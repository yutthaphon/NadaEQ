use crate::{AppState, hotkeys};
use nada_core::{
    AppRule, AutoEqRealtimeConfig, AutoSwitchRule, DeviceProfile, EngineMode, EngineSnapshot,
    EqProfile, GlobalConfig, HeadphoneEntry, HearingSafetyConfig, HotkeyConfig, MicChainConfig,
    ResamplerQuality, apo_parser, headphone_db, store,
};
use nada_dsp::eq::eval_profile_response_db;
use nada_dsp::hrtf::inspect_custom_hrtf_file;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, Manager, State, ipc::Response};
use tauri_plugin_autostart::ManagerExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(serde::Serialize)]
pub struct AppAboutInfo {
    pub product_name: &'static str,
    pub version: &'static str,
    pub author: &'static str,
    pub copyright: &'static str,
    pub license: &'static str,
    pub license_text: &'static str,
    pub repository_url: &'static str,
    pub website_url: &'static str,
    pub releases_url: &'static str,
    pub author_url: &'static str,
    pub rust_edition: &'static str,
    pub tauri_version: &'static str,
    pub arch: &'static str,
}

#[tauri::command]
pub fn get_app_about_info() -> AppAboutInfo {
    AppAboutInfo {
        product_name: "NadaEQ Studio",
        version: env!("CARGO_PKG_VERSION"),
        author: "Yutthaphon Inchaiya",
        copyright: "Copyright (c) 2026 Yutthaphon Inchaiya",
        license: "MIT License",
        license_text: include_str!("../../LICENSE"),
        repository_url: "https://github.com/yutthaphon/NadaEQ",
        website_url: "https://yutthaphon.github.io/NadaEQ/",
        releases_url: "https://github.com/yutthaphon/NadaEQ/releases",
        author_url: "https://github.com/yutthaphon",
        rust_edition: "Rust 2024",
        tauri_version: tauri::VERSION,
        arch: std::env::consts::ARCH,
    }
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    let allowed = matches!(
        trimmed,
        "https://github.com/yutthaphon"
            | "https://github.com/yutthaphon/NadaEQ"
            | "https://github.com/yutthaphon/NadaEQ/releases"
            | "https://github.com/yutthaphon/NadaEQ/releases/latest"
            | "https://github.com/yutthaphon/NadaEQ/issues"
            | "https://yutthaphon.github.io/NadaEQ/"
    );
    if !allowed {
        return Err("URL is not in the NadaEQ allowlist".to_string());
    }
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", trimmed])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to open browser: {e}"))?;
    Ok(())
}

#[derive(serde::Serialize)]
pub struct SnapshotDelta {
    pub seq: u64,
    pub snapshot: EngineSnapshot,
}

#[tauri::command]
pub fn get_initial_tab(state: State<'_, AppState>) -> String {
    state.initial_tab.clone()
}

#[tauri::command]
pub fn get_engine_snapshot(state: State<'_, AppState>) -> EngineSnapshot {
    state.engine.snapshot()
}

#[tauri::command]
pub fn get_engine_snapshot_delta(
    state: State<'_, AppState>,
    last_seq: u64,
) -> Option<SnapshotDelta> {
    state
        .engine
        .snapshot_if_changed(last_seq)
        .map(|(seq, snapshot)| SnapshotDelta { seq, snapshot })
}

#[tauri::command]
pub fn get_global_config(state: State<'_, AppState>) -> GlobalConfig {
    state.engine.config()
}

#[tauri::command]
pub fn get_factory_presets() -> Vec<EqProfile> {
    store::factory_presets()
}

#[tauri::command]
pub fn set_engine_mode(
    state: State<'_, AppState>,
    mode: EngineMode,
    virtual_sink_id: Option<String>,
) -> Result<GlobalConfig, String> {
    state.engine.set_engine_mode(mode, virtual_sink_id)
}

#[tauri::command]
pub fn set_global_bypass(state: State<'_, AppState>, bypass: bool) -> GlobalConfig {
    state.engine.update_config(|cfg| cfg.global_bypass = bypass)
}

#[tauri::command]
pub fn set_system_master_volume(state: State<'_, AppState>, volume: f32) -> EngineSnapshot {
    state.engine.set_system_volume(volume)
}

#[tauri::command]
pub fn set_system_master_mute(state: State<'_, AppState>, muted: bool) -> EngineSnapshot {
    state.engine.set_system_mute(muted)
}

#[tauri::command]
pub fn set_device_priority(
    state: State<'_, AppState>,
    priority_ids: Vec<String>,
) -> GlobalConfig {
    state
        .engine
        .update_config(|cfg| cfg.device_priority = priority_ids)
}

#[tauri::command]
pub fn update_device_profile(
    state: State<'_, AppState>,
    profile: DeviceProfile,
) -> GlobalConfig {
    state.engine.update_config(|cfg| {
        cfg.devices.insert(profile.device_id.clone(), profile);
    })
}

#[tauri::command]
pub fn update_app_rule(state: State<'_, AppState>, rule: AppRule) -> GlobalConfig {
    let key = rule.exe_name.to_ascii_lowercase();
    state.engine.update_config(|cfg| {
        cfg.app_rules.insert(key, rule);
    })
}

#[tauri::command]
pub fn update_master_autoeq(
    state: State<'_, AppState>,
    autoeq: AutoEqRealtimeConfig,
) -> GlobalConfig {
    state.engine.update_config(|cfg| cfg.master_autoeq = autoeq)
}

#[tauri::command]
pub fn commit_learned_reference(state: State<'_, AppState>) -> GlobalConfig {
    state.engine.commit_learned_reference()
}

