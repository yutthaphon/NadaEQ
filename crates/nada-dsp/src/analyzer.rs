use crate::eq::{SvfCoeffs, SvfStereoSection, linear_to_db};
use crate::{TelemetrySnapshot, VIS_FFT_BINS, VIS_SCOPE_LEN, VIS_WAVEFORM_HISTORY};
use nada_core::{AUTOEQ_RT_BAND_COUNT, FilterType, HearingSafetyConfig};
use realfft::{RealFftPlanner, RealToComplex};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const FFT_SIZE: usize = 2048;

/// Maps 256 logarithmically spaced display bins from 20 Hz to 20,000 Hz.
pub fn vis_bin_frequency(bin: usize) -> f32 {
    let t = bin as f32 / (VIS_FFT_BINS - 1) as f32;
    20.0 * (1000.0f32).powf(t)
}

/// Real-time off-audio-thread Analyzer computing:
/// 1. 2048-point Hann-windowed `realfft` Pre-EQ & Post-EQ 256-log-bin RTA Spectrum + Peak Hold
/// 2. 3-Band Linkwitz-Riley Crossover RGB Multiband Scrolling Waveform columns (`[low, mid, high, peak]`)
/// 3. Zero-Crossing Triggered aligned Pre/Post 512-sample Oscilloscope
/// 4. WHO / NIOSH 85 dB 8-Hour Cumulative Hearing Safe Dose Monitor
/// 5. Smart Visualizer Sleep (skips heavy FFT/Scope packing when UI window is hidden/destroyed)
pub struct RealtimeAnalyzer {
    sample_rate: f32,
    active_flag: Arc<AtomicBool>,
    rta_flag: Arc<AtomicBool>,
    fft: Arc<dyn RealToComplex<f32>>,
    hann_window: Vec<f32>,
    fft_in: Vec<f32>,
    fft_out: Vec<realfft::num_complex::Complex<f32>>,
    fft_scratch: Vec<realfft::num_complex::Complex<f32>>,

    // Circular capture history (mono mix of Pre & Post) for FFT + Scope
    pre_ring: Vec<f32>,
    post_ring: Vec<f32>,
    ring_pos: usize,

    // 3-band RGB waveform crossover filters (Low <200 Hz, Mid 200..2500 Hz, High >2500 Hz)
    low_lp1: SvfStereoSection,
    low_lp2: SvfStereoSection,
    high_hp1: SvfStereoSection,
    high_hp2: SvfStereoSection,
    wf_accum_samples: usize,
    wf_col_samples: usize,
    wf_acc_low: f32,
    wf_acc_mid: f32,
    wf_acc_high: f32,
    wf_acc_peak: f32,
    wf_queue: VecDeque<[f32; 4]>,

    // Hearing safety dose state (WHO/NIOSH 85 dB / 8h = 28,800 sec reference, 3 dB exchange rate)
    hearing_cfg: HearingSafetyConfig,
    hearing_dose_fraction: f64,

    // Pre-computed bin edges mapping FFT bins -> 256 log bins + zero-alloc scratch arrays
    log_bin_ranges: Vec<(usize, usize)>,
    pre_bins_scratch: [f32; VIS_FFT_BINS],
    post_bins_scratch: [f32; VIS_FFT_BINS],
    snapshot: TelemetrySnapshot,
}

impl RealtimeAnalyzer {
    pub fn new(sample_rate: f32, active_flag: Arc<AtomicBool>) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let fft_in = fft.make_input_vec();
        let fft_out = fft.make_output_vec();
        let fft_scratch = fft.make_scratch_vec();

        let hann_window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();

