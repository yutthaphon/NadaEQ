#![forbid(unsafe_code)]

pub mod analyzer;
pub mod autoeq_rt;
pub mod comfort;
pub mod convolution;
pub mod eq;
pub mod fx_rack;
pub mod hrtf;
pub mod mic_chain;
pub mod spatial;

pub use analyzer::{RealtimeAnalyzer, vis_bin_frequency};
pub use autoeq_rt::RealtimeAutoEq;
use comfort::ComfortSuite;
pub use convolution::{LoadedImpulse, StereoConvolver};
use eq::{EqStudioProcessor, soft_clip};
pub use fx_rack::FxRackProcessor;
pub use hrtf::BinauralProcessor;
pub use mic_chain::MicProcessor;
use nada_core::{AUTOEQ_RT_BAND_COUNT, AppRule, AutoEqRealtimeConfig, DeviceProfile};
use spatial::{StereoDelayLine, apply_constant_power_pan};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

pub const DEFAULT_SAMPLE_RATE: f32 = 48_000.0;
pub const VIS_FFT_BINS: usize = 256;
pub const VIS_SCOPE_LEN: usize = 512;
pub const VIS_WAVEFORM_HISTORY: usize = 64;
const UNMASK_TTL_MS: u64 = 120;

/// Lock-free shared 12-band vocal-energy bus for Cross-App Spectral Unmasking
/// with automatic 120 ms TTL expiry so muted/closed voice apps never leave ducking stuck (`DSP-M5`).
#[derive(Debug)]
pub struct UnmaskingBus {
    epoch: Instant,
    bands_bits: [AtomicU32; AUTOEQ_RT_BAND_COUNT],
    last_active_ms: AtomicU64,
}

impl Default for UnmaskingBus {
    fn default() -> Self {
        Self::new()
    }
}

