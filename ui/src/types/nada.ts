export type FilterType =
  | 'peaking'
  | 'low_pass'
  | 'high_pass'
  | 'low_shelf'
  | 'high_shelf'
  | 'notch'
  | 'band_pass'
  | 'tilt'
  | 'all_pass';

export type FilterSlope = 'db12' | 'db24' | 'db36' | 'db48';
export type EqMode = 'parametric' | 'graphic10' | 'graphic31';
export type PhaseMode = 'minimum_phase' | 'linear_phase';
export type AbSlot = 'a' | 'b';
export type TargetToneStyle =
  | 'balanced'
  | 'vocal_clarity'
  | 'warm_cinema'
  | 'fps_tactical'
  | 'custom_reference';
export type ResponseSpeed = 'smooth' | 'medium' | 'fast';
export type CrossfeedLevel = 'off' | 'light' | 'medium' | 'strong';
export type BassMode = 'natural' | 'pure_punch' | 'subwoofer';
export type HrtfProfile =
  | 'kemar_standard'
  | 'gaming_fps71'
  | 'cinema_theater71'
  | 'studio_reference'
  | 'custom_sofa';
export type ResamplerQuality = 'fast_cubic' | 'high_sinc128' | 'audiophile_sinc256';
export type DeviceStatus = 'active' | 'standby' | 'disconnected';
export type EngineMode = 'passive_monitor' | 'active_virtual_sink';

export type OutputTarget =
  | { type: 'auto_priority' }
  | { type: 'pinned'; device_id: string };

export const AUTOEQ_RT_FREQS = [
  40, 80, 160, 315, 630, 1250, 2500, 5000, 8000, 11000, 14000, 17500,
];

export const GRAPHIC_10_FREQS = [
  31.25, 62.5, 125, 250, 500, 1000, 2000, 4000, 8000, 16000,
];

export const GRAPHIC_31_FREQS = [
  20, 25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800,
  1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000, 20000,
];

export interface EqBand {
  id: number;
  enabled: boolean;
  filter_type: FilterType;
  freq_hz: number;
  gain_db: number;
  q: number;
  slope: FilterSlope;
}

export interface EqProfile {
  name: string;
  mode: EqMode;
  phase_mode?: PhaseMode;
  bypassed: boolean;
  preamp_db: number;
  auto_gain: boolean;
  limiter_enabled: boolean;
  limiter_ceiling_db: number;
  solo_band_id: number | null;
  bands: EqBand[];
  graphic10_gains: number[];
  graphic31_gains: number[];
}

export interface AutoEqRealtimeConfig {
  enabled: boolean;
  target_style: TargetToneStyle;
  intensity: number;
  speed: ResponseSpeed;
  silence_freeze_enabled: boolean;
  silence_threshold_dbfs: number;
  custom_reference_db: number[];
  learning_reference: boolean;
}

export interface ComfortConfig {
  night_mode_enabled: boolean;
  night_target_lufs: number;
  night_strength: number;
  dynamic_loudness_enabled: boolean;
  dynamic_loudness_ref_volume: number;
  crossfeed: CrossfeedLevel;
  stereo_balance: number;
  mono_sum: boolean;
}

export interface FxRackConfig {
  enabled: boolean;
  bass_enabled: boolean;
  bass_mode: BassMode;
  bass_freq_hz: number;
  bass_boost: number;
  clarity_enabled: boolean;
  clarity_amount: number;
  ambience_amount: number;
  surround_enabled: boolean;
  stereo_width: number;
  haas_delay_ms: number;
  tube_enabled: boolean;
  tube_drive: number;
  analog_warmth: number;
  dynamic_boost_enabled: boolean;
  dynamic_punch: number;
  reverb_enabled: boolean;
  reverb_room_size: number;
  reverb_mix: number;
}

export const DEFAULT_FX_RACK: FxRackConfig = {
  enabled: false,
  bass_enabled: true,
  bass_mode: 'natural',
  bass_freq_hz: 75,
  bass_boost: 0,
  clarity_enabled: true,
  clarity_amount: 0,
  ambience_amount: 0,
  surround_enabled: false,
  stereo_width: 1.0,
  haas_delay_ms: 0,
  tube_enabled: false,
  tube_drive: 0,
  analog_warmth: 0.25,
  dynamic_boost_enabled: false,
  dynamic_punch: 0,
  reverb_enabled: false,
  reverb_room_size: 0.45,
  reverb_mix: 0.18,
};

export interface ConvolutionConfig {
  enabled: boolean;
  preset_id: string | null;
  file_path: string | null;
  wet_mix: number;
  preamp_db: number;
}

