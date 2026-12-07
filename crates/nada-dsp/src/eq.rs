use crate::convolution::{CONV_PARTITION_SIZE, LoadedImpulse, StereoConvolver};
use nada_core::{
    EqBand, EqMode, EqProfile, FilterType, GRAPHIC_10_FREQS, GRAPHIC_31_FREQS,
    MAX_PARAMETRIC_BANDS, PhaseMode,
};
use realfft::RealFftPlanner;
use realfft::num_complex::Complex;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

pub const LINEAR_PHASE_FIR_LEN: usize = 1025;
pub const LINEAR_PHASE_HALF_DELAY: usize = LINEAR_PHASE_FIR_LEN / 2; // 512 frames
pub const LINEAR_PHASE_TOTAL_LATENCY: usize = CONV_PARTITION_SIZE + LINEAR_PHASE_HALF_DELAY; // 768 frames

/// Portable zero-unsafe denormal & non-finite state scrubber for recursive IIR/SVF states.
#[inline]
pub fn flush_denormal(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < 1e-30 {
        0.0
    } else {
        x
    }
}

#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

#[inline]
pub fn linear_to_db(lin: f32) -> f32 {
    20.0 * lin.max(1e-6).log10()
}

/// Cytomic Linear Trapezoidal Integrated State Variable Filter coefficients (Andrew Simper).
/// Unconditionally stable under fast audio-rate modulation (dragging nodes or real-time AutoEQ).
#[derive(Debug, Clone, Copy)]
pub struct SvfCoeffs {
    pub a1: f32,
    pub a2: f32,
    pub a3: f32,
    pub m0: f32,
    pub m1: f32,
    pub m2: f32,
}

impl Default for SvfCoeffs {
    fn default() -> Self {
        Self::bypass()
    }
}

impl SvfCoeffs {
    pub const fn bypass() -> Self {
        Self {
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            m0: 1.0,
            m1: 0.0,
            m2: 0.0,
        }
    }

    pub fn design(
        filter_type: FilterType,
        sample_rate: f32,
        freq_hz: f32,
        gain_db: f32,
        q: f32,
    ) -> Self {
        let nyquist = (sample_rate * 0.49).max(100.0);
        let fc = freq_hz.clamp(10.0, nyquist);
        let q = q.clamp(0.1, 24.0);
        let g = (PI * fc / sample_rate).tan();

        match filter_type {
            FilterType::LowPass => {
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 0.0,
                    m1: 0.0,
                    m2: 1.0,
                }
            }
            FilterType::HighPass => {
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 1.0,
                    m1: -k,
                    m2: -1.0,
                }
            }
            FilterType::BandPass => {
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 0.0,
                    m1: k,
                    m2: 0.0,
                }
            }
            FilterType::Notch => {
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 1.0,
                    m1: -k,
                    m2: 0.0,
                }
            }
            FilterType::Peaking => {
                if gain_db.abs() < 1e-4 {
                    return Self::bypass();
                }
                let a_sqrt = 10.0f32.powf(gain_db / 40.0);
                let k = 1.0 / (q * a_sqrt);
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 1.0,
                    m1: k * (a_sqrt * a_sqrt - 1.0),
                    m2: 0.0,
                }
            }
            FilterType::LowShelf => {
                if gain_db.abs() < 1e-4 {
                    return Self::bypass();
                }
                let a_sqrt = 10.0f32.powf(gain_db / 40.0);
                let gs = g / a_sqrt.sqrt();
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + gs * (gs + k));
                let a2 = gs * a1;
                let a3 = gs * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 1.0,
                    m1: k * (a_sqrt - 1.0),
                    m2: a_sqrt * a_sqrt - 1.0,
                }
            }
            FilterType::HighShelf => {
                if gain_db.abs() < 1e-4 {
                    return Self::bypass();
                }
                let a_sqrt = 10.0f32.powf(gain_db / 40.0);
                let gs = g * a_sqrt.sqrt();
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + gs * (gs + k));
                let a2 = gs * a1;
                let a3 = gs * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: a_sqrt * a_sqrt,
                    m1: k * (1.0 - a_sqrt) * a_sqrt,
                    m2: 1.0 - a_sqrt * a_sqrt,
                }
            }
            // Tilt is handled as 2 paired shelves in `BandFilter`; single section falls back to HighShelf
            FilterType::Tilt => Self::design(FilterType::HighShelf, sample_rate, fc, gain_db * 0.5, 0.707),
            // 2nd-order All-Pass Phase Alignment filter: exact 0.0 dB unity magnitude, smooth 0..-360 deg phase rotation (-180 deg at fc)
            FilterType::AllPass => {
                let k = 1.0 / q;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                Self {
                    a1,
                    a2,
                    a3,
                    m0: 1.0,
                    m1: -2.0 * k,
                    m2: 0.0,
                }
            }
        }
    }

    /// Evaluate exact complex magnitude squared |H(e^{jw})|^2 of this Cytomic SVF section at `freq_hz`.
    pub fn magnitude_sq(&self, freq_hz: f32, sample_rate: f32) -> f32 {
        // Bilinear transform: s_norm = j * tan(pi * f / fs)
        // Standard SVF transfer function via (a1, a2, a3, m0, m1, m2):
        // Note: H_bp = g*s / (s^2 + k*s + g^2) in normalized s = j * w_p where w_p = tan(pi*f/fs).
        // Derive directly in z-domain from difference equations for exactness!
        let w = 2.0 * PI * freq_hz / sample_rate;
        let cos_w = w.cos() as f64;
        let sin_w = w.sin() as f64;
        // z^-1 = cos(w) - j*sin(w), let d = (1 - z^-1)/(1 + z^-1) = j * tan(w/2)
        let t = (w * 0.5).tan() as f64;
        // Recover g and k from a1, a2, a3:
        let a1 = self.a1 as f64;
        let a2 = self.a2 as f64;
        let a3 = self.a3 as f64;
        if a1 == 0.0 && a2 == 0.0 && a3 == 0.0 {
            return (self.m0 * self.m0).max(1e-12);
        }
        let g = a2 / a1;
        let k = (1.0 / a1 - 1.0) / g - g;
        // In trapezoidal integrator domain:
        // v1/v0 = (g * j*t) / (g^2 - t^2 + j*g*k*t)  -> wait: with unit gain integrator s_int = 1/(j*t):
        // v2 = (g / (j*t)) * v1,  v1 = (g / (j*t)) * (v0 - k*v1 - v2)
        // => denominator D(jt) = (j*t)^2 + k*g*(j*t) + g^2 = (g^2 - t^2) + j*(k*g*t)
        // v1/v0 = (j*g*t) / D,   v2/v0 = g^2 / D
        let _ = (cos_w, sin_w);
        let d_re = g * g - t * t;
        let d_im = k * g * t;
        let n_re = self.m0 as f64 * d_re + self.m2 as f64 * (g * g);
        let n_im = self.m0 as f64 * d_im + self.m1 as f64 * (g * t);
        let num_sq = n_re * n_re + n_im * n_im;
        let den_sq = (d_re * d_re + d_im * d_im).max(1e-18);
        (num_sq / den_sq) as f32
    }
}