impl UnmaskingBus {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
            bands_bits: std::array::from_fn(|_| AtomicU32::new((-100.0f32).to_bits())),
            last_active_ms: AtomicU64::new(0),
        }
    }

    #[inline]
    fn now_ms(&self) -> u64 {
        (self.epoch.elapsed().as_millis() as u64).saturating_add(1)
    }

    pub fn publish_band_db(&self, band_idx: usize, db: f32) {
        if band_idx < AUTOEQ_RT_BAND_COUNT {
            let safe = if db.is_finite() { db } else { -100.0 };
            self.bands_bits[band_idx].store(safe.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn read_band_db(&self, band_idx: usize) -> f32 {
        if band_idx < AUTOEQ_RT_BAND_COUNT {
            f32::from_bits(self.bands_bits[band_idx].load(Ordering::Relaxed))
        } else {
            -100.0
        }
    }

    pub fn set_active(&self, active: bool) {
        if active {
            self.last_active_ms.store(self.now_ms(), Ordering::Release);
        } else {
            self.last_active_ms.store(0, Ordering::Release);
        }
    }

    pub fn is_active(&self) -> bool {
        let last = self.last_active_ms.load(Ordering::Acquire);
        if last == 0 {
            return false;
        }
        self.now_ms().saturating_sub(last) <= UNMASK_TTL_MS
    }
}

pub struct ChannelStripPipeline {
    sample_rate: f32,
    rule: AppRule,
    eq: EqStudioProcessor,
    autoeq: RealtimeAutoEq,
    fx_rack: FxRackProcessor,
    unmasking_bus: Option<Arc<UnmaskingBus>>,
}

impl ChannelStripPipeline {
    pub fn new(sample_rate: f32, rule: AppRule, unmasking_bus: Option<Arc<UnmaskingBus>>) -> Self {
        let mut eq = EqStudioProcessor::new(sample_rate);
        eq.update_profile(rule.active_eq(), false);
        eq.snap_parameters();
        let mut autoeq = RealtimeAutoEq::new(sample_rate);
        autoeq.update_config(rule.autoeq.clone());
        let mut fx_rack = FxRackProcessor::new(sample_rate);
        fx_rack.update_config(rule.fx_rack.clone());
        fx_rack.snap_filters();
        Self {
            sample_rate,
            rule,
            eq,
            autoeq,
            fx_rack,
            unmasking_bus,
        }
    }

    pub fn update_rule(&mut self, rule: AppRule) {
        self.eq.update_profile_rt(rule.active_eq(), false);
        self.autoeq.update_config(rule.autoeq.clone());
        self.fx_rack.update_config(rule.fx_rack.clone());
        self.rule = rule;
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn has_unmasking_bus(&self) -> bool {
        self.unmasking_bus.is_some()
    }

    pub fn max_unmask_duck_db(&self) -> f32 {
        self.autoeq.max_unmask_duck_db()
    }

    pub fn is_silence_frozen(&self) -> bool {
        self.autoeq.is_silence_frozen
    }

    /// Process interleaved stereo `f32` audio in place (zero allocation).
    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        if self.rule.muted {
            samples.fill(0.0);
            return;
        }
        for s in samples.iter_mut() {
            if !s.is_finite() {
                *s = 0.0;
            }
        }
        self.autoeq.process_interleaved_stereo(
            samples,
            self.rule.is_unmask_source,
            self.rule.unmask_receive,
            self.rule.unmask_strength,
            self.unmasking_bus.as_ref(),
        );
        self.fx_rack.process_interleaved_stereo(samples);
        self.eq.process_interleaved_stereo(samples);
        apply_constant_power_pan(samples, self.rule.pan);
        let vol = self.rule.volume.clamp(0.0, 1.5);
        let ceiling = if self.eq.limiter_enabled() {
            self.eq.limiter_ceiling_lin()
        } else {
            1.5
        };
        for frame in samples.as_chunks_mut::<2>().0 {
            frame[0] = soft_clip(frame[0] * vol, ceiling);
            frame[1] = soft_clip(frame[1] * vol, ceiling);
        }
    }

    pub fn live_autoeq_gains_db(&self) -> [f32; AUTOEQ_RT_BAND_COUNT] {
        self.autoeq.live_gains_db()
    }
}

/// Converts Windows `IAudioEndpointVolume` scalar (`0.0 ..= 1.0`) to linear amplitude gain,
/// matching Windows' perceptual logarithmic dB taper (`~ -10.3 dB` at 50%, `-34.4 dB` at 10%,
/// exact `0.0` silence at `<= 0.001`, and exact `1.0` bit-identity at `1.0`).
#[inline]
pub fn system_scalar_to_linear_gain(scalar: f32) -> f32 {
    if !scalar.is_finite() || scalar <= 0.001 {
        0.0
    } else if (scalar - 1.0).abs() <= 1e-5 {
        1.0
    } else if scalar < 1.0 {
        scalar.powf(1.72)
    } else {
        scalar.min(1.5)
    }
}

pub struct DeviceMasterPipeline {
    sample_rate: f32,
    profile: DeviceProfile,
    global_bypass: bool,
    system_volume: f32,
    system_muted: bool,
    apply_system_volume_in_dsp: bool,
    last_loudness_vol: f32,
    was_fully_muted: bool,
    smoothed_gain: f32,
    gain_smooth_alpha: f32,
    eq: EqStudioProcessor,
    autoeq: RealtimeAutoEq,
    fx_rack: FxRackProcessor,
    binaural: BinauralProcessor,
    comfort: ComfortSuite,
    convolution: StereoConvolver,
    delay: StereoDelayLine,
}

impl DeviceMasterPipeline {
    pub fn new(sample_rate: f32, profile: DeviceProfile) -> Self {
        let mut eq = EqStudioProcessor::new(sample_rate);
        eq.update_profile(profile.active_eq(), false);
        eq.snap_parameters();
        let autoeq = RealtimeAutoEq::new(sample_rate);
        let mut fx_rack = FxRackProcessor::new(sample_rate);
        fx_rack.update_config(profile.fx_rack.clone());
        fx_rack.snap_filters();
        let mut binaural = BinauralProcessor::new(sample_rate);
        binaural.update_config(profile.binaural.clone());
        binaural.snap_filters();
        let mut comfort = ComfortSuite::new(sample_rate);
        let eff_vol = if profile.muted {
            0.0
        } else {
            profile.volume.clamp(0.0, 1.5)
        };
        comfort.update_config(&profile.comfort, eff_vol);
        let mut convolution = StereoConvolver::new(sample_rate.round() as u32);
        convolution.update_config(&profile.convolution);
        let mut delay = StereoDelayLine::new(sample_rate, 500.0);
        delay.set_delay_ms(profile.delay_ms);
        delay.snap_delay();
        let gain_smooth_alpha = 1.0 - (-1.0 / (sample_rate.max(8_000.0) * 0.005)).exp();
        Self {
            sample_rate,
            profile,
            global_bypass: false,
            system_volume: 1.0,
            system_muted: false,
            apply_system_volume_in_dsp: true,
            last_loudness_vol: eff_vol,
            was_fully_muted: false,
            smoothed_gain: 1.0,
            gain_smooth_alpha,
            eq,
            autoeq,
            fx_rack,
            binaural,
            comfort,
            convolution,
            delay,
        }
    }

    /// Real-time safe profile update (ZERO file I/O, ZERO WAV decode, ZERO FIR FFT synthesis).
    /// Heavy IR/HRIR/FIR assets are compiled off-thread and installed via `install_prepared_assets`.
    pub fn update_profile_rt(&mut self, profile: &DeviceProfile) {
        self.eq.update_profile_rt(profile.active_eq(), self.global_bypass);
        self.fx_rack.update_config(profile.fx_rack.clone());
        self.binaural.update_config_rt(profile.binaural.clone());
        let effective_vol = if self.system_muted || profile.muted {
            0.0
        } else {
            (self.system_volume * profile.volume).clamp(0.0, 1.5)
        };
        self.last_loudness_vol = effective_vol;
        self.comfort.update_config(&profile.comfort, effective_vol);
        self.convolution.update_config_rt(&profile.convolution);
        self.delay.set_delay_ms(profile.delay_ms);
        self.profile = profile.clone();
    }

    /// Install pre-compiled heavy assets (WAV/preset convolution IR, custom HRIR, Linear-Phase FIR)
    /// built on the background asset-loader thread.
    pub fn install_prepared_assets(
        &mut self,
        conv_key: Option<String>,
        conv_ir: Option<Arc<LoadedImpulse>>,
        hrtf_path: Option<String>,
        hrtf_ir: Option<Arc<LoadedImpulse>>,
        fir_ir: Option<&Arc<LoadedImpulse>>,
    ) {
        self.convolution.install_shared_impulse(conv_key, conv_ir);
        self.binaural.install_custom_hrtf(hrtf_path, hrtf_ir);
        if let Some(fir) = fir_ir {
            self.eq.install_linear_phase_fir(fir);
        }
    }

    /// Standalone convenience update (also loads IR/FIR synchronously — for tests/offline).
    pub fn update_profile(&mut self, profile: DeviceProfile) {
        self.eq.update_profile(profile.active_eq(), self.global_bypass);
        self.fx_rack.update_config(profile.fx_rack.clone());
        self.binaural.update_config(profile.binaural.clone());
        let effective_vol = if self.system_muted || profile.muted {
            0.0
        } else {
            (self.system_volume * profile.volume).clamp(0.0, 1.5)
        };
        self.last_loudness_vol = effective_vol;
        self.comfort.update_config(&profile.comfort, effective_vol);
        self.convolution.update_config(&profile.convolution);
        self.delay.set_delay_ms(profile.delay_ms);
        self.profile = profile;
    }

    pub fn update_system_volume(
        &mut self,
        system_volume: f32,
        system_muted: bool,
        apply_in_dsp: bool,
    ) {
        let clamped_vol = if system_volume.is_finite() {
            system_volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.system_volume = clamped_vol;
        self.system_muted = system_muted;
        self.apply_system_volume_in_dsp = apply_in_dsp;

        // Track cumulative delta against `last_loudness_vol` so slow fine steps still update Equal-Loudness (`DSP-L3`)
        let effective_vol = if self.system_muted || self.profile.muted {
            0.0
        } else {
            (self.system_volume * self.profile.volume).clamp(0.0, 1.5)
        };
        if (effective_vol - self.last_loudness_vol).abs() >= 0.005 {
            self.last_loudness_vol = effective_vol;
            self.comfort.update_config(&self.profile.comfort, effective_vol);
        }
    }

    pub fn set_global_bypass(&mut self, bypass: bool) {
        if self.global_bypass != bypass {
            self.global_bypass = bypass;
            self.eq.update_profile_rt(self.profile.active_eq(), bypass);
        }
    }

    pub fn update_master_autoeq(&mut self, cfg: AutoEqRealtimeConfig) {
        self.autoeq.update_config(cfg);
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn short_term_lufs(&self) -> f32 {
        self.comfort.leveler.last_short_term_lufs
    }

    pub fn is_silence_frozen(&self) -> bool {
        self.autoeq.is_silence_frozen
    }

    pub fn learned_reference_db(&self) -> [f32; AUTOEQ_RT_BAND_COUNT] {
        self.autoeq.learned_reference_db()
    }

    fn clear_stale_tails(&mut self) {
        self.fx_rack.clear_history();
        self.binaural.clear_history();
        self.convolution.clear_history();
        self.eq.clear_history();
    }

    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        for s in samples.iter_mut() {
            if !s.is_finite() {
                *s = 0.0;
            }
        }

        let effectively_muted = self.profile.muted
            || self.system_muted
            || self.profile.volume <= 0.0005
            || self.system_volume <= 0.001;

        if effectively_muted {
            if self.smoothed_gain <= 1e-5 {
                self.smoothed_gain = 0.0;
                if !self.was_fully_muted {
                    self.clear_stale_tails();
                    self.was_fully_muted = true;
                }
                samples.fill(0.0);
                return;
            }
            for frame in samples.as_chunks_mut::<2>().0 {
                self.smoothed_gain += (0.0 - self.smoothed_gain) * self.gain_smooth_alpha;
                if self.smoothed_gain <= 1e-5 {
                    self.smoothed_gain = 0.0;
                }
                frame[0] *= self.smoothed_gain;
                frame[1] *= self.smoothed_gain;
            }
            if self.smoothed_gain == 0.0 && !self.was_fully_muted {
                self.clear_stale_tails();
                self.was_fully_muted = true;
            }
            return;
        }
        self.was_fully_muted = false;

        let sys_lin = if self.apply_system_volume_in_dsp {
            system_scalar_to_linear_gain(self.system_volume)
        } else {
            1.0
        };

        if self.profile.bit_perfect_bypass {
            if (sys_lin - 1.0).abs() <= 1e-5 && (self.smoothed_gain - 1.0).abs() <= 1e-5 {
                self.smoothed_gain = 1.0;
                return;
            }
            for frame in samples.as_chunks_mut::<2>().0 {
                let diff = sys_lin - self.smoothed_gain;
                if diff.abs() <= 1e-5 {
                    self.smoothed_gain = sys_lin;
                } else {
                    self.smoothed_gain += diff * self.gain_smooth_alpha;
                }
                frame[0] = (frame[0] * self.smoothed_gain).clamp(-1.0, 1.0);
                frame[1] = (frame[1] * self.smoothed_gain).clamp(-1.0, 1.0);
            }
            return;
        }

        if !self.global_bypass {
            self.autoeq
                .process_interleaved_stereo(samples, false, false, 0.0, None);
            self.fx_rack.process_interleaved_stereo(samples);
            self.binaural.process_interleaved_stereo(samples);
            self.convolution.process_interleaved_stereo(samples);
            self.comfort.process_interleaved_stereo(samples);
        }
        self.eq.process_interleaved_stereo(samples);
        self.delay.process_interleaved_stereo(samples);

        // Apply post-EQ device volume + smooth gain ramp, followed by $C^1$ soft-knee ceiling guard (`DSP-H4`)
        let target_gain = (self.profile.volume.clamp(0.0, 1.5) * sys_lin).clamp(0.0, 1.5);
        let final_ceiling = if self.eq.limiter_enabled() {
            self.eq.limiter_ceiling_lin()
        } else {
            1.0
        };
        for frame in samples.as_chunks_mut::<2>().0 {
            let diff = target_gain - self.smoothed_gain;
            if diff.abs() <= 1e-5 {
                self.smoothed_gain = target_gain;
            } else {
                self.smoothed_gain += diff * self.gain_smooth_alpha;
            }
            frame[0] = soft_clip(frame[0] * self.smoothed_gain, final_ceiling);
            frame[1] = soft_clip(frame[1] * self.smoothed_gain, final_ceiling);
        }
    }

    pub fn live_autoeq_gains_db(&self) -> [f32; AUTOEQ_RT_BAND_COUNT] {
        if self.global_bypass {
            [0.0; AUTOEQ_RT_BAND_COUNT]
        } else {
            self.autoeq.live_gains_db()
        }
    }
}

#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub active: bool,
    pub clipping: bool,
    pub silence_freeze: bool,
    pub hearing_warning: bool,
    pub peak_l: f32,
    pub peak_r: f32,
    pub short_term_lufs: f32,
    pub hearing_dose_percent: f32,
    pub spectrum_pre_db: Vec<f32>,
    pub spectrum_post_db: Vec<f32>,
    pub peak_hold_db: Vec<f32>,
    pub scope_pre: Vec<f32>,
    pub scope_post: Vec<f32>,
    pub rgb_waveform_columns: Vec<[f32; 4]>,
    pub autoeq_live_gains_db: [f32; AUTOEQ_RT_BAND_COUNT],
    pub wf_seq: u32,
    pub system_volume: f32,
    pub system_muted: bool,
}

impl Default for TelemetrySnapshot {
    fn default() -> Self {
        Self {
            active: false,
            clipping: false,
            silence_freeze: false,
            hearing_warning: false,
            peak_l: 0.0,
            peak_r: 0.0,
            short_term_lufs: -70.0,
            hearing_dose_percent: 0.0,
            spectrum_pre_db: vec![-96.0; VIS_FFT_BINS],
            spectrum_post_db: vec![-96.0; VIS_FFT_BINS],
            peak_hold_db: vec![-96.0; VIS_FFT_BINS],
            scope_pre: vec![0.0; VIS_SCOPE_LEN],
            scope_post: vec![0.0; VIS_SCOPE_LEN],
            rgb_waveform_columns: vec![[0.0; 4]; VIS_WAVEFORM_HISTORY],
            autoeq_live_gains_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            wf_seq: 0,
            system_volume: 1.0,
            system_muted: false,
        }
    }
}

impl TelemetrySnapshot {
    /// Zero-allocation steady-state copy into an existing destination snapshot (`DSP-L2`).
    pub fn clone_into(&self, dst: &mut TelemetrySnapshot) {
        dst.active = self.active;
        dst.clipping = self.clipping;
        dst.silence_freeze = self.silence_freeze;
        dst.hearing_warning = self.hearing_warning;
        dst.peak_l = self.peak_l;
        dst.peak_r = self.peak_r;
        dst.short_term_lufs = self.short_term_lufs;
        dst.hearing_dose_percent = self.hearing_dose_percent;
        dst.spectrum_pre_db.clear();
        dst.spectrum_pre_db.extend_from_slice(&self.spectrum_pre_db);
        dst.spectrum_post_db.clear();
        dst.spectrum_post_db
            .extend_from_slice(&self.spectrum_post_db);
        dst.peak_hold_db.clear();
        dst.peak_hold_db.extend_from_slice(&self.peak_hold_db);
        dst.scope_pre.clear();
        dst.scope_pre.extend_from_slice(&self.scope_pre);
        dst.scope_post.clear();
        dst.scope_post.extend_from_slice(&self.scope_post);
        dst.rgb_waveform_columns.clear();
        dst.rgb_waveform_columns
            .extend_from_slice(&self.rgb_waveform_columns);
        dst.autoeq_live_gains_db = self.autoeq_live_gains_db;
        dst.wf_seq = self.wf_seq;
        dst.system_volume = self.system_volume;
        dst.system_muted = self.system_muted;
    }

    /// Pack into compact raw Little-Endian binary frame (`NadaVisFrame`, magic `0x4144414E` "NADA", 36-byte header).
    pub fn encode_binary(&self, app_meters: &[(u32, f32, f32, f32)]) -> Vec<u8> {
        self.encode_binary_slim(app_meters, true)
    }

    /// Pack into raw binary frame, safely bounding all slices against the minimum of each pair (`DSP-L2`).
    pub fn encode_binary_slim(
        &self,
        app_meters: &[(u32, f32, f32, f32)],
        include_rta: bool,
    ) -> Vec<u8> {
        let fft_bins = if include_rta {
            self.spectrum_pre_db
                .len()
                .min(self.spectrum_post_db.len())
                .min(self.peak_hold_db.len())
                .min(u16::MAX as usize)
        } else {
            0
        };
        let scope_len = self
            .scope_pre
            .len()
            .min(self.scope_post.len())
            .min(u16::MAX as usize);
        let autoeq_bands = self.autoeq_live_gains_db.len();
        let wf_cols = self.rgb_waveform_columns.len().min(VIS_WAVEFORM_HISTORY);
        let app_count = app_meters.len().min(u16::MAX as usize);

        let float_count =
            fft_bins * 3 + scope_len * 2 + VIS_WAVEFORM_HISTORY * 4 + autoeq_bands + app_count * 4;
        let mut out = Vec::with_capacity(36 + float_count * 4);

        let mut flags = 0u32;
        if self.active {
            flags |= 1 << 0;
        }
        if self.clipping {
            flags |= 1 << 1;
        }
        if self.silence_freeze {
            flags |= 1 << 2;
        }
        if self.hearing_warning {
            flags |= 1 << 3;
        }
        if self.system_muted {
            flags |= 1 << 4;
        }
        flags |= 1 << 5;
        let vol_permille = (self.system_volume.clamp(0.0, 1.0) * 1000.0).round() as u32;
        flags |= (vol_permille & 0xFFFF) << 16;

        out.extend_from_slice(&0x4144_414Eu32.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.peak_l.to_le_bytes());
        out.extend_from_slice(&self.peak_r.to_le_bytes());
        out.extend_from_slice(&self.short_term_lufs.to_le_bytes());
        out.extend_from_slice(&self.hearing_dose_percent.to_le_bytes());
        out.extend_from_slice(&(fft_bins as u16).to_le_bytes());
        out.extend_from_slice(&(scope_len as u16).to_le_bytes());
        out.extend_from_slice(&(autoeq_bands as u16).to_le_bytes());
        out.extend_from_slice(&(app_count as u16).to_le_bytes());
        out.extend_from_slice(&self.wf_seq.to_le_bytes());

        for &v in &self.spectrum_pre_db[..fft_bins] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.spectrum_post_db[..fft_bins] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.peak_hold_db[..fft_bins] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.scope_pre[..scope_len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.scope_post[..scope_len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for i in 0..VIS_WAVEFORM_HISTORY {
            let col = if i < wf_cols {
                self.rgb_waveform_columns[i]
            } else {
                [0.0; 4]
            };
            for &v in &col {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        for &v in &self.autoeq_live_gains_db {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &(pid, pl, pr, duck_db) in &app_meters[..app_count] {
            out.extend_from_slice(&(pid as f32).to_le_bytes());
            out.extend_from_slice(&pl.to_le_bytes());
            out.extend_from_slice(&pr.to_le_bytes());
            out.extend_from_slice(&duck_db.to_le_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_stereo_sine(frames: usize, amp: f32) -> Vec<f32> {
        let mut buf = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / DEFAULT_SAMPLE_RATE).sin()
                * amp;
            buf.push(s);
            buf.push(s);
        }
        buf
    }

    #[test]
    fn master_pipeline_silences_when_system_volume_zero_or_muted_even_in_bit_perfect() {
        let mut prof = DeviceProfile::new("dev1", "Test DAC");
        prof.bit_perfect_bypass = true;

        let mut master = DeviceMasterPipeline::new(DEFAULT_SAMPLE_RATE, prof.clone());
        master.update_system_volume(0.0, false, false);
        let mut warmup = make_stereo_sine(4096, 0.8);
        master.process_interleaved_stereo(&mut warmup);
        let mut after = make_stereo_sine(256, 0.8);
        master.process_interleaved_stereo(&mut after);
        assert!(
            after.iter().all(|&s| s == 0.0),
            "Expected exact 0.0 silence at system volume 0%"
        );

        prof.bit_perfect_bypass = false;
        let mut master_muted = DeviceMasterPipeline::new(DEFAULT_SAMPLE_RATE, prof);
        master_muted.set_global_bypass(true);
        master_muted.update_system_volume(0.75, true, false);
        let mut warmup_m = make_stereo_sine(4096, 0.8);
        master_muted.process_interleaved_stereo(&mut warmup_m);
        let mut after_m = make_stereo_sine(256, 0.8);
        master_muted.process_interleaved_stereo(&mut after_m);
        assert!(
            after_m.iter().all(|&s| s == 0.0),
            "Expected exact 0.0 silence when system is muted"
        );
    }

    #[test]
    fn master_pipeline_avoids_double_attenuation_when_os_handles_volume_and_attenuates_when_dsp_handles_it() {
        let mut prof = DeviceProfile::new("dev1", "Test DAC");
        prof.master_eq_a.bypassed = true;
        prof.master_eq_a.limiter_enabled = false;

        let mut os_handled = DeviceMasterPipeline::new(DEFAULT_SAMPLE_RATE, prof.clone());
        os_handled.update_system_volume(0.5, false, false);
        let mut buf_os = make_stereo_sine(4096, 0.5);
        os_handled.process_interleaved_stereo(&mut buf_os);
        let tail_peak_os = buf_os[buf_os.len() - 512..]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            (tail_peak_os - 0.5).abs() < 0.03,
            "OS-handled volume should not double-attenuate in DSP, got peak={tail_peak_os}"
        );

        let mut dsp_handled = DeviceMasterPipeline::new(DEFAULT_SAMPLE_RATE, prof);
        dsp_handled.update_system_volume(0.5, false, true);
        let mut buf_dsp = make_stereo_sine(4096, 0.5);
        dsp_handled.process_interleaved_stereo(&mut buf_dsp);
        let tail_peak_dsp = buf_dsp[buf_dsp.len() - 512..]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        let expected = 0.5 * system_scalar_to_linear_gain(0.5);
        assert!(
            (tail_peak_dsp - expected).abs() < 0.03,
            "DSP-handled volume should match tapered gain {expected}, got peak={tail_peak_dsp}"
        );
    }

    #[test]
    fn master_pipeline_150_percent_volume_respects_limiter_ceiling_without_hard_clip() {
        let mut prof = DeviceProfile::new("dev1", "Test DAC");
        prof.volume = 1.5;
        prof.master_eq_a.limiter_enabled = true;
        prof.master_eq_a.limiter_ceiling_db = -0.5;
        let ceiling = eq::db_to_linear(-0.5);

        let mut master = DeviceMasterPipeline::new(DEFAULT_SAMPLE_RATE, prof);
        let mut buf = make_stereo_sine(4096, 0.95);
        master.process_interleaved_stereo(&mut buf);
        for &s in &buf {
            assert!(
                s.is_finite() && s.abs() <= ceiling + 1e-4,
                "150% volume must stay strictly within limiter ceiling {ceiling}, got {s}"
            );
        }
    }

    #[test]
    fn unmasking_bus_expires_automatically_after_ttl() {
        let bus = UnmaskingBus::new();
        assert!(!bus.is_active());
        bus.set_active(true);
        assert!(bus.is_active());
        std::thread::sleep(std::time::Duration::from_millis(UNMASK_TTL_MS + 25));
        assert!(
            !bus.is_active(),
            "UnmaskingBus must auto-expire when speaking app stops/mutes"
        );
    }

    #[test]
    fn telemetry_binary_encodes_system_volume_and_mute_in_flags() {
        let snap = TelemetrySnapshot {
            system_volume: 0.42,
            system_muted: true,
            ..Default::default()
        };
        let bin = snap.encode_binary(&[]);
        let expected_len = 36
            + (VIS_FFT_BINS * 3
                + VIS_SCOPE_LEN * 2
                + VIS_WAVEFORM_HISTORY * 4
                + AUTOEQ_RT_BAND_COUNT)
                * 4;
        assert_eq!(bin.len(), expected_len);
        let flags = u32::from_le_bytes(bin[4..8].try_into().unwrap());
        assert_ne!(flags & (1 << 4), 0, "system_muted bit should be set");
        assert_ne!(
            flags & (1 << 5),
            0,
            "has_system_volume marker bit should be set"
        );
        let vol_permille = (flags >> 16) & 0xFFFF;
        assert_eq!(vol_permille, 420);
    }
}
