use std::f32::consts::FRAC_PI_2;

/// Constant-power stereo panner (-1.0 = full left, 0.0 = center unity, +1.0 = full right).
#[inline]
pub fn apply_constant_power_pan(samples: &mut [f32], pan: f32) {
    let p = pan.clamp(-1.0, 1.0);
    if p.abs() < 1e-4 {
        return;
    }
    // Map -1..1 -> 0..pi/2 and normalize so center (pi/4) = 1.0 gain
    let angle = (p + 1.0) * 0.5 * FRAC_PI_2;
    let norm = std::f32::consts::SQRT_2;
    let gain_l = angle.cos() * norm;
    let gain_r = angle.sin() * norm;
    for frame in samples.as_chunks_mut::<2>().0 {
        frame[0] *= gain_l;
        frame[1] *= gain_r;
    }
}

/// Pre-allocated zero-allocation 500ms fractional stereo Delay Line with click-free delay slewing.
/// Used for Multi-Output Mirroring & Bluetooth lip-sync alignment (`0.0 ..= 500.0 ms`).
pub struct StereoDelayLine {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    mask: usize,
    write_idx: usize,
    current_delay_samples: f32,
    target_delay_samples: f32,
    max_delay_samples: f32,
}

impl StereoDelayLine {
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let max_samples = ((sample_rate * max_delay_ms / 1000.0).ceil() as usize).max(64);
        let cap = (max_samples + 16).next_power_of_two();
        Self {
            sample_rate,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            mask: cap - 1,
            write_idx: 0,
            current_delay_samples: 0.0,
            target_delay_samples: 0.0,
            max_delay_samples: max_samples as f32,
        }
    }

    pub fn set_delay_ms(&mut self, delay_ms: f32) {
        let clamped = delay_ms.clamp(0.0, 500.0);
        self.target_delay_samples =
            (clamped * self.sample_rate / 1000.0).clamp(0.0, self.max_delay_samples);
    }

    pub fn snap_delay(&mut self) {
        self.current_delay_samples = self.target_delay_samples;
    }

    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        if self.target_delay_samples < 0.01 && self.current_delay_samples < 0.01 {
            return;
        }
        let cap = self.buf_l.len();
        let mask = self.mask;

        for frame in samples.as_chunks_mut::<2>().0 {
            // Smoothly slew delay time (max ~0.12 samples/sample) to avoid clicks while adjusting ms
            let diff = self.target_delay_samples - self.current_delay_samples;
            self.current_delay_samples += diff.clamp(-0.12, 0.12);

            self.buf_l[self.write_idx] = frame[0];
            self.buf_r[self.write_idx] = frame[1];

            let d = self.current_delay_samples;
            let d_int = d.floor() as usize;
            let frac = d - d_int as f32;

            let idx0 = (self.write_idx + cap - d_int) & mask;
            let idx1 = (self.write_idx + cap - d_int - 1) & mask;

            frame[0] = self.buf_l[idx0] * (1.0 - frac) + self.buf_l[idx1] * frac;
            frame[1] = self.buf_r[idx0] * (1.0 - frac) + self.buf_r[idx1] * frac;

            self.write_idx = (self.write_idx + 1) & mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_line_exact_sample_offset() {
        let sr = 48_000.0;
        let mut dl = StereoDelayLine::new(sr, 500.0);
        dl.set_delay_ms(10.0); // exactly 480 samples
        dl.snap_delay();

        let mut buf = vec![0.0f32; 600 * 2];
        buf[0] = 1.0;
        buf[1] = -0.5;
        dl.process_interleaved_stereo(&mut buf);

        assert!(buf[0].abs() < 1e-6);
        assert!((buf[480 * 2] - 1.0).abs() < 1e-5, "left impulse missing at 480");
        assert!((buf[480 * 2 + 1] - (-0.5)).abs() < 1e-5, "right impulse missing at 480");
    }

    #[test]
    fn delay_line_slews_smoothly_without_nan() {
        let mut dl = StereoDelayLine::new(48_000.0, 500.0);
        dl.set_delay_ms(25.0);
        let mut buf = vec![0.5f32; 4096 * 2];
        dl.process_interleaved_stereo(&mut buf);
        for &s in &buf {
            assert!(s.is_finite());
        }
    }
}
