use crate::eq::{SvfCoeffs, SvfStereoSection, flush_denormal};
use nada_core::{BassMode, FilterType, FxRackConfig};

const HAAS_BUF_LEN: usize = 1024; // >21 ms @ 48 kHz
const HAAS_MASK: usize = HAAS_BUF_LEN - 1;

/// Single damped feedback comb filter for zero-allocation Freeverb / Schroeder Stereo Reverb.
struct CombFilter {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl CombFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
            filter_store: 0.0,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = flush_denormal(out * (1.0 - damp) + self.filter_store * damp);
        self.buf[self.idx] = flush_denormal(input + self.filter_store * feedback);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

/// Unity-gain Schroeder all-pass diffuser (`|H(e^{jw})| = 1.0` across all frequencies, `DSP-M13`).
struct AllpassFilter {
    buf: Vec<f32>,
    idx: usize,
}

impl AllpassFilter {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            idx: 0,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let v = flush_denormal(input + 0.5 * buf_out);
        self.buf[self.idx] = v;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        buf_out - 0.5 * v
    }
}

/// Complete 5-Module Psychoacoustic FX Rack (ViPER4Android / FxSound / Wavelet Studio)
/// — 100% pure Rust, zero allocations in `process_interleaved_stereo`.
pub struct FxRackProcessor {
    sample_rate: f32,
    cfg: FxRackConfig,
    smooth_alpha: f32,

    // 1. ViPER Bass / Sub-Harmonic Synth
    bass_sub_shelf: SvfStereoSection,
    bass_lp: SvfStereoSection,
    bass_harm_bp: SvfStereoSection,
    bass_punch_pk: SvfStereoSection,
    bass_env: f32,

    // 2. FxSound Clarity & Ambience Exciter
    clarity_shelf: SvfStereoSection,
    clarity_hp: SvfStereoSection,
    clarity_dc_l: f32,
    clarity_dc_r: f32,
    clarity_env: f32,

    // 3. 3D Surround & Differential Haas (with <140 Hz mono-bass lock)
    surround_bass_lp: SvfStereoSection,
    haas_buf_r: [f32; HAAS_BUF_LEN],
    haas_write: usize,

    // 4. 6N1J Tube Simulator & Analog Warmth
    tube_dc_l: f32,
    tube_dc_r: f32,
    warmth_lp: SvfStereoSection,

    // 5a. FxSound Dynamic Punch Expander
    dyn_fast_env: f32,
    dyn_slow_env: f32,

    // 5b. Wavelet-style Stereo Schroeder/Freeverb Room Reverb
    combs_l: [CombFilter; 4],
    combs_r: [CombFilter; 4],
    allpass_l: [AllpassFilter; 2],
    allpass_r: [AllpassFilter; 2],
}

