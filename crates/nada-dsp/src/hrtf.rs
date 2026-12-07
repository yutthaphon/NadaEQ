use crate::convolution::{LoadedImpulse, MAX_AUDIO_ASSET_BYTES, StereoConvolver};
use crate::eq::{SvfCoeffs, SvfStereoSection, db_to_linear, flush_denormal};
use nada_core::{BinauralConfig, FilterType, HrtfProfile};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::path::Path;
use std::sync::Arc;

const MAX_DELAY_SAMPLES: usize = 2048; // ~42ms @ 48kHz
const SOFA_HDF5_MAGIC: [u8; 8] = [0x89, b'H', b'D', b'F', 0x0d, 0x0a, 0x1a, 0x0a];

/// Metadata returned when validating/loading a custom `.wav` or uncompressed `.sofa` HRIR file.
#[derive(Debug, Clone)]
pub struct HrtfFileSummary {
    pub format: String,
    pub sample_rate: u32,
    pub tap_length: usize,
    pub description: String,
}

/// Pre-allocated fractional circular delay line for zero-allocation Woodworth ITD & surround reflections.
struct FracDelay {
    buf: Vec<f32>,
    write: usize,
}

impl FracDelay {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(16)],
            write: 0,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
    }

    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.write] = flush_denormal(x);
        self.write = (self.write + 1) % self.buf.len();
    }

    #[inline]
    fn read_frac(&self, delay_samples: f32) -> f32 {
        let len = self.buf.len();
        let d = delay_samples.clamp(0.0, (len - 2) as f32);
        let d0 = d.floor() as usize;
        let frac = d - d0 as f32;
        let idx0 = (self.write + len - 1 - d0) % len;
        let idx1 = (self.write + len - 1 - d0 - 1) % len;
        self.buf[idx0] * (1.0 - frac) + self.buf[idx1] * frac
    }
}

/// Unity-gain 1st-order Schroeder all-pass decorrelator for spatial surround diffusion.
struct AllPassDecorrelator {
    buf: Vec<f32>,
    idx: usize,
    g: f32,
}

impl AllPassDecorrelator {
    fn new(delay: usize, g: f32) -> Self {
        Self {
            buf: vec![0.0; delay.max(4)],
            idx: 0,
            g,
        }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.buf[self.idx];
        let v = flush_denormal(x + self.g * d);
        self.buf[self.idx] = v;
        self.idx = (self.idx + 1) % self.buf.len();
        d - self.g * v
    }
}

/// Zero-allocation Real-Time HRTF Virtual 7.1 Binaural Surround & Personalized `.wav`/`.sofa` HRIR Engine.
pub struct BinauralProcessor {
    sample_rate: f32,
    config: BinauralConfig,
    dl_fl: FracDelay,
    dl_fr: FracDelay,
    dl_sl: FracDelay,
    dl_sr: FracDelay,
    dl_bl: FracDelay,
    dl_br: FracDelay,
    decorr_l: AllPassDecorrelator,
    decorr_r: AllPassDecorrelator,
    lfe_lpf: SvfStereoSection,
    head_shadow_contra: SvfStereoSection,
    front_presence: SvfStereoSection,
    rear_pinna_notch: SvfStereoSection,
    custom_convolver: StereoConvolver,
    loaded_hrtf_path: Option<String>,
    failed_hrtf_path: Option<String>,
    has_custom_hrtf: bool,
}

