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

#[derive(Debug, Error)]
pub enum ConvolutionError {
    #[error("WAV load error: {0}")]
    Wav(#[from] hound::Error),
    #[error("Empty or unsupported Impulse Response")]
    EmptyIr,
    #[error("Resampling IR failed: {0}")]
    Resample(String),
}

/// Pre-computed frequency-domain stereo IR partitions (built off the audio thread).
#[derive(Clone)]
pub struct LoadedImpulse {
    pub name: String,
    pub partitions_l: Vec<Vec<Complex<f32>>>,
    pub partitions_r: Vec<Vec<Complex<f32>>>,
}

/// Single-channel zero-allocation Uniformly Partitioned Overlap-Save FFT Convolver.
struct MonoPartitionConvolver {
    fft_fwd: Arc<dyn RealToComplex<f32>>,
    fft_inv: Arc<dyn ComplexToReal<f32>>,
    partitions: Vec<Vec<Complex<f32>>>,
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
        partitions: Vec<Vec<Complex<f32>>>,
    ) -> Self {
        let num_p = partitions.len().max(1);
        let fdl = (0..num_p).map(|_| vec![Complex::new(0.0, 0.0); CONV_BINS]).collect();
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

    #[inline]
    fn process_sample(&mut self, x: f32) -> f32 {
        // Fill second half of overlap-save input window; emit previously computed block
        let y = self.out_block[self.in_fill];
        self.input_window[CONV_PARTITION_SIZE + self.in_fill] = x;
        self.in_fill += 1;

        if self.in_fill >= CONV_PARTITION_SIZE {
            self.in_fill = 0;
            self.convolve_block();
            // Shift new block into previous half for overlap-save continuity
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

        // 1. Forward FFT of 512-sample overlap-save window into current FDL slot
        self.time_in.copy_from_slice(&self.input_window);
        let num_p = self.partitions.len();
        let _ = self.fft_fwd.process_with_scratch(
            &mut self.time_in,
            &mut self.fdl[self.fdl_pos],
            &mut self.scratch_fwd,
        );

        // 2. Complex multiply-accumulate across all IR partitions in FDL
        self.spec_accum.fill(Complex::new(0.0, 0.0));
        for p in 0..num_p {
            let fdl_idx = (self.fdl_pos + num_p - p) % num_p;
            let x_spec = &self.fdl[fdl_idx];
            let h_spec = &self.partitions[p];
            for k in 0..CONV_BINS {
                self.spec_accum[k] += x_spec[k] * h_spec[k];
            }
        }
        self.fdl_pos = (self.fdl_pos + 1) % num_p;

        // 3. Inverse FFT and take valid second half (Overlap-Save: indices 256..512)
        // Enforce real-valued DC and Nyquist imaginary parts = 0 for realfft c2r safety
        self.spec_accum[0].im = 0.0;
        self.spec_accum[CONV_BINS - 1].im = 0.0;
        let _ = self.fft_inv.process_with_scratch(
            &mut self.spec_accum,
            &mut self.time_out,
            &mut self.scratch_inv,
        );

        let inv_n = 1.0 / CONV_FFT_SIZE as f32;
        for i in 0..CONV_PARTITION_SIZE {
            self.out_block[i] = self.time_out[CONV_PARTITION_SIZE + i] * inv_n;
        }
    }
}

/// Stereo Uniformly Partitioned FFT Convolution Engine (for Room / Studio / Speaker IR simulation).
pub struct StereoConvolver {
    sample_rate: u32,
    fft_fwd: Arc<dyn RealToComplex<f32>>,
    fft_inv: Arc<dyn ComplexToReal<f32>>,
    enabled: bool,
    wet_mix: f32,
    preamp_lin: f32,
    loaded_key: Option<String>,
    left: Option<MonoPartitionConvolver>,
    right: Option<MonoPartitionConvolver>,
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
            left: None,
            right: None,
        }
    }

    pub fn update_config(&mut self, cfg: &ConvolutionConfig) {
        self.enabled = cfg.enabled;
        self.wet_mix = cfg.wet_mix.clamp(0.0, 1.0);
        self.preamp_lin = db_to_linear(cfg.preamp_db.clamp(-24.0, 24.0));

        if !cfg.enabled {
            return;
        }

        let desired_key = cfg
            .file_path
            .as_ref()
            .filter(|p| !p.trim().is_empty())
            .map(|p| format!("file:{p}"))
            .or_else(|| cfg.preset_id.as_ref().map(|id| format!("preset:{id}")));

        if desired_key == self.loaded_key {
            return;
        }

        if let Some(ref key) = desired_key {
            let loaded = if let Some(path) = key.strip_prefix("file:") {
                self.load_wav_file(Path::new(path)).ok()
            } else { key.strip_prefix("preset:").map(|preset| self.build_builtin_preset(preset)) };

            if let Some(ir) = loaded {
                self.install_impulse(ir);
                self.loaded_key = desired_key;
            }
        }
    }

