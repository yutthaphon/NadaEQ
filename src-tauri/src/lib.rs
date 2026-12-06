mod commands;
mod hotkeys;
mod tray;

use nada_audio::AudioEngine;
use nada_core::store;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

pub struct AppState {
    pub engine: Arc<AudioEngine>,
    pub should_exit: Arc<AtomicBool>,
    pub initial_tab: String,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_config = store::load_default_config();
    let args: Vec<String> = std::env::args().collect();
    let start_minimized =
        initial_config.start_minimized || args.iter().any(|a| a == "--minimized");
    let start_test_signal = args.iter().any(|a| a == "--test-signal");
    let initial_tab = if args.iter().any(|a| a == "--open-fx") {
        "fx".to_string()
    } else if let Some(pos) = args.iter().position(|a| a == "--tab") {
        args.get(pos + 1).cloned().unwrap_or_else(|| "studio".to_string())
    } else {
        "studio".to_string()
    };

    let engine = AudioEngine::start(initial_config.clone());
    if start_test_signal {
        engine.set_test_signal(true);
    }
    let should_exit = Arc::new(AtomicBool::new(false));
    let exit_flag_run = Arc::clone(&should_exit);
    let engine_run = Arc::clone(&engine);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .manage(AppState {
            engine: Arc::clone(&engine),
            should_exit: Arc::clone(&should_exit),
            initial_tab,
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_tab,
            commands::get_engine_snapshot,
            commands::get_global_config,
            commands::get_factory_presets,
            commands::set_engine_mode,
            commands::set_global_bypass,
            commands::set_device_priority,
            commands::update_device_profile,
            commands::update_app_rule,
            commands::update_master_autoeq,
            commands::commit_learned_reference,
            commands::update_mic_config,
            commands::search_headphone_catalog,
            commands::import_apo_txt,
            commands::export_apo_txt,
            commands::fit_fr_csv_to_harman,
            commands::eval_eq_response,
            commands::update_global_settings,
            commands::update_pro_audio_settings,
            commands::inspect_hrtf_file,
            commands::reset_hearing_dose,
            commands::set_visualizer_active,
            commands::set_test_signal,
            commands::install_virtual_driver,
            commands::get_visualizer_binary,
        ])
        .setup(move |app| {
            let handle = app.handle();
            tray::build_system_tray(handle)?;
            hotkeys::apply_hotkeys(handle, &initial_config.hotkeys);

            if let Some(main_win) = app.get_webview_window("main") {
                tray::attach_close_to_tray_handler(&main_win);
                if start_minimized {
                    engine.set_visualizer_active(false);
                    if initial_config.destroy_webview_on_close {
                        let _ = main_win.destroy();
                    } else {
                        let _ = main_win.hide();
                    }
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Failed to build NadaEQ Tauri application");

    // CRITICAL: Keep the Rust Audio Engine & System Tray alive when the last WebView2 window
    // is destroyed for Zero-WebView Background Mode! Only exit when `should_exit` is explicitly set.
    app.run(move |_app_handle, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !exit_flag_run.load(Ordering::Relaxed) {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => {
            engine_run.shutdown_and_restore_default();
        }
        _ => {}
    });
}