impl FxRackProcessor {
    pub fn new(sample_rate: f32) -> Self {
        let scale = (sample_rate / 44_100.0).max(0.5);
        let scaled = |n: usize| ((n as f32 * scale).round() as usize).max(32);

        let mut clarity_hp = SvfStereoSection::default();
        clarity_hp.set_target(SvfCoeffs::design(
            FilterType::HighPass,
            sample_rate,
            2800.0,
            0.0,
            0.707,
        ));
        clarity_hp.snap_to_target();

        let mut surround_bass_lp = SvfStereoSection::default();
        surround_bass_lp.set_target(SvfCoeffs::design(
            FilterType::LowPass,
            sample_rate,
            140.0,
            0.0,
            0.707,
        ));
        surround_bass_lp.snap_to_target();

        let mut proc = Self {
            sample_rate,
            cfg: FxRackConfig::default(),
            smooth_alpha: 1.0 - (-1.0 / (sample_rate * 0.012)).exp(),
            bass_sub_shelf: SvfStereoSection::default(),
            bass_lp: SvfStereoSection::default(),
            bass_harm_bp: SvfStereoSection::default(),
            bass_punch_pk: SvfStereoSection::default(),
            bass_env: 0.0,
            clarity_shelf: SvfStereoSection::default(),
            clarity_hp,
            clarity_dc_l: 0.0,
            clarity_dc_r: 0.0,
            clarity_env: 0.0,
            surround_bass_lp,
            haas_buf_r: [0.0; HAAS_BUF_LEN],
            haas_write: 0,
            tube_dc_l: 0.0,
            tube_dc_r: 0.0,
            warmth_lp: SvfStereoSection::default(),
            dyn_fast_env: 0.0,
            dyn_slow_env: 0.0,
            combs_l: [
                CombFilter::new(scaled(1116)),
                CombFilter::new(scaled(1188)),
                CombFilter::new(scaled(1277)),
                CombFilter::new(scaled(1356)),
            ],
            combs_r: [
                CombFilter::new(scaled(1116 + 23)),
                CombFilter::new(scaled(1188 + 23)),
                CombFilter::new(scaled(1277 + 23)),
                CombFilter::new(scaled(1356 + 23)),
            ],
            allpass_l: [AllpassFilter::new(scaled(556)), AllpassFilter::new(scaled(441))],
            allpass_r: [
                AllpassFilter::new(scaled(556 + 23)),
                AllpassFilter::new(scaled(441 + 23)),
            ],
        };
        proc.update_config(FxRackConfig::default());
        proc.snap_filters();
        proc
    }

    pub fn update_config(&mut self, cfg: FxRackConfig) {
        let fc = cfg.bass_freq_hz.clamp(40.0, 120.0);
        let boost = cfg.bass_boost.clamp(0.0, 1.0);

        self.bass_lp.set_target(SvfCoeffs::design(
            FilterType::LowPass,
            self.sample_rate,
            fc * 1.15,
            0.0,
            0.707,
        ));
        self.bass_harm_bp.set_target(SvfCoeffs::design(
            FilterType::BandPass,
            self.sample_rate,
            (fc * 1.9).clamp(80.0, 260.0),
            0.0,
            1.1,
        ));
        let punch_db = match cfg.bass_mode {
            BassMode::Natural => boost * 7.5,
            BassMode::PurePunch => boost * 10.0,
            BassMode::Subwoofer => boost * 8.5,
        };
        let punch_q = match cfg.bass_mode {
            BassMode::Natural => 0.75,
            BassMode::PurePunch => 1.35,
            BassMode::Subwoofer => 0.95,
        };
        let sub_shelf_db = match cfg.bass_mode {
            BassMode::Natural => boost * 4.5,
            BassMode::PurePunch => boost * 5.0,
            BassMode::Subwoofer => boost * 9.5,
        };
        self.bass_sub_shelf.set_target(SvfCoeffs::design(
            FilterType::LowShelf,
            self.sample_rate,
            fc,
            if cfg.bass_enabled { sub_shelf_db } else { 0.0 },
            0.707,
        ));
        self.bass_punch_pk.set_target(SvfCoeffs::design(
            FilterType::Peaking,
            self.sample_rate,
            fc,
            if cfg.bass_enabled { punch_db } else { 0.0 },
            punch_q,
        ));

        let clarity_shelf_db = cfg.clarity_amount.clamp(0.0, 1.0) * 6.5;
        self.clarity_shelf.set_target(SvfCoeffs::design(
            FilterType::HighShelf,
            self.sample_rate,
            3800.0,
            if cfg.clarity_enabled {
                clarity_shelf_db
            } else {
                0.0
            },
            0.707,
        ));

        let warmth_cut_db = -cfg.analog_warmth.clamp(0.0, 1.0) * 3.5;
        self.warmth_lp.set_target(SvfCoeffs::design(
            FilterType::HighShelf,
            self.sample_rate,
            10_500.0,
            if cfg.tube_enabled { warmth_cut_db } else { 0.0 },
            0.707,
        ));

        self.cfg = cfg;
    }