        // Build 256 log-spaced bin ranges across [20 Hz .. 20 kHz]
        let bin_hz = sample_rate / FFT_SIZE as f32;
        let max_k = FFT_SIZE / 2;
        let mut log_bin_ranges = Vec::with_capacity(VIS_FFT_BINS);
        for i in 0..VIS_FFT_BINS {
            let f_lo = if i == 0 {
                20.0
            } else {
                (vis_bin_frequency(i - 1) * vis_bin_frequency(i)).sqrt()
            };
            let f_hi = if i + 1 == VIS_FFT_BINS {
                20_000.0
            } else {
                (vis_bin_frequency(i) * vis_bin_frequency(i + 1)).sqrt()
            };
            let k0 = ((f_lo / bin_hz).floor() as usize).clamp(1, max_k);
            let k1 = ((f_hi / bin_hz).ceil() as usize).clamp(k0, max_k);
            log_bin_ranges.push((k0, k1));
        }

        // Linkwitz-Riley 24 dB/oct-style cascaded Butterworth (2x Q=0.707) crossovers
        let mut low_lp1 = SvfStereoSection::default();
        low_lp1.set_target(SvfCoeffs::design(
            FilterType::LowPass,
            sample_rate,
            200.0,
            0.0,
            0.707,
        ));
        low_lp1.snap_to_target();
        let mut low_lp2 = low_lp1.clone();
        low_lp2.snap_to_target();

        let mut high_hp1 = SvfStereoSection::default();
        high_hp1.set_target(SvfCoeffs::design(
            FilterType::HighPass,
            sample_rate,
            2500.0,
            0.0,
            0.707,
        ));
        high_hp1.snap_to_target();
        let mut high_hp2 = high_hp1.clone();
        high_hp2.snap_to_target();

        // ~120 waveform columns/sec (400 samples per column at 48 kHz = 8.3ms)
        let wf_col_samples = ((sample_rate / 120.0).round() as usize).max(64);
        let mut wf_queue = VecDeque::with_capacity(VIS_WAVEFORM_HISTORY * 2);
        for _ in 0..VIS_WAVEFORM_HISTORY {
            wf_queue.push_back([0.0; 4]);
        }

