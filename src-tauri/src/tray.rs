use crate::AppState;
use nada_core::{AbSlot, store};
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub const TRAY_ID: &str = "nada-tray";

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
    let lang_pref = app.state::<AppState>().engine.config().language;
    let locale = crate::i18n::for_preference(&lang_pref);

    let win_res = if let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main")
        && let Ok(builder) = WebviewWindowBuilder::from_config(app, cfg)
    {
        builder.visible(visible).build()
    } else {
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title(&locale.meta.window_title)
            .inner_size(crate::MAIN_WINDOW_WIDTH, crate::MAIN_WINDOW_HEIGHT)
            .min_inner_size(crate::MAIN_WINDOW_MIN_WIDTH, crate::MAIN_WINDOW_MIN_HEIGHT)
            .additional_browser_args(crate::WEBVIEW_DIET_ARGS)
            .center()
            .visible(visible)
            .build()
    };

    if let Ok(win) = win_res {
        let _ = win.set_title(&locale.meta.window_title);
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

fn build_tray_menu(app: &AppHandle, lang_pref: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let locale = crate::i18n::for_preference(lang_pref);

    let open_item = MenuItem::with_id(app, "open", &locale.tray.open_studio, true, None::<&str>)?;
    let bypass_item = MenuItem::with_id(
        app,
        "toggle_bypass",
        &locale.tray.toggle_bypass,
        true,
        None::<&str>,
    )?;
    let cycle_dev_item = MenuItem::with_id(
        app,
        "cycle_device",
        &locale.tray.cycle_device,
        true,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let p_flat = MenuItem::with_id(
        app,
        "preset_flat",
        &locale.tray.preset_flat,
        true,
        None::<&str>,
    )?;
    let p_harman = MenuItem::with_id(
        app,
        "preset_harman",
        &locale.tray.preset_harman,
        true,
        None::<&str>,
    )?;
    let p_fps = MenuItem::with_id(
        app,
        "preset_fps",
        &locale.tray.preset_fps,
        true,
        None::<&str>,
    )?;
    let p_night = MenuItem::with_id(
        app,
        "preset_night",
        &locale.tray.preset_night,
        true,
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let switch_lang_item = MenuItem::with_id(
        app,
        "switch_language",
        &locale.tray.switch_language,
        true,
        None::<&str>,
    )?;
    #[cfg(not(feature = "ms-store"))]
    let check_updates_item = MenuItem::with_id(
        app,
        "check_updates",
        &locale.tray.check_updates,
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(
        app,
        "safe_quit",
        &locale.tray.safe_quit,
        true,
        None::<&str>,
    )?;

    #[cfg(not(feature = "ms-store"))]
    return Menu::with_items(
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
            &switch_lang_item,
            &check_updates_item,
            &quit_item,
        ],
    );
    #[cfg(feature = "ms-store")]
    Menu::with_items(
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
            &switch_lang_item,
            &quit_item,
        ],
    )
}

pub fn refresh_system_tray(app: &AppHandle, lang_pref: &str) {
    let locale = crate::i18n::for_preference(lang_pref);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = build_tray_menu(app, lang_pref) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(&locale.tray.tooltip));
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(&locale.meta.window_title);
    }
}

pub fn build_system_tray(app: &AppHandle, lang_pref: &str) -> tauri::Result<()> {
    let locale = crate::i18n::for_preference(lang_pref);
    let menu = build_tray_menu(app, lang_pref)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(&locale.tray.tooltip)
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
            "switch_language" => {
                let st = app.state::<AppState>();
                let updated = st.engine.update_config(|c| {
                    c.language = crate::i18n::next_language_code(&c.language).to_string();
                });
                refresh_system_tray(app, &updated.language);
                let _ = app.emit("nada://config-updated", &updated);
            }
            "check_updates" if !cfg!(feature = "ms-store") => {
                let st = app.state::<AppState>();
                *st.pending_tab.lock() = Some("about".to_string());
                ensure_main_window(app);
                let _ = app.emit("nada://switch-tab", "about");
                let app_clone = app.clone();
                let cache_clone = std::sync::Arc::clone(&st.update_cache);
                let _ = std::thread::Builder::new()
                    .name("nada-tray-update-check".into())
                    .spawn(move || {
                        let res = crate::updater::fetch_latest_github_release();
                        *cache_clone.lock() = Some(res.clone());
                        let _ = app_clone.emit("nada://update-status", &res);
                    });
            }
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