export interface AppRule {
  exe_name: string;
  display_name: string;
  volume: number;
  muted: boolean;
  solo: boolean;
  pan: number;
  output_target: OutputTarget;
  active_slot: AbSlot;
  eq_a: EqProfile;
  eq_b: EqProfile;
  autoeq: AutoEqRealtimeConfig;
  fx_rack: FxRackConfig;
  is_unmask_source: boolean;
  unmask_receive: boolean;
  unmask_strength: number;
}

export interface BinauralConfig {
  enabled: boolean;
  profile: HrtfProfile;
  virtual_71_enabled: boolean;
  head_width_cm: number;
  pinna_cue_strength: number;
  room_ambience: number;
  lfe_gain_db: number;
  sofa_file_path: string | null;
}

export const DEFAULT_BINAURAL: BinauralConfig = {
  enabled: false,
  profile: 'kemar_standard',
  virtual_71_enabled: true,
  head_width_cm: 15.2,
  pinna_cue_strength: 1.0,
  room_ambience: 0.25,
  lfe_gain_db: 0.0,
  sofa_file_path: null,
};

export interface AutoSwitchRule {
  exe_name: string;
  display_name: string;
  enabled: boolean;
  eq_preset_name: string | null;
  fx_preset_id: string | null;
  binaural_profile: HrtfProfile | null;
  autoeq_style: TargetToneStyle | null;
}

export interface DeviceProfile {
  device_id: string;
  friendly_name: string;
  mirror_enabled: boolean;
  delay_ms: number;
  volume: number;
  muted: boolean;
  headphone_autoeq_model: string | null;
  active_slot: AbSlot;
  master_eq_a: EqProfile;
  master_eq_b: EqProfile;
  comfort: ComfortConfig;
  fx_rack: FxRackConfig;
  binaural?: BinauralConfig;
  convolution: ConvolutionConfig;
  exclusive_mode?: boolean;
  bit_perfect_bypass?: boolean;
}

export interface MicChainConfig {
  enabled: boolean;
  input_device_id: string | null;
  output_virtual_mic_id: string | null;
  monitor_self: boolean;
  input_gain_db: number;
  rumble_hpf_enabled: boolean;
  rumble_hpf_hz: number;
  ai_denoise_enabled: boolean;
  ai_denoise_strength: number;
  gate_enabled: boolean;
  gate_threshold_db: number;
  compressor_enabled: boolean;
  compressor_threshold_db: number;
  compressor_ratio: number;
  eq: EqProfile;
}

export interface HearingSafetyConfig {
  enabled: boolean;
  reference_spl_0dbfs: number;
  safe_limit_db: number;
  warn_dose_percent: number;
}

export interface HotkeyConfig {
  toggle_master_bypass: string;
  toggle_night_mode: string;
  toggle_autoeq: string;
  cycle_priority_device: string;
}

export interface GlobalConfig {
  schema_version?: number;
  language?: string;
  engine_mode: EngineMode;
  virtual_sink_id: string | null;
  virtual_sink_name: string | null;
  global_bypass: boolean;
  master_autoeq: AutoEqRealtimeConfig;
  device_priority: string[];
  device_name_memory: Record<string, string>;
  devices: Record<string, DeviceProfile>;
  app_rules: Record<string, AppRule>;
  mic: MicChainConfig;
  hearing_safety: HearingSafetyConfig;
  hotkeys: HotkeyConfig;
  destroy_webview_on_close: boolean;
  start_with_windows: boolean;
  start_minimized: boolean;
  user_presets: EqProfile[];
  resampler_quality?: ResamplerQuality;
  foreground_autoswitch_enabled?: boolean;
  foreground_rules?: AutoSwitchRule[];
  auto_check_updates?: boolean;
  skipped_update_version?: string | null;
}

export interface LiveDeviceInfo {
  device_id: string;
  friendly_name: string;
  is_virtual_candidate: boolean;
  is_designated_sink: boolean;
  is_system_default: boolean;
  status: DeviceStatus;
  priority_rank: number | null;
  is_primary_active: boolean;
  mirror_enabled: boolean;
  delay_ms: number;
  sample_rate: number;
  exclusive_active?: boolean;
}

export interface LiveAppSession {
  pid: number;
  exe_name: string;
  display_name: string;
  active_output_device_id: string | null;
  active_output_name: string;
  is_fallback: boolean;
  is_playing?: boolean;
  peak_level: number;
  rule: AppRule;
}

