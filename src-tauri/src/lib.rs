mod commands;
mod hotkeys;
mod tray;

use nada_audio::AudioEngine;
use nada_core::store;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::Manager;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_QUOTA, SetEvent, SetProcessWorkingSetSize, WaitForSingleObject,
};
use windows::core::PCWSTR;

/// Chromium WebView2 memory & GPU diet flags applied to both initial window (`tauri.conf.json`)
/// and recreated Zero-WebView Tray windows (`tray::ensure_main_window`):
/// - `--disable-accelerated-2d-canvas` eliminates Skia's ~256 MB GPU 2D Canvas cache and high GPU load.
/// - Disables unused Edge mini-menus, PDF UI, SmartScreen, Translate, SpareRenderer, BFCache, MediaRouter,
///   and WebView2's own AudioService (all audio runs in pure Rust).
pub const WEBVIEW_DIET_ARGS: &str = "--disable-accelerated-2d-canvas --disable-gpu-shader-disk-cache --renderer-process-limit=1 --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,TranslateUI,SpareRendererForSitePerProcess,BackForwardCache,MediaRouter,AudioServiceOutOfProcess,OptimizationHints --disable-extensions --disable-component-update --disable-background-networking --no-pings";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct SingleInstanceGuard {
    mutex: HANDLE,
    show_event: HANDLE,
}

impl SingleInstanceGuard {
    /// Acquires a per-session Win32 mutex (`Local\NadaEqSingleInstance`).
    /// Returns `None` if another instance is already running (signaling it to open/focus its
    /// Studio window unless this second launch passed `--minimized`).
    fn acquire_or_signal_existing(is_minimized: bool) -> Option<Self> {
        let ev_name = to_wide_null(r"Local\NadaEqShowMainEvent");
        let mtx_name = to_wide_null(r"Local\NadaEqSingleInstance");
        unsafe {
            let show_event = CreateEventW(None, false, false, PCWSTR(ev_name.as_ptr())).ok()?;
            let mutex = match CreateMutexW(None, false, PCWSTR(mtx_name.as_ptr())) {
                Ok(h) => h,
                Err(_) => {
                    let _ = CloseHandle(show_event);
                    return None;
                }
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if !is_minimized {
                    let _ = SetEvent(show_event);
                }
                let _ = CloseHandle(mutex);
                let _ = CloseHandle(show_event);
                return None;
            }
            Some(Self { mutex, show_event })
        }
    }

    fn show_event_addr(&self) -> usize {
        self.show_event.0 as usize
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.show_event.is_invalid() {
                let _ = CloseHandle(self.show_event);
            }
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

/// One-shot background working-set trim for `nada-eq.exe` and its descendant `msedgewebview2.exe`
/// processes to reclaim cold one-time Chromium startup/font/ICU pages without impacting active DSP.
pub fn schedule_working_set_trim(delay_ms: u64) {
    let _ = std::thread::Builder::new()
        .name("nada-ws-trim".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(delay_ms));
            trim_process_tree_working_set();
        });
}

fn trim_process_tree_working_set() {
    let self_pid = std::process::id();
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);

        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut children_by_parent: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul_pos = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul_pos]).to_ascii_lowercase();
                children_by_parent
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push((entry.th32ProcessID, exe));

                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);

        // BFS from `self_pid` to find our `msedgewebview2.exe` manager + renderer/gpu/utility children
        let mut queue = vec![self_pid];
        let mut visited = HashSet::new();
        visited.insert(self_pid);
        let mut targets = Vec::new();

        while let Some(parent_pid) = queue.pop() {
            if let Some(kids) = children_by_parent.get(&parent_pid) {
                for (pid, exe) in kids {
                    if visited.insert(*pid) && exe == "msedgewebview2.exe" {
                        targets.push(*pid);
                        queue.push(*pid);
                    }
                }
            }
        }

        for pid in targets {
            if let Ok(proc_h) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = SetProcessWorkingSetSize(proc_h, usize::MAX, usize::MAX);
                let _ = CloseHandle(proc_h);
            }
        }
    }
}

pub struct AppState {
    pub engine: Arc<AudioEngine>,
    pub should_exit: Arc<AtomicBool>,
    pub initial_tab: String,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_config = store::load_default_config();
    let args: Vec<String> = std::env::args().collect();
    let explicit_minimized = args.iter().any(|a| a == "--minimized");
    let explicit_open = args
        .iter()
        .any(|a| a == "--show" || a == "--open-fx" || a == "--tab" || a == "--test-signal");
    let start_minimized = !explicit_open && (initial_config.start_minimized || explicit_minimized);

    let Some(single_instance_guard) =
        SingleInstanceGuard::acquire_or_signal_existing(explicit_minimized)
    else {
        return;
    };
    let show_event_addr = single_instance_guard.show_event_addr();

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
    let exit_flag_ipc = Arc::clone(&should_exit);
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
            commands::get_app_about_info,
            commands::open_external_url,
            commands::get_engine_snapshot,
            commands::get_engine_snapshot_delta,
            commands::get_global_config,
            commands::get_factory_presets,
            commands::set_engine_mode,
            commands::set_global_bypass,
            commands::set_system_master_volume,
            commands::set_system_master_mute,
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
            commands::set_rta_active,
            commands::set_test_signal,
            commands::install_virtual_driver,
            commands::get_visualizer_binary,
            commands::minimize_to_tray,
        ])
        .setup(move |app| {
            let handle = app.handle();
            tray::build_system_tray(handle)?;
            hotkeys::apply_hotkeys(handle, &initial_config.hotkeys);

            let wake_handle = handle.clone();
            let _ = std::thread::Builder::new()
                .name("nada-single-instance".into())
                .spawn(move || {
                    let ev = HANDLE(show_event_addr as *mut std::ffi::c_void);
                    while !exit_flag_ipc.load(Ordering::Relaxed) {
                        let wait = unsafe { WaitForSingleObject(ev, 400) };
                        if wait == WAIT_OBJECT_0 {
                            let h = wake_handle.clone();
                            let _ = wake_handle.run_on_main_thread(move || {
                                tray::ensure_main_window(&h);
                            });
                        }
                    }
                });

            if let Some(main_win) = app.get_webview_window("main") {
                tray::attach_close_to_tray_handler(&main_win);
                if start_minimized {
                    engine.set_visualizer_active(false);
                    engine.set_rta_active(false);
                    if initial_config.destroy_webview_on_close {
                        let _ = main_win.destroy();
                    } else {
                        let _ = main_win.hide();
                    }
                    schedule_working_set_trim(350);
                } else {
                    schedule_working_set_trim(2500);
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
    drop(single_instance_guard);
}
