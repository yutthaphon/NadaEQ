import { invoke } from '@tauri-apps/api/core';
import {
  decodeBinaryVisFrame,
  type AppAboutInfo,
  type AppRule,
  type AutoEqRealtimeConfig,
  type AutoSwitchRule,
  type DecodedVisFrame,
  type DeviceProfile,
  type EngineMode,
  type EngineSnapshot,
  type EqProfile,
  type GlobalConfig,
  type HeadphoneEntry,
  type HearingSafetyConfig,
  type HotkeyConfig,
  type MicChainConfig,
  type ResamplerQuality,
  type UpdateCheckResult,
} from '../types/nada';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function getInitialTab(): Promise<string> {
  return invoke<string>('get_initial_tab');
}

export async function getAppAboutInfo(): Promise<AppAboutInfo> {
  return invoke<AppAboutInfo>('get_app_about_info');
}

export async function openExternalUrl(url: string): Promise<void> {
  return invoke<void>('open_external_url', { url });
}

export async function getUpdateStatus(): Promise<UpdateCheckResult | null> {
  return invoke<UpdateCheckResult | null>('get_update_status');
}

export async function checkForUpdates(): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>('check_for_updates');
}

export async function setUpdatePreferences(
  autoCheckUpdates: boolean,
  skippedUpdateVersion: string | null,
): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('set_update_preferences', {
    autoCheckUpdates,
    skippedUpdateVersion,
  });
}

export interface SnapshotDelta {
  seq: number;
  snapshot: EngineSnapshot;
}

export async function getEngineSnapshot(): Promise<EngineSnapshot> {
  return invoke<EngineSnapshot>('get_engine_snapshot');
}

export async function getEngineSnapshotDelta(lastSeq: number): Promise<SnapshotDelta | null> {
  return invoke<SnapshotDelta | null>('get_engine_snapshot_delta', { lastSeq });
}

export async function getGlobalConfig(): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('get_global_config');
}

export async function getFactoryPresets(): Promise<EqProfile[]> {
  return invoke<EqProfile[]>('get_factory_presets');
}

export async function setEngineMode(
  mode: EngineMode,
  virtualSinkId: string | null,
): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('set_engine_mode', { mode, virtualSinkId });
}

export async function setGlobalBypass(bypass: boolean): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('set_global_bypass', { bypass });
}

export async function setSystemMasterVolume(volume: number): Promise<EngineSnapshot> {
  return invoke<EngineSnapshot>('set_system_master_volume', { volume });
}

export async function setSystemMasterMute(muted: boolean): Promise<EngineSnapshot> {
  return invoke<EngineSnapshot>('set_system_master_mute', { muted });
}

export async function setDevicePriority(priorityIds: string[]): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('set_device_priority', { priorityIds });
}

export async function updateDeviceProfile(profile: DeviceProfile): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_device_profile', { profile });
}

export async function updateAppRule(rule: AppRule): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_app_rule', { rule });
}

export async function updateMasterAutoeq(autoeq: AutoEqRealtimeConfig): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_master_autoeq', { autoeq });
}

export async function commitLearnedReference(): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('commit_learned_reference');
}

export async function updateMicConfig(mic: MicChainConfig): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_mic_config', { mic });
}

export async function searchHeadphoneCatalog(query: string): Promise<HeadphoneEntry[]> {
  return invoke<HeadphoneEntry[]>('search_headphone_catalog', { query });
}

export async function importApoTxt(name: string, text: string): Promise<EqProfile> {
  return invoke<EqProfile>('import_apo_txt', { name, text });
}

export async function exportApoTxt(profile: EqProfile): Promise<string> {
  return invoke<string>('export_apo_txt', { profile });
}

export async function fitFrCsvToHarman(
  name: string,
  csv: string,
  bassOffsetDb: number,
  trebleOffsetDb: number,
): Promise<EqProfile> {
  return invoke<EqProfile>('fit_fr_csv_to_harman', {
    name,
    csv,
    bassOffsetDb,
    trebleOffsetDb,
  });
}

export async function evalEqResponse(profile: EqProfile, freqsHz: number[]): Promise<number[]> {
  return invoke<number[]>('eval_eq_response', { profile, freqsHz });
}

export async function updateGlobalSettings(params: {
  destroyWebviewOnClose: boolean;
  startWithWindows: boolean;
  startMinimized: boolean;
  hearingSafety: HearingSafetyConfig;
  hotkeys: HotkeyConfig;
}): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_global_settings', params);
}

export async function updateProAudioSettings(params: {
  resamplerQuality: ResamplerQuality;
  foregroundAutoswitchEnabled: boolean;
  foregroundRules: AutoSwitchRule[];
}): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('update_pro_audio_settings', params);
}

export async function inspectHrtfFile(path: string): Promise<string> {
  return invoke<string>('inspect_hrtf_file', { path });
}

export async function resetHearingDose(): Promise<void> {
  return invoke<void>('reset_hearing_dose');
}

export async function setVisualizerActive(active: boolean): Promise<void> {
  return invoke<void>('set_visualizer_active', { active });
}

export async function setRtaActive(active: boolean): Promise<void> {
  return invoke<void>('set_rta_active', { active });
}

export async function minimizeToTray(): Promise<void> {
  return invoke<void>('minimize_to_tray');
}

export async function setTestSignal(enabled: boolean): Promise<boolean> {
  return invoke<boolean>('set_test_signal', { enabled });
}

export async function installVirtualDriver(): Promise<EngineSnapshot> {
  return invoke<EngineSnapshot>('install_virtual_driver');
}

export async function setLanguage(language: string): Promise<GlobalConfig> {
  return invoke<GlobalConfig>('set_language', { language });
}

export async function pollVisualizerBinary(): Promise<DecodedVisFrame | null> {
  const buf = await invoke<ArrayBuffer>('get_visualizer_binary');
  return decodeBinaryVisFrame(buf);
}