#[tauri::command]
pub fn update_mic_config(state: State<'_, AppState>, mic: MicChainConfig) -> GlobalConfig {
    state.engine.update_mic_config(mic)
}

#[tauri::command]
pub fn search_headphone_catalog(query: String) -> Vec<HeadphoneEntry> {
    headphone_db::search_headphones(&query)
}

#[tauri::command]
pub fn import_apo_txt(name: String, text: String) -> Result<EqProfile, String> {
    apo_parser::parse_apo_txt(name, &text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_apo_txt(profile: EqProfile) -> String {
    apo_parser::export_apo_txt(&profile)
}

#[tauri::command]
pub fn fit_fr_csv_to_harman(
    name: String,
    csv: String,
    bass_offset_db: f32,
    treble_offset_db: f32,
) -> Result<EqProfile, String> {
    apo_parser::fit_fr_measurement_to_harman(name, &csv, bass_offset_db, treble_offset_db)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn eval_eq_response(profile: EqProfile, freqs_hz: Vec<f32>) -> Vec<f32> {
    let mut out = vec![0.0f32; freqs_hz.len()];
    eval_profile_response_db(&profile, &freqs_hz, nada_dsp::DEFAULT_SAMPLE_RATE, &mut out);
    out
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_global_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    destroy_webview_on_close: bool,
    start_with_windows: bool,
    start_minimized: bool,
    hearing_safety: HearingSafetyConfig,
    hotkeys_cfg: Option<HotkeyConfig>,
    hotkeys: Option<HotkeyConfig>,
) -> GlobalConfig {
    let hk = hotkeys.or(hotkeys_cfg);
    let updated = state.engine.update_config(|cfg| {
        cfg.destroy_webview_on_close = destroy_webview_on_close;
        cfg.start_with_windows = start_with_windows;
        cfg.start_minimized = start_minimized;
        cfg.hearing_safety = hearing_safety;
        if let Some(new_hk) = hk {
            cfg.hotkeys = new_hk;
        }
    });

    // Apply Windows Startup autolaunch registration safely
    let al = app.autolaunch();
    if updated.start_with_windows {
        let _ = al.enable();
    } else {
        let _ = al.disable();
    }

    // Re-register global hotkeys conflict-safely
    hotkeys::apply_hotkeys(&app, &updated.hotkeys);
    updated
}

#[tauri::command]
pub fn reset_hearing_dose(state: State<'_, AppState>) {
    state.engine.reset_hearing_dose();
}

#[tauri::command]
pub fn set_visualizer_active(state: State<'_, AppState>, active: bool) {
    state.engine.set_visualizer_active(active);
}

#[tauri::command]
pub fn set_rta_active(state: State<'_, AppState>, active: bool) {
    state.engine.set_rta_active(active);
}

/// Immediately collapse Studio window to Zero-WebView Tray (`0 MB` WebView2 RAM) while keeping
/// the pure-Rust audio DSP engine & System Tray active.
#[tauri::command]
pub fn minimize_to_tray(app: AppHandle, state: State<'_, AppState>) {
    state.engine.set_visualizer_active(false);
    state.engine.set_rta_active(false);
    if let Some(win) = app.get_webview_window("main") {
        if state.engine.config().destroy_webview_on_close {
            let _ = win.destroy();
        } else {
            let _ = win.hide();
        }
    }
    crate::schedule_working_set_trim(350);
}

#[tauri::command]
pub fn set_test_signal(state: State<'_, AppState>, enabled: bool) -> bool {
    state.engine.set_test_signal(enabled)
}

/// 1-Click WHQL Virtual Audio Driver (VB-Audio Virtual Cable) installer with UAC elevation.
/// Auto-assigns the newly active `CABLE Input` endpoint as `virtual_sink_id` and returns
/// the refreshed `EngineSnapshot`.
#[tauri::command]
pub async fn install_virtual_driver(
    state: State<'_, AppState>,
) -> Result<EngineSnapshot, String> {
    let engine = std::sync::Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || {
        let (sink_id, sink_name) =
            nada_audio::driver_installer::install_vbcable_with_elevation()?;
        engine.update_config(|cfg| {
            cfg.virtual_sink_id = Some(sink_id.clone());
            cfg.virtual_sink_name = Some(sink_name.clone());
            cfg.device_priority.retain(|id| id != &sink_id);
        });
        // Give coordinator loop 1 scan tick (600ms) to refresh WASAPI endpoint snapshot
        std::thread::sleep(std::time::Duration::from_millis(650));
        Ok(engine.snapshot())
    })
    .await
    .map_err(|e| format!("Driver installer worker panicked: {e}"))?
}

#[tauri::command]
pub fn update_pro_audio_settings(
    state: State<'_, AppState>,
    resampler_quality: ResamplerQuality,
    foreground_autoswitch_enabled: bool,
    foreground_rules: Vec<AutoSwitchRule>,
) -> GlobalConfig {
    state.engine.update_config(|cfg| {
        cfg.resampler_quality = resampler_quality;
        cfg.foreground_autoswitch_enabled = foreground_autoswitch_enabled;
        cfg.foreground_rules = foreground_rules;
    })
}

#[tauri::command]
pub fn inspect_hrtf_file(path: String) -> Result<String, String> {
    let summary = inspect_custom_hrtf_file(Path::new(&path), 48_000)?;
    Ok(summary.description)
}

/// Zero-JSON raw binary Little-Endian visualizer frame (`NadaVisFrame`).
#[tauri::command]
pub fn get_visualizer_binary(state: State<'_, AppState>) -> Response {
    Response::new(state.engine.encode_visualizer_binary())
}