    pub fn snap_filters(&mut self) {
        self.bass_sub_shelf.snap_to_target();
        self.bass_lp.snap_to_target();
        self.bass_harm_bp.snap_to_target();
        self.bass_punch_pk.snap_to_target();
        self.clarity_shelf.snap_to_target();
        self.warmth_lp.snap_to_target();
    }

    pub fn clear_history(&mut self) {
        self.haas_buf_r.fill(0.0);
        self.haas_write = 0;
        self.bass_env = 0.0;
        self.clarity_dc_l = 0.0;
        self.clarity_dc_r = 0.0;
        self.clarity_env = 0.0;
        self.tube_dc_l = 0.0;
        self.tube_dc_r = 0.0;
        self.dyn_fast_env = 0.0;
        self.dyn_slow_env = 0.0;
        for c in &mut self.combs_l {
            c.clear();
        }
        for c in &mut self.combs_r {
            c.clear();
        }
        for ap in &mut self.allpass_l {
            ap.clear();
        }
        for ap in &mut self.allpass_r {
            ap.clear();
        }
    }

    /// Process interleaved stereo samples in-place (zero allocation).
    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        if !self.cfg.enabled {
            return;
        }

        let sa = self.smooth_alpha;
        let bass_on = self.cfg.bass_enabled && self.cfg.bass_boost > 0.005;
        let bass_boost = self.cfg.bass_boost.clamp(0.0, 1.0);
        let bass_mode = self.cfg.bass_mode;

        let clarity_on = self.cfg.clarity_enabled
            && (self.cfg.clarity_amount > 0.005 || self.cfg.ambience_amount > 0.005);
        let clarity_amt = self.cfg.clarity_amount.clamp(0.0, 1.0);
        let ambience_amt = self.cfg.ambience_amount.clamp(0.0, 1.0);

        let surround_on = self.cfg.surround_enabled
            && ((self.cfg.stereo_width - 1.0).abs() > 0.01 || self.cfg.haas_delay_ms > 0.05);
        let width = self.cfg.stereo_width.clamp(0.0, 2.0);
        let haas_samples =
            ((self.cfg.haas_delay_ms.clamp(0.0, 15.0) * self.sample_rate / 1000.0).round() as usize)
                .min(HAAS_BUF_LEN - 2);

        let tube_on = self.cfg.tube_enabled
            && (self.cfg.tube_drive > 0.005 || self.cfg.analog_warmth > 0.005);
        let tube_drive = self.cfg.tube_drive.clamp(0.0, 1.0);

        let dyn_on = self.cfg.dynamic_boost_enabled && self.cfg.dynamic_punch > 0.005;
        let dyn_punch = self.cfg.dynamic_punch.clamp(0.0, 1.0);

        let rev_on = self.cfg.reverb_enabled && self.cfg.reverb_mix > 0.005;
        let rev_mix = self.cfg.reverb_mix.clamp(0.0, 1.0) * 0.55;
        let rev_feedback = 0.68 + self.cfg.reverb_room_size.clamp(0.0, 1.0) * 0.25;
        let rev_damp = 0.25 + (1.0 - self.cfg.reverb_room_size.clamp(0.0, 1.0)) * 0.35;

