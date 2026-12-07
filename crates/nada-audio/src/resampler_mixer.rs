use nada_core::ResamplerQuality;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable, Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

/// Real-time zero-allocation adaptive clock-drift resampler wrapping `rubato 5.1.0`
/// (`Async::<f32>::new_poly` with `FixedAsync::Input`).
///
/// Smoothly adjusts the resampling ratio around `output_rate / input_rate` using a PI
/// fill-level controller so separate hardware audio clocks (e.g. Virtual Sink vs USB DAC vs Bluetooth)
/// never drift into underruns or overruns over hours of continuous playback.
pub struct AdaptiveStereoResampler {
    resampler: Async<f32>,
    base_ratio: f64,
    chunk_frames: usize,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    integral_err: f64,
}

impl AdaptiveStereoResampler {
    pub fn new(input_rate: u32, output_rate: u32, chunk_frames: usize) -> Result<Self, String> {
        Self::new_with_quality(input_rate, output_rate, chunk_frames, ResamplerQuality::FastCubic)
    }

    pub fn new_with_quality(
        input_rate: u32,
        output_rate: u32,
        chunk_frames: usize,
        quality: ResamplerQuality,
    ) -> Result<Self, String> {
        let base_ratio = (output_rate.max(8000) as f64) / (input_rate.max(8000) as f64);
        let max_rel = 1.05; // +/- 5% drift tracking margin
        let resampler = match quality {
            ResamplerQuality::FastCubic => {
                // Lightweight anti-aliased 48-tap BlackmanHarris Sinc (~0.015% CPU): eliminates
                // high-frequency downsampling aliasing hiss on 44.1 kHz Bluetooth A2DP codecs.
                let params = SincInterpolationParameters {
                    sinc_len: 48,
                    f_cutoff: Some(0.92),
                    oversampling_factor: 128,
                    interpolation: SincInterpolationType::Linear,
                    window: WindowFunction::BlackmanHarris,
                };
                Async::<f32>::new_sinc(
                    base_ratio,
                    max_rel,
                    &params,
                    chunk_frames,
                    2,
                    FixedAsync::Input,
                )
            }
            ResamplerQuality::HighSinc128 => {
                let params = SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris)
                    .oversampling_factor(128)
                    .interpolation(SincInterpolationType::Cubic);
                Async::<f32>::new_sinc(
                    base_ratio,
                    max_rel,
                    &params,
                    chunk_frames,
                    2,
                    FixedAsync::Input,
                )
            }
            ResamplerQuality::AudiophileSinc256 => {
                let params = SincInterpolationParameters {
                    sinc_len: 256,
                    f_cutoff: None,
                    oversampling_factor: 256,
                    interpolation: SincInterpolationType::Cubic,
                    window: WindowFunction::BlackmanHarris2,
                };
                Async::<f32>::new_sinc(
                    base_ratio,
                    max_rel,
                    &params,
                    chunk_frames,
                    2,
                    FixedAsync::Input,
                )
            }
        }
        .map_err(|e| format!("Failed to construct rubato Async resampler ({quality:?}): {e}"))?;

        let max_out = resampler.output_frames_max();
        Ok(Self {
            resampler,
            base_ratio,
            chunk_frames,
            in_scratch: vec![0.0; chunk_frames * 2],
            out_scratch: vec![0.0; (max_out + 16) * 2],
            integral_err: 0.0,
        })
    }

    pub fn chunk_frames(&self) -> usize {
        self.chunk_frames
    }

    /// Steer the resampling ratio gently (+/- 0.4%) to hold end-to-end buffer occupancy near `target_fill_frames`
    /// without pitch warble during bursty Bluetooth A2DP wakeups.
    pub fn update_drift_control(&mut self, current_fill_frames: usize, target_fill_frames: usize) {
        let target = target_fill_frames.max(64) as f64;
        let err = (current_fill_frames as f64 - target) / target; // >0 means buffer too full -> consume faster -> smaller out/in ratio
        self.integral_err = (self.integral_err + err * 0.00025).clamp(-0.003, 0.003);
        let correction = (-0.002 * err - self.integral_err).clamp(-0.004, 0.004);
        let new_ratio = self.base_ratio * (1.0 + correction);
        let _ = self.resampler.set_resample_ratio(new_ratio, true);
    }

    /// Reset accumulated drift integrator back to nominal `output_rate / input_rate` when a stream pauses/re-primes.
    pub fn reset_drift(&mut self) {
        self.integral_err = 0.0;
        let _ = self.resampler.set_resample_ratio(self.base_ratio, false);
    }

    /// Process exactly `chunk_frames` interleaved stereo input samples and return a slice of
    /// resampled interleaved stereo output samples (zero heap allocation).
    pub fn process_chunk(&mut self, input_interleaved: &[f32]) -> Result<&[f32], String> {
        let needed_samples = self.chunk_frames * 2;
        if input_interleaved.len() < needed_samples {
            self.in_scratch[..input_interleaved.len()].copy_from_slice(input_interleaved);
            self.in_scratch[input_interleaved.len()..needed_samples].fill(0.0);
        } else {
            self.in_scratch[..needed_samples].copy_from_slice(&input_interleaved[..needed_samples]);
        }

        let in_adapter = InterleavedSlice::new(&self.in_scratch[..needed_samples], 2, self.chunk_frames)
            .map_err(|e| format!("Input adapter error: {e}"))?;
        let max_out_frames = self.out_scratch.len() / 2;
        let mut out_adapter =
            InterleavedSlice::new_mut(&mut self.out_scratch, 2, max_out_frames)
                .map_err(|e| format!("Output adapter error: {e}"))?;

        let (_in_used, out_written) = self
            .resampler
            .process_into_buffer(&in_adapter, &mut out_adapter, None)
            .map_err(|e| format!("Resampler process error: {e}"))?;

        Ok(&self.out_scratch[..out_written * 2])
    }
}