impl BinauralProcessor {
    pub fn new(sample_rate: f32) -> Self {
        let scale = (sample_rate / 48_000.0).max(0.5);
        let mut proc = Self {
            sample_rate,
            config: BinauralConfig::default(),
            dl_fl: FracDelay::new(MAX_DELAY_SAMPLES),
            dl_fr: FracDelay::new(MAX_DELAY_SAMPLES),
            dl_sl: FracDelay::new(MAX_DELAY_SAMPLES),
            dl_sr: FracDelay::new(MAX_DELAY_SAMPLES),
            dl_bl: FracDelay::new(MAX_DELAY_SAMPLES),
            dl_br: FracDelay::new(MAX_DELAY_SAMPLES),
            decorr_l: AllPassDecorrelator::new((193.0 * scale) as usize, 0.52),
            decorr_r: AllPassDecorrelator::new((269.0 * scale) as usize, -0.52),
            lfe_lpf: SvfStereoSection::default(),
            head_shadow_contra: SvfStereoSection::default(),
            front_presence: SvfStereoSection::default(),
            rear_pinna_notch: SvfStereoSection::default(),
            custom_convolver: StereoConvolver::new(sample_rate.round() as u32),
            loaded_hrtf_path: None,
            failed_hrtf_path: None,
            has_custom_hrtf: false,
        };
        proc.reconfigure_filters();
        proc.snap_filters();
        proc
    }

    /// Real-time safe parameter update (ZERO file I/O or FFT compilation).
    pub fn update_config_rt(&mut self, cfg: BinauralConfig) {
        let changed = self.config != cfg;
        self.config = cfg;
        if changed {
            self.reconfigure_filters();
            let desired = self
                .config
                .sofa_file_path
                .as_ref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            if self.config.profile != HrtfProfile::CustomSofa || desired.is_none() {
                self.has_custom_hrtf = false;
                self.loaded_hrtf_path = None;
                self.custom_convolver.clear_impulse();
            }
        }
    }

    /// Install a pre-compiled custom HRIR impulse produced on a background asset-loader thread.
    pub fn install_custom_hrtf(&mut self, path: Option<String>, ir: Option<Arc<LoadedImpulse>>) {
        if path == self.loaded_hrtf_path && ir.is_some() == self.has_custom_hrtf {
            return;
        }
        match (path, ir) {
            (Some(p), Some(loaded)) => {
                self.custom_convolver.install_impulse_ref(&loaded);
                self.loaded_hrtf_path = Some(p);
                self.failed_hrtf_path = None;
                self.has_custom_hrtf = true;
            }
            _ => {
                self.custom_convolver.clear_impulse();
                self.loaded_hrtf_path = None;
                self.has_custom_hrtf = false;
            }
        }
    }

    /// Standalone convenience update (loads custom HRIR synchronously — for tests/offline).
    pub fn update_config(&mut self, cfg: BinauralConfig) {
        self.update_config_rt(cfg);
        if self.config.profile == HrtfProfile::CustomSofa {
            let desired = self
                .config
                .sofa_file_path
                .as_ref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if desired != self.loaded_hrtf_path && desired != self.failed_hrtf_path {
                self.has_custom_hrtf = false;
                if let Some(ref p) = desired {
                    if let Ok((ir_l, ir_r, _summary)) =
                        load_hrtf_impulses(Path::new(p), self.sample_rate.round() as u32)
                        && let Ok(compiled) = self
                            .custom_convolver
                            .compile_impulse_from_stereo("CustomHRTF", &ir_l, &ir_r, true)
                    {
                        self.custom_convolver.install_impulse(compiled);
                        self.loaded_hrtf_path = desired;
                        self.failed_hrtf_path = None;
                        self.has_custom_hrtf = true;
                    } else {
                        self.loaded_hrtf_path = None;
                        self.failed_hrtf_path = desired;
                        self.custom_convolver.clear_impulse();
                    }
                }
            }
        }
    }

    pub fn clear_history(&mut self) {
        self.dl_fl.clear();
        self.dl_fr.clear();
        self.dl_sl.clear();
        self.dl_sr.clear();
        self.dl_bl.clear();
        self.dl_br.clear();
        self.decorr_l.clear();
        self.decorr_r.clear();
        self.lfe_lpf.reset_state();
        self.head_shadow_contra.reset_state();
        self.front_presence.reset_state();
        self.rear_pinna_notch.reset_state();
        self.custom_convolver.clear_history();
    }

    pub fn snap_filters(&mut self) {
        self.lfe_lpf.snap_to_target();
        self.head_shadow_contra.snap_to_target();
        self.front_presence.snap_to_target();
        self.rear_pinna_notch.snap_to_target();
    }

