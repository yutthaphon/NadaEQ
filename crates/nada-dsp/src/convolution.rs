use crate::eq::db_to_linear;
use nada_core::ConvolutionConfig;
use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::path::Path;
use std::sync::Arc;
use thiserror::Error;

pub const CONV_PARTITION_SIZE: usize = 256;
const CONV_FFT_SIZE: usize = CONV_PARTITION_SIZE * 2; // 512-pt Overlap-Save
const CONV_BINS: usize = CONV_FFT_SIZE / 2 + 1; // 257 complex bins
const MAX_IR_SECONDS: usize = 4;
pub const MAX_AUDIO_ASSET_BYTES: u64 = 32 * 1024 * 1024; // 32 MiB hard safety limit

#[derive(Debug, Error)]
pub enum ConvolutionError {
    #[error("WAV load error: {0}")]
    Wav(#[from] hound::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Impulse response file exceeds 32 MiB safety limit")]
    FileTooLarge,
    #[error("Empty or unsupported Impulse Response")]
    EmptyIr,
    #[error("Impulse Response contains NaN or infinite samples")]
    NonFiniteIr,
    #[error("Resampling IR failed: {0}")]
    Resample(String),
}

/// Pre-computed frequency-domain stereo IR partitions (built off the audio thread and shared via `Arc`).
#[derive(Clone)]
pub struct LoadedImpulse {
    pub name: String,
    pub partitions_l: Arc<[Vec<Complex<f32>>]>,
    pub partitions_r: Arc<[Vec<Complex<f32>>]>,
}

/// Single-channel zero-allocation Uniformly Partitioned Overlap-Save FFT Convolver.
struct MonoPartitionConvolver {
    fft_fwd: Arc<dyn RealToComplex<f32>>,
    fft_inv: Arc<dyn ComplexToReal<f32>>,
    partitions: Arc<[Vec<Complex<f32>>]>,
    /// Frequency-Domain Delay Line (ring of past input spectra)
    fdl: Vec<Vec<Complex<f32>>>,
    fdl_pos: usize,
    /// Overlap-save input window `[prev_block (256) | curr_block (256)]`
    input_window: Vec<f32>,
    in_fill: usize,
    /// Pre-allocated buffers
    time_in: Vec<f32>,
    spec_accum: Vec<Complex<f32>>,
    time_out: Vec<f32>,
    out_block: Vec<f32>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
}

impl MonoPartitionConvolver {
    fn new(
        fft_fwd: Arc<dyn RealToComplex<f32>>,
        fft_inv: Arc<dyn ComplexToReal<f32>>,
        partitions: Arc<[Vec<Complex<f32>>]>,
    ) -> Self {
        let num_p = partitions.len().max(1);
        let fdl = (0..num_p)
            .map(|_| vec![Complex::new(0.0, 0.0); CONV_BINS])
            .collect();
        let scratch_fwd = fft_fwd.make_scratch_vec();
        let scratch_inv = fft_inv.make_scratch_vec();

        Self {
            fft_fwd,
            fft_inv,
            partitions,
            fdl,
            fdl_pos: 0,
            input_window: vec![0.0; CONV_FFT_SIZE],
            in_fill: 0,
            time_in: vec![0.0; CONV_FFT_SIZE],
            spec_accum: vec![Complex::new(0.0, 0.0); CONV_BINS],
            time_out: vec![0.0; CONV_FFT_SIZE],
            out_block: vec![0.0; CONV_PARTITION_SIZE],
            scratch_fwd,
            scratch_inv,
        }
    }

    /// Update IR partitions in-place while preserving active FDL history when partition count matches
    /// (eliminates silent block drops when updating Linear-Phase FIR kernels!).
    fn swap_partitions(&mut self, partitions: Arc<[Vec<Complex<f32>>]>) {
        let new_num = partitions.len().max(1);
        if self.fdl.len() != new_num {
            self.fdl = (0..new_num)
                .map(|_| vec![Complex::new(0.0, 0.0); CONV_BINS])
                .collect();
            self.fdl_pos = 0;
        }
        self.partitions = partitions;
    }

