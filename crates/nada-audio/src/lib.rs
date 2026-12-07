pub mod device_router;
pub mod driver_installer;
pub mod foreground_watcher;
pub mod loopback_capture;
pub mod policy_config;
pub mod resampler_mixer;
pub mod session_manager;
pub mod system_volume;
pub mod watchdog;

use device_router::{
    DiscoveredDevice, build_live_device_list, enumerate_wasapi_devices, resolve_app_output,
    resolve_primary_and_mirrors, sync_discovered_into_config,
};
use loopback_capture::{
    CaptureStreamWorker, INTERNAL_SAMPLE_RATE, MicStudioWorker, OutputRenderWorker,
};
use nada_core::{
    AppRule, AutoEqRealtimeConfig, DeviceProfile, EngineMode, EngineSnapshot, GlobalConfig,
    LiveAppSession, MicChainConfig, store,
};
use nada_dsp::{DeviceMasterPipeline, RealtimeAnalyzer, TelemetrySnapshot, UnmaskingBus};
use parking_lot::{Mutex, RwLock};
use session_manager::{FastMeterPoller, SessionScanner};
use system_volume::{
    RenderVolTarget, SharedSystemVolume, SyncRoutingInfo, SystemVolumePoller,
    copy_endpoint_volume_current_thread, copy_endpoint_volume_mta, read_endpoint_volume_mta,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wasapi::{DeviceEnumerator, DeviceEventCallbacks, Direction};
use watchdog::{SafeExitWatchdog, is_forbidden_output_device};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::core::PCWSTR;

type AppMeterList = Vec<(u32, f32, f32, f32)>;

/// Windows 10/11 High-Resolution Waitable Timer (0.5–3 ms precision, completely immune to
/// Windows' default 15.625 ms `thread::sleep` tick granularity without raising system battery drain).
struct HighResTimer {
    handle: Option<HANDLE>,
}

impl HighResTimer {
    fn new() -> Self {
        let handle = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .ok()
        };
        Self { handle }
    }

    fn sleep_ms(&self, ms: f32) {
        if let Some(h) = self.handle {
            let due_100ns = -((ms * 10_000.0).round() as i64).max(5_000);
            let ok = unsafe { SetWaitableTimer(h, &due_100ns, 0, None, None, false).is_ok() };
            if ok {
                unsafe {
                    let _ = WaitForSingleObject(h, (ms.ceil() as u32).saturating_add(15));
                }
                return;
            }
        }
        thread::sleep(Duration::from_micros((ms * 1000.0) as u64));
    }
}

impl Drop for HighResTimer {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

/// Shared audio worker handles and pre-resolved routing metadata swapped by `nada-discovery`
/// and consumed by the 3ms lock-minimal `nada-rt-pump` thread.
struct RtAudioState {
    engine_mode: EngineMode,
    global_bypass: bool,
    primary_device_id: Option<String>,
    mirror_device_ids: Vec<String>,
    effective_preview_profile: DeviceProfile,
    effective_master_autoeq: AutoEqRealtimeConfig,
    passive_capture: Option<CaptureStreamWorker>,
    app_captures: HashMap<u32, (String, CaptureStreamWorker)>,
    /// Pre-resolved output device targets & mute-by-solo flag per active `root_pid`
    app_routing: HashMap<u32, (bool, Vec<String>)>,
    render_workers: HashMap<String, OutputRenderWorker>,
}

impl Default for RtAudioState {
    fn default() -> Self {
        Self {
            engine_mode: EngineMode::PassiveMonitor,
            global_bypass: false,
            primary_device_id: None,
            mirror_device_ids: Vec::new(),
            effective_preview_profile: DeviceProfile::new("preview", "Preview"),
            effective_master_autoeq: AutoEqRealtimeConfig::default(),
            passive_capture: None,
            app_captures: HashMap::new(),
            app_routing: HashMap::new(),
            render_workers: HashMap::new(),
        }
    }
}

/// Main coordinator managing Windows audio discovery, hot-plug priority fallback/reconnect,
/// per-app isolation, high-res 3ms real-time DSP pump, 66Hz per-app metering, mic studio,
/// safe exit watchdog, and zero-allocation binary telemetry.
pub struct AudioEngine {
    config: Arc<RwLock<GlobalConfig>>,
    snapshot: Arc<RwLock<EngineSnapshot>>,
    telemetry: Arc<RwLock<TelemetrySnapshot>>,
    app_meters: Arc<RwLock<AppMeterList>>,
    pid_root_map: Arc<RwLock<HashMap<u32, u32>>>,
    learned_reference: Arc<RwLock<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>>,
    visualizer_active: Arc<AtomicBool>,
    rta_active: Arc<AtomicBool>,
    snapshot_seq: AtomicU64,
    test_signal_enabled: Arc<AtomicBool>,
    global_bypass: Arc<AtomicBool>,
    device_dirty: Arc<AtomicBool>,
    reset_dose_flag: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    watchdog: Arc<Mutex<SafeExitWatchdog>>,
    mic_worker: Arc<Mutex<Option<MicStudioWorker>>>,
    shared_sys_vol: Arc<SharedSystemVolume>,
    rt_state: Arc<Mutex<RtAudioState>>,
    discovery_thread: Mutex<Option<JoinHandle<()>>>,
    rt_pump_thread: Mutex<Option<JoinHandle<()>>>,
    meter_thread: Mutex<Option<JoinHandle<()>>>,
    sys_vol_thread: Mutex<Option<JoinHandle<()>>>,
}

impl AudioEngine {
    pub fn start(initial_config: GlobalConfig) -> Arc<Self> {
        // Recover any orphaned virtual-sink state from a prior crash or power cut on an isolated
        // MTA worker thread so the Tauri GUI main thread stays clean STA for `OleInitialize`!
        let _ = thread::spawn(SafeExitWatchdog::recover_orphaned_state_on_startup).join();

        let (init_sys_vol, init_sys_muted) = read_endpoint_volume_mta(None).unwrap_or((1.0, false));
        let shared_sys_vol = Arc::new(SharedSystemVolume::new());
        shared_sys_vol.store_observed(init_sys_vol, init_sys_muted);

        let global_bypass = Arc::new(AtomicBool::new(initial_config.global_bypass));
        let visualizer_active = Arc::new(AtomicBool::new(true));
        let rta_active = Arc::new(AtomicBool::new(true));
        let test_signal_enabled = Arc::new(AtomicBool::new(false));
        let device_dirty = Arc::new(AtomicBool::new(true));
        let reset_dose_flag = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let mic_cfg = initial_config.mic.clone();

        let initial_snapshot = EngineSnapshot {
            engine_mode: initial_config.engine_mode,
            virtual_sink_id: initial_config.virtual_sink_id.clone(),
            active_primary_device_id: None,
            active_primary_device_name: "Initializing...".to_string(),
            global_bypass: initial_config.global_bypass,
            watchdog_armed: false,
            devices: Vec::new(),
            capture_devices: Vec::new(),
            active_apps: Vec::new(),
            mic_vad_probability: 0.0,
            test_signal_active: false,
            foreground_exe: None,
            active_autoswitch_rule: None,
            system_volume: init_sys_vol,
            system_muted: init_sys_muted,
            status_message: "Starting NadaEQ Audio Engine...".to_string(),
        };

        let initial_rt = RtAudioState {
            engine_mode: initial_config.engine_mode,
            global_bypass: initial_config.global_bypass,
            effective_master_autoeq: initial_config.master_autoeq.clone(),
            ..RtAudioState::default()
        };

        let engine = Arc::new(Self {
            config: Arc::new(RwLock::new(initial_config)),
            snapshot: Arc::new(RwLock::new(initial_snapshot)),
            telemetry: Arc::new(RwLock::new(TelemetrySnapshot::default())),
            app_meters: Arc::new(RwLock::new(Vec::new())),
            pid_root_map: Arc::new(RwLock::new(HashMap::new())),
            learned_reference: Arc::new(RwLock::new([0.0; nada_core::AUTOEQ_RT_BAND_COUNT])),
            visualizer_active,
            rta_active,
            snapshot_seq: AtomicU64::new(1),
            test_signal_enabled,
            global_bypass,
            device_dirty,
            reset_dose_flag,
            stop_flag,
            watchdog: Arc::new(Mutex::new(SafeExitWatchdog::new())),
            mic_worker: Arc::new(Mutex::new(Some(MicStudioWorker::spawn(mic_cfg)))),
            shared_sys_vol,
            rt_state: Arc::new(Mutex::new(initial_rt)),
            discovery_thread: Mutex::new(None),
            rt_pump_thread: Mutex::new(None),
            meter_thread: Mutex::new(None),
            sys_vol_thread: Mutex::new(None),
        });

        let eng_disc = Arc::clone(&engine);
        *engine.discovery_thread.lock() = thread::Builder::new()
            .name("nada-discovery".into())
            .spawn(move || eng_disc.discovery_loop())
            .ok();

        let eng_rt = Arc::clone(&engine);
        *engine.rt_pump_thread.lock() = thread::Builder::new()
            .name("nada-rt-pump".into())
            .spawn(move || eng_rt.rt_pump_loop())
            .ok();

        let eng_meter = Arc::clone(&engine);
        *engine.meter_thread.lock() = thread::Builder::new()
            .name("nada-meter-60hz".into())
            .spawn(move || eng_meter.meter_60hz_loop())
            .ok();

        let eng_sys_vol = Arc::clone(&engine);
        *engine.sys_vol_thread.lock() = thread::Builder::new()
            .name("nada-sys-vol".into())
            .spawn(move || eng_sys_vol.sys_vol_loop())
            .ok();

        engine
    }