#[derive(Debug, Clone, Default)]
pub struct SvfStereoSection {
    ic1_l: f32,
    ic2_l: f32,
    ic1_r: f32,
    ic2_r: f32,
    current: SvfCoeffs,
    target: SvfCoeffs,
}

impl SvfStereoSection {
    pub fn set_target(&mut self, coeffs: SvfCoeffs) {
        self.target = coeffs;
    }

    pub fn snap_to_target(&mut self) {
        self.current = self.target;
    }

    pub fn reset_state(&mut self) {
        self.ic1_l = 0.0;
        self.ic2_l = 0.0;
        self.ic1_r = 0.0;
        self.ic2_r = 0.0;
    }

    pub fn is_settled_bypass(&self) -> bool {
        let c = self.current;
        let t = self.target;
        (t.m0 - 1.0).abs() < 1e-5
            && t.a1.abs() < 1e-5
            && t.m1.abs() < 1e-5
            && t.m2.abs() < 1e-5
            && (c.m0 - 1.0).abs() < 1e-4
            && c.a1.abs() < 1e-4
            && c.a2.abs() < 1e-4
            && c.a3.abs() < 1e-4
            && c.m1.abs() < 1e-4
            && c.m2.abs() < 1e-4
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32, smooth_alpha: f32) -> (f32, f32) {
        let l = if l.is_finite() { l } else { 0.0 };
        let r = if r.is_finite() { r } else { 0.0 };

        // 1-pole smooth towards target coefficients for click-free live dragging
        self.current.a1 += (self.target.a1 - self.current.a1) * smooth_alpha;
        self.current.a2 += (self.target.a2 - self.current.a2) * smooth_alpha;
        self.current.a3 += (self.target.a3 - self.current.a3) * smooth_alpha;
        self.current.m0 += (self.target.m0 - self.current.m0) * smooth_alpha;
        self.current.m1 += (self.target.m1 - self.current.m1) * smooth_alpha;
        self.current.m2 += (self.target.m2 - self.current.m2) * smooth_alpha;

        let c = self.current;

        // Left channel
        let v3_l = l - self.ic2_l;
        let v1_l = c.a1 * self.ic1_l + c.a2 * v3_l;
        let v2_l = self.ic2_l + c.a2 * self.ic1_l + c.a3 * v3_l;
        self.ic1_l = flush_denormal(2.0 * v1_l - self.ic1_l);
        self.ic2_l = flush_denormal(2.0 * v2_l - self.ic2_l);
        let out_l = c.m0 * l + c.m1 * v1_l + c.m2 * v2_l;

        // Right channel
        let v3_r = r - self.ic2_r;
        let v1_r = c.a1 * self.ic1_r + c.a2 * v3_r;
        let v2_r = self.ic2_r + c.a2 * self.ic1_r + c.a3 * v3_r;
        self.ic1_r = flush_denormal(2.0 * v1_r - self.ic1_r);
        self.ic2_r = flush_denormal(2.0 * v2_r - self.ic2_r);
        let out_r = c.m0 * r + c.m1 * v1_r + c.m2 * v2_r;

        (
            if out_l.is_finite() { out_l } else { 0.0 },
            if out_r.is_finite() { out_r } else { 0.0 },
        )
    }
}

/// Up to 4 cascaded SVF sections per band (supports 12/24/36/48 dB/oct LP/HP slopes and 2-stage Tilt).
#[derive(Debug, Clone)]
pub struct MultiStageBand {
    active_stages: usize,
    stages: [SvfStereoSection; 4],
}

impl Default for MultiStageBand {
    fn default() -> Self {
        Self {
            active_stages: 0,
            stages: std::array::from_fn(|_| SvfStereoSection::default()),
        }
    }
}