    fn clear_history(&mut self) {
        for slot in &mut self.fdl {
            slot.fill(Complex::new(0.0, 0.0));
        }
        self.fdl_pos = 0;
        self.input_window.fill(0.0);
        self.out_block.fill(0.0);
        self.in_fill = 0;
    }

    #[inline]
    fn process_sample(&mut self, x: f32) -> f32 {
        let clean_x = if x.is_finite() { x } else { 0.0 };
        let y = self.out_block[self.in_fill];
        self.input_window[CONV_PARTITION_SIZE + self.in_fill] = clean_x;
        self.in_fill += 1;

        if self.in_fill >= CONV_PARTITION_SIZE {
            self.in_fill = 0;
            self.convolve_block();
            self.input_window
                .copy_within(CONV_PARTITION_SIZE..CONV_FFT_SIZE, 0);
        }
        y
    }

    fn convolve_block(&mut self) {
        if self.partitions.is_empty() {
            self.out_block.fill(0.0);
            return;
        }

        self.time_in.copy_from_slice(&self.input_window);
        let num_p = self.partitions.len();
        let _ = self.fft_fwd.process_with_scratch(
            &mut self.time_in,
            &mut self.fdl[self.fdl_pos],
            &mut self.scratch_fwd,
        );

        self.spec_accum.fill(Complex::new(0.0, 0.0));
        for (p, h_spec) in self.partitions.iter().enumerate() {
            let fdl_idx = (self.fdl_pos + num_p - p) % num_p;
            let x_spec = &self.fdl[fdl_idx];
            for k in 0..CONV_BINS {
                self.spec_accum[k] += x_spec[k] * h_spec[k];
            }
        }
        self.fdl_pos = (self.fdl_pos + 1) % num_p;

        self.spec_accum[0].im = 0.0;
        self.spec_accum[CONV_BINS - 1].im = 0.0;
        let _ = self.fft_inv.process_with_scratch(
            &mut self.spec_accum,
            &mut self.time_out,
            &mut self.scratch_inv,
        );

        let inv_n = 1.0 / CONV_FFT_SIZE as f32;
        for i in 0..CONV_PARTITION_SIZE {
            let v = self.time_out[CONV_PARTITION_SIZE + i] * inv_n;
            self.out_block[i] = if v.is_finite() { v } else { 0.0 };
        }
    }
}

/// Stereo Uniformly Partitioned FFT Convolution Engine with exact 256-frame dry/wet latency alignment.
pub struct StereoConvolver {
    sample_rate: u32,
    fft_fwd: Arc<dyn RealToComplex<f32>>,
    fft_inv: Arc<dyn ComplexToReal<f32>>,
    enabled: bool,
    wet_mix: f32,
    preamp_lin: f32,
    loaded_key: Option<String>,
    failed_key: Option<String>,
    left: Option<MonoPartitionConvolver>,
    right: Option<MonoPartitionConvolver>,
    /// Pre-allocated exact 256-frame dry delay line so `dry` aligns sample-for-sample with `wet` (zero comb filtering!)
    dry_delay_l: [f32; CONV_PARTITION_SIZE],
    dry_delay_r: [f32; CONV_PARTITION_SIZE],
    dry_pos: usize,
}

impl StereoConvolver {
    pub fn new(sample_rate: u32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(CONV_FFT_SIZE);
        let fft_inv = planner.plan_fft_inverse(CONV_FFT_SIZE);
        Self {
            sample_rate,
            fft_fwd,
            fft_inv,
            enabled: false,
            wet_mix: 0.35,
            preamp_lin: 1.0,
            loaded_key: None,
            failed_key: None,
            left: None,
            right: None,
            dry_delay_l: [0.0; CONV_PARTITION_SIZE],
            dry_delay_r: [0.0; CONV_PARTITION_SIZE],
            dry_pos: 0,
        }
    }

