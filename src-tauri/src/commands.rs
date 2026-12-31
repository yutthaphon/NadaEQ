use crate::{AppState, autostart, hotkeys, updater};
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
use tauri::{AppHandle, Emitter, Manager, State, ipc::Response};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_EVAL_FREQS: usize = 2048;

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
    pub is_ms_store: bool,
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
        is_ms_store: cfg!(feature = "ms-store"),
    }
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    let has_forbidden_chars = trimmed.contains("..")
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control());
    let allowed = !has_forbidden_chars
        && (matches!(
            trimmed,
            "https://github.com/yutthaphon"
                | "https://github.com/yutthaphon/NadaEQ"
                | "https://github.com/yutthaphon/NadaEQ/releases"
                | "https://github.com/yutthaphon/NadaEQ/releases/latest"
                | "https://github.com/yutthaphon/NadaEQ/issues"
                | "https://yutthaphon.github.io/NadaEQ/"
                | "https://yutthaphon.github.io/NadaEQ/privacy.html"
        ) || trimmed.starts_with("https://github.com/yutthaphon/NadaEQ/releases/tag/")
            || trimmed.starts_with("https://github.com/yutthaphon/NadaEQ/releases/download/"));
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

#[tauri::command]
pub fn get_update_status(state: State<'_, AppState>) -> Option<updater::UpdateCheckResult> {
    state.update_cache.lock().clone()
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<updater::UpdateCheckResult, String> {
    if cfg!(feature = "ms-store") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let res = updater::UpdateCheckResult {
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            latest_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            release_name: None,
            update_available: false,
            release_url: updater::DEFAULT_RELEASES_URL.to_string(),
            download_url: None,
            asset_name: None,
            asset_size_bytes: None,
            release_notes: None,
            published_at: None,
            checked_at_unix: now,
            error: None,
        };
        *state.update_cache.lock() = Some(res.clone());
        return Ok(res);
    }
    let res = tauri::async_runtime::spawn_blocking(updater::fetch_latest_github_release)
        .await
        .map_err(|e| format!("Update check worker error: {e}"))?;
    *state.update_cache.lock() = Some(res.clone());
    let _ = app.emit("nada://update-status", &res);
    Ok(res)
}

#[tauri::command]
pub fn set_update_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    auto_check_updates: bool,
    skipped_update_version: Option<String>,
) -> Result<GlobalConfig, String> {
    let clean_skip = skipped_update_version
        .map(|s| s.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|s| !s.is_empty());
    let updated = state.engine.update_config(|cfg| {
        cfg.auto_check_updates = auto_check_updates;
        cfg.skipped_update_version = clean_skip;
    });
    let _ = app.emit("nada://config-updated", &updated);
    Ok(updated)
}

#[derive(serde::Serialize)]
pub struct SnapshotDelta {
    pub seq: u64,
    pub snapshot: EngineSnapshot,
}

#[tauri::command]
pub fn get_initial_tab(state: State<'_, AppState>) -> String {
    state
        .pending_tab
        .lock()
        .take()
        .unwrap_or_else(|| state.initial_tab.clone())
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
    let safe_vol = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        1.0
    };
    state.engine.set_system_volume(safe_vol)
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
    mut profile: DeviceProfile,
) -> GlobalConfig {
    profile.sanitize();
    state.engine.update_config(|cfg| {
        if !profile.device_id.trim().is_empty() {
            cfg.devices.insert(profile.device_id.clone(), profile);
        }
    })
}

#[tauri::command]
pub fn update_app_rule(state: State<'_, AppState>, mut rule: AppRule) -> GlobalConfig {
    rule.sanitize();
    let key = rule.exe_name.to_ascii_lowercase();
    state.engine.update_config(|cfg| {
        if !key.trim().is_empty() {
            cfg.app_rules.insert(key, rule);
        }
    })
}