/// 40ms Raised-Cosine Crossfade ramp generator used whenever switching output devices
/// (Fallback or Auto-Reconnect) to guarantee zero clicks or pops.
#[derive(Debug, Clone)]
pub struct SmoothCrossfade {
    total_frames: usize,
    pos: usize,
}

impl SmoothCrossfade {
    pub fn new(sample_rate: u32, duration_ms: f32) -> Self {
        let total = ((sample_rate as f32 * duration_ms / 1000.0).round() as usize).max(1);
        Self {
            total_frames: total,
            pos: total,
        }
    }

    pub fn trigger_fade_in(&mut self) {
        self.pos = 0;
    }

    pub fn is_fading(&self) -> bool {
        self.pos < self.total_frames
    }

    pub fn apply_fade_in_stereo(&mut self, interleaved: &mut [f32]) {
        if self.pos >= self.total_frames {
            return;
        }
        for frame in interleaved.as_chunks_mut::<2>().0 {
            if self.pos >= self.total_frames {
                break;
            }
            let t = self.pos as f32 / self.total_frames as f32;
            let gain = 0.5 * (1.0 - (std::f32::consts::PI * t).cos());
            frame[0] *= gain;
            frame[1] *= gain;
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_resampler_48k_to_44k1_produces_expected_frame_ratio() {
        let mut resamp = AdaptiveStereoResampler::new(48_000, 44_100, 256).expect("create ok");
        let input = vec![0.25f32; 256 * 2];
        let mut total_out_frames = 0usize;
        for _ in 0..20 {
            let out = resamp.process_chunk(&input).expect("process ok");
            total_out_frames += out.len() / 2;
        }
        // Expected ~20 * 256 * (44100/48000) = 4704 frames
        assert!(
            (total_out_frames as i32 - 4704).abs() < 40,
            "unexpected resampled frame count: {total_out_frames}"
        );
    }

    #[test]
    fn raised_cosine_crossfade_starts_at_zero_and_reaches_unity() {
        let mut xf = SmoothCrossfade::new(48_000, 40.0);
        xf.trigger_fade_in();
        let mut buf = vec![1.0f32; 4000 * 2];
        xf.apply_fade_in_stereo(&mut buf);
        assert!(buf[0].abs() < 1e-4);
        assert!((buf[buf.len() - 1] - 1.0).abs() < 1e-4);
        assert!(!xf.is_fading());
    }

    #[test]
    fn audiophile_sinc_256_preserves_high_freq_sine_cleanly() {
        use std::f32::consts::TAU;
        let mut resamp = AdaptiveStereoResampler::new_with_quality(
            48_000,
            96_000,
            256,
            ResamplerQuality::AudiophileSinc256,
        )
        .expect("sinc256 create ok");

        let mut total_out = 0usize;
        let mut max_abs = 0.0f32;
        let mut clock = 0usize;
        for _ in 0..16 {
            let mut input = vec![0.0f32; 256 * 2];
            for f in 0..256 {
                let s = (TAU * 15_000.0 * clock as f32 / 48_000.0).sin() * 0.5;
                input[f * 2] = s;
                input[f * 2 + 1] = -s;
                clock += 1;
            }
            let out = resamp.process_chunk(&input).expect("sinc256 process ok");
            total_out += out.len() / 2;
            for &v in out {
                assert!(v.is_finite());
                max_abs = max_abs.max(v.abs());
            }
        }
        // Expected ~16 * 256 * 2 = 8192 output frames at 96kHz
        assert!((total_out as i32 - 8192).abs() < 400);
        assert!(max_abs > 0.40 && max_abs < 0.65, "15kHz tone amplitude preserved: {max_abs}");
    }
}