impl MultiStageBand {
    pub fn configure(&mut self, band: Option<&EqBand>, sample_rate: f32) {
        let Some(b) = band.filter(|b| b.enabled) else {
            // Keep existing `active_stages` running smoothly toward bypass to prevent zipper clicks (`DSP-M8`)!
            for s in &mut self.stages {
                s.set_target(SvfCoeffs::bypass());
            }
            return;
        };

        match b.filter_type {
            FilterType::LowPass | FilterType::HighPass => {
                let n = b.slope.stages().clamp(1, 4);
                self.active_stages = self.active_stages.max(n);
                let qs = butterworth_cascade_qs(n, b.q);
                for (i, &q_val) in qs.iter().enumerate() {
                    if i < n {
                        self.stages[i].set_target(SvfCoeffs::design(
                            b.filter_type,
                            sample_rate,
                            b.freq_hz,
                            0.0,
                            q_val,
                        ));
                    } else {
                        self.stages[i].set_target(SvfCoeffs::bypass());
                    }
                }
            }
            FilterType::Tilt => {
                self.active_stages = self.active_stages.max(2);
                let half = b.gain_db * 0.5;
                self.stages[0].set_target(SvfCoeffs::design(
                    FilterType::LowShelf,
                    sample_rate,
                    b.freq_hz,
                    -half,
                    0.707,
                ));
                self.stages[1].set_target(SvfCoeffs::design(
                    FilterType::HighShelf,
                    sample_rate,
                    b.freq_hz,
                    half,
                    0.707,
                ));
                self.stages[2].set_target(SvfCoeffs::bypass());
                self.stages[3].set_target(SvfCoeffs::bypass());
            }
            FilterType::AllPass => {
                let n = b.slope.stages().clamp(1, 4);
                self.active_stages = self.active_stages.max(n);
                for i in 0..4 {
                    if i < n {
                        self.stages[i].set_target(SvfCoeffs::design(
                            FilterType::AllPass,
                            sample_rate,
                            b.freq_hz,
                            0.0,
                            b.q,
                        ));
                    } else {
                        self.stages[i].set_target(SvfCoeffs::bypass());
                    }
                }
            }
            _ => {
                self.active_stages = self.active_stages.max(1);
                self.stages[0].set_target(SvfCoeffs::design(
                    b.filter_type,
                    sample_rate,
                    b.freq_hz,
                    b.gain_db,
                    b.q,
                ));
                for i in 1..4 {
                    self.stages[i].set_target(SvfCoeffs::bypass());
                }
            }
        }
    }

    pub fn snap_all(&mut self) {
        for s in &mut self.stages {
            s.snap_to_target();
        }
        self.trim_settled_bypass_stages();
    }

    pub fn reset_states(&mut self) {
        for s in &mut self.stages {
            s.reset_state();
        }
    }

    fn trim_settled_bypass_stages(&mut self) {
        while self.active_stages > 0 && self.stages[self.active_stages - 1].is_settled_bypass() {
            self.stages[self.active_stages - 1].snap_to_target();
            self.stages[self.active_stages - 1].reset_state();
            self.active_stages -= 1;
        }
    }

    #[inline]
    pub fn process_stereo(&mut self, mut l: f32, mut r: f32, alpha: f32) -> (f32, f32) {
        for i in 0..self.active_stages {
            let (nl, nr) = self.stages[i].process_stereo(l, r, alpha);
            l = nl;
            r = nr;
        }
        (l, r)
    }
}

fn butterworth_cascade_qs(stages: usize, user_q: f32) -> [f32; 4] {
    use std::f32::consts::FRAC_1_SQRT_2;
    match stages {
        1 => [user_q, FRAC_1_SQRT_2, FRAC_1_SQRT_2, FRAC_1_SQRT_2],
        2 => [0.5411961, 1.306_563, FRAC_1_SQRT_2, FRAC_1_SQRT_2],
        3 => [0.5176381, FRAC_1_SQRT_2, 1.9318517, FRAC_1_SQRT_2],
        _ => [0.5097956, 0.6013449, 0.8999762, 2.5629154],
    }
}

/// Lookahead-free True Soft-Knee Brickwall Safety Limiter (-0.1 dBFS default ceiling).
/// Guarantees zero digital clipping above `[-1.0, 1.0]` even under +18 dB bass boosts.
#[derive(Debug, Clone)]
pub struct SafetyLimiter {
    enabled: bool,
    ceiling: f32,
    envelope: f32,
    attack_coeff: f32,
    release_coeff: f32,
}

impl SafetyLimiter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            enabled: true,
            ceiling: db_to_linear(-0.1),
            envelope: 0.0,
            attack_coeff: (-1.0 / (sample_rate * 0.0002)).exp(), // 0.2ms attack
            release_coeff: (-1.0 / (sample_rate * 0.080)).exp(), // 80ms release
        }
    }

    pub fn configure(&mut self, enabled: bool, ceiling_db: f32) {
        self.enabled = enabled;
        self.ceiling = db_to_linear(ceiling_db.clamp(-6.0, -0.05));
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let peak = l.abs().max(r.abs());
        if peak > self.envelope {
            self.envelope = self.attack_coeff * self.envelope + (1.0 - self.attack_coeff) * peak;
        } else {
            self.envelope = self.release_coeff * self.envelope + (1.0 - self.release_coeff) * peak;
        }

        let gain = if self.envelope > self.ceiling {
            self.ceiling / self.envelope
        } else {
            1.0
        };

        // Soft-saturation final safety ceiling strictly within [-ceiling, +ceiling]
        let sl = soft_clip(l * gain, self.ceiling);
        let sr = soft_clip(r * gain, self.ceiling);
        (sl, sr)
    }
}

/// $C^1$-continuous, strictly monotonic soft-knee ceiling saturation bounded in `[-ceiling, +ceiling]`.
/// Linear unity below `0.85 * ceiling`, smoothly joining `tanh` slope `1.0` at the knee (`DSP-H4`).
#[inline]
pub fn soft_clip(x: f32, ceiling: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let c = ceiling.max(1e-4);
    let abs_x = x.abs();
    let knee = c * 0.85;
    if abs_x <= knee {
        x
    } else {
        let headroom = (c - knee).max(1e-6);
        let compressed = knee + headroom * ((abs_x - knee) / headroom).tanh();
        compressed.copysign(x)
    }
}

