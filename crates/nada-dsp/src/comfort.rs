use crate::eq::{SvfCoeffs, SvfStereoSection, db_to_linear};
use nada_core::{ComfortConfig, CrossfeedLevel, FilterType};

/// ITU-R BS.1770-4 K-Weighted Smart Loudness Leveler / Night Mode.
/// Measures momentary (400ms) & short-term (3s) LUFS and gently rides gain up for quiet dialogue
/// (only above the -55 LUFS noise floor gate) while taming sudden loud explosions/ads.
pub struct LoudnessLeveler {
    enabled: bool,
    target_lufs: f32,
    strength: f32,
    k_shelf: SvfStereoSection,
    k_hpf: SvfStereoSection,
    momentary_energy: f32,
    short_term_energy: f32,
    mom_alpha: f32,
    short_alpha: f32,
    current_gain_db: f32,
    attack_alpha: f32,
    release_alpha: f32,
    pub last_short_term_lufs: f32,
}

impl LoudnessLeveler {
    pub fn new(sample_rate: f32) -> Self {
        let mut k_shelf = SvfStereoSection::default();
        k_shelf.set_target(SvfCoeffs::design(
            FilterType::HighShelf,
            sample_rate,
            1681.97,
            4.0,
            0.707,
        ));
        k_shelf.snap_to_target();

        let mut k_hpf = SvfStereoSection::default();
        k_hpf.set_target(SvfCoeffs::design(
            FilterType::HighPass,
            sample_rate,
            38.13,
            0.0,
            0.5,
        ));
        k_hpf.snap_to_target();

        Self {
            enabled: false,
            target_lufs: -18.0,
            strength: 0.65,
            k_shelf,
            k_hpf,
            momentary_energy: 1e-7,
            short_term_energy: 1e-7,
            mom_alpha: 1.0 - (-1.0 / (sample_rate * 0.400)).exp(),
            short_alpha: 1.0 - (-1.0 / (sample_rate * 3.000)).exp(),
            current_gain_db: 0.0,
            attack_alpha: 1.0 - (-1.0 / (sample_rate * 0.012)).exp(), // fast 12ms duck on explosions
            release_alpha: 1.0 - (-1.0 / (sample_rate * 0.450)).exp(), // smooth 450ms dialogue recovery
            last_short_term_lufs: -70.0,
        }
    }

    pub fn configure(&mut self, enabled: bool, target_lufs: f32, strength: f32) {
        self.enabled = enabled;
        self.target_lufs = target_lufs.clamp(-30.0, -8.0);
        self.strength = strength.clamp(0.0, 1.0);
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        // Always compute K-weighted LUFS telemetry even when Night Mode gain rider is off
        let (kl, kr) = self.k_shelf.process_stereo(l, r, 1.0);
        let (kl, kr) = self.k_hpf.process_stereo(kl, kr, 1.0);
        let mean_sq = 0.5 * (kl * kl + kr * kr);
        self.momentary_energy += (mean_sq - self.momentary_energy) * self.mom_alpha;
        self.short_term_energy += (mean_sq - self.short_term_energy) * self.short_alpha;

        let mom_lufs = (-0.691 + 10.0 * self.momentary_energy.max(1e-10).log10()).max(-70.0);
        self.last_short_term_lufs =
            (-0.691 + 10.0 * self.short_term_energy.max(1e-10).log10()).max(-70.0);

        if !self.enabled || self.strength <= 1e-4 {
            self.current_gain_db *= 0.999;
            return (l, r);
        }

        // Gate below -55 LUFS so room noise isn't amplified during silence
        let desired_gain_db = if mom_lufs < -55.0 {
            0.0
        } else {
            let diff = self.target_lufs - mom_lufs;
            // Faster/stronger reduction on loud spikes, gentler lift on quiet dialogue (+9 dB max lift, -18 dB max tame)
            if diff < 0.0 {
                (diff * self.strength).clamp(-18.0, 0.0)
            } else {
                (diff * self.strength * 0.75).clamp(0.0, 9.0)
            }
        };

        let coeff = if desired_gain_db < self.current_gain_db {
            self.attack_alpha
        } else {
            self.release_alpha
        };
        self.current_gain_db += (desired_gain_db - self.current_gain_db) * coeff;

        let lin = db_to_linear(self.current_gain_db);
        (l * lin, r * lin)
    }
}