    pub fn config(&self) -> GlobalConfig {
        self.config.read().clone()
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.snapshot.read().clone()
    }

    pub fn snapshot_seq(&self) -> u64 {
        self.snapshot_seq.load(Ordering::Relaxed)
    }

    pub fn snapshot_if_changed(&self, last_seq: u64) -> Option<(u64, EngineSnapshot)> {
        let cur = self.snapshot_seq.load(Ordering::Relaxed);
        if cur == last_seq {
            None
        } else {
            Some((cur, self.snapshot.read().clone()))
        }
    }

    pub fn set_visualizer_active(&self, active: bool) {
        self.visualizer_active.store(active, Ordering::Relaxed);
    }

    pub fn set_rta_active(&self, active: bool) {
        self.rta_active.store(active, Ordering::Relaxed);
    }

    pub fn set_test_signal(&self, enabled: bool) -> bool {
        self.test_signal_enabled.store(enabled, Ordering::Relaxed);
        self.snapshot.write().test_signal_active = enabled;
        self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
        enabled
    }

    pub fn is_test_signal_enabled(&self) -> bool {
        self.test_signal_enabled.load(Ordering::Relaxed)
    }

    pub fn reset_hearing_dose(&self) {
        self.reset_dose_flag.store(true, Ordering::Relaxed);
    }

    pub fn commit_learned_reference(&self) -> GlobalConfig {
        let learned = *self.learned_reference.read();
        self.update_config(|cfg| {
            cfg.master_autoeq.custom_reference_db = learned;
            cfg.master_autoeq.learning_reference = false;
            cfg.master_autoeq.target_style = nada_core::TargetToneStyle::CustomReference;
        })
    }

    fn wake_sys_vol_thread(&self) {
        if let Some(ref handle) = *self.sys_vol_thread.lock() {
            handle.thread().unpark();
        }
    }

    /// Set Master System Volume (`0.0 ..= 1.0`) from UI and mirror to Windows System & physical endpoints.
    pub fn set_system_volume(&self, volume: f32) -> EngineSnapshot {
        self.shared_sys_vol.request_user_volume(volume);
        let cur_vol = self.shared_sys_vol.volume();
        let cur_muted = self.shared_sys_vol.is_muted();
        {
            let mut snap = self.snapshot.write();
            snap.system_volume = cur_vol;
            snap.system_muted = cur_muted;
        }
        self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
        self.wake_sys_vol_thread();
        self.snapshot()
    }

    /// Set Master System Mute from UI and mirror to Windows System & physical endpoints.
    pub fn set_system_mute(&self, muted: bool) -> EngineSnapshot {
        self.shared_sys_vol.request_user_mute(muted);
        let cur_vol = self.shared_sys_vol.volume();
        let cur_muted = self.shared_sys_vol.is_muted();
        {
            let mut snap = self.snapshot.write();
            snap.system_volume = cur_vol;
            snap.system_muted = cur_muted;
        }
        self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
        self.wake_sys_vol_thread();
        self.snapshot()
    }

    /// Encode latest real-time visualizer frame directly to raw Little-Endian binary bytes (zero JSON).
    pub fn encode_visualizer_binary(&self) -> Vec<u8> {
        let mut bin = {
            let snap = self.telemetry.read();
            let meters = self.app_meters.read();
            snap.encode_binary_slim(&meters, self.rta_active.load(Ordering::Relaxed))
        };
        if bin.len() >= 8 {
            let mut flags = u32::from_le_bytes(bin[4..8].try_into().unwrap_or([0; 4]));
            flags &= !((1 << 4) | (0xFFFF << 16));
            if self.shared_sys_vol.is_muted() {
                flags |= 1 << 4;
            }
            flags |= 1 << 5;
            let vol_permille =
                (self.shared_sys_vol.volume().clamp(0.0, 1.0) * 1000.0).round() as u32;
            flags |= (vol_permille & 0xFFFF) << 16;
            bin[4..8].copy_from_slice(&flags.to_le_bytes());
        }
        bin
    }

    /// Mutate global config, persist atomically, and push DSP updates immediately to RT workers.
    pub fn update_config<F: FnOnce(&mut GlobalConfig)>(&self, f: F) -> GlobalConfig {
        let updated = {
            let mut cfg = self.config.write();
            f(&mut cfg);
            self.global_bypass.store(cfg.global_bypass, Ordering::Relaxed);
            if let Some(ref mic) = *self.mic_worker.lock() {
                *mic.config.lock() = cfg.mic.clone();
            }
            cfg.clone()
        };
        // Immediately reflect EQ/FX/Binaural/Bypass updates into RT state without waiting for discovery tick
        {
            let mut rt = self.rt_state.lock();
            rt.engine_mode = updated.engine_mode;
            rt.global_bypass = updated.global_bypass;
            rt.effective_master_autoeq = updated.master_autoeq.clone();
            let p_key = rt
                .primary_device_id
                .as_deref()
                .unwrap_or("master_preview");
            if let Some(prof) = updated.devices.get(p_key) {
                rt.effective_preview_profile = prof.clone();
            }
            for (dev_id, w) in &rt.render_workers {
                if let Some(prof) = updated.devices.get(dev_id) {
                    *w.profile.lock() = prof.clone();
                }
                *w.master_autoeq.lock() = updated.master_autoeq.clone();
            }
            for (exe_key, w) in rt.app_captures.values() {
                if let Some(rule) = updated.app_rules.get(exe_key) {
                    *w.target_rule.lock() = rule.clone();
                }
            }
        }
        self.device_dirty.store(true, Ordering::Relaxed);
        let _ = store::save_default_config(&updated);
        updated
    }

