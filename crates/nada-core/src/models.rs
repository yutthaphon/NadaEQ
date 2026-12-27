use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const CURRENT_SCHEMA_VERSION: u32 = 2;
pub const MAX_PARAMETRIC_BANDS: usize = 24;
pub const MAX_FOREGROUND_RULES: usize = 128;
pub const MAX_NAME_CHARS: usize = 512;
pub const MAX_PATH_CHARS: usize = 1024;
pub const AUTOEQ_RT_BAND_COUNT: usize = 12;
pub const AUTOEQ_RT_FREQS: [f32; AUTOEQ_RT_BAND_COUNT] = [
    40.0, 80.0, 160.0, 315.0, 630.0, 1250.0, 2500.0, 5000.0, 8000.0, 11000.0, 14000.0, 17500.0,
];

pub const GRAPHIC_10_FREQS: [f32; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const GRAPHIC_31_FREQS: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0,
    500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0,
    8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterType {
    Peaking,
    LowPass,
    HighPass,
    LowShelf,
    HighShelf,
    Notch,
    BandPass,
    Tilt,
    AllPass,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseMode {
    #[default]
    MinimumPhase,
    LinearPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterSlope {
    Db12,
    Db24,
    Db36,
    Db48,
}

impl FilterSlope {
    pub fn stages(self) -> usize {
        match self {
            FilterSlope::Db12 => 1,
            FilterSlope::Db24 => 2,
            FilterSlope::Db36 => 3,
            FilterSlope::Db48 => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqBand {
    pub id: u32,
    pub enabled: bool,
    pub filter_type: FilterType,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub slope: FilterSlope,
}

impl Default for EqBand {
    fn default() -> Self {
        Self::peaking(1, 1000.0, 0.0, 1.0)
    }
}

impl EqBand {
    pub fn peaking(id: u32, freq_hz: f32, gain_db: f32, q: f32) -> Self {
        Self {
            id,
            enabled: true,
            filter_type: FilterType::Peaking,
            freq_hz,
            gain_db,
            q,
            slope: FilterSlope::Db12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EqMode {
    Parametric,
    Graphic10,
    Graphic31,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbSlot {
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqProfile {
    pub name: String,
    pub mode: EqMode,
    #[serde(default)]
    pub phase_mode: PhaseMode,
    pub bypassed: bool,
    pub preamp_db: f32,
    pub auto_gain: bool,
    pub limiter_enabled: bool,
    pub limiter_ceiling_db: f32,
    pub solo_band_id: Option<u32>,
    pub bands: Vec<EqBand>,
    pub graphic10_gains: [f32; 10],
    pub graphic31_gains: [f32; 31],
}

impl Default for EqProfile {
    fn default() -> Self {
        Self {
            name: "Flat".to_string(),
            mode: EqMode::Parametric,
            phase_mode: PhaseMode::MinimumPhase,
            bypassed: false,
            preamp_db: 0.0,
            auto_gain: true,
            limiter_enabled: true,
            limiter_ceiling_db: -0.1,
            solo_band_id: None,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 80.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(2, 250.0, 0.0, 1.0),
                EqBand::peaking(3, 1000.0, 0.0, 1.0),
                EqBand::peaking(4, 4000.0, 0.0, 1.2),
                EqBand {
                    id: 5,
                    enabled: true,
                    filter_type: FilterType::HighShelf,
                    freq_hz: 10000.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
            ],
            graphic10_gains: [0.0; 10],
            graphic31_gains: [0.0; 31],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetToneStyle {
    Balanced,
    VocalClarity,
    WarmCinema,
    FpsTactical,
    CustomReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseSpeed {
    Smooth,
    Medium,
    Fast,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoEqRealtimeConfig {
    pub enabled: bool,
    pub target_style: TargetToneStyle,
    /// 0.0 ..= 1.0 (maps to max +/- 6.0 dB range)
    pub intensity: f32,
    pub speed: ResponseSpeed,
    pub silence_freeze_enabled: bool,
    pub silence_threshold_dbfs: f32,
    pub custom_reference_db: [f32; AUTOEQ_RT_BAND_COUNT],
    pub learning_reference: bool,
}

impl Default for AutoEqRealtimeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_style: TargetToneStyle::Balanced,
            intensity: 0.55,
            speed: ResponseSpeed::Smooth,
            silence_freeze_enabled: true,
            silence_threshold_dbfs: -52.0,
            custom_reference_db: [0.0; AUTOEQ_RT_BAND_COUNT],
            learning_reference: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossfeedLevel {
    Off,
    Light,
    Medium,
    Strong,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComfortConfig {
    pub night_mode_enabled: bool,
    pub night_target_lufs: f32,
    pub night_strength: f32,
    pub dynamic_loudness_enabled: bool,
    pub dynamic_loudness_ref_volume: f32,
    pub crossfeed: CrossfeedLevel,
    pub stereo_balance: f32,
    pub mono_sum: bool,
}

impl Default for ComfortConfig {
    fn default() -> Self {
        Self {
            night_mode_enabled: false,
            night_target_lufs: -18.0,
            night_strength: 0.65,
            dynamic_loudness_enabled: false,
            dynamic_loudness_ref_volume: 0.8,
            crossfeed: CrossfeedLevel::Off,
            stereo_balance: 0.0,
            mono_sum: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BassMode {
    #[default]
    Natural,
    PurePunch,
    Subwoofer,
}

/// ViPER4Android / FxSound / Wavelet-inspired Psychoacoustic Enhancement FX Rack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FxRackConfig {
    pub enabled: bool,
    // 1. ViPER Bass / Sub-Harmonic Synth
    pub bass_enabled: bool,
    pub bass_mode: BassMode,
    pub bass_freq_hz: f32,
    pub bass_boost: f32,
    // 2. FxSound Clarity & Ambience Exciter
    pub clarity_enabled: bool,
    pub clarity_amount: f32,
    pub ambience_amount: f32,
    // 3. 3D Field & Differential Haas Surround
    pub surround_enabled: bool,
    pub stereo_width: f32,
    pub haas_delay_ms: f32,
    // 4. 6N1J Tube Simulator & Analog Warmth
    pub tube_enabled: bool,
    pub tube_drive: f32,
    pub analog_warmth: f32,
    // 5. FxSound Dynamic Boost & Wavelet Room Reverb
    pub dynamic_boost_enabled: bool,
    pub dynamic_punch: f32,
    pub reverb_enabled: bool,
    pub reverb_room_size: f32,
    pub reverb_mix: f32,
}

impl Default for FxRackConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bass_enabled: true,
            bass_mode: BassMode::Natural,
            bass_freq_hz: 75.0,
            bass_boost: 0.0,
            clarity_enabled: true,
            clarity_amount: 0.0,
            ambience_amount: 0.0,
            surround_enabled: false,
            stereo_width: 1.0,
            haas_delay_ms: 0.0,
            tube_enabled: false,
            tube_drive: 0.0,
            analog_warmth: 0.25,
            dynamic_boost_enabled: false,
            dynamic_punch: 0.0,
            reverb_enabled: false,
            reverb_room_size: 0.45,
            reverb_mix: 0.18,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConvolutionConfig {
    pub enabled: bool,
    pub preset_id: Option<String>,
    pub file_path: Option<String>,
    pub wet_mix: f32,
    pub preamp_db: f32,
}

impl Default for ConvolutionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset_id: None,
            file_path: None,
            wet_mix: 0.35,
            preamp_db: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "device_id", rename_all = "snake_case")]
pub enum OutputTarget {
    #[default]
    AutoPriority,
    Pinned(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    pub exe_name: String,
    pub display_name: String,
    /// 0.0 ..= 1.5
    pub volume: f32,
    pub muted: bool,
    pub solo: bool,
    /// -1.0 (left) ..= 1.0 (right)
    pub pan: f32,
    pub output_target: OutputTarget,
    pub active_slot: AbSlot,
    pub eq_a: EqProfile,
    pub eq_b: EqProfile,
    pub autoeq: AutoEqRealtimeConfig,
    #[serde(default)]
    pub fx_rack: FxRackConfig,
    /// Marks this app (e.g. Discord.exe) as a priority voice source for cross-app unmasking
    pub is_unmask_source: bool,
    /// Ducks vocal frequencies (315Hz-4kHz) when an unmask source is speaking
    pub unmask_receive: bool,
    pub unmask_strength: f32,
}

impl Default for AppRule {
    fn default() -> Self {
        Self::new("unknown.exe", "Unknown App")
    }
}

impl AppRule {
    pub fn new(exe_name: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            exe_name: exe_name.into(),
            display_name: display_name.into(),
            volume: 1.0,
            muted: false,
            solo: false,
            pan: 0.0,
            output_target: OutputTarget::AutoPriority,
            active_slot: AbSlot::A,
            eq_a: EqProfile::default(),
            eq_b: EqProfile::default(),
            autoeq: AutoEqRealtimeConfig::default(),
            fx_rack: FxRackConfig::default(),
            is_unmask_source: false,
            unmask_receive: false,
            unmask_strength: 0.65,
        }
    }

    pub fn active_eq(&self) -> &EqProfile {
        match self.active_slot {
            AbSlot::A => &self.eq_a,
            AbSlot::B => &self.eq_b,
        }
    }

    pub fn active_eq_mut(&mut self) -> &mut EqProfile {
        match self.active_slot {
            AbSlot::A => &mut self.eq_a,
            AbSlot::B => &mut self.eq_b,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Active,
    Standby,
    Disconnected,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HrtfProfile {
    #[default]
    KemarStandard,
    GamingFps71,
    CinemaTheater71,
    StudioReference,
    CustomSofa,
}

/// HRTF Virtual 7.1 Binaural Surround & Personalized `.sofa` / HRIR Spatial Audio Config.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BinauralConfig {
    pub enabled: bool,
    pub profile: HrtfProfile,
    pub virtual_71_enabled: bool,
    /// Listener head diameter in cm for Woodworth spherical-head ITD model (12.0..=22.0 cm)
    pub head_width_cm: f32,
    /// Pinna notch & concha front/back elevation cue strength (0.0..=1.5)
    pub pinna_cue_strength: f32,
    /// Early spatial room reflection blend (0.0..=1.0)
    pub room_ambience: f32,
    /// Virtual 7.1 Subwoofer LFE channel trim in dB (-12.0..=12.0 dB)
    pub lfe_gain_db: f32,
    /// Optional path to a `.sofa` (AES69 HDF5) or multi-channel `.wav` HRIR file
    pub sofa_file_path: Option<String>,
}

impl Default for BinauralConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            profile: HrtfProfile::KemarStandard,
            virtual_71_enabled: true,
            head_width_cm: 15.2,
            pinna_cue_strength: 1.0,
            room_ambience: 0.25,
            lfe_gain_db: 0.0,
            sofa_file_path: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResamplerQuality {
    #[default]
    FastCubic,
    HighSinc128,
    AudiophileSinc256,
}

/// Foreground Window / Game Auto-Profile Switching Rule (non-destructive overlay on Alt+Tab).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSwitchRule {
    pub exe_name: String,
    pub display_name: String,
    pub enabled: bool,
    pub eq_preset_name: Option<String>,
    pub fx_preset_id: Option<String>,
    pub binaural_profile: Option<HrtfProfile>,
    pub autoeq_style: Option<TargetToneStyle>,
}

impl Default for AutoSwitchRule {
    fn default() -> Self {
        Self {
            exe_name: String::new(),
            display_name: String::new(),
            enabled: true,
            eq_preset_name: None,
            fx_preset_id: None,
            binaural_profile: None,
            autoeq_style: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProfile {
    pub device_id: String,
    pub friendly_name: String,
    pub mirror_enabled: bool,
    /// 0.0 ..= 500.0 ms sync delay (useful for syncing wired headphones with Bluetooth)
    pub delay_ms: f32,
    pub volume: f32,
    pub muted: bool,
    pub headphone_autoeq_model: Option<String>,
    pub active_slot: AbSlot,
    pub master_eq_a: EqProfile,
    pub master_eq_b: EqProfile,
    pub comfort: ComfortConfig,
    #[serde(default)]
    pub fx_rack: FxRackConfig,
    #[serde(default)]
    pub binaural: BinauralConfig,
    pub convolution: ConvolutionConfig,
    /// Attempt WASAPI Hardware Exclusive Mode (bypasses Windows Audio Engine Mixer & APOs)
    #[serde(default)]
    pub exclusive_mode: bool,
    /// Pure Direct Bit-Perfect bypass: skips all DSP coloration & sends untouched audio to DAC
    #[serde(default)]
    pub bit_perfect_bypass: bool,
}

impl Default for DeviceProfile {
    fn default() -> Self {
        Self::new("", "Audio Device")
    }
}

impl DeviceProfile {
    pub fn new(device_id: impl Into<String>, friendly_name: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            friendly_name: friendly_name.into(),
            mirror_enabled: false,
            delay_ms: 0.0,
            volume: 1.0,
            muted: false,
            headphone_autoeq_model: None,
            active_slot: AbSlot::A,
            master_eq_a: EqProfile::default(),
            master_eq_b: EqProfile::default(),
            comfort: ComfortConfig::default(),
            fx_rack: FxRackConfig::default(),
            binaural: BinauralConfig::default(),
            convolution: ConvolutionConfig::default(),
            exclusive_mode: false,
            bit_perfect_bypass: false,
        }
    }

    pub fn active_eq(&self) -> &EqProfile {
        match self.active_slot {
            AbSlot::A => &self.master_eq_a,
            AbSlot::B => &self.master_eq_b,
        }
    }

    pub fn active_eq_mut(&mut self) -> &mut EqProfile {
        match self.active_slot {
            AbSlot::A => &mut self.master_eq_a,
            AbSlot::B => &mut self.master_eq_b,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MicChainConfig {
    pub enabled: bool,
    pub input_device_id: Option<String>,
    pub output_virtual_mic_id: Option<String>,
    pub monitor_self: bool,
    pub input_gain_db: f32,
    pub rumble_hpf_enabled: bool,
    pub rumble_hpf_hz: f32,
    pub ai_denoise_enabled: bool,
    /// 0.0 ..= 1.0 wet suppression blend
    pub ai_denoise_strength: f32,
    pub gate_enabled: bool,
    pub gate_threshold_db: f32,
    pub compressor_enabled: bool,
    pub compressor_threshold_db: f32,
    pub compressor_ratio: f32,
    pub eq: EqProfile,
}

impl Default for MicChainConfig {
    fn default() -> Self {
        let eq = EqProfile {
            name: "Mic Clean".to_string(),
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::HighPass,
                    freq_hz: 80.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db24,
                },
                EqBand::peaking(2, 160.0, 1.5, 1.0),
                EqBand::peaking(3, 400.0, -2.0, 1.4),
                EqBand::peaking(4, 3200.0, 2.5, 1.2),
                EqBand {
                    id: 5,
                    enabled: true,
                    filter_type: FilterType::HighShelf,
                    freq_hz: 10000.0,
                    gain_db: 1.5,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
            ],
            ..EqProfile::default()
        };
        Self {
            enabled: false,
            input_device_id: None,
            output_virtual_mic_id: None,
            monitor_self: false,
            input_gain_db: 0.0,
            rumble_hpf_enabled: true,
            rumble_hpf_hz: 80.0,
            ai_denoise_enabled: true,
            ai_denoise_strength: 0.85,
            gate_enabled: true,
            gate_threshold_db: -45.0,
            compressor_enabled: true,
            compressor_threshold_db: -18.0,
            compressor_ratio: 3.0,
            eq,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineMode {
    /// Safe first-run mode: passive loopback visualizer + OS Priority Auto-Switch via IPolicyConfig
    #[default]
    PassiveMonitor,
    /// Full inline system-wide + per-app DSP routing via selected Virtual Sink + Crash Watchdog
    ActiveVirtualSink,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HearingSafetyConfig {
    pub enabled: bool,
    /// Reference SPL assumed at 0 dBFS playback (typical headphones ~100 dB SPL)
    pub reference_spl_0dbfs: f32,
    /// Safe continuous exposure limit in dBA (WHO/NIOSH default: 85.0 dB)
    pub safe_limit_db: f32,
    /// Dose % warning threshold (default 80.0%)
    pub warn_dose_percent: f32,
}

impl Default for HearingSafetyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            reference_spl_0dbfs: 98.0,
            safe_limit_db: 85.0,
            warn_dose_percent: 80.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub toggle_master_bypass: String,
    pub toggle_night_mode: String,
    pub toggle_autoeq: String,
    pub cycle_priority_device: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_master_bypass: "Ctrl+Alt+E".to_string(),
            toggle_night_mode: "Ctrl+Alt+N".to_string(),
            toggle_autoeq: "Ctrl+Alt+A".to_string(),
            cycle_priority_device: "Ctrl+Alt+D".to_string(),
        }
    }
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_language() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_language")]
    pub language: String,
    pub engine_mode: EngineMode,
    /// Designated Virtual Playback Sink ID (protected by Anti-Loop Guard)
    pub virtual_sink_id: Option<String>,
    pub virtual_sink_name: Option<String>,
    pub global_bypass: bool,
    pub master_autoeq: AutoEqRealtimeConfig,
    /// Ordered list of physical playback device IDs (index 0 = highest priority)
    pub device_priority: Vec<String>,
    /// Friendly name map to recover identity if Windows reassigns USB endpoint GUIDs
    pub device_name_memory: HashMap<String, String>,
    pub devices: HashMap<String, DeviceProfile>,
    pub app_rules: HashMap<String, AppRule>,
    pub mic: MicChainConfig,
    pub hearing_safety: HearingSafetyConfig,
    pub hotkeys: HotkeyConfig,
    pub destroy_webview_on_close: bool,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub user_presets: Vec<EqProfile>,
    #[serde(default)]
    pub resampler_quality: ResamplerQuality,
    #[serde(default)]
    pub foreground_autoswitch_enabled: bool,
    #[serde(default)]
    pub foreground_rules: Vec<AutoSwitchRule>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            language: default_language(),
            engine_mode: EngineMode::PassiveMonitor,
            virtual_sink_id: None,
            virtual_sink_name: None,
            global_bypass: false,
            master_autoeq: AutoEqRealtimeConfig::default(),
            device_priority: Vec::new(),
            device_name_memory: HashMap::new(),
            devices: HashMap::new(),
            app_rules: HashMap::new(),
            mic: MicChainConfig::default(),
            hearing_safety: HearingSafetyConfig::default(),
            hotkeys: HotkeyConfig::default(),
            destroy_webview_on_close: true,
            start_with_windows: false,
            start_minimized: false,
            user_presets: Vec::new(),
            resampler_quality: ResamplerQuality::FastCubic,
            foreground_autoswitch_enabled: false,
            foreground_rules: Vec::new(),
            auto_check_updates: true,
            skipped_update_version: None,
        }
    }
}

/// Runtime snapshot sent to the UI for live status display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveDeviceInfo {
    pub device_id: String,
    pub friendly_name: String,
    pub is_virtual_candidate: bool,
    pub is_designated_sink: bool,
    pub is_system_default: bool,
    pub status: DeviceStatus,
    pub priority_rank: Option<usize>,
    pub is_primary_active: bool,
    pub mirror_enabled: bool,
    pub delay_ms: f32,
    pub sample_rate: u32,
    #[serde(default)]
    pub exclusive_active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveAppSession {
    pub pid: u32,
    pub exe_name: String,
    pub display_name: String,
    pub active_output_device_id: Option<String>,
    pub active_output_name: String,
    pub is_fallback: bool,
    #[serde(default)]
    pub is_playing: bool,
    pub peak_level: f32,
    pub rule: AppRule,
}

fn default_unity_volume() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub engine_mode: EngineMode,
    pub virtual_sink_id: Option<String>,
    pub active_primary_device_id: Option<String>,
    pub active_primary_device_name: String,
    pub global_bypass: bool,
    pub watchdog_armed: bool,
    pub devices: Vec<LiveDeviceInfo>,
    pub capture_devices: Vec<LiveDeviceInfo>,
    pub active_apps: Vec<LiveAppSession>,
    pub mic_vad_probability: f32,
    #[serde(default)]
    pub test_signal_active: bool,
    #[serde(default)]
    pub foreground_exe: Option<String>,
    #[serde(default)]
    pub active_autoswitch_rule: Option<String>,
    #[serde(default = "default_unity_volume")]
    pub system_volume: f32,
    #[serde(default)]
    pub system_muted: bool,
    #[serde(default)]
    pub config_rev: u64,
    #[serde(default)]
    pub last_warning: Option<String>,
    pub status_message: String,
}

#[inline]
fn sanitize_f32(v: f32, default: f32, min: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        default.clamp(min, max)
    }
}

fn sanitize_str(s: &mut String, max_chars: usize) {
    if s.chars().count() > max_chars {
        *s = s.chars().take(max_chars).collect();
    }
}

/// Sanitize an optional local file path, trimming whitespace, capping length, and rejecting UNC paths.
pub fn sanitize_local_asset_path(opt: &mut Option<String>) {
    if let Some(raw) = opt.as_mut() {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(r"\\")
            || trimmed.starts_with("//")
            || trimmed.contains('\0')
        {
            *opt = None;
            return;
        }
        let mut s = trimmed.to_string();
        sanitize_str(&mut s, MAX_PATH_CHARS);
        *raw = s;
    }
}

impl EqBand {
    pub fn sanitize(&mut self) {
        self.freq_hz = sanitize_f32(self.freq_hz, 1000.0, 10.0, 24_000.0);
        self.gain_db = sanitize_f32(self.gain_db, 0.0, -24.0, 24.0);
        self.q = sanitize_f32(self.q, 0.707, 0.1, 24.0);
    }
}

impl EqProfile {
    pub fn sanitize(&mut self) {
        sanitize_str(&mut self.name, MAX_NAME_CHARS);
        self.preamp_db = sanitize_f32(self.preamp_db, 0.0, -24.0, 24.0);
        self.limiter_ceiling_db = sanitize_f32(self.limiter_ceiling_db, -0.1, -12.0, -0.05);
        self.bands.truncate(MAX_PARAMETRIC_BANDS);
        let mut seen_ids = std::collections::HashSet::with_capacity(self.bands.len());
        let mut next_id = self
            .bands
            .iter()
            .map(|b| b.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        for band in &mut self.bands {
            band.sanitize();
            if band.id == 0 || !seen_ids.insert(band.id) {
                while !seen_ids.insert(next_id) {
                    next_id = next_id.saturating_add(1);
                }
                band.id = next_id;
                next_id = next_id.saturating_add(1);
            }
        }
        if let Some(solo) = self.solo_band_id
            && !self.bands.iter().any(|b| b.id == solo)
        {
            self.solo_band_id = None;
        }
        for g in &mut self.graphic10_gains {
            *g = sanitize_f32(*g, 0.0, -24.0, 24.0);
        }
        for g in &mut self.graphic31_gains {
            *g = sanitize_f32(*g, 0.0, -24.0, 24.0);
        }
    }
}

impl AutoEqRealtimeConfig {
    pub fn sanitize(&mut self) {
        self.intensity = sanitize_f32(self.intensity, 0.55, 0.0, 1.0);
        self.silence_threshold_dbfs = sanitize_f32(self.silence_threshold_dbfs, -52.0, -90.0, -10.0);
        for v in &mut self.custom_reference_db {
            *v = sanitize_f32(*v, 0.0, -24.0, 24.0);
        }
    }
}

impl ComfortConfig {
    pub fn sanitize(&mut self) {
        self.night_target_lufs = sanitize_f32(self.night_target_lufs, -18.0, -30.0, -8.0);
        self.night_strength = sanitize_f32(self.night_strength, 0.65, 0.0, 1.0);
        self.dynamic_loudness_ref_volume =
            sanitize_f32(self.dynamic_loudness_ref_volume, 0.8, 0.2, 1.0);
        self.stereo_balance = sanitize_f32(self.stereo_balance, 0.0, -1.0, 1.0);
    }
}

impl FxRackConfig {
    pub fn sanitize(&mut self) {
        self.bass_freq_hz = sanitize_f32(self.bass_freq_hz, 75.0, 40.0, 120.0);
        self.bass_boost = sanitize_f32(self.bass_boost, 0.0, 0.0, 1.0);
        self.clarity_amount = sanitize_f32(self.clarity_amount, 0.0, 0.0, 1.0);
        self.ambience_amount = sanitize_f32(self.ambience_amount, 0.0, 0.0, 1.0);
        self.stereo_width = sanitize_f32(self.stereo_width, 1.0, 0.0, 2.0);
        self.haas_delay_ms = sanitize_f32(self.haas_delay_ms, 0.0, 0.0, 15.0);
        self.tube_drive = sanitize_f32(self.tube_drive, 0.0, 0.0, 1.0);
        self.analog_warmth = sanitize_f32(self.analog_warmth, 0.25, 0.0, 1.0);
        self.dynamic_punch = sanitize_f32(self.dynamic_punch, 0.0, 0.0, 1.0);
        self.reverb_room_size = sanitize_f32(self.reverb_room_size, 0.45, 0.0, 1.0);
        self.reverb_mix = sanitize_f32(self.reverb_mix, 0.18, 0.0, 1.0);
    }
}

impl BinauralConfig {
    pub fn sanitize(&mut self) {
        self.head_width_cm = sanitize_f32(self.head_width_cm, 15.2, 12.0, 22.0);
        self.pinna_cue_strength = sanitize_f32(self.pinna_cue_strength, 1.0, 0.0, 1.5);
        self.room_ambience = sanitize_f32(self.room_ambience, 0.25, 0.0, 1.0);
        self.lfe_gain_db = sanitize_f32(self.lfe_gain_db, 0.0, -12.0, 12.0);
        sanitize_local_asset_path(&mut self.sofa_file_path);
    }
}

impl ConvolutionConfig {
    pub fn sanitize(&mut self) {
        if let Some(ref mut id) = self.preset_id {
            let trimmed = id.trim().to_string();
            if trimmed.is_empty() {
                self.preset_id = None;
            } else {
                *id = trimmed;
                sanitize_str(id, 128);
            }
        }
        sanitize_local_asset_path(&mut self.file_path);
        self.wet_mix = sanitize_f32(self.wet_mix, 0.35, 0.0, 1.0);
        self.preamp_db = sanitize_f32(self.preamp_db, 0.0, -24.0, 24.0);
    }
}

impl AppRule {
    pub fn sanitize(&mut self) {
        sanitize_str(&mut self.exe_name, MAX_NAME_CHARS);
        sanitize_str(&mut self.display_name, MAX_NAME_CHARS);
        self.volume = sanitize_f32(self.volume, 1.0, 0.0, 1.5);
        self.pan = sanitize_f32(self.pan, 0.0, -1.0, 1.0);
        self.eq_a.sanitize();
        self.eq_b.sanitize();
        self.autoeq.sanitize();
        self.fx_rack.sanitize();
        self.unmask_strength = sanitize_f32(self.unmask_strength, 0.65, 0.0, 1.0);
    }
}

impl DeviceProfile {
    pub fn sanitize(&mut self) {
        sanitize_str(&mut self.device_id, MAX_NAME_CHARS);
        sanitize_str(&mut self.friendly_name, MAX_NAME_CHARS);
        self.delay_ms = sanitize_f32(self.delay_ms, 0.0, 0.0, 500.0);
        self.volume = sanitize_f32(self.volume, 1.0, 0.0, 1.5);
        if let Some(ref mut model) = self.headphone_autoeq_model {
            sanitize_str(model, MAX_NAME_CHARS);
        }
        self.master_eq_a.sanitize();
        self.master_eq_b.sanitize();
        self.comfort.sanitize();
        self.fx_rack.sanitize();
        self.binaural.sanitize();
        self.convolution.sanitize();
    }
}

impl MicChainConfig {
    pub fn sanitize(&mut self) {
        self.input_gain_db = sanitize_f32(self.input_gain_db, 0.0, -24.0, 24.0);
        self.rumble_hpf_hz = sanitize_f32(self.rumble_hpf_hz, 80.0, 20.0, 300.0);
        self.ai_denoise_strength = sanitize_f32(self.ai_denoise_strength, 0.85, 0.0, 1.0);
        self.gate_threshold_db = sanitize_f32(self.gate_threshold_db, -45.0, -80.0, -6.0);
        self.compressor_threshold_db = sanitize_f32(self.compressor_threshold_db, -18.0, -40.0, -2.0);
        self.compressor_ratio = sanitize_f32(self.compressor_ratio, 3.0, 1.0, 12.0);
        self.eq.sanitize();
    }
}

impl HearingSafetyConfig {
    pub fn sanitize(&mut self) {
        self.reference_spl_0dbfs = sanitize_f32(self.reference_spl_0dbfs, 98.0, 70.0, 130.0);
        self.safe_limit_db = sanitize_f32(self.safe_limit_db, 85.0, 70.0, 100.0);
        self.warn_dose_percent = sanitize_f32(self.warn_dose_percent, 80.0, 10.0, 200.0);
    }
}

impl AutoSwitchRule {
    pub fn sanitize(&mut self) {
        sanitize_str(&mut self.exe_name, MAX_NAME_CHARS);
        sanitize_str(&mut self.display_name, MAX_NAME_CHARS);
        if let Some(ref mut s) = self.eq_preset_name {
            sanitize_str(s, MAX_NAME_CHARS);
        }
        if let Some(ref mut s) = self.fx_preset_id {
            sanitize_str(s, 128);
        }
    }
}

impl HotkeyConfig {
    pub fn sanitize(&mut self) {
        sanitize_str(&mut self.toggle_master_bypass, 64);
        sanitize_str(&mut self.toggle_night_mode, 64);
        sanitize_str(&mut self.toggle_autoeq, 64);
        sanitize_str(&mut self.cycle_priority_device, 64);
    }
}

impl GlobalConfig {
    pub fn sanitize(&mut self) {
        self.schema_version = CURRENT_SCHEMA_VERSION;
        let lang = self.language.trim().to_ascii_lowercase();
        if lang.is_empty()
            || lang.len() > 16
            || !lang
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            self.language = default_language();
        } else {
            self.language = lang;
        }
        self.master_autoeq.sanitize();
        let mut seen_prio = std::collections::HashSet::with_capacity(self.device_priority.len());
        self.device_priority
            .retain(|id| !id.trim().is_empty() && seen_prio.insert(id.clone()));
        for prof in self.devices.values_mut() {
            prof.sanitize();
        }
        for rule in self.app_rules.values_mut() {
            rule.sanitize();
        }
        self.mic.sanitize();
        self.hearing_safety.sanitize();
        self.hotkeys.sanitize();
        for p in &mut self.user_presets {
            p.sanitize();
        }
        self.foreground_rules.truncate(MAX_FOREGROUND_RULES);
        for r in &mut self.foreground_rules {
            r.sanitize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_scrubs_nan_clamps_ranges_dedups_ids_and_blocks_unc_paths() {
        let mut cfg = GlobalConfig {
            device_priority: vec!["a".into(), "b".into(), "a".into(), "".into()],
            ..GlobalConfig::default()
        };
        let mut prof = DeviceProfile::new("dev1", "Test");
        prof.volume = f32::NAN;
        prof.delay_ms = 9999.0;
        prof.convolution.file_path = Some(r"\\evil-server\share\ir.wav".into());
        prof.binaural.sofa_file_path = Some("//evil-server/share/hrtf.sofa".into());
        prof.master_eq_a.preamp_db = f32::INFINITY;
        prof.master_eq_a.bands = (0..30)
            .map(|_| EqBand {
                id: 7,
                enabled: true,
                filter_type: FilterType::Peaking,
                freq_hz: f32::NAN,
                gain_db: 99.0,
                q: -5.0,
                slope: FilterSlope::Db12,
            })
            .collect();
        cfg.devices.insert("dev1".into(), prof);
        cfg.sanitize();

        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(cfg.device_priority, vec!["a".to_string(), "b".to_string()]);
        let p = &cfg.devices["dev1"];
        assert!((p.volume - 1.0).abs() < 1e-6);
        assert!((p.delay_ms - 500.0).abs() < 1e-6);
        assert!(p.convolution.file_path.is_none());
        assert!(p.binaural.sofa_file_path.is_none());
        assert_eq!(p.master_eq_a.preamp_db, 0.0);
        assert_eq!(p.master_eq_a.bands.len(), MAX_PARAMETRIC_BANDS);
        let ids: std::collections::HashSet<u32> = p.master_eq_a.bands.iter().map(|b| b.id).collect();
        assert_eq!(ids.len(), MAX_PARAMETRIC_BANDS);
        for b in &p.master_eq_a.bands {
            assert!(b.freq_hz.is_finite() && (10.0..=24_000.0).contains(&b.freq_hz));
            assert!((b.gain_db - 24.0).abs() < 1e-6);
            assert!((b.q - 0.1).abs() < 1e-6);
        }
    }

    #[test]
    fn legacy_partial_json_deserializes_with_defaults_and_migrates_schema() {
        let legacy_json = r#"{"global_bypass": true, "device_priority": ["usb_dac"]}"#;
        let mut cfg: GlobalConfig = serde_json::from_str(legacy_json).expect("legacy json parses");
        assert!(cfg.global_bypass);
        assert_eq!(cfg.device_priority, vec!["usb_dac".to_string()]);
        assert!(cfg.auto_check_updates);
        assert!(cfg.skipped_update_version.is_none());
        assert_eq!(cfg.language, "auto");
        cfg.sanitize();
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(cfg.language, "auto");
    }

    #[test]
    fn sanitize_normalizes_language_preference() {
        let mut cfg = GlobalConfig {
            language: "  TH ".to_string(),
            ..GlobalConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.language, "th");

        cfg.language = "en-US".to_string();
        cfg.sanitize();
        assert_eq!(cfg.language, "en-us");

        cfg.language = "../../bad!".to_string();
        cfg.sanitize();
        assert_eq!(cfg.language, "auto");

        cfg.language = "   ".to_string();
        cfg.sanitize();
        assert_eq!(cfg.language, "auto");
    }
}