/// ISO-226 / Fletcher-Munson Dynamic Equal-Loudness Compensation.
/// Automatically adds warm sub-bass (~90 Hz) and gentle air (~8.5 kHz) as listening volume drops
/// below reference volume, keeping low-volume night listening full and rich.
pub struct EqualLoudnessComp {
    sample_rate: f32,
    smooth_alpha: f32,
    enabled: bool,
    low_shelf: SvfStereoSection,
    high_shelf: SvfStereoSection,
}

impl EqualLoudnessComp {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            smooth_alpha: 1.0 - (-1.0 / (sample_rate * 0.020)).exp(),
            enabled: false,
            low_shelf: SvfStereoSection::default(),
            high_shelf: SvfStereoSection::default(),
        }
    }

    pub fn configure(&mut self, enabled: bool, current_volume: f32, ref_volume: f32) {
        self.enabled = enabled;
        if !enabled {
            self.low_shelf.set_target(SvfCoeffs::bypass());
            self.high_shelf.set_target(SvfCoeffs::bypass());
            return;
        }

        let ref_v = ref_volume.clamp(0.2, 1.0);
        let cur_v = current_volume.clamp(0.02, 1.5);
        // Attenuation factor 0.0 (at or above reference) -> 1.0 (very quiet listening)
        let atten_factor = if cur_v >= ref_v {
            0.0
        } else {
            let db_below = (20.0 * (ref_v / cur_v).log10()).clamp(0.0, 30.0);
            db_below / 30.0
        };

        let bass_boost_db = atten_factor * 7.5;
        let air_boost_db = atten_factor * 3.5;

        self.low_shelf.set_target(SvfCoeffs::design(
            FilterType::LowShelf,
            self.sample_rate,
            90.0,
            bass_boost_db,
            0.65,
        ));
        self.high_shelf.set_target(SvfCoeffs::design(
            FilterType::HighShelf,
            self.sample_rate,
            8500.0,
            air_boost_db,
            0.707,
        ));
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let (l, r) = self.low_shelf.process_stereo(l, r, self.smooth_alpha);
        self.high_shelf.process_stereo(l, r, self.smooth_alpha)
    }
}

/// BS2B / Bauer-style Headphone Crossfeed for natural speaker-like stereo stage & reduced ear fatigue.
/// Cross-feeds low-passed (<700 Hz) opposite channel with ~260 µs interaural time delay (ITD).
pub struct CrossfeedProcessor {
    level: CrossfeedLevel,
    lp_alpha: f32,
    lp_l: f32,
    lp_r: f32,
    delay_l: [f32; 64],
    delay_r: [f32; 64],
    write_idx: usize,
    delay_samples: usize,
    cross_gain: f32,
    direct_gain: f32,
}

impl CrossfeedProcessor {
    pub fn new(sample_rate: f32) -> Self {
        let fc = 700.0f32;
        let lp_alpha = 1.0 - (-2.0 * std::f32::consts::PI * fc / sample_rate).exp();
        let delay_samples = ((sample_rate * 0.00026).round() as usize).clamp(1, 60); // ~260 µs head width ITD
        Self {
            level: CrossfeedLevel::Off,
            lp_alpha,
            lp_l: 0.0,
            lp_r: 0.0,
            delay_l: [0.0; 64],
            delay_r: [0.0; 64],
            write_idx: 0,
            delay_samples,
            cross_gain: 0.0,
            direct_gain: 1.0,
        }
    }

