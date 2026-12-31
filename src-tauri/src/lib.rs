pub mod autostart;
mod commands;
mod hotkeys;
pub mod i18n;
mod tray;
pub mod updater;

use nada_audio::AudioEngine;
use nada_core::store;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcess, OpenEventW, OpenMutexW,
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, SYNCHRONIZATION_ACCESS_RIGHTS,
    SetEvent, SetProcessWorkingSetSize, WaitForMultipleObjects,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
};
use windows::core::PCWSTR;

pub const MAIN_WINDOW_TITLE: &str = "NadaEQ — Real-Time Audio Studio & Per-App Router";
pub const MAIN_WINDOW_WIDTH: f64 = 1220.0;
pub const MAIN_WINDOW_HEIGHT: f64 = 760.0;
pub const MAIN_WINDOW_MIN_WIDTH: f64 = 860.0;
pub const MAIN_WINDOW_MIN_HEIGHT: f64 = 600.0;

/// Chromium WebView2 memory & GPU diet flags (SmartScreen & security updates remain enabled, `CT-L5`).
pub const WEBVIEW_DIET_ARGS: &str = "--disable-accelerated-2d-canvas --disable-gpu-shader-disk-cache --renderer-process-limit=1 --disable-features=msWebOOUI,msPdfOOUI,TranslateUI,SpareRendererForSitePerProcess,BackForwardCache,MediaRouter,AudioServiceOutOfProcess,OptimizationHints --disable-extensions --disable-background-networking --no-pings";

const SINGLE_INSTANCE_MUTEX: &str = r"Local\NadaEqSingleInstance";
const SHOW_MAIN_EVENT: &str = r"Local\NadaEqShowMainEvent";
const QUIT_EVENT: &str = r"Local\NadaEqQuitEvent";

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LaunchIntent {
    tab: Option<String>,
    test_signal: Option<bool>,
}

fn launch_intent_path() -> std::path::PathBuf {
    store::config_dir().join("launch_intent.json")
}

/// Signal any running NadaEQ instance to perform a clean graceful shutdown (restoring Windows
/// default playback via the 3-role watchdog) and wait up to 4 seconds for it to exit (`CT-H5`).
pub fn request_graceful_quit_existing() {
    let quit_w = to_wide_null(QUIT_EVENT);
    let mtx_w = to_wide_null(SINGLE_INSTANCE_MUTEX);
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(quit_w.as_ptr())) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        } else {
            return;
        }

        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            match OpenMutexW(
                SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
                false,
                PCWSTR(mtx_w.as_ptr()),
            ) {
                Ok(h) => {
                    let _ = CloseHandle(h);
                    thread::sleep(Duration::from_millis(60));
                }
                Err(_) => break,
            }
        }
    }
}

struct SingleInstanceGuard {
    mutex: HANDLE,
    show_event: HANDLE,
    quit_event: HANDLE,
    watcher: Option<JoinHandle<()>>,
}

enum InstanceAcquire {
    Primary(SingleInstanceGuard),
    SecondarySignaled,
    Failed(String),
}