    fn reconfigure_filters(&mut self) {
        let sr = self.sample_rate;
        let pinna = self.config.pinna_cue_strength.clamp(0.0, 1.5);
        self.lfe_lpf
            .set_target(SvfCoeffs::design(FilterType::LowPass, sr, 92.0, 0.0, 0.707));

        let shadow_hz = match self.config.profile {
            HrtfProfile::GamingFps71 => 1650.0,
            HrtfProfile::CinemaTheater71 => 1350.0,
            HrtfProfile::StudioReference => 1900.0,
            _ => 1500.0,
        };
        self.head_shadow_contra.set_target(SvfCoeffs::design(
            FilterType::LowPass,
            sr,
            shadow_hz,
            0.0,
            0.65,
        ));
        self.front_presence.set_target(SvfCoeffs::design(
            FilterType::Peaking,
            sr,
            3200.0,
            2.2 * pinna,
            1.4,
        ));
        self.rear_pinna_notch.set_target(SvfCoeffs::design(
            FilterType::Peaking,
            sr,
            7800.0,
            -6.5 * pinna,
            2.4,
        ));
    }

    /// Process interleaved stereo samples in-place (zero allocation).
    pub fn process_interleaved_stereo(&mut self, samples: &mut [f32]) {
        if !self.config.enabled {
            return;
        }

        if self.config.profile == HrtfProfile::CustomSofa && self.has_custom_hrtf {
            self.custom_convolver.process_wet_only_stereo(samples);
            return;
        }

        let sr = self.sample_rate;
        let head_radius_m = self.config.head_width_cm.clamp(12.0, 22.0) * 0.005;
        let speed_of_sound = 343.0f32;

        use std::f32::consts::{FRAC_PI_2, FRAC_PI_6};
        let itd_front = (head_radius_m / speed_of_sound) * (FRAC_PI_6 + FRAC_PI_6.sin()) * sr;
        let itd_side = (head_radius_m / speed_of_sound) * (FRAC_PI_2 + 1.0) * sr;
        let rear_rad = 35.0_f32.to_radians();
        let itd_rear = (head_radius_m / speed_of_sound) * (rear_rad + rear_rad.sin()) * sr;

        let (contra_gain, side_gain, rear_gain, room_scale) = match self.config.profile {
            HrtfProfile::GamingFps71 => (0.28f32, 0.36f32, 0.28f32, 0.45f32),
            HrtfProfile::CinemaTheater71 => (0.34, 0.42, 0.36, 1.0),
            HrtfProfile::StudioReference => (0.32, 0.18, 0.12, 0.55),
            _ => (0.30, 0.30, 0.24, 0.75),
        };

        let v71 = self.config.virtual_71_enabled;
        let amb = self.config.room_ambience.clamp(0.0, 1.0) * room_scale;
        let lfe_lin = db_to_linear(self.config.lfe_gain_db.clamp(-12.0, 12.0)) - 1.0;

        let side_predelay = (0.0065 * sr).min(900.0);
        let rear_predelay = (0.0135 * sr).min(1500.0);
        let alpha = 0.002f32;

        for frame in samples.as_chunks_mut::<2>().0 {
            let in_l = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let in_r = if frame[1].is_finite() { frame[1] } else { 0.0 };

            let mid = 0.5 * (in_l + in_r);
            let side = 0.5 * (in_l - in_r);
            let (lfe_s, _) = self.lfe_lpf.process_stereo(mid, mid, alpha);

            let (fl_p, fr_p) = self.front_presence.process_stereo(in_l, in_r, alpha);
            self.dl_fl.push(fl_p);
            self.dl_fr.push(fr_p);

            let contra_from_l = self.dl_fl.read_frac(itd_front);
            let contra_from_r = self.dl_fr.read_frac(itd_front);
            let (sh_r_from_l, sh_l_from_r) =
                self.head_shadow_contra
                    .process_stereo(contra_from_l, contra_from_r, alpha);

            let mut out_l = fl_p * 0.84 + sh_l_from_r * contra_gain + mid * 0.12;
            let mut out_r = fr_p * 0.84 + sh_r_from_l * contra_gain + mid * 0.12;

            if v71 {
                let sl_raw = self.decorr_l.process(side + in_l * 0.25);
                let sr_raw = self.decorr_r.process(-side + in_r * 0.25);
                self.dl_sl.push(sl_raw);
                self.dl_sr.push(sr_raw);

                let sl_ipsi = self.dl_sl.read_frac(side_predelay);
                let sr_ipsi = self.dl_sr.read_frac(side_predelay);
                let sl_contra = self.dl_sl.read_frac(side_predelay + itd_side);
                let sr_contra = self.dl_sr.read_frac(side_predelay + itd_side);

                let (bl_p, br_p) = self.rear_pinna_notch.process_stereo(sl_raw, sr_raw, alpha);
                self.dl_bl.push(bl_p);
                self.dl_br.push(br_p);

                let bl_ipsi = self.dl_bl.read_frac(rear_predelay);
                let br_ipsi = self.dl_br.read_frac(rear_predelay);
                let bl_contra = self.dl_bl.read_frac(rear_predelay + itd_rear);
                let br_contra = self.dl_br.read_frac(rear_predelay + itd_rear);

                let sg = side_gain * (0.45 + 0.55 * amb);
                let rg = rear_gain * (0.35 + 0.65 * amb);

                out_l += sl_ipsi * sg
                    + sr_contra * (sg * 0.35)
                    + bl_ipsi * rg
                    + br_contra * (rg * 0.40);
                out_r += sr_ipsi * sg
                    + sl_contra * (sg * 0.35)
                    + br_ipsi * rg
                    + bl_contra * (rg * 0.40);
            }

            out_l += lfe_s * lfe_lin * 0.65;
            out_r += lfe_s * lfe_lin * 0.65;

            frame[0] = (out_l * 0.88).clamp(-1.5, 1.5);
            frame[1] = (out_r * 0.88).clamp(-1.5, 1.5);
        }
    }
}

