use crate::eq::{EqStudioProcessor, SvfCoeffs, SvfStereoSection, db_to_linear, linear_to_db};
use nada_core::{FilterType, MicChainConfig};
use nnnoiseless::DenoiseState;

const RNNOISE_FRAME: usize = DenoiseState::FRAME_SIZE; // 480 samples @ 48 kHz (10 ms)
const RNNOISE_SCALE: f32 = 32_767.0;
const RNNOISE_INV_SCALE: f32 = 1.0 / 32_767.0;

/// Real-Time Microphone Studio Processor:
/// Input Gain -> 80 Hz Rumble HPF -> `nnnoiseless` AI Noise Suppression (480-sample framing,
/// properly scaled to [-32768, 32767]) -> Hysteresis Noise Gate -> Soft-Knee Vocal Compressor
/// -> 8-Band Mic Parametric EQ & Brickwall Safety Limiter.
pub struct MicProcessor {
    sample_rate: f32,
    cfg: MicChainConfig,
    rumble_hpf: SvfStereoSection,
    denoise: Box<DenoiseState<'static>>,
    in_fifo: [f32; RNNOISE_FRAME],
    out_fifo: [f32; RNNOISE_FRAME],
    raw_frame: [f32; RNNOISE_FRAME],
    denoised_frame: [f32; RNNOISE_FRAME],
    fifo_pos: usize,
    last_vad: f32,
    // Hysteresis Gate state
    gate_env: f32,
    gate_env_alpha: f32,
    gate_open: bool,
    gate_gain: f32,
    gate_att: f32,
    gate_rel: f32,
    // Soft-knee Vocal Compressor state
    comp_env_db: f32,
    comp_att: f32,
    comp_rel: f32,
    // Mic EQ + Safety Limiter
    eq: EqStudioProcessor,
    stereo_scratch: Vec<f32>,
}

impl MicProcessor {
    pub fn new(sample_rate: f32, cfg: MicChainConfig) -> Self {
        let mut rumble_hpf = SvfStereoSection::default();
        rumble_hpf.set_target(SvfCoeffs::design(
            FilterType::HighPass,
            sample_rate,
            cfg.rumble_hpf_hz.clamp(20.0, 300.0),
            0.0,
            0.707,
        ));
        rumble_hpf.snap_to_target();

        let mut eq = EqStudioProcessor::new(sample_rate);
        eq.update_profile(&cfg.eq, false);
        eq.snap_parameters();

        Self {
            sample_rate,
            cfg,
            rumble_hpf,
            denoise: DenoiseState::new(),
            in_fifo: [0.0; RNNOISE_FRAME],
            out_fifo: [0.0; RNNOISE_FRAME],
            raw_frame: [0.0; RNNOISE_FRAME],
            denoised_frame: [0.0; RNNOISE_FRAME],
            fifo_pos: 0,
            last_vad: 0.0,
            gate_env: 0.0,
            gate_env_alpha: 1.0 - (-1.0 / (sample_rate.max(8_000.0) * 0.003)).exp(),
            gate_open: false,
            gate_gain: 0.0,
            gate_att: 1.0 - (-1.0 / (sample_rate * 0.005)).exp(),
            gate_rel: 1.0 - (-1.0 / (sample_rate * 0.120)).exp(),
            comp_env_db: -60.0,
            comp_att: 1.0 - (-1.0 / (sample_rate * 0.008)).exp(),
            comp_rel: 1.0 - (-1.0 / (sample_rate * 0.120)).exp(),
            eq,
            stereo_scratch: vec![0.0; RNNOISE_FRAME * 4],
        }
    }

    pub fn update_config(&mut self, cfg: MicChainConfig) {
        if cfg.ai_denoise_enabled != self.cfg.ai_denoise_enabled {
            // Reset RNNoise framing FIFOs cleanly when toggling denoise (`DSP-M12`)
            self.fifo_pos = 0;
            self.in_fifo.fill(0.0);
            self.out_fifo.fill(0.0);
            self.last_vad = 0.0;
        }
        self.rumble_hpf.set_target(SvfCoeffs::design(
            FilterType::HighPass,
            self.sample_rate,
            cfg.rumble_hpf_hz.clamp(20.0, 300.0),
            0.0,
            0.707,
        ));
        self.eq.update_profile_rt(&cfg.eq, false);
        self.cfg = cfg;
    }