/// Synthesize a 1025-tap Type-I Symmetric Linear-Phase FIR kernel (Blackman-Harris windowed)
/// matching the exact magnitude response of `profile` with 0.00 deg phase distortion.
pub fn synthesize_linear_phase_fir(profile: &EqProfile, sample_rate: f32) -> Vec<f32> {
    const FFT_N: usize = 2048;
    const BINS: usize = FFT_N / 2 + 1;
    const FIR_LEN: usize = 1025;
    const HALF: usize = FIR_LEN / 2; // 512

    let mut freqs = [0.0f32; BINS];
    for (k, f) in freqs.iter_mut().enumerate() {
        *f = ((k as f32) * sample_rate / FFT_N as f32).max(10.0);
    }
    let mut mag_db = [0.0f32; BINS];
    eval_profile_response_db(profile, &freqs, sample_rate, &mut mag_db);

    let auto_trim = if profile.auto_gain {
        estimate_auto_gain_db(profile)
    } else {
        0.0
    };

    let mut spectrum = vec![Complex::new(0.0f32, 0.0f32); BINS];
    for k in 0..BINS {
        // `eval_profile_response_db` already includes `preamp_db` and `auto_trim` when `auto_gain` is on
        let _ = auto_trim;
        let lin = db_to_linear(mag_db[k].clamp(-36.0, 24.0));
        spectrum[k] = Complex::new(lin, 0.0);
    }
    spectrum[0].im = 0.0;
    spectrum[BINS - 1].im = 0.0;

    let mut planner = RealFftPlanner::<f32>::new();
    let ifft = planner.plan_fft_inverse(FFT_N);
    let mut time_out = vec![0.0f32; FFT_N];
    let mut scratch = ifft.make_scratch_vec();
    let _ = ifft.process_with_scratch(&mut spectrum, &mut time_out, &mut scratch);

    let inv_n = 1.0 / FFT_N as f32;
    let denom = (FIR_LEN - 1) as f32;
    let mut fir = vec![0.0f32; FIR_LEN];
    for (n, dst) in fir.iter_mut().enumerate() {
        let src_idx = (n + FFT_N - HALF) % FFT_N;
        let t = n as f32 / denom;
        // 4-term Blackman-Harris window (<-92 dB sidelobe suppression, exact symmetry)
        let w = 0.35875 - 0.48829 * (TAU * t).cos() + 0.14128 * (2.0 * TAU * t).cos()
            - 0.01168 * (3.0 * TAU * t).cos();
        *dst = time_out[src_idx] * inv_n * w;
    }
    fir
}

/// Complete real-time EQ Studio processor supporting:
/// - Up to 24 Parametric Bands (Cytomic SVF, 12–48 dB/oct slopes, Tilt, Notch, Shelves, Peaking, All-Pass)
/// - Dual Phase Engine: Zero-Latency Minimum-Phase SVF OR 1025-Tap Symmetric Linear-Phase FIR
/// - 10-Band & 31-Band Graphic EQ modes
/// - Band Solo isolator
/// - Smooth Bypass (15ms click-free ramp)
/// - Preamp + Auto-Gain estimation + Brickwall Safety Limiter
pub struct EqStudioProcessor {
    sample_rate: f32,
    smooth_alpha: f32,
    bypass_alpha: f32,
    mode: EqMode,
    phase_mode: PhaseMode,
    parametric_bands: [MultiStageBand; MAX_PARAMETRIC_BANDS],
    allpass_bands: [MultiStageBand; MAX_PARAMETRIC_BANDS],
    has_allpass: bool,
    fir_convolver: StereoConvolver,
    fir_dry_l: Vec<f32>,
    fir_dry_r: Vec<f32>,
    fir_dry_pos: usize,
    last_fir_profile: Option<EqProfile>,
    graphic31_bands: [SvfStereoSection; 31],
    solo_filter: SvfStereoSection,
    solo_active: bool,
    solo_mix: f32,
    target_preamp_lin: f32,
    current_preamp_lin: f32,
    target_bypass_wet: f32,
    current_bypass_wet: f32,
    limiter: SafetyLimiter,
}

impl EqStudioProcessor {
    pub fn new(sample_rate: f32) -> Self {
        let smooth_alpha = 1.0 - (-1.0 / (sample_rate * 0.008)).exp(); // 8ms coeff smoothing
        let bypass_alpha = 1.0 - (-1.0 / (sample_rate * 0.015)).exp(); // 15ms bypass ramp
        Self {
            sample_rate,
            smooth_alpha,
            bypass_alpha,
            mode: EqMode::Parametric,
            phase_mode: PhaseMode::MinimumPhase,
            parametric_bands: std::array::from_fn(|_| MultiStageBand::default()),
            allpass_bands: std::array::from_fn(|_| MultiStageBand::default()),
            has_allpass: false,
            fir_convolver: StereoConvolver::new(sample_rate.round() as u32),
            fir_dry_l: vec![0.0; LINEAR_PHASE_TOTAL_LATENCY],
            fir_dry_r: vec![0.0; LINEAR_PHASE_TOTAL_LATENCY],
            fir_dry_pos: 0,
            last_fir_profile: None,
            graphic31_bands: std::array::from_fn(|_| SvfStereoSection::default()),
            solo_filter: SvfStereoSection::default(),
            solo_active: false,
            solo_mix: 0.0,
            target_preamp_lin: 1.0,
            current_preamp_lin: 1.0,
            target_bypass_wet: 1.0,
            current_bypass_wet: 1.0,
            limiter: SafetyLimiter::new(sample_rate),
        }
    }