    /// Compute canonical asset key (`file:<path>` or `preset:<id>`) for a `ConvolutionConfig`.
    pub fn desired_key_for(cfg: &ConvolutionConfig) -> Option<String> {
        cfg.file_path
            .as_ref()
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .map(|p| format!("file:{p}"))
            .or_else(|| {
                cfg.preset_id
                    .as_ref()
                    .map(|id| id.trim())
                    .filter(|id| !id.is_empty())
                    .map(|id| format!("preset:{id}"))
            })
    }

    /// Real-time safe parameter update (ZERO file I/O, ZERO FFT compilation).
    /// Clears installed impulse immediately when both `file_path` and `preset_id` are cleared (`DSP-M2`).
    pub fn update_config_rt(&mut self, cfg: &ConvolutionConfig) {
        self.enabled = cfg.enabled;
        self.wet_mix = if cfg.wet_mix.is_finite() {
            cfg.wet_mix.clamp(0.0, 1.0)
        } else {
            0.35
        };
        let preamp_db = if cfg.preamp_db.is_finite() {
            cfg.preamp_db.clamp(-24.0, 24.0)
        } else {
            0.0
        };
        self.preamp_lin = db_to_linear(preamp_db);

        let desired = Self::desired_key_for(cfg);
        if desired.is_none() && self.loaded_key.is_some() {
            self.clear_impulse();
        }
    }

    /// Standalone convenience update (for offline/tests). Caches failed keys to avoid infinite disk retries.
    pub fn update_config(&mut self, cfg: &ConvolutionConfig) {
        self.update_config_rt(cfg);
        if !cfg.enabled {
            return;
        }
        let desired_key = Self::desired_key_for(cfg);
        if desired_key == self.loaded_key || desired_key == self.failed_key {
            return;
        }
        let Some(ref key) = desired_key else {
            self.clear_impulse();
            return;
        };

        let loaded = if let Some(path) = key.strip_prefix("file:") {
            self.load_wav_file(Path::new(path)).ok()
        } else {
            key.strip_prefix("preset:")
                .map(|preset| self.build_builtin_preset(preset))
        };

        if let Some(ir) = loaded {
            self.install_impulse(ir);
            self.loaded_key = desired_key;
            self.failed_key = None;
        } else {
            self.clear_impulse();
            self.failed_key = desired_key;
        }
    }

    /// Install a pre-compiled shared impulse produced on a background non-RT worker thread.
    pub fn install_shared_impulse(
        &mut self,
        key: Option<String>,
        ir: Option<Arc<LoadedImpulse>>,
    ) {
        if key == self.loaded_key && ir.is_some() == self.left.is_some() {
            return;
        }
        match (key, ir) {
            (Some(k), Some(loaded)) => {
                self.install_impulse_ref(&loaded);
                self.loaded_key = Some(k);
                self.failed_key = None;
            }
            _ => {
                self.clear_impulse();
            }
        }
    }

    pub fn clear_impulse(&mut self) {
        self.left = None;
        self.right = None;
        self.loaded_key = None;
        self.dry_delay_l.fill(0.0);
        self.dry_delay_r.fill(0.0);
        self.dry_pos = 0;
    }

    pub fn clear_history(&mut self) {
        if let Some(ref mut l) = self.left {
            l.clear_history();
        }
        if let Some(ref mut r) = self.right {
            r.clear_history();
        }
        self.dry_delay_l.fill(0.0);
        self.dry_delay_r.fill(0.0);
        self.dry_pos = 0;
    }

    pub fn install_impulse(&mut self, ir: LoadedImpulse) {
        self.install_impulse_ref(&ir);
    }

    pub fn install_impulse_ref(&mut self, ir: &LoadedImpulse) {
        if let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) {
            left.swap_partitions(Arc::clone(&ir.partitions_l));
            right.swap_partitions(Arc::clone(&ir.partitions_r));
        } else {
            self.left = Some(MonoPartitionConvolver::new(
                Arc::clone(&self.fft_fwd),
                Arc::clone(&self.fft_inv),
                Arc::clone(&ir.partitions_l),
            ));
            self.right = Some(MonoPartitionConvolver::new(
                Arc::clone(&self.fft_fwd),
                Arc::clone(&self.fft_inv),
                Arc::clone(&ir.partitions_r),
            ));
        }
    }

