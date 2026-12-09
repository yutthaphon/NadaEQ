use crate::AppState;
use nada_core::{AbSlot, store};
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

pub fn attach_close_to_tray_handler(window: &WebviewWindow) {
    let win_clone = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            let state = win_clone.app_handle().state::<AppState>();
            if state.should_exit.load(Ordering::Relaxed) {
                return;
            }
            api.prevent_close();
            state.engine.set_visualizer_active(false);
            state.engine.set_rta_active(false);
            if state.engine.config().destroy_webview_on_close {
                let _ = win_clone.destroy();
            } else {
                let _ = win_clone.hide();
            }
            crate::schedule_working_set_trim(350);
        }
    });
}

pub fn build_main_window(app: &AppHandle, visible: bool) -> Option<WebviewWindow> {
    let win_res = if let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main")
        && let Ok(builder) = WebviewWindowBuilder::from_config(app, cfg)
    {
        builder.visible(visible).build()
    } else {
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title(crate::MAIN_WINDOW_TITLE)
            .inner_size(crate::MAIN_WINDOW_WIDTH, crate::MAIN_WINDOW_HEIGHT)
            .min_inner_size(crate::MAIN_WINDOW_MIN_WIDTH, crate::MAIN_WINDOW_MIN_HEIGHT)
            .additional_browser_args(crate::WEBVIEW_DIET_ARGS)
            .center()
            .visible(visible)
            .build()
    };

    if let Ok(win) = win_res {
        attach_close_to_tray_handler(&win);
        if visible {
            let _ = win.set_focus();
        }
        return Some(win);
    }
    None
}

pub fn ensure_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.engine.set_visualizer_active(true);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return;
    }

    if build_main_window(app, true).is_some() {
        crate::schedule_working_set_trim(2500);
    }
}

pub fn build_system_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Open NadaEQ Studio", true, None::<&str>)?;
    let bypass_item = MenuItem::with_id(
        app,
        "toggle_bypass",
        "Toggle Global EQ Bypass",
        true,
        None::<&str>,
    )?;
    let cycle_dev_item = MenuItem::with_id(
        app,
        "cycle_device",
        "Cycle Priority Output Device",
        true,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let p_flat = MenuItem::with_id(app, "preset_flat", "Preset: Flat", true, None::<&str>)?;
    let p_harman = MenuItem::with_id(
        app,
        "preset_harman",
        "Preset: Music Harman",
        true,
        None::<&str>,
    )?;
    let p_fps = MenuItem::with_id(
        app,
        "preset_fps",
        "Preset: FPS Footsteps",
        true,
        None::<&str>,
    )?;
    let p_night = MenuItem::with_id(
        app,
        "preset_night",
        "Preset: Late Night",
        true,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(
        app,
        "safe_quit",
        "Safe Quit (Restore Default Audio)",
        true,
        None::<&str>,
    )?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &bypass_item,
            &cycle_dev_item,
            &sep1,
            &p_flat,
            &p_harman,
            &p_fps,
            &p_night,
            &sep2,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("NadaEQ — Real-Time Audio Studio (Rust Engine Running)")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => ensure_main_window(app),
            "toggle_bypass" => {
                let st = app.state::<AppState>();
                let updated = st
                    .engine
                    .update_config(|c| c.global_bypass = !c.global_bypass);
                let _ = app.emit("nada://config-updated", &updated);
            }
            "cycle_device" => {
                let st = app.state::<AppState>();
                let updated = st.engine.cycle_priority_device();
                let _ = app.emit("nada://config-updated", &updated);
            }
            "preset_flat" => apply_quick_preset(app, "Flat"),
            "preset_harman" => apply_quick_preset(app, "Music Harman"),
            "preset_fps" => apply_quick_preset(app, "FPS Footsteps"),
            "preset_night" => apply_quick_preset(app, "Late Night"),
            "safe_quit" => {
                let st = app.state::<AppState>();
                st.should_exit.store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                ensure_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let _ = builder.build(app)?;
    Ok(())
}

fn apply_quick_preset(app: &AppHandle, preset_name: &str) {
    let presets = store::factory_presets();
    let Some(found) = presets.into_iter().find(|p| p.name == preset_name) else {
        return;
    };
    let st = app.state::<AppState>();
    let snap = st.engine.snapshot();
    if let Some(dev_id) = snap.active_primary_device_id {
        let updated = st.engine.update_config(|cfg| {
            if let Some(prof) = cfg.devices.get_mut(&dev_id) {
                match prof.active_slot {
                    AbSlot::A => prof.master_eq_a = found.clone(),
                    AbSlot::B => prof.master_eq_b = found.clone(),
                }
            }
        });
        let _ = app.emit("nada://config-updated", &updated);
    }
}