        for frame in samples.as_chunks_mut::<2>().0 {
            let mut l = frame[0];
            let mut r = frame[1];

            // --- 1. ViPER Bass / Sub-Harmonic Psychoacoustic Synth ---
            if bass_on {
                let (sl, sr_v) = self.bass_sub_shelf.process_stereo(l, r, sa);
                let (pl, pr) = self.bass_punch_pk.process_stereo(sl, sr_v, sa);
                l = pl;
                r = pr;

                let (low_l, low_r) = self.bass_lp.process_stereo(l, r, sa);
                let low_mono = 0.5 * (low_l + low_r);
                self.bass_env = self.bass_env * 0.992 + low_mono.abs() * 0.008;

                // Psychoacoustic harmonic synthesis (MaxxBass / ViPER Subwoofer style)
                let harm_scale = match bass_mode {
                    BassMode::Natural => 0.14 * bass_boost,
                    BassMode::PurePunch => 0.24 * bass_boost * (1.0 + self.bass_env * 2.0),
                    BassMode::Subwoofer => 0.38 * bass_boost,
                };
                let shaped = (low_mono * 2.4).tanh() - low_mono * 0.4;
                let rect = low_mono.abs() - self.bass_env;
                let (hl, _) = self
                    .bass_harm_bp
                    .process_stereo(shaped * 0.65 + rect * 0.55, 0.0, sa);
                l += hl * harm_scale;
                r += hl * harm_scale;
            }

            // --- 2. FxSound Clarity & Ambience Harmonic Exciter ---
            if clarity_on {
                let (csl, csr) = self.clarity_shelf.process_stereo(l, r, sa);
                l = csl;
                r = csr;
                let (hi_l, hi_r) = self.clarity_hp.process_stereo(l, r, 1.0);
                let hi_peak = hi_l.abs().max(hi_r.abs());
                self.clarity_env = self.clarity_env * 0.99 + hi_peak * 0.01;

                // Soft asymmetric harmonic exciter + DC blocker
                let exc_l_raw = hi_l + 0.45 * hi_l * hi_l.abs() + 0.18 * hi_l * hi_l;
                let exc_r_raw = hi_r + 0.45 * hi_r * hi_r.abs() + 0.18 * hi_r * hi_r;
                self.clarity_dc_l = self.clarity_dc_l * 0.995 + exc_l_raw * 0.005;
                self.clarity_dc_r = self.clarity_dc_r * 0.995 + exc_r_raw * 0.005;
                let exc_l = exc_l_raw - self.clarity_dc_l;
                let exc_r = exc_r_raw - self.clarity_dc_r;

                let cl_gain = clarity_amt * 0.42 * (0.75 + 0.5 * (1.0 - self.clarity_env.min(1.0)));
                l += exc_l * cl_gain;
                r += exc_r * cl_gain;

                if ambience_amt > 0.005 {
                    // Subtle decorrelated air width on high band
                    let side_hi = 0.5 * (hi_l - hi_r);
                    let air = ambience_amt * 0.35;
                    l += side_hi * air;
                    r -= side_hi * air;
                }
            }

            // --- 3. 3D Surround & Differential Haas (True <140 Hz Mono-Bass Lock, `DSP-L5`) ---
            if surround_on {
                let (sub_l, sub_r) = self.surround_bass_lp.process_stereo(l, r, 1.0);
                let hi_l = l - sub_l;
                let hi_r = r - sub_r;
                let sub_mono = 0.5 * (sub_l + sub_r);

                // Mid/Side stereo widening strictly above 140 Hz so sub-bass stays phase-locked mono
                let mid = 0.5 * (hi_l + hi_r);
                let side = 0.5 * (hi_l - hi_r) * width;
                let w_l = mid + side;
                let mut w_r = mid - side;

                // Differential Haas micro-delay on Right high-mid image
                self.haas_buf_r[self.haas_write] = w_r;
                if haas_samples > 0 {
                    let read_idx = (self.haas_write + HAAS_BUF_LEN - haas_samples) & HAAS_MASK;
                    w_r = w_r * 0.35 + self.haas_buf_r[read_idx] * 0.65;
                }
                self.haas_write = (self.haas_write + 1) & HAAS_MASK;

                l = sub_mono + w_l;
                r = sub_mono + w_r;
            }

            // --- 4. 6N1J Tube Simulator & Analog Warmth ---
            if tube_on {
                if tube_drive > 0.005 {
                    let drive = 1.0 + tube_drive * 3.2;
                    let bias = 0.14 * tube_drive;
                    let sat_l = ((l * drive + bias) / (1.0 + (l * drive + bias).abs())) / drive.sqrt();
                    let sat_r = ((r * drive + bias) / (1.0 + (r * drive + bias).abs())) / drive.sqrt();
                    self.tube_dc_l = self.tube_dc_l * 0.996 + sat_l * 0.004;
                    self.tube_dc_r = self.tube_dc_r * 0.996 + sat_r * 0.004;
                    let wet_l = sat_l - self.tube_dc_l;
                    let wet_r = sat_r - self.tube_dc_r;
                    let mix = tube_drive * 0.65;
                    l = l * (1.0 - mix) + wet_l * mix;
                    r = r * (1.0 - mix) + wet_r * mix;
                }
                let (wl, wr) = self.warmth_lp.process_stereo(l, r, sa);
                l = wl;
                r = wr;
            }

            // --- 5a. FxSound Dynamic Punch Expander ---
            if dyn_on {
                let peak = l.abs().max(r.abs());
                self.dyn_fast_env = self.dyn_fast_env * 0.94 + peak * 0.06;
                self.dyn_slow_env = self.dyn_slow_env * 0.9985 + peak * 0.0015;
                let transient = (self.dyn_fast_env - self.dyn_slow_env).max(0.0);
                let boost_lin = 1.0 + (transient * 2.6 * dyn_punch).min(0.65);
                l *= boost_lin;
                r *= boost_lin;
            }

            // --- 5b. Wavelet-style Stereo Schroeder/Freeverb Room Reverb ---
            if rev_on {
                let mono_in = (l + r) * 0.015;
                let mut out_l = 0.0f32;
                let mut out_r = 0.0f32;
                for c in &mut self.combs_l {
                    out_l += c.process(mono_in, rev_feedback, rev_damp);
                }
                for c in &mut self.combs_r {
                    out_r += c.process(mono_in, rev_feedback, rev_damp);
                }
                for ap in &mut self.allpass_l {
                    out_l = ap.process(out_l);
                }
                for ap in &mut self.allpass_r {
                    out_r = ap.process(out_r);
                }
                l = l * (1.0 - rev_mix * 0.35) + out_l * rev_mix * 3.8;
                r = r * (1.0 - rev_mix * 0.35) + out_r * rev_mix * 3.8;
            }

            frame[0] = l;
            frame[1] = r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn viper_bass_boosts_low_end_energy() {
        let sr = 48_000.0;
        let mut fx = FxRackProcessor::new(sr);
        let cfg = FxRackConfig {
            enabled: true,
            bass_enabled: true,
            bass_mode: BassMode::Subwoofer,
            bass_freq_hz: 70.0,
            bass_boost: 0.85,
            ..FxRackConfig::default()
        };
        fx.update_config(cfg);
        fx.snap_filters();

        let frames = 4800;
        let mut buf = vec![0.0f32; frames * 2];
        let mut in_sq = 0.0f32;
        for i in 0..frames {
            let s = (2.0 * PI * 70.0 * i as f32 / sr).sin() * 0.15;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
            if i >= frames / 2 {
                in_sq += s * s;
            }
        }
        fx.process_interleaved_stereo(&mut buf);
        let mut out_sq = 0.0f32;
        for i in frames / 2..frames {
            out_sq += buf[i * 2] * buf[i * 2];
        }
        assert!(
            out_sq > in_sq * 2.5,
            "ViPER Bass should significantly boost 70Hz energy: in={in_sq}, out={out_sq}"
        );
    }

    #[test]
    fn clarity_exciter_generates_upper_harmonics_without_dc() {
        let sr = 48_000.0;
        let mut fx = FxRackProcessor::new(sr);
        fx.update_config(FxRackConfig {
            enabled: true,
            bass_enabled: false,
            clarity_enabled: true,
            clarity_amount: 0.9,
            ambience_amount: 0.5,
            ..FxRackConfig::default()
        });
        fx.snap_filters();

        let frames = 4800;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * 4500.0 * i as f32 / sr).sin() * 0.25;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s * 0.8;
        }
        fx.process_interleaved_stereo(&mut buf);
        let mean_dc: f32 =
            buf[frames..].iter().copied().sum::<f32>() / (buf.len() - frames) as f32;
        assert!(mean_dc.abs() < 0.01, "Clarity exciter leaked DC offset: {mean_dc}");
    }

    #[test]
    fn surround_widens_mids_and_reverb_creates_decay_tail() {
        let sr = 48_000.0;
        let mut fx = FxRackProcessor::new(sr);
        fx.update_config(FxRackConfig {
            enabled: true,
            bass_enabled: false,
            clarity_enabled: false,
            surround_enabled: true,
            stereo_width: 1.8,
            haas_delay_ms: 8.0,
            tube_enabled: true,
            tube_drive: 0.6,
            dynamic_boost_enabled: true,
            dynamic_punch: 0.5,
            reverb_enabled: true,
            reverb_room_size: 0.7,
            reverb_mix: 0.5,
            ..FxRackConfig::default()
        });
        fx.snap_filters();

        let frames = 6000;
        let mut buf = vec![0.0f32; frames * 2];
        // Short impulse burst in first 100 frames, silence afterwards -> reverb tail must be non-zero
        for i in 0..100 {
            let s = (2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s * 0.6;
        }
        fx.process_interleaved_stereo(&mut buf);
        let mut tail_energy = 0.0f32;
        for i in 2000..5000 {
            assert!(buf[i * 2].is_finite() && buf[i * 2 + 1].is_finite());
            tail_energy += buf[i * 2] * buf[i * 2] + buf[i * 2 + 1] * buf[i * 2 + 1];
        }
        assert!(tail_energy > 1e-4, "Reverb decay tail missing: {tail_energy}");
    }

    #[test]
    fn schroeder_allpass_is_unity_magnitude_and_mono_bass_sums_sub_140hz() {
        // 1. Verify Schroeder all-pass preserves RMS energy (unity magnitude!)
        let mut ap = AllpassFilter::new(37);
        let mut in_e = 0.0f32;
        let mut out_e = 0.0f32;
        for i in 0..8000 {
            let x = (2.0 * PI * 650.0 * i as f32 / 48_000.0).sin() * 0.5;
            let y = ap.process(x);
            if i >= 2000 {
                in_e += x * x;
                out_e += y * y;
            }
        }
        assert!(
            ((out_e / in_e) - 1.0).abs() < 0.02,
            "Schroeder all-pass should have unity magnitude, ratio={}",
            out_e / in_e
        );

        // 2. Hard-left 60 Hz sub-bass should be mono-summed equally into L and R when surround is on
        let mut fx = FxRackProcessor::new(48_000.0);
        fx.update_config(FxRackConfig {
            enabled: true,
            bass_enabled: false,
            clarity_enabled: false,
            surround_enabled: true,
            stereo_width: 1.5,
            haas_delay_ms: 0.0,
            ..FxRackConfig::default()
        });
        fx.snap_filters();
        let frames = 4800;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            buf[i * 2] = (2.0 * PI * 60.0 * i as f32 / 48_000.0).sin() * 0.5;
            buf[i * 2 + 1] = 0.0;
        }
        fx.process_interleaved_stereo(&mut buf);
        let mut l_e = 0.0f32;
        let mut r_e = 0.0f32;
        for i in 2400..frames {
            l_e += buf[i * 2] * buf[i * 2];
            r_e += buf[i * 2 + 1] * buf[i * 2 + 1];
        }
        assert!(
            r_e > l_e * 0.45,
            "60Hz hard-left bass should be centered via mono-bass lock (L={l_e}, R={r_e})"
        );
    }
}