    /// Switch between `PassiveMonitor` (safe default) and `ActiveVirtualSink` (full system-wide inline DSP).
    pub fn set_engine_mode(
        &self,
        mode: EngineMode,
        virtual_sink_id: Option<String>,
    ) -> Result<GlobalConfig, String> {
        if mode == EngineMode::ActiveVirtualSink {
            let sink = virtual_sink_id
                .clone()
                .or_else(|| self.config.read().virtual_sink_id.clone())
                .ok_or_else(|| "Please select a Virtual Sink device first".to_string())?;

            // Remember current physical default BEFORE switching to virtual sink
            let current_default = policy_config::get_current_default_render_id();
            let discovered = enumerate_wasapi_devices(Direction::Render);
            let cfg_snapshot = self.config.read().clone();
            let fallback_physical = current_default
                .filter(|id| !is_forbidden_output_device(id, Some(&sink), None))
                .or_else(|| {
                    resolve_primary_and_mirrors(&discovered, &cfg_snapshot).primary_device_id
                })
                .ok_or_else(|| "No active physical output device found for Safe Fallback".to_string())?;

            // Arm crash watchdog first!
            self.watchdog.lock().arm(&sink, &fallback_physical)?;

            // Seamlessly copy current physical endpoint volume/mute onto Virtual Sink before switching default
            if let Some((vol, muted)) = copy_endpoint_volume_mta(&fallback_physical, &sink) {
                self.shared_sys_vol.store_observed(vol, muted);
            }
            self.shared_sys_vol.bump_rebind_epoch();

            if let Err(e) = policy_config::set_system_default_endpoint(&sink) {
                self.watchdog.lock().disarm_and_restore();
                return Err(format!("Failed activating virtual sink: {e}"));
            }

            let updated = self.update_config(|cfg| {
                cfg.engine_mode = EngineMode::ActiveVirtualSink;
                cfg.virtual_sink_id = Some(sink.clone());
                cfg.virtual_sink_name = discovered
                    .iter()
                    .find(|d| d.device_id == sink)
                    .map(|d| d.friendly_name.clone());
                cfg.device_priority.retain(|id| id != &sink);
            });
            self.wake_sys_vol_thread();
            return Ok(updated);
        }

        // Preserve latest Virtual Sink volume/mute onto primary physical device before restoring default
        {
            let sink_opt = self.config.read().virtual_sink_id.clone();
            let prim_opt = self.rt_state.lock().primary_device_id.clone();
            if let (Some(sink), Some(phys)) = (sink_opt, prim_opt) {
                let _ = copy_endpoint_volume_mta(&sink, &phys);
            }
            self.shared_sys_vol.bump_rebind_epoch();
        }

        // Switching back to PassiveMonitor -> safely disarm watchdog & restore physical default
        self.watchdog.lock().disarm_and_restore();
        let updated = self.update_config(|cfg| {
            cfg.engine_mode = EngineMode::PassiveMonitor;
            if let Some(sink) = virtual_sink_id {
                cfg.virtual_sink_id = Some(sink);
            }
        });
        self.wake_sys_vol_thread();
        Ok(updated)
    }

    pub fn update_mic_config(&self, mic_cfg: MicChainConfig) -> GlobalConfig {
        self.update_config(|cfg| cfg.mic = mic_cfg)
    }

    /// Cycle top priority physical device (for Global Hotkey / Tray quick switch).
    pub fn cycle_priority_device(&self) -> GlobalConfig {
        let discovered = enumerate_wasapi_devices(Direction::Render);
        let active_ids: Vec<String> = discovered
            .iter()
            .filter(|d| d.is_active)
            .map(|d| d.device_id.clone())
            .collect();

        self.update_config(|cfg| {
            let sink = cfg.virtual_sink_id.as_deref();
            let active_ranked: Vec<usize> = cfg
                .device_priority
                .iter()
                .enumerate()
                .filter(|(_, id)| {
                    active_ids.contains(id) && !is_forbidden_output_device(id, sink, None)
                })
                .map(|(i, _)| i)
                .collect();
            if active_ranked.len() >= 2 {
                let first_id = cfg.device_priority.remove(active_ranked[0]);
                cfg.device_priority.push(first_id);
            }
        })
    }

    /// Cleanly stop all background threads and guarantee restoring physical default Windows audio.
    pub fn shutdown_and_restore_default(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.wake_sys_vol_thread();
        if let Some(handle) = self.sys_vol_thread.lock().take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.rt_pump_thread.lock().take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.meter_thread.lock().take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.discovery_thread.lock().take() {
            let _ = handle.join();
        }
        // Preserve latest Virtual Sink volume/mute onto primary physical device before restoring default
        {
            let cfg = self.config.read();
            let prim_opt = self.rt_state.lock().primary_device_id.clone();
            if cfg.engine_mode == EngineMode::ActiveVirtualSink
                && let (Some(sink), Some(phys)) = (&cfg.virtual_sink_id, &prim_opt)
            {
                let _ = copy_endpoint_volume_mta(sink, phys);
            }
        }
        // Drop any remaining stream workers outside locks
        {
            let mut rt = self.rt_state.lock();
            rt.passive_capture = None;
            rt.app_captures.clear();
            rt.render_workers.clear();
        }
        if let Some(mut mic) = self.mic_worker.lock().take() {
            mic.stop();
        }
        self.watchdog.lock().disarm_and_restore();
    }