#[tauri::command]
pub fn update_master_autoeq(
    state: State<'_, AppState>,
    mut autoeq: AutoEqRealtimeConfig,
) -> GlobalConfig {
    autoeq.sanitize();
    state.engine.update_config(|cfg| cfg.master_autoeq = autoeq)
}

#[tauri::command]
pub fn commit_learned_reference(state: State<'_, AppState>) -> GlobalConfig {
    state.engine.commit_learned_reference()
}

#[tauri::command]
pub fn update_mic_config(state: State<'_, AppState>, mut mic: MicChainConfig) -> GlobalConfig {
    mic.sanitize();
    state.engine.update_mic_config(mic)
}

#[tauri::command]
pub fn search_headphone_catalog(query: String) -> Vec<HeadphoneEntry> {
    let bounded: String = query.chars().take(128).collect();
    headphone_db::search_headphones(&bounded)
}

#[tauri::command]
pub fn import_apo_txt(name: String, text: String) -> Result<EqProfile, String> {
    let safe_name: String = name.chars().take(128).collect();
    let mut prof = apo_parser::parse_apo_txt(safe_name, &text).map_err(|e| e.to_string())?;
    prof.sanitize();
    Ok(prof)
}

#[tauri::command]
pub fn export_apo_txt(mut profile: EqProfile) -> String {
    profile.sanitize();
    apo_parser::export_apo_txt(&profile)
}

#[tauri::command]
pub fn fit_fr_csv_to_harman(
    name: String,
    csv: String,
    bass_offset_db: f32,
    treble_offset_db: f32,
) -> Result<EqProfile, String> {
    let safe_name: String = name.chars().take(128).collect();
    let bass = if bass_offset_db.is_finite() {
        bass_offset_db.clamp(-12.0, 12.0)
    } else {
        0.0
    };
    let treble = if treble_offset_db.is_finite() {
        treble_offset_db.clamp(-12.0, 12.0)
    } else {
        0.0
    };
    let mut prof = apo_parser::fit_fr_measurement_to_harman(safe_name, &csv, bass, treble)
        .map_err(|e| e.to_string())?;
    prof.sanitize();
    Ok(prof)
}