        Self {
            sample_rate,
            active_flag,
            rta_flag: Arc::new(AtomicBool::new(true)),
            fft,
            hann_window,
            fft_in,
            fft_out,
            fft_scratch,
            pre_ring: vec![0.0; FFT_SIZE * 2],
            post_ring: vec![0.0; FFT_SIZE * 2],
            ring_pos: 0,
            low_lp1,
            low_lp2,
            high_hp1,
            high_hp2,
            wf_accum_samples: 0,
            wf_col_samples,
            wf_acc_low: 0.0,
            wf_acc_mid: 0.0,
            wf_acc_high: 0.0,
            wf_acc_peak: 0.0,
            wf_queue,
            hearing_cfg: HearingSafetyConfig::default(),
            hearing_dose_fraction: 0.0,
            log_bin_ranges,
            pre_bins_scratch: [-96.0; VIS_FFT_BINS],
            post_bins_scratch: [-96.0; VIS_FFT_BINS],
            snapshot: TelemetrySnapshot::default(),
        }
    }

    pub fn set_rta_flag(&mut self, flag: Arc<AtomicBool>) {
        self.rta_flag = flag;
    }

    pub fn update_hearing_config(&mut self, cfg: HearingSafetyConfig) {
        self.hearing_cfg = cfg;
    }

    pub fn reset_hearing_dose(&mut self) {
        self.hearing_dose_fraction = 0.0;
        self.snapshot.hearing_dose_percent = 0.0;
        self.snapshot.hearing_warning = false;
    }

    pub fn set_autoeq_gains(&mut self, gains: [f32; AUTOEQ_RT_BAND_COUNT], freeze: bool) {
        self.snapshot.autoeq_live_gains_db = gains;
        self.snapshot.silence_freeze = freeze;
    }

    pub fn set_short_term_lufs(&mut self, lufs: f32) {
        self.snapshot.short_term_lufs = lufs;
    }

    pub fn snapshot(&self) -> &TelemetrySnapshot {
        &self.snapshot
    }

    /// Push a block of interleaved stereo Pre-EQ and Post-EQ audio samples and immediately
    /// update FFT spectra & triggered Oscilloscope.
    pub fn push_stereo_block(&mut self, pre: &[f32], post: &[f32]) {
        self.ingest_stereo_samples(pre, post);
        self.refresh_spectrum_and_scope();
    }

    /// Zero-allocation sample ingestion: updates circular capture rings, 3-band RGB waveform columns
    /// (with monotonic `wf_seq`), peak meters, and WHO/NIOSH Hearing Safe Dose at full audio cadence.
    pub fn ingest_stereo_samples(&mut self, pre: &[f32], post: &[f32]) {
        let frames = (pre.len().min(post.len())) / 2;
        if frames == 0 {
            return;
        }

        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut sum_sq_post = 0.0f64;

        let vis_on = self.active_flag.load(Ordering::Relaxed);
        let ring_len = self.pre_ring.len();

        for i in 0..frames {
            let pre_l = pre[i * 2];
            let pre_r = pre[i * 2 + 1];
            let post_l = post[i * 2];
            let post_r = post[i * 2 + 1];

            peak_l = peak_l.max(post_l.abs());
            peak_r = peak_r.max(post_r.abs());
            sum_sq_post += 0.5 * ((post_l as f64) * (post_l as f64) + (post_r as f64) * (post_r as f64));

            if vis_on {
                let pre_m = 0.5 * (pre_l + pre_r);
                let post_m = 0.5 * (post_l + post_r);
                self.pre_ring[self.ring_pos] = pre_m;
                self.post_ring[self.ring_pos] = post_m;
                self.ring_pos = (self.ring_pos + 1) % ring_len;

                // 3-band RGB Multiband Waveform decomposition (Zero-alloc SVF)
                let (low1, _) = self.low_lp1.process_stereo(post_m, 0.0, 1.0);
                let (low, _) = self.low_lp2.process_stereo(low1, 0.0, 1.0);
                let (hi1, _) = self.high_hp1.process_stereo(post_m, 0.0, 1.0);
                let (high, _) = self.high_hp2.process_stereo(hi1, 0.0, 1.0);
                let mid = post_m - low - high;

                self.wf_acc_low += low * low;
                self.wf_acc_mid += mid * mid;
                self.wf_acc_high += high * high;
                self.wf_acc_peak = self.wf_acc_peak.max(post_m.abs());
                self.wf_accum_samples += 1;

                if self.wf_accum_samples >= self.wf_col_samples {
                    let inv = 1.0 / self.wf_accum_samples as f32;
                    let col = [
                        (self.wf_acc_low * inv).sqrt().min(1.0),
                        (self.wf_acc_mid * inv).sqrt().min(1.0),
                        (self.wf_acc_high * inv).sqrt().min(1.0),
                        self.wf_acc_peak.min(1.0),
                    ];
                    if self.wf_queue.len() >= VIS_WAVEFORM_HISTORY {
                        self.wf_queue.pop_front();
                    }
                    self.wf_queue.push_back(col);
                    self.snapshot.wf_seq = self.snapshot.wf_seq.wrapping_add(1);
                    self.wf_accum_samples = 0;
                    self.wf_acc_low = 0.0;
                    self.wf_acc_mid = 0.0;
                    self.wf_acc_high = 0.0;
                    self.wf_acc_peak = 0.0;
                }
            }
        }

        // Update WHO / NIOSH Hearing Safe Dose Monitor (runs even when UI is sleeping!)
        let block_rms = (sum_sq_post / frames as f64).sqrt() as f32;
        let block_dbfs = linear_to_db(block_rms);
        let block_sec = frames as f64 / self.sample_rate as f64;
        self.update_hearing_dose(block_dbfs, block_sec);

        // Time-constant-correct exponential peak release (~120ms decay independent of chunk size)
        let decay = (-block_sec as f32 / 0.12).exp();
        self.snapshot.active = true;
        self.snapshot.peak_l = peak_l.max(self.snapshot.peak_l * decay);
        self.snapshot.peak_r = peak_r.max(self.snapshot.peak_r * decay);
        self.snapshot.clipping = peak_l >= 0.99 || peak_r >= 0.99;

        if vis_on {
            self.snapshot.rgb_waveform_columns.clear();
            self.snapshot
                .rgb_waveform_columns
                .extend(self.wf_queue.iter().copied());
        }
    }

    /// Zero-allocation Pre/Post 2048-pt FFT spectrum & zero-crossing triggered Oscilloscope refresh.
    /// Call at visual frame cadence (~60–90 Hz) instead of every tiny audio chunk.
    pub fn refresh_spectrum_and_scope(&mut self) {
        if !self.active_flag.load(Ordering::Relaxed) {
            return;
        }

        if self.rta_flag.load(Ordering::Relaxed) {
            self.compute_log_spectrum_from_pre();
            self.compute_log_spectrum_from_post();

            for i in 0..VIS_FFT_BINS {
                // Fast attack (0.65), smooth visual decay (0.28)
                let p_pre = self.pre_bins_scratch[i];
                let prev_pre = self.snapshot.spectrum_pre_db[i];
                let a_pre = if p_pre > prev_pre { 0.65 } else { 0.28 };
                self.snapshot.spectrum_pre_db[i] = prev_pre + (p_pre - prev_pre) * a_pre;

                let p_post = self.post_bins_scratch[i];
                let prev_post = self.snapshot.spectrum_post_db[i];
                let a_post = if p_post > prev_post { 0.65 } else { 0.28 };
                let smoothed = prev_post + (p_post - prev_post) * a_post;
                self.snapshot.spectrum_post_db[i] = smoothed;

                // Peak hold with gentle gravity decay
                if smoothed >= self.snapshot.peak_hold_db[i] {
                    self.snapshot.peak_hold_db[i] = smoothed;
                } else {
                    self.snapshot.peak_hold_db[i] =
                        (self.snapshot.peak_hold_db[i] - 0.35).max(smoothed);
                }
            }
        }

        self.extract_triggered_oscilloscope();
    }

    fn update_hearing_dose(&mut self, rms_dbfs: f32, duration_sec: f64) {
        if !self.hearing_cfg.enabled || rms_dbfs < -65.0 {
            return;
        }
        let est_spl = self.hearing_cfg.reference_spl_0dbfs + rms_dbfs;
        // Only accumulate significant exposure above (safe_limit - 10 dB)
        if est_spl >= (self.hearing_cfg.safe_limit_db - 10.0) {
            // NIOSH 3 dB exchange rate: allowed time = 8h * 2^((limit - SPL)/3)
            let allowed_sec =
                28_800.0 * 2.0f64.powf(((self.hearing_cfg.safe_limit_db - est_spl) / 3.0) as f64);
            if allowed_sec > 0.1 {
                self.hearing_dose_fraction += duration_sec / allowed_sec;
            }
        }
        let pct = (self.hearing_dose_fraction * 100.0).min(999.9) as f32;
        self.snapshot.hearing_dose_percent = pct;
        self.snapshot.hearing_warning = pct >= self.hearing_cfg.warn_dose_percent;
    }

    fn compute_log_spectrum_from_pre(&mut self) {
        let len = self.pre_ring.len();
        let start = (self.ring_pos + len - FFT_SIZE) % len;
        for i in 0..FFT_SIZE {
            self.fft_in[i] = self.pre_ring[(start + i) % len] * self.hann_window[i];
        }
        Self::run_fft_into_bins(
            &self.fft,
            &mut self.fft_in,
            &mut self.fft_out,
            &mut self.fft_scratch,
            &self.log_bin_ranges,
            &mut self.pre_bins_scratch,
        );
    }

    fn compute_log_spectrum_from_post(&mut self) {
        let len = self.post_ring.len();
        let start = (self.ring_pos + len - FFT_SIZE) % len;
        for i in 0..FFT_SIZE {
            self.fft_in[i] = self.post_ring[(start + i) % len] * self.hann_window[i];
        }
        Self::run_fft_into_bins(
            &self.fft,
            &mut self.fft_in,
            &mut self.fft_out,
            &mut self.fft_scratch,
            &self.log_bin_ranges,
            &mut self.post_bins_scratch,
        );
    }

    fn run_fft_into_bins(
        fft: &Arc<dyn RealToComplex<f32>>,
        fft_in: &mut [f32],
        fft_out: &mut [realfft::num_complex::Complex<f32>],
        fft_scratch: &mut [realfft::num_complex::Complex<f32>],
        log_bin_ranges: &[(usize, usize)],
        out_db: &mut [f32],
    ) {
        if fft.process_with_scratch(fft_in, fft_out, fft_scratch).is_err() {
            return;
        }

        // Hann window coherent gain compensation = 2.0 / (FFT_SIZE / 2) = 4.0 / FFT_SIZE
        let norm = 4.0 / FFT_SIZE as f32;
        for (bin_idx, &(k0, k1)) in log_bin_ranges.iter().enumerate() {
            let mut max_mag = 0.0f32;
            for c in &fft_out[k0..=k1.min(fft_out.len() - 1)] {
                let mag = (c.re * c.re + c.im * c.im).sqrt() * norm;
                if mag > max_mag {
                    max_mag = mag;
                }
            }
            out_db[bin_idx] = linear_to_db(max_mag).clamp(-96.0, 6.0);
        }
    }

    fn extract_triggered_oscilloscope(&mut self) {
        let len = self.post_ring.len();
        // Search backwards within the most recent window (leaving at least VIS_SCOPE_LEN samples ahead)
        let search_span = VIS_SCOPE_LEN;
        let latest_end = self.ring_pos;
        let oldest_anchor = (latest_end + len - VIS_SCOPE_LEN - search_span) % len;

        // Search backwards from newest valid trigger window so oscilloscope always displays freshest cycle (`DSP-L7`)
        let mut trigger_offset = search_span / 2;
        for step in (1..search_span).rev() {
            let prev_idx = (oldest_anchor + step - 1) % len;
            let curr_idx = (oldest_anchor + step) % len;
            if self.post_ring[prev_idx] < -0.002 && self.post_ring[curr_idx] >= 0.0 {
                trigger_offset = step;
                break;
            }
        }

        let start = (oldest_anchor + trigger_offset) % len;
        for i in 0..VIS_SCOPE_LEN {
            let idx = (start + i) % len;
            self.snapshot.scope_pre[i] = self.pre_ring[idx];
            self.snapshot.scope_post[i] = self.post_ring[idx];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_stereo_sine(freq: f32, sr: f32, frames: usize, amp: f32) -> Vec<f32> {
        let mut v = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (2.0 * PI * freq * i as f32 / sr).sin() * amp;
            v[i * 2] = s;
            v[i * 2 + 1] = s;
        }
        v
    }

    #[test]
    fn fft_localizes_1khz_sine_peak_accurately() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(true));
        let mut an = RealtimeAnalyzer::new(sr, active);
        let buf = make_stereo_sine(1000.0, sr, 4096, 0.5);
        an.push_stereo_block(&buf, &buf);

        let snap = an.snapshot();
        let (peak_bin, _) = snap
            .spectrum_post_db
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let detected_hz = vis_bin_frequency(peak_bin);
        assert!(
            (detected_hz - 1000.0).abs() < 60.0,
            "expected ~1000 Hz peak, got {detected_hz:.1} Hz (bin {peak_bin})"
        );
    }

    #[test]
    fn rgb_multiband_separates_bass_mid_treble() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(true));

        // Bass 80 Hz
        let mut an_bass = RealtimeAnalyzer::new(sr, Arc::clone(&active));
        let bass = make_stereo_sine(80.0, sr, 4800, 0.8);
        an_bass.push_stereo_block(&bass, &bass);
        let col_b = *an_bass.snapshot().rgb_waveform_columns.last().unwrap();
        assert!(
            col_b[0] > col_b[1] && col_b[0] > col_b[2],
            "80Hz should be bass dominant: {:?}",
            col_b
        );

        // Mid 1000 Hz
        let mut an_mid = RealtimeAnalyzer::new(sr, Arc::clone(&active));
        let mid = make_stereo_sine(1000.0, sr, 4800, 0.8);
        an_mid.push_stereo_block(&mid, &mid);
        let col_m = *an_mid.snapshot().rgb_waveform_columns.last().unwrap();
        assert!(
            col_m[1] > col_m[0] && col_m[1] > col_m[2],
            "1kHz should be mid dominant: {:?}",
            col_m
        );

        // Treble 8000 Hz
        let mut an_hi = RealtimeAnalyzer::new(sr, active);
        let hi = make_stereo_sine(8000.0, sr, 4800, 0.8);
        an_hi.push_stereo_block(&hi, &hi);
        let col_h = *an_hi.snapshot().rgb_waveform_columns.last().unwrap();
        assert!(
            col_h[2] > col_h[0] && col_h[2] > col_h[1],
            "8kHz should be treble dominant: {:?}",
            col_h
        );
    }

    #[test]
    fn oscilloscope_zero_crossing_locks_rising_edge() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(true));
        let mut an = RealtimeAnalyzer::new(sr, active);
        let buf = make_stereo_sine(250.0, sr, 4096, 0.7);
        an.push_stereo_block(&buf, &buf);
        let scope = &an.snapshot().scope_post;
        // Sample 0 is right at rising zero-crossing -> >= 0 and rising (scope[1] > scope[0])
        assert!(scope[0] >= -0.02 && scope[0] < 0.15, "start sample={}", scope[0]);
        assert!(scope[2] > scope[0], "expected rising edge: {} -> {}", scope[0], scope[2]);
    }

    #[test]
    fn hearing_dose_accumulates_under_high_spl() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(false)); // Even when UI sleeps, hearing safety tracks!
        let mut an = RealtimeAnalyzer::new(sr, active);
        an.update_hearing_config(HearingSafetyConfig {
            enabled: true,
            reference_spl_0dbfs: 105.0,
            safe_limit_db: 85.0,
            warn_dose_percent: 0.01,
        });
        let hot = make_stereo_sine(1000.0, sr, 48_000, 0.9); // ~102 dB SPL for 1s
        an.push_stereo_block(&hot, &hot);
        assert!(an.snapshot().hearing_dose_percent > 0.1);
        assert!(an.snapshot().hearing_warning);
    }

    #[test]
    fn wf_seq_increments_monotonically_and_binary_header_encodes_it() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(true));
        let mut an = RealtimeAnalyzer::new(sr, active);
        let buf = make_stereo_sine(440.0, sr, 4800, 0.6); // 4800 / 400 = 12 columns
        an.push_stereo_block(&buf, &buf);
        assert_eq!(an.snapshot().wf_seq, 12);

        let bin = an.snapshot().encode_binary(&[(1234, 0.5, 0.5, 0.0)]);
        assert_eq!(u32::from_le_bytes(bin[0..4].try_into().unwrap()), 0x4144_414E);
        assert_eq!(u32::from_le_bytes(bin[32..36].try_into().unwrap()), 12);
        // Header (36) + (256*3 + 512*2 + 64*4 + 12 + 4) * 4 floats
        let expected_len = 36 + (256 * 3 + 512 * 2 + VIS_WAVEFORM_HISTORY * 4 + 12 + 4) * 4;
        assert_eq!(bin.len(), expected_len);
    }

    #[test]
    fn slim_binary_omits_rta_bins_when_inactive() {
        let sr = 48_000.0;
        let active = Arc::new(AtomicBool::new(true));
        let mut an = RealtimeAnalyzer::new(sr, active);
        let buf = make_stereo_sine(440.0, sr, 4800, 0.6);
        an.push_stereo_block(&buf, &buf);

        let full = an.snapshot().encode_binary(&[(42, 0.5, 0.5, 0.0)]);
        let slim = an.snapshot().encode_binary_slim(&[(42, 0.5, 0.5, 0.0)], false);

        assert_eq!(u16::from_le_bytes(slim[24..26].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(slim[32..36].try_into().unwrap()), 12);
        assert_eq!(full.len() - slim.len(), VIS_FFT_BINS * 3 * 4);
    }
}