    pub fn compile_impulse_from_stereo(
        &self,
        name: impl Into<String>,
        ir_l: &[f32],
        ir_r: &[f32],
        normalize: bool,
    ) -> Result<LoadedImpulse, ConvolutionError> {
        let max_len = (self.sample_rate as usize) * MAX_IR_SECONDS;
        let len = ir_l.len().min(ir_r.len()).min(max_len);
        if len == 0 {
            return Err(ConvolutionError::EmptyIr);
        }
        if ir_l[..len].iter().any(|s| !s.is_finite())
            || ir_r[..len].iter().any(|s| !s.is_finite())
        {
            return Err(ConvolutionError::NonFiniteIr);
        }

        let scale = if normalize {
            let energy: f32 = ir_l[..len]
                .iter()
                .zip(&ir_r[..len])
                .map(|(a, b)| 0.5 * (a * a + b * b))
                .sum();
            let norm = energy.sqrt().max(1e-5);
            if norm > 1.0 { 1.0 / norm } else { 1.0 }
        } else {
            1.0
        };

        let partitions_l: Arc<[Vec<Complex<f32>>]> =
            self.partition_channel(&ir_l[..len], scale).into();
        let partitions_r: Arc<[Vec<Complex<f32>>]> =
            self.partition_channel(&ir_r[..len], scale).into();
        Ok(LoadedImpulse {
            name: name.into(),
            partitions_l,
            partitions_r,
        })
    }

    fn partition_channel(&self, ir: &[f32], scale: f32) -> Vec<Vec<Complex<f32>>> {
        let num_p = ir.len().div_ceil(CONV_PARTITION_SIZE).max(1);
        let mut parts = Vec::with_capacity(num_p);
        let mut buf = vec![0.0f32; CONV_FFT_SIZE];
        let mut scratch = self.fft_fwd.make_scratch_vec();

        for p in 0..num_p {
            buf.fill(0.0);
            let start = p * CONV_PARTITION_SIZE;
            let end = (start + CONV_PARTITION_SIZE).min(ir.len());
            for (i, &s) in ir[start..end].iter().enumerate() {
                buf[i] = s * scale;
            }
            let mut spec = self.fft_fwd.make_output_vec();
            let _ = self
                .fft_fwd
                .process_with_scratch(&mut buf, &mut spec, &mut scratch);
            parts.push(spec);
        }
        parts
    }

    /// Load a mono or stereo `.wav` Impulse Response (16/24/32-bit int or float),
    /// enforcing a 32 MiB file size limit, finite samples, and strict WAV error checking.
    pub fn load_wav_file(&self, path: &Path) -> Result<LoadedImpulse, ConvolutionError> {
        let meta = std::fs::metadata(path)?;
        if meta.len() > MAX_AUDIO_ASSET_BYTES {
            return Err(ConvolutionError::FileTooLarge);
        }

        let mut reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        let channels = spec.channels as usize;
        if channels == 0 || spec.sample_rate == 0 {
            return Err(ConvolutionError::EmptyIr);
        }

        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => {
                reader.samples::<f32>().collect::<Result<Vec<f32>, _>>()?
            }
            hound::SampleFormat::Int => {
                let bits = spec.bits_per_sample.clamp(1, 32);
                let scale = 1.0 / ((1i64 << (bits - 1)) as f32);
                reader
                    .samples::<i32>()
                    .map(|r| r.map(|v| v as f32 * scale))
                    .collect::<Result<Vec<f32>, _>>()?
            }
        };

        if interleaved.iter().any(|s| !s.is_finite()) {
            return Err(ConvolutionError::NonFiniteIr);
        }

        let frames = interleaved.len() / channels;
        if frames == 0 {
            return Err(ConvolutionError::EmptyIr);
        }

        let mut stereo = Vec::with_capacity(frames * 2);
        for f in 0..frames {
            let l = interleaved[f * channels];
            let r = if channels >= 2 {
                interleaved[f * channels + 1]
            } else {
                l
            };
            stereo.push(l);
            stereo.push(r);
        }