/// Validate and inspect a custom `.wav` (HeSuVi / KEMAR) or uncompressed `.sofa` HRIR spatial file.
pub fn inspect_custom_hrtf_file(path: &Path, target_sr: u32) -> Result<HrtfFileSummary, String> {
    let (_l, _r, summary) = load_hrtf_impulses(path, target_sr)?;
    Ok(summary)
}

/// Load stereo binaural HRIR impulses from either a `.wav` (2/7/14-ch HeSuVi/KEMAR) or uncompressed `.sofa` file.
pub fn load_hrtf_impulses(
    path: &Path,
    target_sr: u32,
) -> Result<(Vec<f32>, Vec<f32>, HrtfFileSummary), String> {
    let path_str = path.to_string_lossy();
    if path_str.starts_with(r"\\") || path_str.starts_with("//") {
        return Err("Network UNC paths are not allowed for local HRTF assets".into());
    }
    let meta = std::fs::metadata(path)
        .map_err(|_| format!("HRTF file not found: {}", path.display()))?;
    if meta.len() > MAX_AUDIO_ASSET_BYTES {
        return Err("HRTF file exceeds 32 MiB safety limit".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "sofa" {
        return load_sofa_hrir(path, target_sr);
    }
    if ext == "wav" {
        return load_wav_hrir(path, target_sr);
    }

    Err("Unsupported HRTF file format (expected .wav HRIR or uncompressed .sofa)".into())
}

fn load_wav_hrir(
    path: &Path,
    target_sr: u32,
) -> Result<(Vec<f32>, Vec<f32>, HrtfFileSummary), String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| format!("WAV HRIR read error: {e}"))?;
    let spec = reader.spec();
    let ch = spec.channels as usize;
    if ch == 0 || spec.sample_rate == 0 {
        return Err("Empty WAV HRIR".into());
    }

    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<f32>, _>>()
            .map_err(|e| format!("Corrupt WAV HRIR sample: {e}"))?,
        hound::SampleFormat::Int => {
            let bits = spec.bits_per_sample.clamp(1, 32);
            let scale = 1.0 / ((1i64 << (bits - 1)) as f32);
            reader
                .samples::<i32>()
                .map(|r| r.map(|v| v as f32 * scale))
                .collect::<Result<Vec<f32>, _>>()
                .map_err(|e| format!("Corrupt WAV HRIR sample: {e}"))?
        }
    };

    if raw.iter().any(|s| !s.is_finite()) {
        return Err("WAV HRIR contains NaN or infinite samples".into());
    }

    let frames = raw.len() / ch;
    if frames == 0 {
        return Err("WAV HRIR contains zero frames".into());
    }

    // Build stereo binaural pair:
    // - 1/2-ch: standard mono/stereo HRIR
    // - 7-ch HeSuVi (L-L, L-R, SL-L, SL-R, RL-L, RL-R, C): fold front + subtle surround energy symmetrically
    // - 14-ch HeSuVi (7-ch left ear + 7-ch right ear): combine left-ear and right-ear speaker responses
    let mut stereo = Vec::with_capacity(frames * 2);
    for f in 0..frames {
        let base = f * ch;
        let (l, r) = if ch == 14 {
            let fl_l = raw[base];
            let fl_r = raw[base + 1];
            let sl_l = raw[base + 2] * 0.25;
            let sl_r = raw[base + 3] * 0.25;
            let rl_l = raw[base + 4] * 0.18;
            let rl_r = raw[base + 5] * 0.18;
            let fr_r = raw[base + 7];
            let fr_l = raw[base + 8];
            let sr_r = raw[base + 9] * 0.25;
            let sr_l = raw[base + 10] * 0.25;
            let rr_r = raw[base + 11] * 0.18;
            let rr_l = raw[base + 12] * 0.18;
            (
                fl_l + fr_l * 0.35 + sl_l + sr_l * 0.35 + rl_l + rr_l * 0.35,
                fr_r + fl_r * 0.35 + sr_r + sl_r * 0.35 + rr_r + rl_r * 0.35,
            )
        } else if ch == 7 {
            let l_main = raw[base] + raw[base + 2] * 0.25 + raw[base + 4] * 0.18;
            let r_main = raw[base + 1] + raw[base + 3] * 0.25 + raw[base + 5] * 0.18;
            (l_main, r_main)
        } else {
            let l = raw[base];
            let r = if ch >= 2 { raw[base + 1] } else { l };
            (l, r)
        };
        stereo.push(l);
        stereo.push(r);
    }

    // Resample even short (<64 frame) HRIRs accurately by zero-padding before rubato FFT (`DSP-M4`)
    let final_stereo = if spec.sample_rate != target_sr {
        let chunk_size = frames.clamp(64, 1024);
        let mut padded = stereo;
        if frames < chunk_size {
            padded.resize(chunk_size * 2, 0.0);
        }
        let in_frames = padded.len() / 2;
        let mut fft_resamp = Fft::<f32>::new(
            spec.sample_rate as usize,
            target_sr as usize,
            chunk_size,
            2,
            FixedSync::Both,
        )
        .map_err(|e| format!("HRIR resample error: {e}"))?;
        let adapter = InterleavedSlice::new(&padded, 2, in_frames)
            .map_err(|e| format!("HRIR adapter error: {e}"))?;
        let out = fft_resamp
            .process_all(&adapter, in_frames, None)
            .map_err(|e| format!("HRIR resample process error: {e}"))?;
        let mut data = out.take_data();
        let target_frames =
            ((frames as f64 * target_sr as f64 / spec.sample_rate as f64).ceil() as usize).max(1);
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

    let summary = HrtfFileSummary {
        format: if ch >= 7 {
            format!("HeSuVi {ch}-ch WAV HRIR")
        } else {
            format!("Stereo {ch}-ch WAV HRIR")
        },
        sample_rate: target_sr,
        tap_length: out_frames,
        description: format!(
            "{} ({} taps @ {} Hz)",
            path.file_name().unwrap_or_default().to_string_lossy(),
            out_frames,
            target_sr
        ),
    };
    Ok((ir_l, ir_r, summary))
}

