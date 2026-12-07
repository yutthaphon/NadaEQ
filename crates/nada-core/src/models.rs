use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_PARAMETRIC_BANDS: usize = 24;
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
pub struct EqBand {
    pub id: u32,
    pub enabled: bool,
    pub filter_type: FilterType,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub slope: FilterSlope,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalConfig {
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
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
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
    pub status_message: String,
}
