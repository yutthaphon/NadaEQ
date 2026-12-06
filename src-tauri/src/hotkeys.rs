use crate::AppState;
use nada_core::HotkeyConfig;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Conflict-safe global shortcut registration (logs warnings rather than panicking
/// if another desktop app already owns a hotkey).
pub fn apply_hotkeys(app: &AppHandle, hk: &HotkeyConfig) {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    register_action(app, &hk.toggle_master_bypass, |app_handle| {
        let state = app_handle.state::<AppState>();
        state.engine.update_config(|cfg| {
            cfg.global_bypass = !cfg.global_bypass;
        });
    });

    register_action(app, &hk.toggle_night_mode, |app_handle| {
        let state = app_handle.state::<AppState>();
        let snap = state.engine.snapshot();
        if let Some(dev_id) = snap.active_primary_device_id {
            state.engine.update_config(|cfg| {
                if let Some(prof) = cfg.devices.get_mut(&dev_id) {
                    prof.comfort.night_mode_enabled = !prof.comfort.night_mode_enabled;
                }
            });
        }
    });

    register_action(app, &hk.toggle_autoeq, |app_handle| {
        let state = app_handle.state::<AppState>();
        state.engine.update_config(|cfg| {
            cfg.master_autoeq.enabled = !cfg.master_autoeq.enabled;
        });
    });

    register_action(app, &hk.cycle_priority_device, |app_handle| {
        let state = app_handle.state::<AppState>();
        let _ = state.engine.cycle_priority_device();
    });
}

fn register_action<F>(app: &AppHandle, shortcut: &str, action: F)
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
        log::warn!("Global hotkey '{trimmed}' skipped (conflict or invalid): {e}");
    }
}