/// Load uncompressed contiguous `Data.IR` HRIR pairs from an AES69 `.sofa` (HDF5) file.
/// NEVER invents a synthetic fallback impulse (`DSP-H2`): compressed/chunked HDF5 files return a clear error.
fn load_sofa_hrir(
    path: &Path,
    target_sr: u32,
) -> Result<(Vec<f32>, Vec<f32>, HrtfFileSummary), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed reading .sofa file: {e}"))?;
    if bytes.len() < 64 || bytes[..8] != SOFA_HDF5_MAGIC {
        return Err("Invalid .sofa file: missing AES69/HDF5 signature".into());
    }

    for &taps in &[256usize, 512, 128, 1024] {
        if let Some((ir_l, ir_r)) = scan_uncompressed_sofa_f64_pair(&bytes, taps) {
            let summary = HrtfFileSummary {
                format: "Uncompressed AES69 SOFA (f64 Data.IR)".into(),
                sample_rate: target_sr,
                tap_length: taps,
                description: format!(
                    "SOFA Loaded: {} ({taps} taps @ {target_sr} Hz)",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
            };
            return Ok((ir_l, ir_r, summary));
        }
        if let Some((ir_l, ir_r)) = scan_uncompressed_sofa_f32_pair(&bytes, taps) {
            let summary = HrtfFileSummary {
                format: "Uncompressed AES69 SOFA (f32 Data.IR)".into(),
                sample_rate: target_sr,
                tap_length: taps,
                description: format!(
                    "SOFA Loaded: {} ({taps} taps @ {target_sr} Hz)",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
            };
            return Ok((ir_l, ir_r, summary));
        }
    }

    Err(
        "Compressed/chunked HDF5 .sofa Data.IR cannot be decoded directly. Please convert to a 2-ch / 7-ch / 14-ch HeSuVi .wav HRIR or export an uncompressed .sofa file."
            .into(),
    )
}

fn scan_uncompressed_sofa_f64_pair(bytes: &[u8], taps: usize) -> Option<(Vec<f32>, Vec<f32>)> {
    let pair_bytes = taps * 2 * 8;
    if bytes.len() < pair_bytes + 64 {
        return None;
    }

    let step = 64;
    let mut offset = 64;
    while offset + pair_bytes <= bytes.len() {
        let chunk = &bytes[offset..offset + pair_bytes];
        let mut valid = true;
        let mut peak = 0.0f64;
        let mut energy = 0.0f64;
        for b in chunk.as_chunks::<8>().0 {
            let v = f64::from_le_bytes(*b);
            if !v.is_finite() || v.abs() > 4.0 {
                valid = false;
                break;
            }
            peak = peak.max(v.abs());
            energy += v * v;
        }
        if valid && peak >= 0.05 && energy >= 0.01 && energy < (taps as f64) * 0.5 {
            let mut l = Vec::with_capacity(taps);
            let mut r = Vec::with_capacity(taps);
            for (i, b) in chunk.as_chunks::<8>().0.iter().enumerate() {
                let v = f64::from_le_bytes(*b) as f32;
                if i < taps {
                    l.push(v);
                } else {
                    r.push(v);
                }
            }
            return Some((l, r));
        }
        offset += step;
    }
    None
}

fn scan_uncompressed_sofa_f32_pair(bytes: &[u8], taps: usize) -> Option<(Vec<f32>, Vec<f32>)> {
    let pair_bytes = taps * 2 * 4;
    if bytes.len() < pair_bytes + 64 {
        return None;
    }

    let step = 64;
    let mut offset = 64;
    while offset + pair_bytes <= bytes.len() {
        let chunk = &bytes[offset..offset + pair_bytes];
        let mut valid = true;
        let mut peak = 0.0f32;
        let mut energy = 0.0f32;
        for b in chunk.as_chunks::<4>().0 {
            let v = f32::from_le_bytes(*b);
            if !v.is_finite() || v.abs() > 4.0 {
                valid = false;
                break;
            }
            peak = peak.max(v.abs());
            energy += v * v;
        }
        if valid && peak >= 0.05 && energy >= 0.01 && energy < (taps as f32) * 0.5 {
            let mut l = Vec::with_capacity(taps);
            let mut r = Vec::with_capacity(taps);
            for (i, b) in chunk.as_chunks::<4>().0.iter().enumerate() {
                let v = f32::from_le_bytes(*b);
                if i < taps {
                    l.push(v);
                } else {
                    r.push(v);
                }
            }
            return Some((l, r));
        }
        offset += step;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn binaural_71_creates_realistic_itd_and_ild_for_hard_left_source() {
        let sr = 48_000.0;
        let mut proc = BinauralProcessor::new(sr);
        proc.update_config(BinauralConfig {
            enabled: true,
            profile: HrtfProfile::GamingFps71,
            virtual_71_enabled: true,
            head_width_cm: 16.0,
            pinna_cue_strength: 1.0,
            room_ambience: 0.3,
            lfe_gain_db: 0.0,
            sofa_file_path: None,
        });
        proc.snap_filters();

        let frames = 2048;
        let mut buf = vec![0.0f32; frames * 2];
        for i in 0..frames {
            buf[i * 2] = (TAU * 3000.0 * i as f32 / sr).sin() * 0.5;
            buf[i * 2 + 1] = 0.0;
        }
        proc.process_interleaved_stereo(&mut buf);

        let mut energy_l = 0.0f32;
        let mut energy_r = 0.0f32;
        for i in 512..frames {
            energy_l += buf[i * 2] * buf[i * 2];
            energy_r += buf[i * 2 + 1] * buf[i * 2 + 1];
        }
        assert!(
            energy_l > energy_r * 2.0,
            "expected strong ILD favoring Left ear (L={energy_l}, R={energy_r})"
        );
        assert!(
            energy_r > 0.05,
            "expected natural contralateral cross-ear bleed (R={energy_r})"
        );
    }

    #[test]
    fn custom_sofa_uncompressed_loads_and_compressed_fails_honestly() {
        let tmp = std::env::temp_dir().join(format!("nada_test_hrtf_{}.sofa", std::process::id()));
        let mut data = vec![0u8; 64];
        data[..8].copy_from_slice(&SOFA_HDF5_MAGIC);
        for ch in 0..2 {
            for i in 0..256 {
                let sample: f64 = if i == 10 + ch * 4 { 0.85 } else { 0.0 };
                data.extend_from_slice(&sample.to_le_bytes());
            }
        }
        std::fs::write(&tmp, &data).unwrap();

        let summary = inspect_custom_hrtf_file(&tmp, 48_000).expect("valid uncompressed sofa");
        assert_eq!(summary.tap_length, 256);

        let mut proc = BinauralProcessor::new(48_000.0);
        proc.update_config(BinauralConfig {
            enabled: true,
            profile: HrtfProfile::CustomSofa,
            sofa_file_path: Some(tmp.to_string_lossy().to_string()),
            ..Default::default()
        });
        let mut audio = vec![0.25f32; 1024 * 2];
        proc.process_interleaved_stereo(&mut audio);
        assert!(audio.iter().all(|s| s.is_finite()));
        let _ = std::fs::remove_file(&tmp);

        // Compressed/opaque HDF5 file with no readable Data.IR MUST return Err (never fake "Verified"!)
        let tmp_comp = std::env::temp_dir()
            .join(format!("nada_test_compressed_{}.sofa", std::process::id()));
        let mut comp_data = vec![0xFFu8; 2048];
        comp_data[..8].copy_from_slice(&SOFA_HDF5_MAGIC);
        std::fs::write(&tmp_comp, &comp_data).unwrap();
        assert!(
            inspect_custom_hrtf_file(&tmp_comp, 48_000).is_err(),
            "compressed SOFA without decodable Data.IR must fail honestly"
        );
        let _ = std::fs::remove_file(&tmp_comp);
    }
}
