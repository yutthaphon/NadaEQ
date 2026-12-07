use crate::UnmaskingBus;
use crate::eq::{SvfCoeffs, SvfStereoSection, linear_to_db};
use nada_core::{
    AUTOEQ_RT_BAND_COUNT, AUTOEQ_RT_FREQS, AutoEqRealtimeConfig, FilterType, ResponseSpeed,
    TargetToneStyle,
};
use std::sync::Arc;

/// Zero-Latency 12-Band Real-Time Adaptive AutoEQ + Reference Tone Learner + Cross-App Spectral Unmasking.
///
/// Uses a zero-latency constant-Q SVF analysis bank driving 12 smoothly-modulated Cytomic SVF
/// correction peaking filters -> 0.0 ms added audio latency and zero STFT phase artifacts!
pub struct RealtimeAutoEq {
    sample_rate: f32,
    cfg: AutoEqRealtimeConfig,
    /// Analysis constant-Q bandpass detectors (one per critical band)
    detectors: [SvfStereoSection; AUTOEQ_RT_BAND_COUNT],
    /// Correction peaking SVF filters applied directly to the audio path
    correctors: [SvfStereoSection; AUTOEQ_RT_BAND_COUNT],
    /// Smoothed RMS energy per band
    band_env_sq: [f32; AUTOEQ_RT_BAND_COUNT],
    /// Current live adaptive gain delta (dB) per band
    adaptive_gains_db: [f32; AUTOEQ_RT_BAND_COUNT],
    /// Current live cross-app unmasking ducking delta (dB, <= 0.0) per band
    unmask_duck_db: [f32; AUTOEQ_RT_BAND_COUNT],
    /// Combined live gain delta exported to UI visualizer
    combined_gains_db: [f32; AUTOEQ_RT_BAND_COUNT],
    /// Reference learner accumulator
    learned_ref_db: [f32; AUTOEQ_RT_BAND_COUNT],
    learn_frames: u32,
    /// True when input is below silence threshold and gains are safely frozen
    pub is_silence_frozen: bool,
    smooth_alpha: f32,
}

impl RealtimeAutoEq {
    pub fn new(sample_rate: f32) -> Self {
        let mut detectors: [SvfStereoSection; AUTOEQ_RT_BAND_COUNT] =
            std::array::from_fn(|_| SvfStereoSection::default());
        for (i, &fc) in AUTOEQ_RT_FREQS.iter().enumerate() {
            detectors[i].set_target(SvfCoeffs::design(
                FilterType::BandPass,
                sample_rate,
                fc,
                0.0,
                1.6,
            ));
            detectors[i].snap_to_target();
        }
        let correctors: [SvfStereoSection; AUTOEQ_RT_BAND_COUNT] =
            std::array::from_fn(|_| SvfStereoSection::default());

        Self {
            sample_rate,
            cfg: AutoEqRealtimeConfig::default(),
            detectors,
            correctors,
            band_env_sq: [1e-8; AUTOEQ_RT_BAND_COUNT],
            adaptive_gains_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            unmask_duck_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            combined_gains_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            learned_ref_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            learn_frames: 0,
            is_silence_frozen: false,
            smooth_alpha: 1.0 - (-1.0 / (sample_rate * 0.012)).exp(),
        }
    }

    pub fn update_config(&mut self, cfg: AutoEqRealtimeConfig) {
        if cfg.learning_reference && !self.cfg.learning_reference {
            self.learn_frames = 0;
            self.learned_ref_db = [0.0; AUTOEQ_RT_BAND_COUNT];
        }
        self.cfg = cfg;
    }

    pub fn live_gains_db(&self) -> [f32; AUTOEQ_RT_BAND_COUNT] {
        self.combined_gains_db
    }

    pub fn learned_reference_db(&self) -> [f32; AUTOEQ_RT_BAND_COUNT] {
        self.learned_ref_db
    }