    /// Real-time safe profile update (ZERO FFT synthesis or allocation on the audio thread).
    /// Linear-Phase FIR kernels are synthesized off-thread and installed via `install_linear_phase_fir`.
    pub fn update_profile_rt(&mut self, profile: &EqProfile, global_bypass: bool) {
        self.mode = profile.mode;
        self.phase_mode = profile.phase_mode;
        self.target_bypass_wet = if global_bypass || profile.bypassed {
            0.0
        } else {
            1.0
        };

        let auto_trim_db = if profile.auto_gain {
            estimate_auto_gain_db(profile)
        } else {
            0.0
        };
        let preamp = if profile.preamp_db.is_finite() {
            profile.preamp_db
        } else {
            0.0
        };
        self.target_preamp_lin = db_to_linear((preamp + auto_trim_db).clamp(-24.0, 24.0));
        self.limiter
            .configure(profile.limiter_enabled, profile.limiter_ceiling_db);

        self.has_allpass = false;
        for i in 0..MAX_PARAMETRIC_BANDS {
            let band = profile.bands.get(i);
            self.parametric_bands[i].configure(band, self.sample_rate);
            if let Some(b) = band
                && b.enabled
                && b.filter_type == FilterType::AllPass
            {
                self.allpass_bands[i].configure(Some(b), self.sample_rate);
                self.has_allpass = true;
            } else {
                self.allpass_bands[i].configure(None, self.sample_rate);
            }
        }

        match profile.mode {
            EqMode::Graphic10 => {
                for (i, band) in self.graphic31_bands.iter_mut().enumerate() {
                    if i < 10 && profile.graphic10_gains[i].abs() > 0.01 {
                        band.set_target(SvfCoeffs::design(
                            FilterType::Peaking,
                            self.sample_rate,
                            GRAPHIC_10_FREQS[i],
                            profile.graphic10_gains[i],
                            1.41,
                        ));
                    } else {
                        band.set_target(SvfCoeffs::bypass());
                    }
                }
            }
            EqMode::Graphic31 => {
                for (i, band) in self.graphic31_bands.iter_mut().enumerate() {
                    if profile.graphic31_gains[i].abs() > 0.01 {
                        band.set_target(SvfCoeffs::design(
                            FilterType::Peaking,
                            self.sample_rate,
                            GRAPHIC_31_FREQS[i],
                            profile.graphic31_gains[i],
                            4.31,
                        ));
                    } else {
                        band.set_target(SvfCoeffs::bypass());
                    }
                }
            }
            EqMode::Parametric => {}
        }

        if let Some(solo_id) = profile.solo_band_id {
            if let Some(b) = profile
                .bands
                .iter()
                .take(MAX_PARAMETRIC_BANDS)
                .find(|b| b.id == solo_id)
            {
                self.solo_active = true;
                self.solo_filter.set_target(SvfCoeffs::design(
                    FilterType::BandPass,
                    self.sample_rate,
                    b.freq_hz,
                    0.0,
                    b.q.clamp(0.7, 12.0),
                ));
            } else {
                self.solo_active = false;
            }
        } else {
            self.solo_active = false;
        }
    }

    /// Install a pre-compiled Linear-Phase FIR impulse built off the audio thread (in-place FDL swap!).
    pub fn install_linear_phase_fir(&mut self, ir: &Arc<LoadedImpulse>) {
        self.fir_convolver.install_impulse_ref(ir);
    }

    /// Standalone convenience update (synthesizes Linear-Phase FIR synchronously when needed — for tests/offline).
    pub fn update_profile(&mut self, profile: &EqProfile, global_bypass: bool) {
        self.update_profile_rt(profile, global_bypass);
        if profile.phase_mode == PhaseMode::LinearPhase
            && self.last_fir_profile.as_ref() != Some(profile)
        {
            let fir = synthesize_linear_phase_fir(profile, self.sample_rate);
            if let Ok(ir) = self
                .fir_convolver
                .compile_impulse_from_stereo("LinearPhaseEQ", &fir, &fir, false)
            {
                self.fir_convolver.install_impulse(ir);
                self.last_fir_profile = Some(profile.clone());
            }
        }
    }

    pub fn clear_history(&mut self) {
        for b in &mut self.parametric_bands {
            b.reset_states();
        }
        for ap in &mut self.allpass_bands {
            ap.reset_states();
        }
        for g in &mut self.graphic31_bands {
            g.reset_state();
        }
        self.solo_filter.reset_state();
        self.fir_convolver.clear_history();
        self.fir_dry_l.fill(0.0);
        self.fir_dry_r.fill(0.0);
        self.fir_dry_pos = 0;
    }

    pub fn limiter_ceiling_lin(&self) -> f32 {
        self.limiter.ceiling
    }

    pub fn limiter_enabled(&self) -> bool {
        self.limiter.enabled
    }

    pub fn snap_parameters(&mut self) {
        self.current_preamp_lin = self.target_preamp_lin;
        self.current_bypass_wet = self.target_bypass_wet;
        for b in &mut self.parametric_bands {
            b.snap_all();
        }
        for ap in &mut self.allpass_bands {
            ap.snap_all();
        }
        for g in &mut self.graphic31_bands {
            g.snap_to_target();
        }
        self.solo_filter.snap_to_target();
    }

    /// Process stereo interleaved samples in-place (zero allocation).
    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        let sa = self.smooth_alpha;
        let ba = self.bypass_alpha;
        let solo_target = if self.solo_active { 1.0 } else { 0.0 };
        let is_linear_phase = self.phase_mode == PhaseMode::LinearPhase;