    /// Process mono microphone samples in-place (zero allocation after initial capacity).
    /// Returns the latest RNNoise Voice Activity Detection (VAD) probability in `[0.0, 1.0]`.
    pub fn process_mono(&mut self, samples: &mut [f32]) -> f32 {
        if !self.cfg.enabled || samples.is_empty() {
            return 0.0;
        }

        let in_gain = db_to_linear(self.cfg.input_gain_db.clamp(-24.0, 24.0));
        let denoise_on = self.cfg.ai_denoise_enabled;
        let denoise_wet = self.cfg.ai_denoise_strength.clamp(0.0, 1.0);
        let hpf_on = self.cfg.rumble_hpf_enabled;

        // 1. Preamp + Rumble HPF + AI Noise Suppression (exact 480-sample framing)
        for s in samples.iter_mut() {
            let mut x = *s * in_gain;
            if hpf_on {
                let (hx, _) = self.rumble_hpf.process_stereo(x, 0.0, 0.01);
                x = hx;
            }

            if denoise_on {
                self.in_fifo[self.fifo_pos] = x;
                let y = self.out_fifo[self.fifo_pos];
                self.fifo_pos += 1;

                if self.fifo_pos >= RNNOISE_FRAME {
                    self.fifo_pos = 0;
                    // CRITICAL: nnnoiseless expects samples scaled to [-32768.0, 32767.0]
                    for i in 0..RNNOISE_FRAME {
                        self.raw_frame[i] =
                            (self.in_fifo[i] * RNNOISE_SCALE).clamp(-32_768.0, 32_767.0);
                    }
                    self.last_vad = self
                        .denoise
                        .process_frame(&mut self.denoised_frame, &self.raw_frame);
                    for i in 0..RNNOISE_FRAME {
                        let clean = self.denoised_frame[i] * RNNOISE_INV_SCALE;
                        self.out_fifo[i] =
                            self.in_fifo[i] * (1.0 - denoise_wet) + clean * denoise_wet;
                    }
                }
                *s = y;
            } else {
                *s = x;
            }
        }

        // 2. Hysteresis Noise Gate & Soft-Knee Vocal Compressor
        let gate_on = self.cfg.gate_enabled;
        let gate_open_lin = db_to_linear(self.cfg.gate_threshold_db.clamp(-80.0, -6.0));
        let gate_close_lin = db_to_linear((self.cfg.gate_threshold_db - 4.0).clamp(-84.0, -10.0));
        let comp_on = self.cfg.compressor_enabled;
        let comp_thresh = self.cfg.compressor_threshold_db.clamp(-40.0, -2.0);
        let comp_ratio = self.cfg.compressor_ratio.clamp(1.0, 12.0);

        for s in samples.iter_mut() {
            let mut x = *s;
            let abs_x = x.abs();

            if gate_on {
                self.gate_env += (abs_x - self.gate_env) * self.gate_env_alpha;
                if !self.gate_open && self.gate_env >= gate_open_lin {
                    self.gate_open = true;
                } else if self.gate_open && self.gate_env <= gate_close_lin {
                    self.gate_open = false;
                }
                let target = if self.gate_open { 1.0 } else { 0.02 };
                let a = if target > self.gate_gain {
                    self.gate_att
                } else {
                    self.gate_rel
                };
                self.gate_gain += (target - self.gate_gain) * a;
                x *= self.gate_gain;
            }

            if comp_on {
                let x_db = linear_to_db(x.abs());
                let a = if x_db > self.comp_env_db {
                    self.comp_att
                } else {
                    self.comp_rel
                };
                self.comp_env_db += (x_db - self.comp_env_db) * a;
                // True 6 dB soft-knee compression curve (`DSP-L6`)
                const KNEE_DB: f32 = 6.0;
                let over = self.comp_env_db - comp_thresh;
                let slope = 1.0 - 1.0 / comp_ratio;
                let gr_db = if over <= -KNEE_DB * 0.5 {
                    0.0
                } else if over < KNEE_DB * 0.5 {
                    let t = over + KNEE_DB * 0.5;
                    -(t * t) * slope / (2.0 * KNEE_DB)
                } else {
                    -over * slope
                };
                let makeup = (-comp_thresh * 0.15).clamp(0.0, 6.0);
                x *= db_to_linear(gr_db + makeup);
            }

            *s = x;
        }

        // 3. 8-Band Mic Parametric EQ + Brickwall Safety Limiter in fixed chunks (zero reallocation, `DSP-L1`)
        let max_chunk = self.stereo_scratch.len() / 2;
        for chunk in samples.chunks_mut(max_chunk.max(1)) {
            let n = chunk.len();
            for (i, &s) in chunk.iter().enumerate() {
                self.stereo_scratch[i * 2] = s;
                self.stereo_scratch[i * 2 + 1] = s;
            }
            self.eq
                .process_interleaved_stereo(&mut self.stereo_scratch[..n * 2]);
            for (i, s) in chunk.iter_mut().enumerate() {
                *s = self.stereo_scratch[i * 2];
            }
        }

        self.last_vad
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn mic_chain_scales_and_denoises_without_muting_voice() {
        let sr = 48_000.0;
        let cfg = MicChainConfig {
            enabled: true,
            ai_denoise_enabled: true,
            ai_denoise_strength: 0.85,
            gate_enabled: false,
            ..MicChainConfig::default()
        };
        let mut proc = MicProcessor::new(sr, cfg);

        // Feed multiple 480-sample voice-band frames (300Hz + 900Hz harmonic tone)
        let mut out_rms = 0.0f32;
        for blk in 0..8 {
            let mut frame = vec![0.0f32; 480];
            for (i, sample) in frame.iter_mut().enumerate() {
                let t = (blk * 480 + i) as f32 / sr;
                *sample =
                    0.25 * (2.0 * PI * 300.0 * t).sin() + 0.15 * (2.0 * PI * 900.0 * t).sin();
            }
            let vad = proc.process_mono(&mut frame);
            assert!(vad.is_finite() && (0.0..=1.0).contains(&vad));
            if blk >= 3 {
                let sq: f32 = frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32;
                out_rms = out_rms.max(sq.sqrt());
            }
        }
        // If [-32768, 32767] scaling were missing, RNNoise would mute the entire signal near 0.0!
        assert!(
            out_rms > 0.05,
            "voice signal was unexpectedly muted by mic chain, rms={out_rms}"
        );
    }
}