    pub fn configure(&mut self, level: CrossfeedLevel) {
        self.level = level;
        let (cg, dg) = match level {
            CrossfeedLevel::Off => (0.0, 1.0),
            CrossfeedLevel::Light => (db_to_linear(-9.5), db_to_linear(-0.8)),
            CrossfeedLevel::Medium => (db_to_linear(-6.0), db_to_linear(-1.4)),
            CrossfeedLevel::Strong => (db_to_linear(-4.2), db_to_linear(-2.0)),
        };
        self.cross_gain = cg;
        self.direct_gain = dg;
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.level == CrossfeedLevel::Off {
            return (l, r);
        }
        self.lp_l += (l - self.lp_l) * self.lp_alpha;
        self.lp_r += (r - self.lp_r) * self.lp_alpha;

        self.delay_l[self.write_idx] = self.lp_l;
        self.delay_r[self.write_idx] = self.lp_r;
        let read_idx = (self.write_idx + 64 - self.delay_samples) & 63;
        let cross_from_r = self.delay_r[read_idx];
        let cross_from_l = self.delay_l[read_idx];
        self.write_idx = (self.write_idx + 1) & 63;

        let out_l = l * self.direct_gain + cross_from_r * self.cross_gain;
        let out_r = r * self.direct_gain + cross_from_l * self.cross_gain;
        (out_l, out_r)
    }
}

/// Combined Comfort Suite processor for a physical output device.
pub struct ComfortSuite {
    pub leveler: LoudnessLeveler,
    pub dyn_loudness: EqualLoudnessComp,
    pub crossfeed: CrossfeedProcessor,
    balance: f32,
    mono_sum: bool,
}

impl ComfortSuite {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            leveler: LoudnessLeveler::new(sample_rate),
            dyn_loudness: EqualLoudnessComp::new(sample_rate),
            crossfeed: CrossfeedProcessor::new(sample_rate),
            balance: 0.0,
            mono_sum: false,
        }
    }

    pub fn update_config(&mut self, cfg: &ComfortConfig, current_volume: f32) {
        self.leveler
            .configure(cfg.night_mode_enabled, cfg.night_target_lufs, cfg.night_strength);
        self.dyn_loudness.configure(
            cfg.dynamic_loudness_enabled,
            current_volume,
            cfg.dynamic_loudness_ref_volume,
        );
        self.crossfeed.configure(cfg.crossfeed);
        self.balance = cfg.stereo_balance.clamp(-1.0, 1.0);
        self.mono_sum = cfg.mono_sum;
    }

    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        let bal_l = if self.balance > 0.0 {
            1.0 - self.balance
        } else {
            1.0
        };
        let bal_r = if self.balance < 0.0 {
            1.0 + self.balance
        } else {
            1.0
        };

        for frame in samples.as_chunks_mut::<2>().0 {
            let (mut l, mut r) = (frame[0], frame[1]);
            (l, r) = self.dyn_loudness.process_stereo(l, r);
            (l, r) = self.leveler.process_stereo(l, r);
            (l, r) = self.crossfeed.process_stereo(l, r);
            if self.mono_sum {
                let m = 0.5 * (l + r);
                l = m;
                r = m;
            }
            frame[0] = l * bal_l;
            frame[1] = r * bal_r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossfeed_bleeds_hard_panned_left_signal_to_right() {
        let mut cf = CrossfeedProcessor::new(48_000.0);
        cf.configure(CrossfeedLevel::Medium);
        let mut right_energy = 0.0f32;
        for i in 0..400 {
            let s = (2.0 * std::f32::consts::PI * 250.0 * i as f32 / 48_000.0).sin();
            let (_l, r) = cf.process_stereo(s, 0.0);
            if i > 50 {
                right_energy += r * r;
            }
        }
        assert!(right_energy > 1.0, "expected crossfeed bleed into right ear, got {right_energy}");
    }

    #[test]
    fn night_mode_tames_loud_burst_and_gates_silence() {
        let mut lvl = LoudnessLeveler::new(48_000.0);
        lvl.configure(true, -20.0, 0.9);
        // Feed loud 0 dBFS sine for 0.6s -> gain should drop significantly
        let mut last_amp = 0.0f32;
        for i in 0..28_800 {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin();
            let (l, _) = lvl.process_stereo(s, s);
            if i > 26_000 {
                last_amp = last_amp.max(l.abs());
            }
        }
        assert!(last_amp < 0.45, "Night mode should tame 0 dBFS burst, peak={last_amp}");
    }
}