    pub fn install_impulse(&mut self, ir: LoadedImpulse) {
        self.left = Some(MonoPartitionConvolver::new(
            Arc::clone(&self.fft_fwd),
            Arc::clone(&self.fft_inv),
            ir.partitions_l,
        ));
        self.right = Some(MonoPartitionConvolver::new(
            Arc::clone(&self.fft_fwd),
            Arc::clone(&self.fft_inv),
            ir.partitions_r,
        ));
    }

    pub fn compile_impulse_from_stereo(
        &self,
        name: impl Into<String>,
        ir_l: &[f32],
        ir_r: &[f32],
        normalize: bool,
    ) -> LoadedImpulse {
        let max_len = (self.sample_rate as usize) * MAX_IR_SECONDS;
        let len = ir_l.len().min(ir_r.len()).min(max_len);

        let scale = if normalize && len > 0 {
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

        let partitions_l = self.partition_channel(&ir_l[..len], scale);
        let partitions_r = self.partition_channel(&ir_r[..len], scale);
        LoadedImpulse {
            name: name.into(),
            partitions_l,
            partitions_r,
        }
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
    /// automatically resampling to the engine sample rate via `rubato::Fft` if required.
    pub fn load_wav_file(&self, path: &Path) -> Result<LoadedImpulse, ConvolutionError> {
        let mut reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        let channels = spec.channels as usize;
        if channels == 0 {
            return Err(ConvolutionError::EmptyIr);
        }

        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .filter_map(Result::ok)
                .collect(),
            hound::SampleFormat::Int => {
                let scale = 1.0 / ((1i64 << (spec.bits_per_sample - 1)) as f32);
                reader
                    .samples::<i32>()
                    .filter_map(Result::ok)
                    .map(|v| v as f32 * scale)
                    .collect()
            }
        };

        let frames = interleaved.len() / channels;
        if frames == 0 {
            return Err(ConvolutionError::EmptyIr);
        }

        // Convert to stereo interleaved first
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

        // Resample offline using rubato 5.1 Fft resampler if sample rate differs
        let final_stereo = if spec.sample_rate != self.sample_rate {
            let mut fft_resamp = Fft::<f32>::new(
                spec.sample_rate as usize,
                self.sample_rate as usize,
                1024,
                2,
                FixedSync::Both,
            )
            .map_err(|e| ConvolutionError::Resample(e.to_string()))?;

            let adapter = InterleavedSlice::new(&stereo, 2, frames)
                .map_err(|e| ConvolutionError::Resample(e.to_string()))?;
            let resampled = fft_resamp
                .process_all(&adapter, frames, None)
                .map_err(|e| ConvolutionError::Resample(e.to_string()))?;
            resampled.take_data()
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
        Ok(self.compile_impulse_from_stereo(name, &ir_l, &ir_r, true))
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

        // Direct impulse + realistic early reflections (slightly asymmetric L/R for spatial width)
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

        // Smooth deterministic diffused tail (LCG noise + 1-pole lowpass warmth damping)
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
            let dl = frame[0];
            let dr = frame[1];
            let wl = left.process_sample(dl) * pre;
            let wr = right.process_sample(dr) * pre;
            frame[0] = dl * dry + wl * wet;
            frame[1] = dr * dry + wr * wet;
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
        let ir = conv.compile_impulse_from_stereo("Dirac", &[1.0], &[1.0], false);
        conv.install_impulse(ir);
        conv.enabled = true;
        conv.wet_mix = 1.0;

        // Overlap-save block latency is exactly CONV_PARTITION_SIZE (256 frames)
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
    fn delayed_impulse_across_partitions_shifts_accurately() {
        let mut conv = StereoConvolver::new(48_000);
        let delay = 350usize; // crosses 256-sample partition boundary into partition #1!
        let mut ir_vec = vec![0.0f32; 512];
        ir_vec[delay] = 0.75;
        let ir = conv.compile_impulse_from_stereo("Delayed", &ir_vec, &ir_vec, false);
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