#[tauri::command]
pub fn eval_eq_response(mut profile: EqProfile, mut freqs_hz: Vec<f32>) -> Vec<f32> {
    profile.sanitize();
    freqs_hz.truncate(MAX_EVAL_FREQS);
    for f in &mut freqs_hz {
        if !f.is_finite() {
            *f = 1000.0;
        } else {
            *f = f.clamp(10.0, 24_000.0);
        }
    }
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
    mut hearing_safety: HearingSafetyConfig,
    hotkeys_cfg: Option<HotkeyConfig>,
    hotkeys: Option<HotkeyConfig>,
) -> GlobalConfig {
    hearing_safety.sanitize();
    let prev_cfg = state.engine.config();
    let mut new_hk_opt = hotkeys.or(hotkeys_cfg);
    if let Some(ref mut hk) = new_hk_opt {
        hk.sanitize();
    }

    let mut warnings: Vec<String> = Vec::new();
    let mut final_start_with_windows = start_with_windows;

    // Enforce Windows Startup registry state BEFORE committing config so failures are accurately
    // reported (`CT-M6`, `UI-M12`) AND out-of-sync/missing registry keys self-heal on save.
    if start_with_windows {
        if (!prev_cfg.start_with_windows || !autostart::is_healthy_for_current_exe())
            && let Err(e) = autostart::enable_for_current_exe()
        {
            log::warn!("Autostart registration failed: {e}");
            warnings.push(format!("Autostart setting could not be updated: {e}"));
            final_start_with_windows = false;
        }
    } else if (prev_cfg.start_with_windows || autostart::is_registered_anywhere())
        && let Err(e) = autostart::disable_autostart()
    {
        log::warn!("Autostart removal failed: {e}");
        warnings.push(format!("Autostart setting could not be updated: {e}"));
        final_start_with_windows = prev_cfg.start_with_windows;
    }

    // Re-register global hotkeys ONLY when hotkeys actually changed (`CT-M7`: dragging hearing sliders won't unregister shortcuts!)
    let hk_changed = new_hk_opt
        .as_ref()
        .is_some_and(|nhk| *nhk != prev_cfg.hotkeys);
    if hk_changed && let Some(ref nhk) = new_hk_opt {
        let hk_warns = hotkeys::apply_hotkeys(&app, nhk);
        warnings.extend(hk_warns);
    }

    let updated = state.engine.update_config(|cfg| {
        cfg.destroy_webview_on_close = destroy_webview_on_close;
        cfg.start_with_windows = final_start_with_windows;
        cfg.start_minimized = start_minimized;
        cfg.hearing_safety = hearing_safety;
        if let Some(new_hk) = new_hk_opt {
            cfg.hotkeys = new_hk;
        }
    });

    if warnings.is_empty() {
        state.engine.set_warning(None);
    } else {
        state.engine.set_warning(Some(warnings.join("; ")));
    }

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

#[tauri::command]
pub async fn install_virtual_driver(
    state: State<'_, AppState>,
) -> Result<EngineSnapshot, String> {
    let engine = std::sync::Arc::clone(&state.engine);
    tauri::async_runtime::spawn_blocking(move || {
        if cfg!(feature = "ms-store") {
            if let Some((sink_id, sink_name)) =
                nada_audio::driver_installer::find_active_vbcable_render_endpoint()
            {
                engine.update_config(|cfg| {
                    cfg.virtual_sink_id = Some(sink_id.clone());
                    cfg.virtual_sink_name = Some(sink_name.clone());
                    cfg.device_priority.retain(|id| id != &sink_id);
                });
                return Ok(engine.snapshot());
            }
            return Err("Microsoft Store edition does not bundle third-party kernel drivers. Per-App Mixer, Physical Output EQ/FX, Spatial 7.1, and AI Mic Studio work natively without extra drivers.".to_string());
        }
        let (sink_id, sink_name) =
            nada_audio::driver_installer::install_vbcable_with_elevation()?;
        engine.update_config(|cfg| {
            cfg.virtual_sink_id = Some(sink_id.clone());
            cfg.virtual_sink_name = Some(sink_name.clone());
            cfg.device_priority.retain(|id| id != &sink_id);
        });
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
    mut foreground_rules: Vec<AutoSwitchRule>,
) -> GlobalConfig {
    foreground_rules.truncate(nada_core::MAX_FOREGROUND_RULES);
    for r in &mut foreground_rules {
        r.sanitize();
    }
    state.engine.update_config(|cfg| {
        cfg.resampler_quality = resampler_quality;
        cfg.foreground_autoswitch_enabled = foreground_autoswitch_enabled;
        cfg.foreground_rules = foreground_rules;
    })
}

#[tauri::command]
pub fn inspect_hrtf_file(path: String) -> Result<String, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.len() > nada_core::MAX_PATH_CHARS {
        return Err("Invalid HRTF file path".into());
    }
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err("Network UNC paths are blocked for local HRTF assets".into());
    }
    let summary = inspect_custom_hrtf_file(Path::new(trimmed), 48_000)?;
    Ok(summary.description)
}

#[tauri::command]
pub fn set_language(app: AppHandle, state: State<'_, AppState>, language: String) -> GlobalConfig {
    let updated = state.engine.update_config(|cfg| {
        cfg.language = language;
        cfg.sanitize();
    });
    crate::tray::refresh_system_tray(&app, &updated.language);
    let _ = app.emit("nada://config-updated", &updated);
    updated
}

#[tauri::command]
pub fn get_visualizer_binary(state: State<'_, AppState>) -> Response {
    Response::new(state.engine.encode_visualizer_binary())
}