        for frame in samples.as_chunks_mut::<2>().0 {
            let dry_l = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let dry_r = if frame[1].is_finite() { frame[1] } else { 0.0 };

            self.current_preamp_lin += (self.target_preamp_lin - self.current_preamp_lin) * sa;
            self.current_bypass_wet += (self.target_bypass_wet - self.current_bypass_wet) * ba;
            self.solo_mix += (solo_target - self.solo_mix) * ba;

            // Keep 768-frame dry delay line aligned with Linear-Phase FIR group delay (`DSP-H3`)
            let aligned_dry_l = if is_linear_phase {
                let d = self.fir_dry_l[self.fir_dry_pos];
                self.fir_dry_l[self.fir_dry_pos] = dry_l;
                d
            } else {
                dry_l
            };
            let aligned_dry_r = if is_linear_phase {
                let d = self.fir_dry_r[self.fir_dry_pos];
                self.fir_dry_r[self.fir_dry_pos] = dry_r;
                d
            } else {
                dry_r
            };
            if is_linear_phase {
                self.fir_dry_pos = (self.fir_dry_pos + 1) % LINEAR_PHASE_TOTAL_LATENCY;
            }

            let (mut l, mut r) = if is_linear_phase {
                let (mut fl, mut fr) = self.fir_convolver.process_wet_sample_pair(dry_l, dry_r);
                if self.has_allpass && self.mode == EqMode::Parametric {
                    for ap in &mut self.allpass_bands {
                        let (nl, nr) = ap.process_stereo(fl, fr, sa);
                        fl = nl;
                        fr = nr;
                    }
                }
                (fl, fr)
            } else {
                let mut l = dry_l * self.current_preamp_lin;
                let mut r = dry_r * self.current_preamp_lin;

                match self.mode {
                    EqMode::Parametric => {
                        for band in &mut self.parametric_bands {
                            let (nl, nr) = band.process_stereo(l, r, sa);
                            l = nl;
                            r = nr;
                        }
                    }
                    EqMode::Graphic10 => {
                        for i in 0..10 {
                            let (nl, nr) = self.graphic31_bands[i].process_stereo(l, r, sa);
                            l = nl;
                            r = nr;
                        }
                    }
                    EqMode::Graphic31 => {
                        for i in 0..31 {
                            let (nl, nr) = self.graphic31_bands[i].process_stereo(l, r, sa);
                            l = nl;
                            r = nr;
                        }
                    }
                }
                (l, r)
            };

            if self.solo_mix > 1e-4 {
                let (sl, sr) = self.solo_filter.process_stereo(aligned_dry_l, aligned_dry_r, sa);
                l = l * (1.0 - self.solo_mix) + sl * self.solo_mix;
                r = r * (1.0 - self.solo_mix) + sr * self.solo_mix;
            }

            let wet = self.current_bypass_wet;
            let mix_l = aligned_dry_l * (1.0 - wet) + l * wet;
            let mix_r = aligned_dry_r * (1.0 - wet) + r * wet;

            let (out_l, out_r) = self.limiter.process_stereo(mix_l, mix_r);
            frame[0] = out_l;
            frame[1] = out_r;
        }

        // Trim stages that have smoothly converged to bypass (`DSP-M8`)
        for band in &mut self.parametric_bands {
            band.trim_settled_bypass_stages();
        }
        for ap in &mut self.allpass_bands {
            ap.trim_settled_bypass_stages();
        }
    }
}

/// Estimate negative preamp trim needed to prevent headroom loss when Auto-Gain is enabled.
fn estimate_auto_gain_db(profile: &EqProfile) -> f32 {
    let mut max_boost = 0.0f32;
    match profile.mode {
        EqMode::Parametric => {
            for b in profile.bands.iter().take(MAX_PARAMETRIC_BANDS) {
                if b.enabled
                    && b.filter_type != FilterType::AllPass
                    && b.filter_type != FilterType::LowPass
                    && b.filter_type != FilterType::HighPass
                    && b.filter_type != FilterType::Notch
                    && b.gain_db.is_finite()
                    && b.gain_db > max_boost
                {
                    max_boost = b.gain_db;
                }
            }
        }
        EqMode::Graphic10 => {
            for &g in &profile.graphic10_gains {
                if g.is_finite() && g > max_boost {
                    max_boost = g;
                }
            }
        }
        EqMode::Graphic31 => {
            for &g in &profile.graphic31_gains {
                if g.is_finite() && g > max_boost {
                    max_boost = g;
                }
            }
        }
    }
    (-max_boost * 0.65).clamp(-12.0, 0.0)
}