impl SingleInstanceGuard {
    fn acquire_or_signal_existing(
        is_minimized: bool,
        intent: Option<&LaunchIntent>,
    ) -> InstanceAcquire {
        let show_w = to_wide_null(SHOW_MAIN_EVENT);
        let quit_w = to_wide_null(QUIT_EVENT);
        let mtx_w = to_wide_null(SINGLE_INSTANCE_MUTEX);
        unsafe {
            let show_event = match CreateEventW(None, false, false, PCWSTR(show_w.as_ptr())) {
                Ok(h) => h,
                Err(e) => return InstanceAcquire::Failed(format!("CreateEventW(show): {e}")),
            };
            let quit_event = match CreateEventW(None, false, false, PCWSTR(quit_w.as_ptr())) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseHandle(show_event);
                    return InstanceAcquire::Failed(format!("CreateEventW(quit): {e}"));
                }
            };
            let mutex = match CreateMutexW(None, false, PCWSTR(mtx_w.as_ptr())) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseHandle(quit_event);
                    let _ = CloseHandle(show_event);
                    return InstanceAcquire::Failed(format!("CreateMutexW: {e}"));
                }
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Some(li) = intent
                    && let Ok(bytes) = serde_json::to_vec(li)
                {
                    let _ = store::atomic_write_bytes(&launch_intent_path(), &bytes);
                }
                if !is_minimized {
                    let _ = SetEvent(show_event);
                }
                let _ = CloseHandle(mutex);
                let _ = CloseHandle(quit_event);
                let _ = CloseHandle(show_event);
                return InstanceAcquire::SecondarySignaled;
            }
            InstanceAcquire::Primary(Self {
                mutex,
                show_event,
                quit_event,
                watcher: None,
            })
        }
    }

    fn show_event_addr(&self) -> usize {
        self.show_event.0 as usize
    }

    fn quit_event_addr(&self) -> usize {
        self.quit_event.0 as usize
    }

    fn set_watcher(&mut self, handle: JoinHandle<()>) {
        self.watcher = Some(handle);
    }

    fn shutdown(&mut self, exit_flag: &AtomicBool) {
        exit_flag.store(true, Ordering::SeqCst);
        unsafe {
            if !self.quit_event.is_invalid() {
                let _ = SetEvent(self.quit_event);
            }
        }
        if let Some(j) = self.watcher.take() {
            let _ = j.join();
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Some(j) = self.watcher.take() {
            let _ = j.join();
        }
        unsafe {
            if !self.quit_event.is_invalid() {
                let _ = CloseHandle(self.quit_event);
            }
            if !self.show_event.is_invalid() {
                let _ = CloseHandle(self.show_event);
            }
            if !self.mutex.is_invalid() {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

// Global engine pointer used ONLY by the hidden `WM_ENDSESSION` message loop thread (`ENG-M7`).
static END_SESSION_ENGINE: parking_lot::Mutex<Option<Arc<AudioEngine>>> =
    parking_lot::Mutex::new(None);
static END_SESSION_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn end_session_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0
                && let Some(eng) = END_SESSION_ENGINE.lock().as_ref().cloned()
            {
                eng.shutdown_and_restore_default();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn spawn_endsession_watcher(engine: Arc<AudioEngine>) -> Option<JoinHandle<()>> {
    *END_SESSION_ENGINE.lock() = Some(engine);
    thread::Builder::new()
        .name("nada-endsession".into())
        .spawn(move || unsafe {
            let class_name = to_wide_null("NadaEqEndSessionWatcher");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(end_session_wnd_proc),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide_null("NadaEQ Session Guard");
            if let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            ) {
                END_SESSION_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                END_SESSION_HWND.store(0, Ordering::SeqCst);
            }
            *END_SESSION_ENGINE.lock() = None;
        })
        .ok()
}

fn stop_endsession_watcher(handle: Option<JoinHandle<()>>) {
    let raw = END_SESSION_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(raw as *mut std::ffi::c_void)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    if let Some(j) = handle {
        let _ = j.join();
    }
}

pub fn schedule_working_set_trim(delay_ms: u64) {
    let _ = thread::Builder::new()
        .name("nada-ws-trim".into())
        .spawn(move || {
            thread::sleep(Duration::from_millis(delay_ms));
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
                let exe =
                    String::from_utf16_lossy(&entry.szExeFile[..nul_pos]).to_ascii_lowercase();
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
    pub pending_tab: parking_lot::Mutex<Option<String>>,
    pub update_cache: Arc<parking_lot::Mutex<Option<updater::UpdateCheckResult>>>,
}

/// Synchronize Windows Startup (`HKCU\...\Run\NadaEQ`) with `%APPDATA%\NadaEQ\config.json`
/// without launching the audio engine or GUI (used by NSIS `POSTINSTALL` after upgrades).
pub fn sync_autostart_cli() -> Result<(), String> {
    let mut outcome = store::load_default_config_with_recovery();
    let rec = autostart::reconcile_on_startup(&mut outcome.config);
    if rec.config_changed {
        let _ = store::save_default_config(&outcome.config);
    }
    if let Some(warn) = rec.warning {
        return Err(warn);
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Normalize process working directory when launched by Windows Explorer (`HKCU\...\Run` starts in System32).
    #[cfg(not(debug_assertions))]
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let _ = std::env::set_current_dir(dir);
    }

    let load_outcome = store::load_default_config_with_recovery();
    let mut initial_config = load_outcome.config;
    let mut initial_warning = load_outcome.warning;

    let args: Vec<String> = std::env::args().collect();
    let is_autostart = args.iter().any(|a| a == autostart::AUTOSTART_ARG);
    let explicit_minimized = args.iter().any(|a| a == "--minimized");
    let explicit_open = args
        .iter()
        .any(|a| a == "--show" || a == "--open-fx" || a == "--tab" || a == "--test-signal");

    let start_test_signal = args.iter().any(|a| a == "--test-signal");
    let requested_tab = if args.iter().any(|a| a == "--open-fx") {
        Some("fx".to_string())
    } else {
        args.iter().position(|a| a == "--tab").map(|pos| {
            args.get(pos + 1)
                .cloned()
                .unwrap_or_else(|| "studio".to_string())
        })
    };

    let intent = if requested_tab.is_some() || start_test_signal {
        Some(LaunchIntent {
            tab: requested_tab.clone(),
            test_signal: if start_test_signal { Some(true) } else { None },
        })
    } else {
        None
    };

    let suppress_show_existing =
        explicit_minimized || (is_autostart && initial_config.start_minimized);
    let mut single_instance_guard = match SingleInstanceGuard::acquire_or_signal_existing(
        suppress_show_existing,
        intent.as_ref(),
    ) {
        InstanceAcquire::Primary(guard) => Some(guard),
        InstanceAcquire::SecondarySignaled => return,
        InstanceAcquire::Failed(err) => {
            log::warn!("Single-instance guard warning ({err}); continuing startup");
            None
        }
    };

    // Self-heal missing/stale Windows Startup registry entry after NSIS upgrades or relocations,
    // and reflect explicit Windows Task Manager disable state back into config (`CT-M6`).
    let autostart_rec = autostart::reconcile_on_startup(&mut initial_config);
    if autostart_rec.config_changed {
        let _ = store::save_default_config(&initial_config);
    }
    initial_warning = match (initial_warning, autostart_rec.warning) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    };

    let start_minimized = !explicit_open && (initial_config.start_minimized || explicit_minimized);

    let initial_tab = requested_tab.unwrap_or_else(|| "studio".to_string());

    let engine = AudioEngine::start_with_warning(initial_config.clone(), initial_warning);
    if start_test_signal {
        engine.set_test_signal(true);
    }
    let endsession_handle = spawn_endsession_watcher(Arc::clone(&engine));

    let should_exit = Arc::new(AtomicBool::new(false));
    let exit_flag_run = Arc::clone(&should_exit);
    let exit_flag_ipc = Arc::clone(&should_exit);
    let exit_flag_cleanup = Arc::clone(&should_exit);
    let engine_run = Arc::clone(&engine);

    let show_quit_addrs = single_instance_guard
        .as_ref()
        .map(|g| (g.show_event_addr(), g.quit_event_addr()));
    let watcher_slot: Arc<parking_lot::Mutex<Option<JoinHandle<()>>>> =
        Arc::new(parking_lot::Mutex::new(None));
    let watcher_slot_setup = Arc::clone(&watcher_slot);

    let update_cache: Arc<parking_lot::Mutex<Option<updater::UpdateCheckResult>>> =
        Arc::new(parking_lot::Mutex::new(None));
    let update_cache_setup = Arc::clone(&update_cache);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState {
            engine: Arc::clone(&engine),
            should_exit: Arc::clone(&should_exit),
            initial_tab,
            pending_tab: parking_lot::Mutex::new(None),
            update_cache,
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_tab,
            commands::get_app_about_info,
            commands::open_external_url,
            commands::get_update_status,
            commands::check_for_updates,
            commands::set_update_preferences,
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
            commands::set_language,
            commands::get_visualizer_binary,
            commands::minimize_to_tray,
        ])
        .setup(move |app| {
            let handle = app.handle();
            tray::build_system_tray(handle, &initial_config.language)?;
            let hk_warnings = hotkeys::apply_hotkeys(handle, &initial_config.hotkeys);
            if !hk_warnings.is_empty() {
                engine.set_warning(Some(hk_warnings.join("; ")));
            }

            if let Some((show_addr, quit_addr)) = show_quit_addrs {
                let wake_handle = handle.clone();
                if let Ok(jh) = thread::Builder::new()
                    .name("nada-single-instance".into())
                    .spawn(move || {
                        let events = [
                            HANDLE(show_addr as *mut std::ffi::c_void),
                            HANDLE(quit_addr as *mut std::ffi::c_void),
                        ];
                        while !exit_flag_ipc.load(Ordering::Relaxed) {
                            let wait = unsafe { WaitForMultipleObjects(&events, false, 400) };
                            if wait == WAIT_OBJECT_0 {
                                let intent_p = launch_intent_path();
                                let parsed_intent = std::fs::read_to_string(&intent_p)
                                    .ok()
                                    .and_then(|s| serde_json::from_str::<LaunchIntent>(&s).ok());
                                let _ = std::fs::remove_file(&intent_p);

                                let h = wake_handle.clone();
                                let _ = wake_handle.run_on_main_thread(move || {
                                    if let Some(li) = parsed_intent {
                                        if let Some(ts) = li.test_signal {
                                            h.state::<AppState>().engine.set_test_signal(ts);
                                        }
                                        if let Some(tab) = li.tab {
                                            let _ = h.emit("nada://switch-tab", tab);
                                        }
                                    }
                                    tray::ensure_main_window(&h);
                                });
                            } else if wait.0 == WAIT_OBJECT_0.0 + 1 {
                                exit_flag_ipc.store(true, Ordering::SeqCst);
                                let h = wake_handle.clone();
                                let _ = wake_handle.run_on_main_thread(move || {
                                    h.exit(0);
                                });
                                break;
                            }
                        }
                    })
                {
                    *watcher_slot_setup.lock() = Some(jh);
                }
            }

            if start_minimized {
                engine.set_visualizer_active(false);
                engine.set_rta_active(false);
                if !initial_config.destroy_webview_on_close {
                    let _ = tray::build_main_window(handle, false);
                }
                schedule_working_set_trim(350);
            } else {
                tray::ensure_main_window(handle);
            }

            if !cfg!(feature = "ms-store") && initial_config.auto_check_updates {
                let upd_handle = handle.clone();
                let upd_cache = Arc::clone(&update_cache_setup);
                let _ = thread::Builder::new()
                    .name("nada-update-checker".into())
                    .spawn(move || {
                        thread::sleep(Duration::from_secs(3));
                        let res = updater::fetch_latest_github_release();
                        *upd_cache.lock() = Some(res.clone());
                        let _ = upd_handle.emit("nada://update-status", &res);
                    });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Failed to build NadaEQ Tauri application");

    if let (Some(guard), Some(jh)) = (single_instance_guard.as_mut(), watcher_slot.lock().take()) {
        guard.set_watcher(jh);
    }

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

    if let Some(mut guard) = single_instance_guard {
        guard.shutdown(&exit_flag_cleanup);
    }
    stop_endsession_watcher(endsession_handle);
}