export interface EngineSnapshot {
  engine_mode: EngineMode;
  virtual_sink_id: string | null;
  active_primary_device_id: string | null;
  active_primary_device_name: string;
  global_bypass: boolean;
  watchdog_armed: boolean;
  devices: LiveDeviceInfo[];
  capture_devices: LiveDeviceInfo[];
  active_apps: LiveAppSession[];
  mic_vad_probability: number;
  test_signal_active: boolean;
  foreground_exe?: string | null;
  active_autoswitch_rule?: string | null;
  system_volume?: number;
  system_muted?: boolean;
  config_rev?: number;
  last_warning?: string | null;
  status_message: string;
}

export interface AppAboutInfo {
  product_name: string;
  version: string;
  author: string;
  copyright: string;
  license: string;
  license_text: string;
  repository_url: string;
  website_url: string;
  releases_url: string;
  author_url: string;
  rust_edition: string;
  tauri_version: string;
  arch: string;
  is_ms_store?: boolean;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  release_name: string | null;
  update_available: boolean;
  release_url: string;
  download_url: string | null;
  asset_name: string | null;
  asset_size_bytes: number | null;
  release_notes: string | null;
  published_at: string | null;
  checked_at_unix: number;
  error: string | null;
}

export interface HeadphoneEntry {
  id: string;
  brand: string;
  model: string;
  category: string;
  target: string;
  preamp_db: number;
  bands: EqBand[];
}

export interface DecodedVisFrame {
  active: boolean;
  clipping: boolean;
  silenceFreeze: boolean;
  hearingWarning: boolean;
  systemMuted: boolean;
  systemVolume: number;
  wfSeq: number;
  peakL: number;
  peakR: number;
  shortTermLufs: number;
  hearingDosePercent: number;
  spectrumPreDb: Float32Array;
  spectrumPostDb: Float32Array;
  peakHoldDb: Float32Array;
  scopePre: Float32Array;
  scopePost: Float32Array;
  rgbColumns: Float32Array; // 64 * 4 floats: [low, mid, high, peak]
  autoeqLiveGainsDb: Float32Array; // 12 floats
  appMeters: Float32Array; // appCount * 4 floats: [pid, peakL, peakR, duckDb]
}

const VIS_MAGIC = 0x4144414e;
const WF_HISTORY = 64;

export function decodeBinaryVisFrame(buffer: ArrayBuffer): DecodedVisFrame | null {
  if (buffer.byteLength < 36) return null;
  const dv = new DataView(buffer);
  if (dv.getUint32(0, true) !== VIS_MAGIC) return null;

  const flags = dv.getUint32(4, true);
  const peakL = dv.getFloat32(8, true);
  const peakR = dv.getFloat32(12, true);
  const shortTermLufs = dv.getFloat32(16, true);
  const hearingDosePercent = dv.getFloat32(20, true);
  const fftBins = dv.getUint16(24, true);
  const scopeLen = dv.getUint16(26, true);
  const autoeqBands = dv.getUint16(28, true);
  const appCount = dv.getUint16(30, true);
  const wfSeq = dv.getUint32(32, true);

  const totalFloats = fftBins * 3 + scopeLen * 2 + WF_HISTORY * 4 + autoeqBands + appCount * 4;
  const requiredBytes = 36 + totalFloats * 4;
  if (buffer.byteLength < requiredBytes) return null;

  let offset = 36;
  const take = (count: number) => {
    const arr = new Float32Array(buffer, offset, count);
    offset += count * 4;
    return arr;
  };

  const spectrumPreDb = take(fftBins);
  const spectrumPostDb = take(fftBins);
  const peakHoldDb = take(fftBins);
  const scopePre = take(scopeLen);
  const scopePost = take(scopeLen);
  const rgbColumns = take(WF_HISTORY * 4);
  const autoeqLiveGainsDb = take(autoeqBands);
  const appMeters = take(appCount * 4);

  const hasSysVol = (flags & 32) !== 0;
  const systemMuted = (flags & 16) !== 0;
  const systemVolume = hasSysVol ? ((flags >>> 16) & 0xffff) / 1000 : 1.0;

  return {
    active: (flags & 1) !== 0,
    clipping: (flags & 2) !== 0,
    silenceFreeze: (flags & 4) !== 0,
    hearingWarning: (flags & 8) !== 0,
    systemMuted,
    systemVolume,
    wfSeq,
    peakL,
    peakR,
    shortTermLufs,
    hearingDosePercent,
    spectrumPreDb,
    spectrumPostDb,
    peakHoldDb,
    scopePre,
    scopePost,
    rgbColumns,
    autoeqLiveGainsDb,
    appMeters,
  };
}