    /// Dedicated Background Discovery Thread (`nada-discovery`):
    /// Handles ALL slow Windows COM device enumeration, `sysinfo` process tree resolution,
    /// foreground window auto-switch, OS volume sync, and spawning/stopping stream workers
    /// COMPLETELY OFF the real-time audio & visualizer pump thread!
    fn discovery_loop(self: Arc<Self>) {
        let _ = wasapi::initialize_mta();

        let enumerator = DeviceEnumerator::new().ok();
        let dirty_a = Arc::clone(&self.device_dirty);
        let dirty_b = Arc::clone(&self.device_dirty);
        let dirty_c = Arc::clone(&self.device_dirty);
        let dirty_d = Arc::clone(&self.device_dirty);
        let _event_reg = enumerator.as_ref().and_then(|en| {
            let mut cbs = DeviceEventCallbacks::new();
            cbs.set_device_added_callback(move |_| dirty_a.store(true, Ordering::Relaxed));
            cbs.set_device_removed_callback(move |_| dirty_b.store(true, Ordering::Relaxed));
            cbs.set_device_state_callback(move |_, _| dirty_c.store(true, Ordering::Relaxed));
            cbs.set_default_device_callback(move |_, _, _| dirty_d.store(true, Ordering::Relaxed));
            en.register_notification_callback(cbs).ok()
        });

        let mut scanner = SessionScanner::new();
        let unmasking_bus = Arc::new(UnmaskingBus::new());
        let factory_presets = store::factory_presets();

        let mut discovered_render: Vec<DiscoveredDevice> = Vec::new();
        let mut discovered_capture: Vec<DiscoveredDevice> = Vec::new();
        let mut last_device_scan = Instant::now() - Duration::from_secs(30);
        let mut last_applied_passive_default: Option<String> = None;
        let mut passive_capture_dev: Option<String> = None;
        let mut passive_capture_alive = false;
        let mut last_mode = EngineMode::PassiveMonitor;
        let mut last_foreground_exe: Option<String> = None;

        while !self.stop_flag.load(Ordering::Relaxed) {
            let now = Instant::now();

            // 1. Refresh device inventory ONLY on hot-plug callback or 15s fallback (eliminates COM jitter!)
            if self.device_dirty.swap(false, Ordering::Relaxed)
                || now.duration_since(last_device_scan) >= Duration::from_secs(15)
            {
                discovered_render = enumerate_wasapi_devices(Direction::Render);
                discovered_capture = enumerate_wasapi_devices(Direction::Capture);
                {
                    let mut cfg = self.config.write();
                    sync_discovered_into_config(&discovered_render, &mut cfg);
                    let sink_id = cfg.virtual_sink_id.as_deref();
                    let has_non_sink = discovered_render
                        .iter()
                        .any(|d| d.is_active && sink_id != Some(d.device_id.as_str()));
                    if !has_non_sink {
                        cfg.devices
                            .entry("master_preview".to_string())
                            .or_insert_with(|| {
                                DeviceProfile::new("master_preview", "Studio DSP Bus (Virtual Preview)")
                            });
                    }
                }
                last_device_scan = now;
            }

            let cfg_snap = self.config.read().clone();
            let primary_decision = resolve_primary_and_mirrors(&discovered_render, &cfg_snap);

            // 2. Scan active audio apps across ALL render endpoints (safe off-RT thread!)
            let active_procs = scanner.scan_active_processes(None);
            *self.pid_root_map.write() = scanner.build_pid_root_map();

            // 3. Query foreground window `.exe` for non-destructive Game/App Auto-Profile Switching
            if let Some(fg) = foreground_watcher::query_foreground_exe(&scanner) {
                last_foreground_exe = Some(fg);
            }
            let matched_rule = if cfg_snap.foreground_autoswitch_enabled {
                last_foreground_exe.as_deref().and_then(|fg| {
                    foreground_watcher::match_autoswitch_rule(fg, &cfg_snap.foreground_rules)
                })
            } else {
                None
            };
            let active_autoswitch_label = matched_rule.map(|r| {
                let label = if r.display_name.trim().is_empty() {
                    &r.exe_name
                } else {
                    &r.display_name
                };
                format!("Auto-Switch: {label}")
            });

            let mut all_presets = factory_presets.clone();
            all_presets.extend(cfg_snap.user_presets.iter().cloned());

            // 4. Sync Windows ISimpleAudioVolume in PassiveMonitor (or restore unity once on ActiveVirtualSink)
            if cfg_snap.engine_mode == EngineMode::PassiveMonitor {
                scanner.sync_os_session_volumes(&cfg_snap.app_rules, false);
            } else if last_mode == EngineMode::PassiveMonitor {
                scanner.sync_os_session_volumes(&cfg_snap.app_rules, true);
            }
            last_mode = cfg_snap.engine_mode;

            // 5. Build LiveAppSession list & pre-resolve per-app output routes
            let any_solo = cfg_snap.app_rules.values().any(|r| r.solo);
            let mut live_apps = Vec::with_capacity(active_procs.len());
            let mut active_pids = HashSet::new();
            let mut new_app_routing: HashMap<u32, (bool, Vec<String>)> = HashMap::new();
            let mut needed_app_spawns: Vec<(u32, String, AppRule, bool)> = Vec::new();

            // Read latest 60Hz meters snapshot to enrich EngineSnapshot peaks
            let latest_meters: HashMap<u32, f32> = self
                .app_meters
                .read()
                .iter()
                .map(|&(pid, pl, pr, _)| (pid, pl.max(pr)))
                .collect();

            for proc in active_procs {
                let key = proc.exe_name.to_ascii_lowercase();
                let rule = cfg_snap
                    .app_rules
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| AppRule::new(proc.exe_name.clone(), proc.display_name.clone()));

                let resolved = resolve_app_output(
                    &rule.output_target,
                    &discovered_render,
                    &cfg_snap,
                    &primary_decision,
                );

                let muted_by_solo = any_solo && !rule.solo;
                let mut targets = Vec::with_capacity(3);
                if let Some(ref id) = resolved.active_device_id {
                    let is_primary =
                        primary_decision.primary_device_id.as_deref() == Some(id.as_str());
                    targets.push(id.clone());
                    if is_primary {
                        targets.extend(primary_decision.mirror_device_ids.iter().cloned());
                    }
                }

                let live_peak = proc
                    .root_pids
                    .iter()
                    .filter_map(|p| latest_meters.get(p).copied())
                    .fold(proc.peak_level, f32::max);
                let app_is_playing = proc.is_playing || live_peak > 1e-4;

                for &rpid in &proc.root_pids {
                    active_pids.insert(rpid);
                    new_app_routing.insert(rpid, (muted_by_solo, targets.clone()));
                    if cfg_snap.engine_mode == EngineMode::ActiveVirtualSink {
                        needed_app_spawns.push((rpid, key.clone(), rule.clone(), app_is_playing));
                    }
                }

                live_apps.push(LiveAppSession {
                    pid: proc.root_pid,
                    exe_name: proc.exe_name,
                    display_name: proc.display_name,
                    active_output_device_id: resolved.active_device_id,
                    active_output_name: resolved.active_device_name,
                    is_fallback: resolved.is_fallback,
                    is_playing: app_is_playing,
                    peak_level: live_peak,
                    rule,
                });
            }

            // 6. Compute effective preview profile (with non-destructive Auto-Switch overlay if matched)
            let preview_key = primary_decision
                .primary_device_id
                .as_deref()
                .unwrap_or("master_preview");
            let base_preview = cfg_snap
                .devices
                .get(preview_key)
                .cloned()
                .unwrap_or_else(|| DeviceProfile::new(preview_key, "Studio DSP Bus"));
            let (eff_preview_prof, eff_preview_autoeq) = if let Some(rule) = matched_rule {
                foreground_watcher::apply_autoswitch_overlay(
                    &base_preview,
                    &cfg_snap.master_autoeq,
                    rule,
                    &all_presets,
                )
            } else {
                (base_preview, cfg_snap.master_autoeq.clone())
            };

            // 7. Reconcile Passive vs Active workers — ALWAYS spawn/drop heavy OS worker threads OUTSIDE rt_state lock!
            let mut drop_captures: Vec<CaptureStreamWorker> = Vec::new();
            let mut drop_renders: Vec<OutputRenderWorker> = Vec::new();

            match cfg_snap.engine_mode {
                EngineMode::PassiveMonitor => {
                    // Auto-switch Windows Default Playback according to Priority List on hot-plug!
                    if let Some(ref target_id) = primary_decision.primary_device_id {
                        let cur_default = discovered_render
                            .iter()
                            .find(|d| d.is_system_default)
                            .map(|d| d.device_id.as_str());
                        if cur_default != Some(target_id.as_str())
                            && last_applied_passive_default.as_deref() != Some(target_id.as_str())
                            && policy_config::set_system_default_endpoint(target_id).is_ok()
                        {
                            last_applied_passive_default = Some(target_id.clone());
                            self.device_dirty.store(true, Ordering::Relaxed);
                        }
                    }

                    let desired_cap = primary_decision.primary_device_id.clone();
                    let passive_failed = self
                        .rt_state
                        .lock()
                        .passive_capture
                        .as_ref()
                        .is_some_and(|c| c.is_failed());
                    let new_passive =
                        if passive_capture_dev != desired_cap || !passive_capture_alive || passive_failed {
                            passive_capture_dev = desired_cap.clone();
                            passive_capture_alive = true;
                            Some(CaptureStreamWorker::spawn_endpoint_loopback(desired_cap))
                        } else {
                            None
                        };

                    // Tiny (<10 us) lock swap into rt_state
                    {
                        let mut rt = self.rt_state.lock();
                        rt.engine_mode = EngineMode::PassiveMonitor;
                        rt.global_bypass = cfg_snap.global_bypass;
                        rt.primary_device_id = primary_decision.primary_device_id.clone();
                        rt.mirror_device_ids = primary_decision.mirror_device_ids.clone();
                        rt.effective_preview_profile = eff_preview_prof;
                        rt.effective_master_autoeq = eff_preview_autoeq;
                        rt.app_routing = new_app_routing;
                        if let Some(cap) = new_passive
                            && let Some(old) = rt.passive_capture.replace(cap)
                        {
                            drop_captures.push(old);
                        }
                        for (_, (_, w)) in rt.app_captures.drain() {
                            drop_captures.push(w);
                        }
                        for (_, w) in rt.render_workers.drain() {
                            drop_renders.push(w);
                        }
                    }
                }
                EngineMode::ActiveVirtualSink => {
                    passive_capture_dev = None;
                    passive_capture_alive = false;
                    last_applied_passive_default = None;

                    // Enforce Watchdog & Windows Default Playback = Virtual Sink on startup and
                    // whenever Bluetooth/USB hot-plug steals the system default endpoint!
                    if let Some(ref sink_id) = cfg_snap.virtual_sink_id {
                        let sink_is_active = discovered_render
                            .iter()
                            .any(|d| d.is_active && d.device_id == *sink_id);
                        if sink_is_active {
                            if !self.watchdog.lock().is_armed()
                                && let Some(ref phys_id) = primary_decision.primary_device_id
                            {
                                let _ = self.watchdog.lock().arm(sink_id, phys_id);
                            }
                            let cur_default = discovered_render
                                .iter()
                                .find(|d| d.is_system_default)
                                .map(|d| d.device_id.as_str());
                            if cur_default != Some(sink_id.as_str()) {
                                // Inherit current physical volume/mute onto Virtual Sink before switching default
                                let src_phys = cur_default
                                    .filter(|id| !is_forbidden_output_device(id, Some(sink_id), None))
                                    .or(primary_decision.primary_device_id.as_deref());
                                if let Some(phys_id) = src_phys
                                    && let Some((vol, muted)) =
                                        copy_endpoint_volume_current_thread(phys_id, sink_id)
                                {
                                    self.shared_sys_vol.store_observed(vol, muted);
                                }
                                self.shared_sys_vol.bump_rebind_epoch();

                                if policy_config::set_system_default_endpoint(sink_id).is_ok() {
                                    self.device_dirty.store(true, Ordering::Relaxed);
                                    // Give playing apps (~100ms) to migrate streams to Virtual Sink before tapping
                                    thread::sleep(Duration::from_millis(100));
                                }
                            }
                        }
                    }

                    let mut needed_outputs: HashSet<String> = HashSet::new();
                    if let Some(ref p) = primary_decision.primary_device_id {
                        needed_outputs.insert(p.clone());
                    }
                    for m in &primary_decision.mirror_device_ids {
                        needed_outputs.insert(m.clone());
                    }
                    for app in &live_apps {
                        if let Some(ref dev_id) = app.active_output_device_id {
                            needed_outputs.insert(dev_id.clone());
                        }
                    }

                    // Inspect existing keys under tiny lock, then spawn missing/failed workers OUTSIDE lock!
                    let (existing_apps, existing_renders) = {
                        let rt = self.rt_state.lock();
                        let apps: HashMap<u32, bool> = rt
                            .app_captures
                            .iter()
                            .map(|(&pid, (_, w))| (pid, w.is_failed()))
                            .collect();
                        let renders: HashMap<String, _> = rt
                            .render_workers
                            .iter()
                            .map(|(id, w)| {
                                (
                                    id.clone(),
                                    (w.is_failed(), w.requested_exclusive, w.resampler_quality),
                                )
                            })
                            .collect();
                        (apps, renders)
                    };

                    let mut newly_spawned_apps = Vec::new();
                    for (pid, key, rule, is_playing) in &needed_app_spawns {
                        let needs_spawn = match existing_apps.get(pid) {
                            None => *is_playing,
                            Some(&failed) => failed,
                        };
                        if needs_spawn {
                            newly_spawned_apps.push((
                                *pid,
                                key.clone(),
                                CaptureStreamWorker::spawn_process_loopback(
                                    *pid,
                                    rule.clone(),
                                    Arc::clone(&unmasking_bus),
                                ),
                            ));
                        }
                    }

                    let mut newly_spawned_renders = Vec::new();
                    let mut render_updates: HashMap<String, (DeviceProfile, AutoEqRealtimeConfig)> =
                        HashMap::new();
                    for out_id in &needed_outputs {
                        if is_forbidden_output_device(
                            out_id,
                            cfg_snap.virtual_sink_id.as_deref(),
                            cfg_snap.mic.output_virtual_mic_id.as_deref(),
                        ) {
                            continue;
                        }
                        let base_prof = cfg_snap
                            .devices
                            .get(out_id)
                            .cloned()
                            .unwrap_or_else(|| DeviceProfile::new(out_id.clone(), "Output"));
                        let (eff_prof, eff_autoeq) = if let Some(rule) = matched_rule {
                            foreground_watcher::apply_autoswitch_overlay(
                                &base_prof,
                                &cfg_snap.master_autoeq,
                                rule,
                                &all_presets,
                            )
                        } else {
                            (base_prof, cfg_snap.master_autoeq.clone())
                        };

                        let needs_spawn = match existing_renders.get(out_id) {
                            None => true,
                            Some(&(failed, req_excl, q)) => {
                                failed
                                    || req_excl != eff_prof.exclusive_mode
                                    || q != cfg_snap.resampler_quality
                            }
                        };
                        if needs_spawn {
                            newly_spawned_renders.push((
                                out_id.clone(),
                                OutputRenderWorker::spawn(
                                    out_id.clone(),
                                    eff_prof,
                                    Arc::clone(&self.global_bypass),
                                    Arc::new(Mutex::new(eff_autoeq)),
                                    cfg_snap.resampler_quality,
                                    Arc::clone(&self.shared_sys_vol),
                                ),
                            ));
                        } else {
                            render_updates.insert(out_id.clone(), (eff_prof, eff_autoeq));
                        }
                    }

                    // Tiny lock commit into rt_state
                    let spawned_any_render = !newly_spawned_renders.is_empty();
                    {
                        let mut rt = self.rt_state.lock();
                        rt.engine_mode = EngineMode::ActiveVirtualSink;
                        rt.global_bypass = cfg_snap.global_bypass;
                        rt.primary_device_id = primary_decision.primary_device_id.clone();
                        rt.mirror_device_ids = primary_decision.mirror_device_ids.clone();
                        rt.effective_preview_profile = eff_preview_prof;
                        rt.effective_master_autoeq = eff_preview_autoeq;
                        rt.app_routing = new_app_routing;

                        if let Some(old_passive) = rt.passive_capture.take() {
                            drop_captures.push(old_passive);
                        }

                        // Remove exited app captures
                        let stale_pids: Vec<u32> = rt
                            .app_captures
                            .keys()
                            .copied()
                            .filter(|p| !active_pids.contains(p))
                            .collect();
                        for sp in stale_pids {
                            if let Some((_, w)) = rt.app_captures.remove(&sp) {
                                drop_captures.push(w);
                            }
                        }
                        // Update existing rules & insert newly spawned captures
                        for (pid, _, rule, _) in needed_app_spawns {
                            if let Some((_, w)) = rt.app_captures.get(&pid) {
                                *w.target_rule.lock() = rule;
                            }
                        }
                        for (pid, key, w) in newly_spawned_apps {
                            if let Some((_, old)) = rt.app_captures.insert(pid, (key, w)) {
                                drop_captures.push(old);
                            }
                        }

                        // Remove unused/restarted render workers
                        let stale_renders: Vec<String> = rt
                            .render_workers
                            .keys()
                            .filter(|id| {
                                !needed_outputs.contains(*id)
                                    || newly_spawned_renders.iter().any(|(nid, _)| nid == *id)
                            })
                            .cloned()
                            .collect();
                        for sr in stale_renders {
                            if let Some(w) = rt.render_workers.remove(&sr) {
                                drop_renders.push(w);
                            }
                        }
                        for (id, (prof, aeq)) in render_updates {
                            if let Some(w) = rt.render_workers.get(&id) {
                                *w.profile.lock() = prof;
                                *w.master_autoeq.lock() = aeq;
                            }
                        }
                        for (id, w) in newly_spawned_renders {
                            if let Some(old) = rt.render_workers.insert(id, w) {
                                drop_renders.push(old);
                            }
                        }
                    }
                    if spawned_any_render {
                        self.wake_sys_vol_thread();
                    }
                }
            }

            // Drop replaced/stopped workers COMPLETELY OUTSIDE rt_state lock!
            drop(drop_captures);
            drop(drop_renders);

            // 8. Publish updated EngineSnapshot
            let exclusive_map: HashMap<String, bool> = {
                let rt = self.rt_state.lock();
                rt.render_workers
                    .iter()
                    .map(|(id, w)| (id.clone(), w.is_exclusive_active()))
                    .collect()
            };
            let mut live_devices = build_live_device_list(
                &discovered_render,
                &cfg_snap,
                primary_decision.primary_device_id.as_deref(),
            );
            for ld in &mut live_devices {
                if let Some(&excl) = exclusive_map.get(&ld.device_id) {
                    ld.exclusive_active = excl;
                }
            }

            let mut effective_primary_id = primary_decision.primary_device_id.clone();
            let mut effective_primary_name = primary_decision.primary_device_name.clone();
            if effective_primary_id.is_none() {
                effective_primary_id = Some("master_preview".to_string());
                effective_primary_name = "Studio DSP Bus (Preview)".to_string();
                live_devices.push(nada_core::LiveDeviceInfo {
                    device_id: "master_preview".to_string(),
                    friendly_name: "Studio DSP Bus (Virtual Preview)".to_string(),
                    is_virtual_candidate: false,
                    is_designated_sink: false,
                    is_system_default: live_devices.is_empty(),
                    status: nada_core::DeviceStatus::Active,
                    priority_rank: Some(0),
                    is_primary_active: true,
                    mirror_enabled: false,
                    delay_ms: 0.0,
                    sample_rate: INTERNAL_SAMPLE_RATE,
                    exclusive_active: false,
                });
            }
            let capture_devices = build_live_device_list(&discovered_capture, &cfg_snap, None);
            let vad = self
                .mic_worker
                .lock()
                .as_ref()
                .map(|m| m.vad_probability())
                .unwrap_or(0.0);
            let armed = self.watchdog.lock().is_armed();
            let test_sig = self.test_signal_enabled.load(Ordering::Relaxed);

            let status_message = if test_sig {
                format!(
                    "Built-in Studio Test Signal Active — DSP & Visualizer Live ({})",
                    effective_primary_name
                )
            } else {
                match cfg_snap.engine_mode {
                    EngineMode::PassiveMonitor => format!(
                        "Monitor & Priority Mode — Active: {}",
                        effective_primary_name
                    ),
                    EngineMode::ActiveVirtualSink => format!(
                        "Active Per-App DSP Engine — {} app(s) -> {}",
                        live_apps.len(),
                        effective_primary_name
                    ),
                }
            };

            let new_snap = EngineSnapshot {
                engine_mode: cfg_snap.engine_mode,
                virtual_sink_id: cfg_snap.virtual_sink_id.clone(),
                active_primary_device_id: effective_primary_id,
                active_primary_device_name: effective_primary_name,
                global_bypass: cfg_snap.global_bypass,
                watchdog_armed: armed,
                devices: live_devices,
                capture_devices,
                active_apps: live_apps,
                mic_vad_probability: vad,
                test_signal_active: test_sig,
                foreground_exe: last_foreground_exe.clone(),
                active_autoswitch_rule: active_autoswitch_label,
                system_volume: self.shared_sys_vol.volume(),
                system_muted: self.shared_sys_vol.is_muted(),
                status_message,
            };
            let changed = {
                let guard = self.snapshot.read();
                snapshot_meaningfully_changed(&guard, &new_snap)
            };
            *self.snapshot.write() = new_snap;
            if changed {
                self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
            }

            // Sleep 200ms in short 50ms chunks so newly playing apps, hot-plug & shutdown wake up fast
            for _ in 0..4 {
                if self.stop_flag.load(Ordering::Relaxed) || self.device_dirty.load(Ordering::Relaxed)
                {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Dedicated Real-Time Audio & Visualizer Pump (`nada-rt-pump`):
    /// Runs on a rock-steady 3.0ms Windows High-Resolution Waitable Timer with ZERO COM or
    /// `sysinfo` blocking calls, draining 100% of available ring samples (<4ms latency, zero drops)
    /// and publishing sequence-tracked 83 Hz visualizer telemetry.
    fn rt_pump_loop(self: Arc<Self>) {
        let timer = HighResTimer::new();
        let mut analyzer = RealtimeAnalyzer::new(
            INTERNAL_SAMPLE_RATE as f32,
            Arc::clone(&self.visualizer_active),
        );
        analyzer.set_rta_flag(Arc::clone(&self.rta_active));
        let mut passive_preview_dsp = DeviceMasterPipeline::new(
            INTERNAL_SAMPLE_RATE as f32,
            DeviceProfile::new("preview", "Preview"),
        );

        // Generous 4096-frame (85ms) pre-allocated scratch buffers so bursty Bluetooth A2DP packets
        // are drained in full every 3ms tick with ZERO ring backlog and ZERO heap allocations!
        const MAX_DRAIN_FRAMES: usize = 4096;
        let mut pre_buf = vec![0.0f32; MAX_DRAIN_FRAMES * 2];
        let mut post_buf = vec![0.0f32; MAX_DRAIN_FRAMES * 2];
        let mut device_mix_buffers: HashMap<String, Vec<f32>> = HashMap::new();
        let mut synth_sample_clock: u64 = 0;

        let mut last_tick = Instant::now();
        let mut last_audio_rx = Instant::now();
        let mut last_vis_publish = Instant::now() - Duration::from_millis(20);
        let mut last_hearing_sync = Instant::now() - Duration::from_secs(1);

        while !self.stop_flag.load(Ordering::Relaxed) {
            let now = Instant::now();
            let dt_sec = now.duration_since(last_tick).as_secs_f32().clamp(0.001, 0.05);
            last_tick = now;

            if now.duration_since(last_hearing_sync) >= Duration::from_millis(500) {
                let h_cfg = self.config.read().hearing_safety.clone();
                analyzer.update_hearing_config(h_cfg);
                last_hearing_sync = now;
            }
            if self.reset_dose_flag.swap(false, Ordering::Relaxed) {
                analyzer.reset_hearing_dose();
            }

            let mut pushed_audio = false;
            let (sys_vol, sys_muted) = (
                self.shared_sys_vol.volume(),
                self.shared_sys_vol.is_muted(),
            );

            if self.test_signal_enabled.load(Ordering::Relaxed) {
                let synth_frames = ((dt_sec * INTERNAL_SAMPLE_RATE as f32).round() as usize)
                    .clamp(64, MAX_DRAIN_FRAMES);
                let sample_count = synth_frames * 2;
                synthesize_studio_test_signal(
                    &mut pre_buf[..sample_count],
                    &mut synth_sample_clock,
                    INTERNAL_SAMPLE_RATE as f32,
                );
                post_buf[..sample_count].copy_from_slice(&pre_buf[..sample_count]);

                let (prof, aeq, bypass) = {
                    let mut rt = self.rt_state.lock();
                    // In ActiveVirtualSink mode, also play the Test Signal audibly through hardware outputs!
                    if rt.engine_mode == EngineMode::ActiveVirtualSink {
                        for worker in rt.render_workers.values_mut() {
                            for &s in &pre_buf[..sample_count] {
                                let _ = worker.producer.push(s);
                            }
                        }
                    }
                    (
                        rt.effective_preview_profile.clone(),
                        rt.effective_master_autoeq.clone(),
                        rt.global_bypass,
                    )
                };
                passive_preview_dsp.update_profile(prof);
                passive_preview_dsp.set_global_bypass(bypass);
                passive_preview_dsp.update_system_volume(sys_vol, sys_muted, true);
                passive_preview_dsp.update_master_autoeq(aeq.clone());
                passive_preview_dsp.process_interleaved_stereo(&mut post_buf[..sample_count]);
                analyzer.ingest_stereo_samples(
                    &pre_buf[..sample_count],
                    &post_buf[..sample_count],
                );
                analyzer.set_short_term_lufs(passive_preview_dsp.short_term_lufs());
                analyzer.set_autoeq_gains(
                    passive_preview_dsp.live_autoeq_gains_db(),
                    passive_preview_dsp.is_silence_frozen(),
                );
                if aeq.learning_reference {
                    *self.learned_reference.write() = passive_preview_dsp.learned_reference_db();
                }
                pushed_audio = true;
                last_audio_rx = now;
            } else {
                let mut rt = self.rt_state.lock();
                match rt.engine_mode {
                    EngineMode::PassiveMonitor => {
                        let mut total_avail = 0usize;
                        if let Some(ref mut cap) = rt.passive_capture {
                            let avail = (cap.consumer.slots() & !1).min(pre_buf.len());
                            if avail > 0 {
                                for i in 0..avail {
                                    let s = cap.consumer.pop().unwrap_or(0.0);
                                    pre_buf[i] = s;
                                    post_buf[i] = s;
                                }
                                total_avail = avail;
                            }
                        }
                        let prof = rt.effective_preview_profile.clone();
                        let aeq = rt.effective_master_autoeq.clone();
                        let bypass = rt.global_bypass;
                        drop(rt);

                        if total_avail > 0 {
                            passive_preview_dsp.update_profile(prof);
                            passive_preview_dsp.set_global_bypass(bypass);
                            passive_preview_dsp.update_system_volume(sys_vol, sys_muted, true);
                            passive_preview_dsp.update_master_autoeq(aeq.clone());
                            passive_preview_dsp
                                .process_interleaved_stereo(&mut post_buf[..total_avail]);
                            analyzer.ingest_stereo_samples(
                                &pre_buf[..total_avail],
                                &post_buf[..total_avail],
                            );
                            analyzer.set_short_term_lufs(passive_preview_dsp.short_term_lufs());
                            analyzer.set_autoeq_gains(
                                passive_preview_dsp.live_autoeq_gains_db(),
                                passive_preview_dsp.is_silence_frozen(),
                            );
                            if aeq.learning_reference {
                                *self.learned_reference.write() =
                                    passive_preview_dsp.learned_reference_db();
                            }
                            pushed_audio = true;
                            last_audio_rx = now;
                        } else if now.duration_since(last_audio_rx) >= Duration::from_millis(24) {
                            // Keep RGB waveform gliding cleanly through silent gaps when Windows stops loopback packets
                            let sil_frames = ((dt_sec * INTERNAL_SAMPLE_RATE as f32).round()
                                as usize)
                                .clamp(64, 1024);
                            let sc = sil_frames * 2;
                            pre_buf[..sc].fill(0.0);
                            post_buf[..sc].fill(0.0);
                            analyzer.ingest_stereo_samples(&pre_buf[..sc], &post_buf[..sc]);
                            pushed_audio = true;
                        }
                    }
                    EngineMode::ActiveVirtualSink => {
                        let mut max_avail = 0usize;
                        for (_, worker) in rt.app_captures.values() {
                            let avail = (worker.consumer.slots() & !1).min(pre_buf.len());
                            if avail > max_avail {
                                max_avail = avail;
                            }
                        }

                        if max_avail > 0 {
                            pre_buf[..max_avail].fill(0.0);
                            post_buf[..max_avail].fill(0.0);
                            for buf in device_mix_buffers.values_mut() {
                                if buf.len() < max_avail {
                                    buf.resize(max_avail, 0.0);
                                }
                                buf[..max_avail].fill(0.0);
                            }

                            let mut mixed_any = false;
                            let mut active_meter_vec = Vec::with_capacity(rt.app_captures.len());

                            // Snapshot routing table ref before borrowing app_captures mutably
                            let routing_clone = rt.app_routing.clone();
                            for (&pid, (_, worker)) in rt.app_captures.iter_mut() {
                                let p_peak = f32::from_bits(worker.peak_bits.load(Ordering::Relaxed));
                                let p_duck = f32::from_bits(worker.duck_bits.load(Ordering::Relaxed));
                                active_meter_vec.push((pid, p_peak, p_peak, p_duck));

                                let avail = (worker.consumer.slots() & !1).min(max_avail);
                                if avail == 0 {
                                    continue;
                                }
                                let (muted_by_solo, targets) = routing_clone
                                    .get(&pid)
                                    .map(|(m, t)| (*m, t.as_slice()))
                                    .unwrap_or((false, &[]));

                                for i in 0..avail {
                                    let s = worker.consumer.pop().unwrap_or(0.0);
                                    if muted_by_solo {
                                        continue;
                                    }
                                    mixed_any = true;
                                    pre_buf[i] += s;
                                    post_buf[i] += s;
                                    for t in targets {
                                        let entry = device_mix_buffers
                                            .entry(t.clone())
                                            .or_insert_with(|| vec![0.0; MAX_DRAIN_FRAMES * 2]);
                                        if entry.len() < max_avail {
                                            entry.resize(max_avail, 0.0);
                                        }
                                        entry[i] += s;
                                    }
                                }
                            }

                            // Push mixed audio to each active physical render worker
                            for (dev_id, worker) in rt.render_workers.iter_mut() {
                                if let Some(mix) = device_mix_buffers.get(dev_id) {
                                    for &s in &mix[..max_avail] {
                                        let _ = worker.producer.push(s);
                                    }
                                }
                            }

                            // Read live telemetry from primary render worker
                            let primary_telemetry = rt
                                .primary_device_id
                                .as_ref()
                                .and_then(|pid| rt.render_workers.get(pid))
                                .map(|w| {
                                    (
                                        f32::from_bits(w.live_lufs_bits.load(Ordering::Relaxed)),
                                        *w.live_autoeq_gains.lock(),
                                        w.live_freeze.load(Ordering::Relaxed),
                                        *w.learned_ref_db.lock(),
                                    )
                                });
                            let learning = rt.effective_master_autoeq.learning_reference;
                            let prof = rt.effective_preview_profile.clone();
                            let aeq = rt.effective_master_autoeq.clone();
                            let bypass = rt.global_bypass;
                            drop(rt);

                            *self.app_meters.write() = active_meter_vec;

                            if mixed_any {
                                // Run Master DSP preview on `post_buf` so Post RTA, Scope, and RGB Waveform
                                // visibly reflect Master EQ, ViPER FX, and Spatial 7.1 in real time!
                                passive_preview_dsp.update_profile(prof);
                                passive_preview_dsp.set_global_bypass(bypass);
                                passive_preview_dsp.update_system_volume(sys_vol, sys_muted, true);
                                passive_preview_dsp.update_master_autoeq(aeq);
                                passive_preview_dsp
                                    .process_interleaved_stereo(&mut post_buf[..max_avail]);
                                analyzer.ingest_stereo_samples(
                                    &pre_buf[..max_avail],
                                    &post_buf[..max_avail],
                                );
                                if let Some((lufs, gains, freeze, learned)) = primary_telemetry {
                                    analyzer.set_short_term_lufs(lufs);
                                    analyzer.set_autoeq_gains(gains, freeze);
                                    if learning {
                                        *self.learned_reference.write() = learned;
                                    }
                                }
                                pushed_audio = true;
                                last_audio_rx = now;
                            }
                        } else {
                            drop(rt);
                            if now.duration_since(last_audio_rx) >= Duration::from_millis(24) {
                                let sil_frames = ((dt_sec * INTERNAL_SAMPLE_RATE as f32).round()
                                    as usize)
                                    .clamp(64, 1024);
                                let sc = sil_frames * 2;
                                pre_buf[..sc].fill(0.0);
                                post_buf[..sc].fill(0.0);
                                analyzer.ingest_stereo_samples(&pre_buf[..sc], &post_buf[..sc]);
                                pushed_audio = true;
                            }
                        }
                    }
                }
            }

            // Refresh FFT + Scope & publish binary TelemetrySnapshot at ~83 Hz (every 12 ms)
            // Skip completely when UI window is hidden or destroyed in Zero-WebView Tray mode!
            if pushed_audio
                && self.visualizer_active.load(Ordering::Relaxed)
                && now.duration_since(last_vis_publish) >= Duration::from_millis(12)
            {
                analyzer.refresh_spectrum_and_scope();
                let mut tel = analyzer.snapshot().clone();
                tel.system_volume = sys_vol;
                tel.system_muted = sys_muted;
                *self.telemetry.write() = tel;
                last_vis_publish = now;
            }

            timer.sleep_ms(3.0);
        }
    }

    /// Dedicated 66 Hz Lightweight Per-App Peak Meter Thread (`nada-meter-60hz`):
    /// In `PassiveMonitor` mode, polls cached `IAudioMeterInformation::GetPeakValue()` handles
    /// every 15 ms (<20 µs total) without touching `sysinfo`, giving butter-smooth 60+ FPS meters!
    fn meter_60hz_loop(self: Arc<Self>) {
        let _ = wasapi::initialize_mta();
        let timer = HighResTimer::new();
        let self_pid = std::process::id();
        let mut poller = FastMeterPoller::new();
        let mut scratch: AppMeterList = Vec::with_capacity(16);
        let mut last_refresh = Instant::now() - Duration::from_secs(10);

        while !self.stop_flag.load(Ordering::Relaxed) {
            if !self.visualizer_active.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(100));
                continue;
            }

            let mode = self.config.read().engine_mode;
            if mode == EngineMode::PassiveMonitor {
                let now = Instant::now();
                if now.duration_since(last_refresh) >= Duration::from_millis(1000) {
                    let pid_map = self.pid_root_map.read().clone();
                    poller.refresh_handles(&pid_map, self_pid);
                    last_refresh = now;
                }
                poller.poll_peaks(&mut scratch);
                *self.app_meters.write() = scratch.clone();
                timer.sleep_ms(15.0);
            } else {
                // ActiveVirtualSink mode updates `app_meters` directly from lock-free worker atomics in `rt_pump_loop`
                thread::sleep(Duration::from_millis(60));
            }
        }
    }

    /// Dedicated MTA System Volume & Mute Synchronizer (`nada-sys-vol`):
    /// Always runs (even when UI is destroyed in Zero-WebView Tray mode) at 50 Hz (<5 us/tick)
    /// and wakes instantaneously via `unpark()` on UI Master volume/mute changes.
    fn sys_vol_loop(self: Arc<Self>) {
        let _ = wasapi::initialize_mta();
        let mut poller = SystemVolumePoller::new();

        while !self.stop_flag.load(Ordering::Relaxed) {
            let routing = {
                let (mode, sink_id) = {
                    let cfg = self.config.read();
                    (cfg.engine_mode, cfg.virtual_sink_id.clone())
                };
                let rt = self.rt_state.lock();
                let render_targets = rt
                    .render_workers
                    .iter()
                    .map(|(id, w)| RenderVolTarget {
                        device_id: id.clone(),
                        exclusive_active: w.is_exclusive_active(),
                        apply_sys_vol_in_dsp: Arc::clone(&w.apply_sys_vol_in_dsp),
                        endpoint_self_muted: Arc::clone(&w.endpoint_self_muted),
                    })
                    .collect();
                SyncRoutingInfo {
                    mode,
                    sink_id,
                    primary_id: rt.primary_device_id.clone(),
                    mirror_ids: rt.mirror_device_ids.clone(),
                    render_targets,
                }
            };

            if poller.poll_tick(&self.shared_sys_vol, &routing) {
                let vol = self.shared_sys_vol.volume();
                let muted = self.shared_sys_vol.is_muted();
                {
                    let mut snap = self.snapshot.write();
                    snap.system_volume = vol;
                    snap.system_muted = muted;
                }
                self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
            }

            thread::park_timeout(Duration::from_millis(20));
        }
    }
}

/// Compare structural `EngineSnapshot` fields while ignoring minor float jitter on `peak_level`
/// (which already streams at 60 Hz via binary `appMeters`), so unchanged polls return `None` over IPC.
fn snapshot_meaningfully_changed(a: &EngineSnapshot, b: &EngineSnapshot) -> bool {
    if a.engine_mode != b.engine_mode
        || a.virtual_sink_id != b.virtual_sink_id
        || a.active_primary_device_id != b.active_primary_device_id
        || a.active_primary_device_name != b.active_primary_device_name
        || a.global_bypass != b.global_bypass
        || a.watchdog_armed != b.watchdog_armed
        || a.test_signal_active != b.test_signal_active
        || a.foreground_exe != b.foreground_exe
        || a.active_autoswitch_rule != b.active_autoswitch_rule
        || (a.system_volume - b.system_volume).abs() > 0.004
        || a.system_muted != b.system_muted
        || a.status_message != b.status_message
        || (a.mic_vad_probability - b.mic_vad_probability).abs() > 0.04
        || a.devices != b.devices
        || a.capture_devices != b.capture_devices
        || a.active_apps.len() != b.active_apps.len()
    {
        return true;
    }
    for (x, y) in a.active_apps.iter().zip(b.active_apps.iter()) {
        if x.pid != y.pid
            || x.exe_name != y.exe_name
            || x.display_name != y.display_name
            || x.active_output_device_id != y.active_output_device_id
            || x.active_output_name != y.active_output_name
            || x.is_fallback != y.is_fallback
            || x.is_playing != y.is_playing
            || x.rule != y.rule
        {
            return true;
        }
    }
    false
}

/// Generates a rich multi-band studio musical test signal (sub-bass kick pulse, warm stereo chord,
/// sweeping mid presence harmonic, and crisp hi-hat transients) so the 24-band EQ, Real-time AutoEQ,
/// RGB Multiband Scrolling Waveform, Pre/Post Scope, and 256-bin RTA can be verified live anywhere.
fn synthesize_studio_test_signal(buf: &mut [f32], clock: &mut u64, sr: f32) {
    use std::f32::consts::TAU;
    let mut noise_state = (*clock as u32).wrapping_mul(1664525).wrapping_add(1013904223);
    for frame in buf.as_chunks_mut::<2>().0 {
        let t = *clock as f32 / sr;
        *clock = clock.wrapping_add(1);

        let beat_phase = t % 0.5;
        let kick_env = (-beat_phase * 14.0).exp();
        let kick_freq = 52.0 + 58.0 * (-beat_phase * 28.0).exp();
        let kick = (TAU * kick_freq * beat_phase).sin() * kick_env * 0.42;

        let chord_env = 0.65 + 0.35 * (TAU * 0.25 * t).sin();
        let mid_l = ((TAU * 261.63 * t).sin() * 0.14
            + (TAU * 329.63 * t).sin() * 0.11
            + (TAU * 392.00 * t).sin() * 0.09
            + (TAU * (980.0 + 360.0 * (TAU * 0.18 * t).sin()) * t).sin() * 0.07)
            * chord_env;
        let mid_r = ((TAU * 262.10 * t).sin() * 0.14
            + (TAU * 330.10 * t).sin() * 0.11
            + (TAU * 493.88 * t).sin() * 0.09
            + (TAU * (985.0 + 360.0 * (TAU * 0.18 * t).sin()) * t).sin() * 0.07)
            * chord_env;

        let hat_phase = t % 0.125;
        let hat_env = (-hat_phase * 48.0).exp() * 0.16;
        noise_state = noise_state.wrapping_mul(1664525).wrapping_add(1013904223);
        let n = ((noise_state >> 8) as f32 / 8_388_608.0) - 1.0;
        let shimmer = ((TAU * 6800.0 * t).sin() * 0.5
            + (TAU * 11200.0 * t).sin() * 0.4
            + n * 0.6)
            * hat_env;

        frame[0] = (kick + mid_l + shimmer).clamp(-0.95, 0.95);
        frame[1] = (kick + mid_r - shimmer * 0.85).clamp(-0.95, 0.95);
    }
}