/// Analytically evaluate the total magnitude response (in dB) of an `EqProfile` at each frequency in `freqs_hz`.
/// Includes `preamp_db`, `auto_gain` trim (when active), and respects `MAX_PARAMETRIC_BANDS` (`DSP-M9`).
pub fn eval_profile_response_db(
    profile: &EqProfile,
    freqs_hz: &[f32],
    sample_rate: f32,
    out_db: &mut [f32],
) {
    let n = freqs_hz.len().min(out_db.len());
    if profile.bypassed {
        out_db[..n].fill(0.0);
        return;
    }

    let mut sections: Vec<SvfCoeffs> = Vec::with_capacity(32);
    match profile.mode {
        EqMode::Parametric => {
            for b in profile.bands.iter().take(MAX_PARAMETRIC_BANDS) {
                if !b.enabled {
                    continue;
                }
                match b.filter_type {
                    FilterType::LowPass | FilterType::HighPass => {
                        let st = b.slope.stages().clamp(1, 4);
                        let qs = butterworth_cascade_qs(st, b.q);
                        for &q_val in qs.iter().take(st) {
                            sections.push(SvfCoeffs::design(
                                b.filter_type,
                                sample_rate,
                                b.freq_hz,
                                0.0,
                                q_val,
                            ));
                        }
                    }
                    FilterType::Tilt => {
                        sections.push(SvfCoeffs::design(
                            FilterType::LowShelf,
                            sample_rate,
                            b.freq_hz,
                            -b.gain_db * 0.5,
                            0.707,
                        ));
                        sections.push(SvfCoeffs::design(
                            FilterType::HighShelf,
                            sample_rate,
                            b.freq_hz,
                            b.gain_db * 0.5,
                            0.707,
                        ));
                    }
                    FilterType::AllPass => {
                        // Exact 0 dB unity magnitude across all frequencies (pure phase alignment)
                    }
                    _ => {
                        sections.push(SvfCoeffs::design(
                            b.filter_type,
                            sample_rate,
                            b.freq_hz,
                            b.gain_db,
                            b.q,
                        ));
                    }
                }
            }
        }
        EqMode::Graphic10 => {
            for (i, &g) in profile.graphic10_gains.iter().enumerate() {
                if g.abs() > 0.01 {
                    sections.push(SvfCoeffs::design(
                        FilterType::Peaking,
                        sample_rate,
                        GRAPHIC_10_FREQS[i],
                        g,
                        1.41,
                    ));
                }
            }
        }
        EqMode::Graphic31 => {
            for (i, &g) in profile.graphic31_gains.iter().enumerate() {
                if g.abs() > 0.01 {
                    sections.push(SvfCoeffs::design(
                        FilterType::Peaking,
                        sample_rate,
                        GRAPHIC_31_FREQS[i],
                        g,
                        4.31,
                    ));
                }
            }
        }
    }

    let auto_trim = if profile.auto_gain {
        estimate_auto_gain_db(profile)
    } else {
        0.0
    };
    let total_preamp = (if profile.preamp_db.is_finite() {
        profile.preamp_db
    } else {
        0.0
    } + auto_trim)
        .clamp(-24.0, 24.0);

    for i in 0..n {
        let mut mag_sq = 1.0f32;
        for sec in &sections {
            mag_sq *= sec.magnitude_sq(freqs_hz[i], sample_rate);
        }
        out_db[i] = 10.0 * mag_sq.max(1e-12).log10() + total_preamp;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nada_core::FilterSlope;

    fn measure_sine_gain_db(proc: &mut EqStudioProcessor, freq_hz: f32, sr: f32) -> f32 {
        let frames = 4800; // 100ms settle + measure
        let amp = 0.1f32;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * freq_hz * i as f32 / sr).sin() * amp;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        proc.process_interleaved_stereo(&mut buf);
        // Measure RMS over second half (settled)
        let mut sum_sq = 0.0f32;
        let half = frames / 2;
        for i in half..frames {
            sum_sq += buf[i * 2] * buf[i * 2];
        }
        let rms_out = (sum_sq / (frames - half) as f32).sqrt();
        let rms_in = amp / 2.0f32.sqrt();
        linear_to_db(rms_out / rms_in)
    }

    #[test]
    fn peaking_12db_at_1khz_accuracy() {
        let sr = 48_000.0;
        let profile = EqProfile {
            auto_gain: false,
            limiter_enabled: false,
            bands: vec![EqBand::peaking(1, 1000.0, 12.0, 2.0)],
            ..EqProfile::default()
        };

        let mut proc = EqStudioProcessor::new(sr);
        proc.update_profile(&profile, false);
        proc.snap_parameters();

        let gain_1k = measure_sine_gain_db(&mut proc, 1000.0, sr);
        assert!(
            (gain_1k - 12.0).abs() < 0.35,
            "expected ~12.0 dB at 1kHz, got {gain_1k:.2} dB"
        );

        let mut proc2 = EqStudioProcessor::new(sr);
        proc2.update_profile(&profile, false);
        proc2.snap_parameters();
        let gain_100 = measure_sine_gain_db(&mut proc2, 100.0, sr);
        assert!(
            gain_100.abs() < 0.35,
            "expected ~0.0 dB at 100Hz, got {gain_100:.2} dB"
        );
    }

    #[test]
    fn lowpass_24db_per_oct_attenuates_stopband() {
        let sr = 48_000.0;
        let profile = EqProfile {
            auto_gain: false,
            limiter_enabled: false,
            bands: vec![EqBand {
                id: 1,
                enabled: true,
                filter_type: FilterType::LowPass,
                freq_hz: 1000.0,
                gain_db: 0.0,
                q: 0.707,
                slope: FilterSlope::Db24,
            }],
            ..EqProfile::default()
        };

        let mut proc = EqStudioProcessor::new(sr);
        proc.update_profile(&profile, false);
        proc.snap_parameters();
        let gain_4k = measure_sine_gain_db(&mut proc, 4000.0, sr);
        assert!(
            gain_4k < -42.0,
            "expected < -42 dB at 4kHz for 24dB/oct LP@1kHz, got {gain_4k:.2} dB"
        );
    }

    #[test]
    fn safety_limiter_clamps_plus_18db_hot_sine() {
        let sr = 48_000.0;
        let profile = EqProfile {
            auto_gain: false,
            limiter_enabled: true,
            limiter_ceiling_db: -0.1,
            preamp_db: 18.0,
            bands: Vec::new(),
            ..EqProfile::default()
        };

        let mut proc = EqStudioProcessor::new(sr);
        proc.update_profile(&profile, false);
        proc.snap_parameters();

        let frames = 2048;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * 440.0 * i as f32 / sr).sin();
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        proc.process_interleaved_stereo(&mut buf);
        for &s in &buf {
            assert!(
                s.abs() <= 1.0 && s.is_finite(),
                "Safety limiter leaked sample outside [-1.0, 1.0]: {s}"
            );
        }
    }

    #[test]
    fn soft_clip_knee_is_c1_continuous_and_strictly_monotonic() {
        let ceiling = db_to_linear(-0.1);
        let mut prev = -ceiling;
        let steps = 2000;
        for i in 0..=steps {
            let x = -2.0 + 4.0 * (i as f32 / steps as f32);
            let y = soft_clip(x, ceiling);
            assert!(y.is_finite() && y.abs() <= ceiling + 1e-6);
            assert!(
                y >= prev - 1e-6,
                "soft_clip must be monotonic: at x={x}, prev={prev}, y={y}"
            );
            if i > 0 {
                let jump = (y - prev).abs();
                assert!(
                    jump < 0.005,
                    "discontinuity detected in soft_clip at x={x}: jump={jump}"
                );
            }
            prev = y;
        }
    }

    #[test]
    fn svf_recovers_cleanly_from_nan_input_without_poisoning_stream() {
        let sr = 48_000.0;
        let mut proc = EqStudioProcessor::new(sr);
        let profile = EqProfile {
            auto_gain: false,
            limiter_enabled: false,
            bands: vec![EqBand::peaking(1, 1000.0, 6.0, 1.2)],
            ..EqProfile::default()
        };
        proc.update_profile(&profile, false);
        proc.snap_parameters();

        let mut poison = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
        proc.process_interleaved_stereo(&mut poison);
        assert!(poison.iter().all(|s| s.is_finite()));

        let gain_1k = measure_sine_gain_db(&mut proc, 1000.0, sr);
        assert!(
            (gain_1k - 6.0).abs() < 0.5,
            "SVF should recover cleanly after NaN spike, got {gain_1k:.2} dB"
        );
    }

    #[test]
    fn analytical_response_matches_tilt_pivot() {
        let profile = EqProfile {
            auto_gain: false,
            bands: vec![EqBand {
                id: 1,
                enabled: true,
                filter_type: FilterType::Tilt,
                freq_hz: 1000.0,
                gain_db: 6.0,
                q: 0.707,
                slope: FilterSlope::Db12,
            }],
            ..EqProfile::default()
        };
        let freqs = [100.0, 1000.0, 10_000.0];
        let mut out = [0.0f32; 3];
        eval_profile_response_db(&profile, &freqs, 48_000.0, &mut out);
        assert!(out[0] < -2.0, "low end should be attenuated: {}", out[0]);
        assert!(out[1].abs() < 0.3, "pivot should be ~0 dB: {}", out[1]);
        assert!(out[2] > 2.0, "high end should be boosted: {}", out[2]);
    }

    #[test]
    fn allpass_preserves_unity_magnitude_and_shifts_phase() {
        let sr = 48_000.0;
        let coeffs = SvfCoeffs::design(FilterType::AllPass, sr, 1000.0, 0.0, 0.707);
        for &f in &[80.0, 400.0, 1000.0, 4000.0, 12_000.0] {
            let db = 10.0 * coeffs.magnitude_sq(f, sr).log10();
            assert!(db.abs() < 0.02, "AllPass magnitude must be 0 dB at {f} Hz, got {db} dB");
        }

        // At fc=1000 Hz, 2nd-order AllPass shifts phase by -180 deg (inverted polarity)
        let mut proc = EqStudioProcessor::new(sr);
        let profile = EqProfile {
            auto_gain: false,
            limiter_enabled: false,
            bands: vec![EqBand {
                id: 1,
                enabled: true,
                filter_type: FilterType::AllPass,
                freq_hz: 1000.0,
                gain_db: 0.0,
                q: 0.707,
                slope: FilterSlope::Db12,
            }],
            ..EqProfile::default()
        };
        proc.update_profile(&profile, false);
        proc.snap_parameters();

        let frames = 4096;
        let mut buf = vec![0.0f32; frames * 2];
        let mut orig = vec![0.0f32; frames];
        for i in 0..frames {
            let s = (2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5;
            orig[i] = s;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        proc.process_interleaved_stereo(&mut buf);

        let mut dot = 0.0f32;
        let mut energy_in = 0.0f32;
        let mut energy_out = 0.0f32;
        for i in 2048..frames {
            dot += orig[i] * buf[i * 2];
            energy_in += orig[i] * orig[i];
            energy_out += buf[i * 2] * buf[i * 2];
        }
        let ratio_db = 10.0 * (energy_out / energy_in).log10();
        assert!(ratio_db.abs() < 0.1, "AllPass output RMS should stay unity: {ratio_db} dB");
        assert!(dot < -0.9 * energy_in, "AllPass at fc=1kHz should invert phase (~-180 deg)");
    }

    #[test]
    fn linear_phase_fir_matches_boost_and_is_symmetric() {
        let sr = 48_000.0;
        let profile = EqProfile {
            phase_mode: PhaseMode::LinearPhase,
            auto_gain: false,
            limiter_enabled: false,
            bands: vec![EqBand::peaking(1, 1000.0, 9.0, 1.5)],
            ..EqProfile::default()
        };

        // 1. Verify exact Type-I FIR symmetry (0.00 deg phase distortion)
        let fir = synthesize_linear_phase_fir(&profile, sr);
        assert_eq!(fir.len(), 1025);
        for k in 0..512 {
            assert!(
                (fir[512 - k] - fir[512 + k]).abs() < 1e-6,
                "Linear-phase FIR must be symmetric at offset {k}: {} vs {}",
                fir[512 - k],
                fir[512 + k]
            );
        }

        // 2. Verify real-time LinearPhase processing boosts 1 kHz sine by ~+9 dB
        let mut proc = EqStudioProcessor::new(sr);
        proc.update_profile(&profile, false);
        proc.snap_parameters();

        let frames = 4096;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.1;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        proc.process_interleaved_stereo(&mut buf);

        let mut rms_out = 0.0f32;
        for i in 2048..frames {
            rms_out += buf[i * 2] * buf[i * 2];
        }
        rms_out = (rms_out / (frames - 2048) as f32).sqrt();
        let rms_in = 0.1 / std::f32::consts::SQRT_2;
        let gain_db = 20.0 * (rms_out / rms_in).log10();
        assert!(
            (gain_db - 9.0).abs() < 0.8,
            "LinearPhase FIR expected ~+9 dB boost at 1kHz, got {gain_db:.2} dB"
        );
    }
}