    pub fn max_unmask_duck_db(&self) -> f32 {
        self.unmask_duck_db
            .iter()
            .copied()
            .fold(0.0f32, f32::min)
    }

    /// Process a stereo interleaved block:
    /// - Optionally publishes vocal-band energy to `unmask_bus` (when `is_unmask_source = true`, e.g., Discord)
    /// - Optionally receives cross-app vocal ducking from `unmask_bus` (when `unmask_receive = true`, e.g., Spotify/Game)
    /// - Computes & applies zero-latency 12-band Adaptive AutoEQ + Unmasking SVF correction
    pub fn process_interleaved_stereo(
        &mut self,
        samples: &mut [f32],
        is_unmask_source: bool,
        unmask_receive: bool,
        unmask_strength: f32,
        unmask_bus: Option<&Arc<UnmaskingBus>>,
    ) {
        let frames = samples.len() / 2;
        if frames == 0 {
            return;
        }

        let need_analysis = self.cfg.enabled || is_unmask_source || self.cfg.learning_reference;
        let need_correction = self.cfg.enabled || unmask_receive;

        if !need_analysis && !need_correction {
            self.is_silence_frozen = false;
            self.combined_gains_db = [0.0; AUTOEQ_RT_BAND_COUNT];
            return;
        }

        // 1. Measure true stereo broadband RMS and 12-band critical energies (handles R = -L out-of-phase!)
        let mut sum_sq = 0.0f32;
        let mut block_band_sq = [0.0f32; AUTOEQ_RT_BAND_COUNT];

        if need_analysis {
            for frame in samples.as_chunks::<2>().0 {
                let l = if frame[0].is_finite() { frame[0] } else { 0.0 };
                let r = if frame[1].is_finite() { frame[1] } else { 0.0 };
                sum_sq += 0.5 * (l * l + r * r);
                for (det, acc) in self.detectors.iter_mut().zip(block_band_sq.iter_mut()) {
                    let (bp_l, bp_r) = det.process_stereo(l, r, 1.0);
                    *acc += 0.5 * (bp_l * bp_l + bp_r * bp_r);
                }
            }
        }

        let inv_frames = 1.0 / frames as f32;
        let broadband_rms = (sum_sq * inv_frames).sqrt();
        let broadband_dbfs = linear_to_db(broadband_rms);
        let block_sec = frames as f32 / self.sample_rate;

        // Publish vocal-band energies (bands 2..=7: 160 Hz .. 5000 Hz) if this app is a Priority Voice Source
        if is_unmask_source
            && let Some(bus) = unmask_bus
        {
            let speaking = broadband_dbfs > -48.0;
            bus.set_active(speaking);
            for (b, &sq) in block_band_sq.iter().enumerate() {
                let db = if speaking {
                    linear_to_db((sq * inv_frames).sqrt())
                } else {
                    -100.0
                };
                bus.publish_band_db(b, db);
            }
        }

        // 2. Adaptive AutoEQ control law
        let silence_frozen = self.cfg.silence_freeze_enabled
            && broadband_dbfs < self.cfg.silence_threshold_dbfs;
        self.is_silence_frozen = self.cfg.enabled && silence_frozen;

        if (self.cfg.enabled || self.cfg.learning_reference) && !silence_frozen {
            let (attack_sec, release_sec) = match self.cfg.speed {
                ResponseSpeed::Smooth => (0.400, 1.100),
                ResponseSpeed::Medium => (0.120, 0.400),
                ResponseSpeed::Fast => (0.035, 0.150),
            };
            // True block-size-invariant exponential smoothing alpha (`DSP-M7`)
            let env_alpha = (1.0 - (-block_sec / (attack_sec * 0.5)).exp()).clamp(0.005, 0.9);

            let mut band_db = [0.0f32; AUTOEQ_RT_BAND_COUNT];
            let mut mean_band_db = 0.0f32;
            for b in 0..AUTOEQ_RT_BAND_COUNT {
                let sq = (block_band_sq[b] * inv_frames).max(1e-10);
                self.band_env_sq[b] += (sq - self.band_env_sq[b]) * env_alpha;
                band_db[b] = 0.5 * 10.0 * self.band_env_sq[b].max(1e-10).log10();
                mean_band_db += band_db[b];
            }
            mean_band_db /= AUTOEQ_RT_BAND_COUNT as f32;

            // Optional Reference Tone Learning mode (works even when AutoEQ correction is OFF!)
            if self.cfg.learning_reference {
                self.learn_frames = self.learn_frames.saturating_add(1);
                let learn_alpha = (1.0 - (-block_sec / 0.8).exp()).clamp(0.005, 0.5);
                let blend = if self.learn_frames == 1 {
                    1.0
                } else {
                    learn_alpha
                };
                for (ref_db, &b_db) in self.learned_ref_db.iter_mut().zip(band_db.iter()) {
                    let rel = b_db - mean_band_db;
                    *ref_db += (rel - *ref_db) * blend;
                }
            }

            if self.cfg.enabled {
                let target_curve = target_profile_offsets(&self.cfg);
                let max_range = (self.cfg.intensity.clamp(0.0, 1.0) * 6.0).clamp(0.0, 9.0);

                let mut desired = [0.0f32; AUTOEQ_RT_BAND_COUNT];
                let mut mean_delta = 0.0f32;
                for b in 0..AUTOEQ_RT_BAND_COUNT {
                    let rel_energy = band_db[b] - mean_band_db;
                    let raw_delta =
                        (target_curve[b] - rel_energy) * self.cfg.intensity.clamp(0.0, 1.0);
                    desired[b] = raw_delta.clamp(-max_range, max_range);
                    mean_delta += desired[b];
                }
                mean_delta /= AUTOEQ_RT_BAND_COUNT as f32;

                let a_att = (1.0 - (-block_sec / attack_sec).exp()).clamp(0.005, 0.85);
                let a_rel = (1.0 - (-block_sec / release_sec).exp()).clamp(0.002, 0.65);

                for (gain, &des) in self.adaptive_gains_db.iter_mut().zip(desired.iter()) {
                    let goal = (des - mean_delta).clamp(-max_range, max_range);
                    let alpha = if goal.abs() > gain.abs() { a_att } else { a_rel };
                    *gain += (goal - *gain) * alpha;
                }
            }
        }
        if !self.cfg.enabled {
            // Smoothly relax back to 0 dB when toggled off (time-constant normalized)
            let relax = (-block_sec / 0.060).exp();
            for g in &mut self.adaptive_gains_db {
                *g *= relax;
                if g.abs() < 0.02 {
                    *g = 0.0;
                }
            }
        }

        // 3. Cross-App Spectral Unmasking (duck ONLY vocal presence bands 315 Hz..5 kHz when sidechain speaks!)
        let duck_att = (block_sec / 0.015).clamp(0.05, 0.9); // snappy 15ms duck
        let duck_rel = (block_sec / 0.180).clamp(0.02, 0.5); // natural 180ms return
        let strength = unmask_strength.clamp(0.0, 1.0);

        for b in 0..AUTOEQ_RT_BAND_COUNT {
            // Vocal intelligibility window: indices 3..=7 (315, 630, 1250, 2500, 5000 Hz)
            // Leaves bass (40, 80, 160 Hz) and air (8k-17.5k Hz) completely untouched!
            let is_vocal_band = (3..=7).contains(&b);
            let target_duck = if unmask_receive && is_vocal_band && strength > 0.01 {
                if let Some(bus) = unmask_bus {
                    if bus.is_active() {
                        let sc_db = bus.read_band_db(b);
                        // Map sidechain voice energy (-48 dB .. -12 dB) -> 0 .. -9.0 dB duck
                        let norm = ((sc_db + 48.0) / 36.0).clamp(0.0, 1.0);
                        -9.0 * norm * strength
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let alpha = if target_duck < self.unmask_duck_db[b] {
                duck_att
            } else {
                duck_rel
            };
            self.unmask_duck_db[b] += (target_duck - self.unmask_duck_db[b]) * alpha;
        }

        // 4. Combine Adaptive AutoEQ + Cross-App Unmasking and update 12 zero-latency SVF correctors
        let mut any_active_band = false;
        for (b, &fc) in AUTOEQ_RT_FREQS.iter().enumerate() {
            let total_db = (self.adaptive_gains_db[b] + self.unmask_duck_db[b]).clamp(-12.0, 9.0);
            self.combined_gains_db[b] = total_db;
            if total_db.abs() > 0.05 {
                any_active_band = true;
                self.correctors[b].set_target(SvfCoeffs::design(
                    FilterType::Peaking,
                    self.sample_rate,
                    fc,
                    total_db,
                    1.45,
                ));
            } else {
                self.correctors[b].set_target(SvfCoeffs::bypass());
            }
        }

        if !any_active_band {
            return;
        }

        let sa = self.smooth_alpha;
        for frame in samples.as_chunks_mut::<2>().0 {
            let mut l = frame[0];
            let mut r = frame[1];
            for b in 0..AUTOEQ_RT_BAND_COUNT {
                if self.combined_gains_db[b].abs() > 0.05 {
                    let (nl, nr) = self.correctors[b].process_stereo(l, r, sa);
                    l = nl;
                    r = nr;
                }
            }
            frame[0] = l;
            frame[1] = r;
        }
    }
}

/// Perceptual target curve offsets (in dB relative to flat constant-Q pink-noise energy)
/// across the 12 critical bands: [40, 80, 160, 315, 630, 1250, 2500, 5000, 8000, 11000, 14000, 17500 Hz].
fn target_profile_offsets(cfg: &AutoEqRealtimeConfig) -> [f32; AUTOEQ_RT_BAND_COUNT] {
    match cfg.target_style {
        TargetToneStyle::Balanced => [
            1.2, 1.0, 0.2, -0.3, 0.0, 0.4, 0.6, 0.2, -0.4, -0.8, -1.0, -1.1,
        ],
        TargetToneStyle::VocalClarity => [
            -1.2, -1.0, -2.0, -1.6, 0.5, 2.2, 2.8, 1.5, -0.8, -0.4, 0.0, 0.0,
        ],
        TargetToneStyle::WarmCinema => [
            2.6, 2.4, 1.0, 0.2, 0.0, 0.2, -0.4, -1.6, -2.0, -1.4, -0.6, -0.4,
        ],
        TargetToneStyle::FpsTactical => [
            -3.0, -2.6, -1.4, -0.6, 0.6, 2.5, 3.6, 3.2, 1.0, -0.5, -1.2, -1.6,
        ],
        TargetToneStyle::CustomReference => cfg.custom_reference_db,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn make_sine_block(freq: f32, sr: f32, frames: usize, amp: f32) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * freq * i as f32 / sr).sin() * amp;
            out[i * 2] = s;
            out[i * 2 + 1] = s;
        }
        out
    }

    #[test]
    fn silence_freeze_locks_gains_without_noise_floor_boost() {
        let sr = 48_000.0;
        let mut aeq = RealtimeAutoEq::new(sr);
        let cfg = AutoEqRealtimeConfig {
            enabled: true,
            intensity: 1.0,
            speed: ResponseSpeed::Fast,
            silence_freeze_enabled: true,
            ..AutoEqRealtimeConfig::default()
        };
        aeq.update_config(cfg);

        for _ in 0..15 {
            let mut b = make_sine_block(160.0, sr, 480, 0.5);
            aeq.process_interleaved_stereo(&mut b, false, false, 0.0, None);
        }
        let frozen_snapshot = aeq.live_gains_db();
        assert!(!aeq.is_silence_frozen);

        for _ in 0..20 {
            let mut silent = vec![0.0f32; 480 * 2];
            aeq.process_interleaved_stereo(&mut silent, false, false, 0.0, None);
        }
        assert!(aeq.is_silence_frozen);
        let after_silence = aeq.live_gains_db();
        for (i, (&after_g, &frozen_g)) in after_silence
            .iter()
            .zip(frozen_snapshot.iter())
            .enumerate()
        {
            assert!(
                (after_g - frozen_g).abs() < 1e-5,
                "band {i} drifted during silence freeze: {after_g} vs {frozen_g}"
            );
        }
    }

    #[test]
    fn adaptive_autoeq_cuts_boomy_160hz_resonance() {
        let sr = 48_000.0;
        let mut aeq = RealtimeAutoEq::new(sr);
        let cfg = AutoEqRealtimeConfig {
            enabled: true,
            target_style: TargetToneStyle::Balanced,
            intensity: 0.85,
            speed: ResponseSpeed::Fast,
            ..AutoEqRealtimeConfig::default()
        };
        aeq.update_config(cfg);

        for _ in 0..40 {
            let mut boom = make_sine_block(160.0, sr, 480, 0.6);
            aeq.process_interleaved_stereo(&mut boom, false, false, 0.0, None);
        }
        let gains = aeq.live_gains_db();
        assert!(
            gains[2] < -1.5,
            "expected negative cut at boomy 160Hz (band 2), got {:.2} dB",
            gains[2]
        );
    }

    #[test]
    fn autoeq_detects_out_of_phase_stereo_and_learns_when_disabled() {
        let sr = 48_000.0;
        let mut aeq = RealtimeAutoEq::new(sr);
        aeq.update_config(AutoEqRealtimeConfig {
            enabled: false,
            learning_reference: true,
            silence_freeze_enabled: true,
            ..AutoEqRealtimeConfig::default()
        });

        // Out-of-phase R = -L stereo signal MUST NOT trigger silence freeze (`DSP-M6`)
        for _ in 0..20 {
            let mut buf = vec![0.0f32; 480 * 2];
            for i in 0..480 {
                let s = (2.0 * PI * 1250.0 * i as f32 / sr).sin() * 0.5;
                buf[i * 2] = s;
                buf[i * 2 + 1] = -s;
            }
            aeq.process_interleaved_stereo(&mut buf, false, false, 0.0, None);
        }
        assert!(!aeq.is_silence_frozen);
        let learned = aeq.learned_reference_db();
        assert!(
            learned[5] > 1.0,
            "Reference learner should work even with AutoEQ off and detect 1250Hz R=-L signal, got {:?}",
            learned
        );
    }

    #[test]
    fn cross_app_unmasking_ducks_vocal_bands_preserving_bass() {
        let sr = 48_000.0;
        let bus = Arc::new(UnmaskingBus::new());
        let mut discord = RealtimeAutoEq::new(sr);
        let mut spotify = RealtimeAutoEq::new(sr);

        // Discord speaks strongly around 1250 Hz (band 5)
        for _ in 0..10 {
            let mut voice = make_sine_block(1250.0, sr, 480, 0.5);
            discord.process_interleaved_stereo(&mut voice, true, false, 0.0, Some(&bus));
        }

        // Spotify receives unmasking with strength 1.0
        for _ in 0..15 {
            let mut music = make_sine_block(60.0, sr, 480, 0.5);
            spotify.process_interleaved_stereo(&mut music, false, true, 1.0, Some(&bus));
        }
        let sp_gains = spotify.live_gains_db();
        // Band 5 (1250 Hz vocal presence) should duck sharply, while Band 0 (40 Hz bass) stays 0.0 dB!
        assert!(
            sp_gains[5] < -2.0,
            "expected vocal unmasking duck at 1250Hz (band 5), got {:.2} dB",
            sp_gains[5]
        );
        assert!(
            sp_gains[0].abs() < 0.01,
            "bass band 0 (40Hz) must remain untouched, got {:.2} dB",
            sp_gains[0]
        );
    }
}
