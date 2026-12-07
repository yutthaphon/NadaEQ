use crate::AppState;
use nada_core::HotkeyConfig;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Conflict-safe global shortcut registration returning a list of any warnings for
/// shortcuts that could not be bound (`CT-M7`, `UI-M12`), and emitting `"nada://config-updated"`
/// whenever a hotkey mutates engine configuration (`UI-H3`).
pub fn apply_hotkeys(app: &AppHandle, hk: &HotkeyConfig) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut warnings = Vec::new();

    register_action(app, &hk.toggle_master_bypass, &mut warnings, |app_handle| {
        let state = app_handle.state::<AppState>();
        let updated = state.engine.update_config(|cfg| {
            cfg.global_bypass = !cfg.global_bypass;
        });
        let _ = app_handle.emit("nada://config-updated", &updated);
    });

    register_action(app, &hk.toggle_night_mode, &mut warnings, |app_handle| {
        let state = app_handle.state::<AppState>();
        let snap = state.engine.snapshot();
        if let Some(dev_id) = snap.active_primary_device_id {
            let updated = state.engine.update_config(|cfg| {
                if let Some(prof) = cfg.devices.get_mut(&dev_id) {
                    prof.comfort.night_mode_enabled = !prof.comfort.night_mode_enabled;
                }
            });
            let _ = app_handle.emit("nada://config-updated", &updated);
        }
    });

    register_action(app, &hk.toggle_autoeq, &mut warnings, |app_handle| {
        let state = app_handle.state::<AppState>();
        let updated = state.engine.update_config(|cfg| {
            cfg.master_autoeq.enabled = !cfg.master_autoeq.enabled;
        });
        let _ = app_handle.emit("nada://config-updated", &updated);
    });

    register_action(app, &hk.cycle_priority_device, &mut warnings, |app_handle| {
        let state = app_handle.state::<AppState>();
        let updated = state.engine.cycle_priority_device();
        let _ = app_handle.emit("nada://config-updated", &updated);
    });

    warnings
}

fn register_action<F>(app: &AppHandle, shortcut: &str, warnings: &mut Vec<String>, action: F)
where
    F: Fn(&AppHandle) + Send + Sync + 'static,
{
    let trimmed = shortcut.trim();
    if trimmed.is_empty() {
        return;
    }
    let res = app
        .global_shortcut()
        .on_shortcut(trimmed, move |app_handle, _sc, event| {
            if event.state == ShortcutState::Pressed {
                action(app_handle);
            }
        });
    if let Err(e) = res {
        let msg = format!("Hotkey '{trimmed}' could not be registered: {e}");
        log::warn!("{msg}");
        warnings.push(msg);
    }
}