        let final_stereo = if spec.sample_rate != self.sample_rate {
            let chunk_size = frames.clamp(64, 1024);
            let mut padded = stereo;
            let orig_frames = frames;
            if orig_frames < chunk_size {
                padded.resize(chunk_size * 2, 0.0);
            }
            let in_frames = padded.len() / 2;
            let mut fft_resamp = Fft::<f32>::new(
                spec.sample_rate as usize,
                self.sample_rate as usize,
                chunk_size,
                2,
                FixedSync::Both,
            )
            .map_err(|e| ConvolutionError::Resample(e.to_string()))?;

            let adapter = InterleavedSlice::new(&padded, 2, in_frames)
                .map_err(|e| ConvolutionError::Resample(e.to_string()))?;
            let resampled = fft_resamp
                .process_all(&adapter, in_frames, None)
                .map_err(|e| ConvolutionError::Resample(e.to_string()))?;
            let mut data = resampled.take_data();
            let target_frames = ((orig_frames as f64 * self.sample_rate as f64
                / spec.sample_rate as f64)
                .ceil() as usize)
                .max(1);
            data.truncate(target_frames * 2);
            data
        } else {
            stereo
        };

        let out_frames = final_stereo.len() / 2;
        let mut ir_l = Vec::with_capacity(out_frames);
        let mut ir_r = Vec::with_capacity(out_frames);
        for pair in final_stereo.as_chunks::<2>().0 {
            ir_l.push(pair[0]);
            ir_r.push(pair[1]);
        }

        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Custom IR".into());
        self.compile_impulse_from_stereo(name, &ir_l, &ir_r, true)
    }

    /// Generate built-in synthetic room/studio acoustic IR presets so users can test Convolution
    /// out of the box without downloading external WAV files.
    pub fn build_builtin_preset(&self, preset_id: &str) -> LoadedImpulse {
        let sr = self.sample_rate as f32;
        let (name, rt60_sec, early_ms, warmth) = match preset_id {
            "warm_listening_room" => ("Warm Listening Room", 0.38f32, 11.0f32, 0.72f32),
            "tight_vocal_booth" => ("Tight Vocal Booth", 0.14f32, 4.5f32, 0.55f32),
            _ => ("Nearfield Studio Monitors", 0.22f32, 7.2f32, 0.62f32),
        };

        let len = (sr * rt60_sec).round() as usize;
        let mut ir_l = vec![0.0f32; len.max(256)];
        let mut ir_r = vec![0.0f32; len.max(256)];

        ir_l[0] = 0.85;
        ir_r[0] = 0.85;

        let reflections_l = [
            (early_ms, 0.22f32),
            (early_ms * 1.73, -0.15),
            (early_ms * 2.61, 0.11),
            (early_ms * 3.85, -0.08),
        ];
        let reflections_r = [
            (early_ms * 1.08, 0.21f32),
            (early_ms * 1.89, -0.14),
            (early_ms * 2.47, 0.10),
            (early_ms * 4.02, -0.07),
        ];

        for (ms, amp) in reflections_l {
            let idx = (ms * sr / 1000.0) as usize;
            if idx < ir_l.len() {
                ir_l[idx] += amp;
            }
        }
        for (ms, amp) in reflections_r {
            let idx = (ms * sr / 1000.0) as usize;
            if idx < ir_r.len() {
                ir_r[idx] += amp;
            }
        }

        let mut seed_l = 0x1234_5678u32;
        let mut seed_r = 0x9ABC_DEF1u32;
        let mut lp_l = 0.0f32;
        let mut lp_r = 0.0f32;
        let tail_start = (early_ms * 1.5 * sr / 1000.0) as usize;
        for i in tail_start..ir_l.len() {
            let decay = (-6.9 * (i as f32 / ir_l.len() as f32)).exp() * 0.045;
            seed_l = seed_l.wrapping_mul(1664525).wrapping_add(1013904223);
            seed_r = seed_r.wrapping_mul(1664525).wrapping_add(1013904223);
            let nl = ((seed_l >> 8) as f32 / 8_388_608.0) - 1.0;
            let nr = ((seed_r >> 8) as f32 / 8_388_608.0) - 1.0;
            lp_l = lp_l * warmth + nl * (1.0 - warmth);
            lp_r = lp_r * warmth + nr * (1.0 - warmth);
            ir_l[i] += lp_l * decay;
            ir_r[i] += lp_r * decay;
        }

        self.compile_impulse_from_stereo(name, &ir_l, &ir_r, true)
            .expect("built-in IR preset is finite and non-empty")
    }

    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        if !self.enabled || self.wet_mix <= 1e-4 {
            return;
        }
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return;
        };
        let wet = self.wet_mix;
        let dry = 1.0 - wet;
        let pre = self.preamp_lin;

        for frame in samples.as_chunks_mut::<2>().0 {
            let dl = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let dr = if frame[1].is_finite() { frame[1] } else { 0.0 };

            // Exact CONV_PARTITION_SIZE (256-frame) latency-compensated dry signal (zero comb filtering!)
            let delayed_dl = self.dry_delay_l[self.dry_pos];
            let delayed_dr = self.dry_delay_r[self.dry_pos];
            self.dry_delay_l[self.dry_pos] = dl;
            self.dry_delay_r[self.dry_pos] = dr;
            self.dry_pos = (self.dry_pos + 1) % CONV_PARTITION_SIZE;

            let wl = left.process_sample(dl) * pre;
            let wr = right.process_sample(dr) * pre;
            frame[0] = delayed_dl * dry + wl * wet;
            frame[1] = delayed_dr * dry + wr * wet;
        }
    }

    /// Process stereo interleaved samples 100% wet (used internally by Linear-Phase FIR EQ & HRIR convolver).
    pub fn process_wet_only_stereo(&mut self, samples: &mut [f32]) {
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return;
        };
        for frame in samples.as_chunks_mut::<2>().0 {
            frame[0] = left.process_sample(frame[0]);
            frame[1] = right.process_sample(frame[1]);
        }
    }

    #[inline]
    pub fn process_wet_sample_pair(&mut self, l: f32, r: f32) -> (f32, f32) {
        match (self.left.as_mut(), self.right.as_mut()) {
            (Some(left), Some(right)) => (left.process_sample(l), right.process_sample(r)),
            _ => (l, r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirac_impulse_passes_signal_with_unity_gain() {
        let mut conv = StereoConvolver::new(48_000);
        let ir = conv
            .compile_impulse_from_stereo("Dirac", &[1.0], &[1.0], false)
            .unwrap();
        conv.install_impulse(ir);
        conv.enabled = true;
        conv.wet_mix = 1.0;

        let total = 1024;
        let mut buf = vec![0.0f32; total * 2];
        for i in 0..total {
            let s = (i as f32 * 0.05).sin() * 0.5;
            buf[i * 2] = s;
            buf[i * 2 + 1] = -s;
        }
        let orig = buf.clone();
        conv.process_interleaved_stereo(&mut buf);

        for i in CONV_PARTITION_SIZE..total {
            let expected_l = orig[(i - CONV_PARTITION_SIZE) * 2];
            let expected_r = orig[(i - CONV_PARTITION_SIZE) * 2 + 1];
            assert!(
                (buf[i * 2] - expected_l).abs() < 1e-4,
                "mismatch L at {i}: got {}, expected {}",
                buf[i * 2],
                expected_l
            );
            assert!(
                (buf[i * 2 + 1] - expected_r).abs() < 1e-4,
                "mismatch R at {i}: got {}, expected {}",
                buf[i * 2 + 1],
                expected_r
            );
        }
    }

    #[test]
    fn dry_wet_50_percent_mix_has_zero_comb_filtering_at_93_75_hz() {
        // Without dry latency alignment, 256-frame latency @ 48kHz creates a complete null at 48000 / 512 = 93.75 Hz!
        let sr = 48_000.0;
        let mut conv = StereoConvolver::new(48_000);
        let ir = conv
            .compile_impulse_from_stereo("Dirac", &[1.0], &[1.0], false)
            .unwrap();
        conv.install_impulse(ir);
        conv.enabled = true;
        conv.wet_mix = 0.5;

        let frames = 2048;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let s = (std::f32::consts::TAU * 93.75 * i as f32 / sr).sin() * 0.5;
            buf[i * 2] = s;
            buf[i * 2 + 1] = s;
        }
        conv.process_interleaved_stereo(&mut buf);

        let peak = buf[(CONV_PARTITION_SIZE * 2)..]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            (peak - 0.5).abs() < 0.01,
            "Dry/wet mix must be latency-aligned with unity 0.5 peak at 93.75 Hz, got {peak}"
        );
    }

    #[test]
    fn partitioned_convolution_matches_direct_time_domain_convolution() {
        let mut conv = StereoConvolver::new(48_000);
        let mut ir_l = vec![0.0f32; 400];
        ir_l[0] = 0.6;
        ir_l[13] = -0.25;
        ir_l[270] = 0.35;
        ir_l[399] = 0.1;
        let ir = conv
            .compile_impulse_from_stereo("DirectCheck", &ir_l, &ir_l, false)
            .unwrap();
        conv.install_impulse(ir);
        conv.enabled = true;
        conv.wet_mix = 1.0;

        let n = 1024;
        let mut input = vec![0.0f32; n];
        let mut stereo = vec![0.0f32; n * 2];
        for i in 0..n {
            let s = ((i as f32 * 0.13).sin() + 0.5 * (i as f32 * 0.37).cos()) * 0.3;
            input[i] = s;
            stereo[i * 2] = s;
            stereo[i * 2 + 1] = s;
        }
        conv.process_interleaved_stereo(&mut stereo);

        for t in CONV_PARTITION_SIZE..n {
            let src_t = t - CONV_PARTITION_SIZE;
            let mut expected = 0.0f32;
            for (k, &h) in ir_l.iter().enumerate() {
                if src_t >= k {
                    expected += input[src_t - k] * h;
                }
            }
            assert!(
                (stereo[t * 2] - expected).abs() < 1e-4,
                "partitioned vs direct mismatch at {t}: got {}, expected {expected}",
                stereo[t * 2]
            );
        }
    }

    #[test]
    fn nan_impulse_is_rejected_cleanly() {
        let conv = StereoConvolver::new(48_000);
        let res = conv.compile_impulse_from_stereo("Bad", &[1.0, f32::NAN], &[1.0, 0.0], false);
        assert!(matches!(res, Err(ConvolutionError::NonFiniteIr)));
    }

    #[test]
    fn delayed_impulse_across_partitions_shifts_accurately() {
        let mut conv = StereoConvolver::new(48_000);
        let delay = 350usize;
        let mut ir_vec = vec![0.0f32; 512];
        ir_vec[delay] = 0.75;
        let ir = conv
            .compile_impulse_from_stereo("Delayed", &ir_vec, &ir_vec, false)
            .unwrap();
        conv.install_impulse(ir);
        conv.enabled = true;
        conv.wet_mix = 1.0;

        let mut buf = vec![0.0f32; 1024 * 2];
        buf[0] = 1.0;
        buf[1] = 1.0;
        conv.process_interleaved_stereo(&mut buf);

        let expected_idx = CONV_PARTITION_SIZE + delay;
        assert!(
            (buf[expected_idx * 2] - 0.75).abs() < 1e-4,
            "expected impulse 0.75 at frame {expected_idx}, got {}",
            buf[expected_idx * 2]
        );
    }

    #[test]
    fn builtin_studio_preset_processes_cleanly() {
        let mut conv = StereoConvolver::new(48_000);
        conv.update_config(&ConvolutionConfig {
            enabled: true,
            preset_id: Some("nearfield_studio".into()),
            file_path: None,
            wet_mix: 0.4,
            preamp_db: 0.0,
        });
        let mut buf = vec![0.25f32; 1024 * 2];
        conv.process_interleaved_stereo(&mut buf);
        for &s in &buf {
            assert!(s.is_finite());
        }
    }
}
