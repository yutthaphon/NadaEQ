pub mod device_router;
pub mod driver_installer;
pub mod foreground_watcher;
pub mod loopback_capture;
pub mod mixer;
pub mod policy_config;
pub mod resampler_mixer;
pub mod rt_thread;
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
use mixer::{AppMixStreamState, drain_app_into_mix};
use nada_core::{
    AppRule, AutoEqRealtimeConfig, AutoSwitchRule, DeviceProfile, EngineMode, EngineSnapshot,
    EqProfile, GlobalConfig, HrtfProfile, LiveAppSession, MicChainConfig, PhaseMode, store,
};
use nada_dsp::{
    DeviceMasterPipeline, LoadedImpulse, RealtimeAnalyzer, StereoConvolver, TelemetrySnapshot,
    UnmaskingBus,
};
use parking_lot::{Mutex, RwLock};
use policy_config::RoleDefaults;
use rt_thread::{PreparedDeviceAssets, RtAudioThreadGuard, VersionedSlot};
use session_manager::{FastMeterPoller, SessionScanner};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use system_volume::{
    RenderVolTarget, SharedSystemVolume, SyncRoutingInfo, SystemVolumePoller,
    copy_endpoint_volume_current_thread, copy_endpoint_volume_mta, read_endpoint_volume_mta,
};
use wasapi::{DeviceEnumerator, DeviceEventCallbacks, Direction};
use watchdog::{SafeExitWatchdog, is_forbidden_output_device};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::core::PCWSTR;

type AppMeterList = Vec<(u32, f32, f32, f32)>;
const IDLE_APP_CAPTURE_TIMEOUT: Duration = Duration::from_secs(25);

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
            passive_capture: None,
            app_captures: HashMap::new(),
            app_routing: HashMap::new(),
            render_workers: HashMap::new(),
        }
    }
}

/// Compute effective `(DeviceProfile, AutoEqRealtimeConfig)` consistently for BOTH
/// `update_config` and `discovery_loop` so Auto-Switch overlays never flicker (`ENG-M1`).
fn compute_effective_profile(
    base: &DeviceProfile,
    base_autoeq: &AutoEqRealtimeConfig,
    matched_rule: Option<&AutoSwitchRule>,
    all_presets: &[EqProfile],
) -> (DeviceProfile, AutoEqRealtimeConfig) {
    if let Some(rule) = matched_rule {
        foreground_watcher::apply_autoswitch_overlay(base, base_autoeq, rule, all_presets)
    } else {
        (base.clone(), base_autoeq.clone())
    }
}

/// Main coordinator managing Windows audio discovery, hot-plug priority fallback/reconnect,
/// per-app isolation, MMCSS Pro Audio 3ms RT DSP pump, off-RT asset compilation, debounced
/// atomic persistence, 3-role crash-safe watchdog, and binary telemetry.
pub struct AudioEngine {
    config: Arc<RwLock<GlobalConfig>>,
    config_rev: AtomicU64,
    snapshot: Arc<RwLock<EngineSnapshot>>,
    telemetry: Arc<RwLock<TelemetrySnapshot>>,
    app_meters: Arc<RwLock<AppMeterList>>,
    pid_root_map: Arc<RwLock<HashMap<u32, u32>>>,
    learned_reference: Arc<RwLock<[f32; nada_core::AUTOEQ_RT_BAND_COUNT]>>,
    last_warning: Arc<RwLock<Option<String>>>,
    matched_autoswitch: Arc<RwLock<Option<AutoSwitchRule>>>,
    factory_presets: Vec<EqProfile>,
    visualizer_active: Arc<AtomicBool>,
    rta_active: Arc<AtomicBool>,
    snapshot_seq: AtomicU64,
    test_signal_enabled: Arc<AtomicBool>,
    global_bypass: Arc<AtomicBool>,
    device_dirty: Arc<AtomicBool>,
    backoff_reset: Arc<AtomicBool>,
    asset_dirty: Arc<AtomicBool>,
    save_dirty: Arc<AtomicBool>,
    reset_dose_flag: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    shutdown_done: AtomicBool,
    watchdog: Arc<Mutex<SafeExitWatchdog>>,
    mic_worker: Arc<Mutex<Option<MicStudioWorker>>>,
    shared_sys_vol: Arc<SharedSystemVolume>,
    preview_profile_slot: Arc<VersionedSlot<DeviceProfile>>,
    preview_autoeq_slot: Arc<VersionedSlot<AutoEqRealtimeConfig>>,
    preview_assets_slot: Arc<VersionedSlot<PreparedDeviceAssets>>,
    device_assets_slots: Arc<Mutex<HashMap<String, Arc<VersionedSlot<PreparedDeviceAssets>>>>>,
    rt_state: Arc<Mutex<RtAudioState>>,
    discovery_thread: Mutex<Option<JoinHandle<()>>>,
    rt_pump_thread: Mutex<Option<JoinHandle<()>>>,
    meter_thread: Mutex<Option<JoinHandle<()>>>,
    sys_vol_thread: Mutex<Option<JoinHandle<()>>>,
    asset_thread: Mutex<Option<JoinHandle<()>>>,
    saver_thread: Mutex<Option<JoinHandle<()>>>,
}

impl AudioEngine {
    pub fn start(initial_config: GlobalConfig) -> Arc<Self> {
        Self::start_with_warning(initial_config, None)
    }

    pub fn start_with_warning(
        mut initial_config: GlobalConfig,
        initial_warning: Option<String>,
    ) -> Arc<Self> {
        initial_config.sanitize();
        let _ = thread::spawn(SafeExitWatchdog::recover_orphaned_state_on_startup).join();

        let (init_sys_vol, init_sys_muted) = read_endpoint_volume_mta(None).unwrap_or((1.0, false));
        let shared_sys_vol = Arc::new(SharedSystemVolume::new());
        shared_sys_vol.store_observed(init_sys_vol, init_sys_muted);

        let global_bypass = Arc::new(AtomicBool::new(initial_config.global_bypass));
        let visualizer_active = Arc::new(AtomicBool::new(true));
        let rta_active = Arc::new(AtomicBool::new(true));
        let test_signal_enabled = Arc::new(AtomicBool::new(false));
        let device_dirty = Arc::new(AtomicBool::new(true));
        let backoff_reset = Arc::new(AtomicBool::new(false));
        let asset_dirty = Arc::new(AtomicBool::new(true));
        let save_dirty = Arc::new(AtomicBool::new(false));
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
            config_rev: 1,
            last_warning: initial_warning.clone(),
            status_message: "Starting NadaEQ Audio Engine...".to_string(),
        };

        let initial_rt = RtAudioState {
            engine_mode: initial_config.engine_mode,
            global_bypass: initial_config.global_bypass,
            ..RtAudioState::default()
        };

        let preview_profile_slot = Arc::new(VersionedSlot::new(DeviceProfile::new(
            "preview", "Preview",
        )));
        let preview_autoeq_slot =
            Arc::new(VersionedSlot::new(initial_config.master_autoeq.clone()));
        let preview_assets_slot = Arc::new(VersionedSlot::new(PreparedDeviceAssets::default()));

        let engine = Arc::new(Self {
            config: Arc::new(RwLock::new(initial_config)),
            config_rev: AtomicU64::new(1),
            snapshot: Arc::new(RwLock::new(initial_snapshot)),
            telemetry: Arc::new(RwLock::new(TelemetrySnapshot::default())),
            app_meters: Arc::new(RwLock::new(Vec::new())),
            pid_root_map: Arc::new(RwLock::new(HashMap::new())),
            learned_reference: Arc::new(RwLock::new([0.0; nada_core::AUTOEQ_RT_BAND_COUNT])),
            last_warning: Arc::new(RwLock::new(initial_warning)),
            matched_autoswitch: Arc::new(RwLock::new(None)),
            factory_presets: store::factory_presets(),
            visualizer_active,
            rta_active,
            snapshot_seq: AtomicU64::new(1),
            test_signal_enabled,
            global_bypass,
            device_dirty,
            backoff_reset,
            asset_dirty,
            save_dirty,
            reset_dose_flag,
            stop_flag,
            shutdown_done: AtomicBool::new(false),
            watchdog: Arc::new(Mutex::new(SafeExitWatchdog::new())),
            mic_worker: Arc::new(Mutex::new(Some(MicStudioWorker::spawn(mic_cfg)))),
            shared_sys_vol,
            preview_profile_slot,
            preview_autoeq_slot,
            preview_assets_slot,
            device_assets_slots: Arc::new(Mutex::new(HashMap::new())),
            rt_state: Arc::new(Mutex::new(initial_rt)),
            discovery_thread: Mutex::new(None),
            rt_pump_thread: Mutex::new(None),
            meter_thread: Mutex::new(None),
            sys_vol_thread: Mutex::new(None),
            asset_thread: Mutex::new(None),
            saver_thread: Mutex::new(None),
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

        let eng_asset = Arc::clone(&engine);
        *engine.asset_thread.lock() = thread::Builder::new()
            .name("nada-asset-loader".into())
            .spawn(move || eng_asset.asset_loader_loop())
            .ok();

        let eng_saver = Arc::clone(&engine);
        *engine.saver_thread.lock() = thread::Builder::new()
            .name("nada-config-saver".into())
            .spawn(move || eng_saver.config_saver_loop())
            .ok();

        engine
    }

    pub fn config(&self) -> GlobalConfig {
        self.config.read().clone()
    }

    pub fn config_rev(&self) -> u64 {
        self.config_rev.load(Ordering::Acquire)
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

    pub fn set_warning(&self, warning: Option<String>) {
        *self.last_warning.write() = warning.clone();
        self.snapshot.write().last_warning = warning;
        self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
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

    fn wake_asset_thread(&self) {
        self.asset_dirty.store(true, Ordering::Release);
        if let Some(ref handle) = *self.asset_thread.lock() {
            handle.thread().unpark();
        }
    }

    fn wake_saver_thread(&self) {
        self.save_dirty.store(true, Ordering::Release);
        if let Some(ref handle) = *self.saver_thread.lock() {
            handle.thread().unpark();
        }
    }

    fn get_or_create_device_assets_slot(
        &self,
        dev_id: &str,
    ) -> Arc<VersionedSlot<PreparedDeviceAssets>> {
        let mut map = self.device_assets_slots.lock();
        map.entry(dev_id.to_string())
            .or_insert_with(|| Arc::new(VersionedSlot::new(PreparedDeviceAssets::default())))
            .clone()
    }

    fn all_presets_for(&self, cfg: &GlobalConfig) -> Vec<EqProfile> {
        let mut all = self.factory_presets.clone();
        all.extend(cfg.user_presets.iter().cloned());
        all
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

    /// Mutate global config, sanitize inputs, bump `config_rev`, publish revision-gated updates
    /// (preserving active Auto-Switch overlay, `ENG-M1`), and trigger debounced atomic disk save (`ENG-M2`).
    pub fn update_config<F: FnOnce(&mut GlobalConfig)>(&self, f: F) -> GlobalConfig {
        let updated = {
            let mut cfg = self.config.write();
            f(&mut cfg);
            cfg.sanitize();
            self.global_bypass.store(cfg.global_bypass, Ordering::Relaxed);
            if let Some(ref mic) = *self.mic_worker.lock() {
                mic.config.publish_if_changed(&cfg.mic);
            }
            cfg.clone()
        };
        let new_rev = self.config_rev.fetch_add(1, Ordering::AcqRel).wrapping_add(1);

        // Apply effective profiles through the SAME Auto-Switch overlay helper as `discovery_loop` (`ENG-M1`)
        // and publish into lock-minimal `VersionedSlot`s without blocking RT audio threads (`ENG-H2`).
        let matched = self.matched_autoswitch.read().clone();
        let all_presets = self.all_presets_for(&updated);

        let (primary_id, render_slots, app_slots) = {
            let mut rt = self.rt_state.lock();
            rt.engine_mode = updated.engine_mode;
            rt.global_bypass = updated.global_bypass;
            type RenderSlotEntry = (
                String,
                Arc<VersionedSlot<DeviceProfile>>,
                Arc<VersionedSlot<AutoEqRealtimeConfig>>,
            );
            let renders: Vec<RenderSlotEntry> = rt
                .render_workers
                .iter()
                .map(|(id, w)| {
                    (
                        id.clone(),
                        Arc::clone(&w.profile),
                        Arc::clone(&w.master_autoeq),
                    )
                })
                .collect();
            let apps: Vec<(String, Arc<VersionedSlot<AppRule>>)> = rt
                .app_captures
                .values()
                .map(|(exe_key, w)| (exe_key.clone(), Arc::clone(&w.target_rule)))
                .collect();
            (rt.primary_device_id.clone(), renders, apps)
        };

        let p_key = primary_id.as_deref().unwrap_or("master_preview");
        if let Some(base_prof) = updated.devices.get(p_key) {
            let (eff_prof, eff_aeq) = compute_effective_profile(
                base_prof,
                &updated.master_autoeq,
                matched.as_ref(),
                &all_presets,
            );
            self.preview_profile_slot.publish_if_changed(&eff_prof);
            self.preview_autoeq_slot.publish_if_changed(&eff_aeq);
        } else {
            self.preview_autoeq_slot
                .publish_if_changed(&updated.master_autoeq);
        }

        for (dev_id, prof_slot, aeq_slot) in render_slots {
            if let Some(base_prof) = updated.devices.get(&dev_id) {
                let (eff_prof, eff_aeq) = compute_effective_profile(
                    base_prof,
                    &updated.master_autoeq,
                    matched.as_ref(),
                    &all_presets,
                );
                prof_slot.publish_if_changed(&eff_prof);
                aeq_slot.publish_if_changed(&eff_aeq);
            } else {
                aeq_slot.publish_if_changed(&updated.master_autoeq);
            }
        }
        for (exe_key, rule_slot) in app_slots {
            if let Some(rule) = updated.app_rules.get(&exe_key) {
                rule_slot.publish_if_changed(rule);
            }
        }

        {
            let mut snap = self.snapshot.write();
            snap.config_rev = new_rev;
            snap.global_bypass = updated.global_bypass;
        }
        self.snapshot_seq.fetch_add(1, Ordering::Relaxed);
        self.device_dirty.store(true, Ordering::Relaxed);
        self.wake_asset_thread();
        self.wake_saver_thread();
        updated
    }

    /// Build a safe 3-role `RoleDefaults` snapshot guaranteed free of virtual sink and virtual mic (`AUX-H5`, `AUX-H6`).
    fn build_safe_restore_roles(
        sink_id: &str,
        vmic_id: Option<&str>,
        fallback_physical: &str,
    ) -> RoleDefaults {
        let current_roles = policy_config::get_current_default_render_roles();
        let pick = |cand: Option<&str>| -> String {
            cand.filter(|id| !is_forbidden_output_device(id, Some(sink_id), vmic_id))
                .map(str::to_string)
                .unwrap_or_else(|| fallback_physical.to_string())
        };
        RoleDefaults {
            console: pick(current_roles.as_ref().map(|r| r.console.as_str())),
            multimedia: pick(current_roles.as_ref().map(|r| r.multimedia.as_str())),
            communications: pick(current_roles.as_ref().map(|r| r.communications.as_str())),
        }
    }

    /// Switch between `PassiveMonitor` (safe default) and `ActiveVirtualSink` (full system-wide inline DSP).
    /// Enforces strict transactional invariant: NEVER switches Windows default audio to the virtual sink
    /// unless the 3-role watchdog journal + helper process armed cleanly (`AUX-H4`, `AUX-H5`, `AUX-H6`).
    pub fn set_engine_mode(
        &self,
        mode: EngineMode,
        virtual_sink_id: Option<String>,
    ) -> Result<GlobalConfig, String> {
        self.backoff_reset.store(true, Ordering::Relaxed);
        if mode == EngineMode::ActiveVirtualSink {
            let cfg_snapshot = self.config.read().clone();
            let sink = virtual_sink_id
                .clone()
                .or_else(|| cfg_snapshot.virtual_sink_id.clone())
                .ok_or_else(|| "Please select a Virtual Sink device first".to_string())?;
            let vmic_id = cfg_snapshot.mic.output_virtual_mic_id.as_deref();

            let discovered = enumerate_wasapi_devices(Direction::Render);
            let current_default = policy_config::get_current_default_render_id();
            let fallback_physical = current_default
                .filter(|id| !is_forbidden_output_device(id, Some(&sink), vmic_id))
                .or_else(|| {
                    resolve_primary_and_mirrors(&discovered, &cfg_snapshot).primary_device_id
                })
                .filter(|id| !is_forbidden_output_device(id, Some(&sink), vmic_id))
                .ok_or_else(|| {
                    "No active physical output device found for Safe Fallback".to_string()
                })?;

            let restore_roles = Self::build_safe_restore_roles(&sink, vmic_id, &fallback_physical);

            // Arm 3-role crash watchdog FIRST — abort activation if arming fails (`AUX-H4`)!
            self.watchdog.lock().arm(&sink, vmic_id, restore_roles)?;

            if let Some((vol, muted)) = copy_endpoint_volume_mta(&fallback_physical, &sink) {
                self.shared_sys_vol.store_observed(vol, muted);
            }
            self.shared_sys_vol.bump_rebind_epoch();

            if let Err(e) = policy_config::set_system_default_endpoint(&sink) {
                let _ = self.watchdog.lock().disarm_and_restore();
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

        if let Err(e) = self.watchdog.lock().disarm_and_restore() {
            self.set_warning(Some(format!(
                "Could not immediately restore physical default audio ({e}); journal retained for retry"
            )));
        }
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
            let vmic = cfg.mic.output_virtual_mic_id.as_deref();
            let active_ranked: Vec<usize> = cfg
                .device_priority
                .iter()
                .enumerate()
                .filter(|(_, id)| {
                    active_ids.contains(id) && !is_forbidden_output_device(id, sink, vmic)
                })
                .map(|(i, _)| i)
                .collect();
            if active_ranked.len() >= 2 {
                let first_id = cfg.device_priority.remove(active_ranked[0]);
                cfg.device_priority.push(first_id);
            }
        })
    }

    /// Idempotent clean shutdown (`CT-M8`): stops all worker threads, flushes pending config save
    /// synchronously, and guarantees restoring all 3 physical Windows default audio roles.
    pub fn shutdown_and_restore_default(&self) {
        if self.shutdown_done.swap(true, Ordering::SeqCst) {
            return;
        }
        self.stop_flag.store(true, Ordering::SeqCst);
        self.wake_sys_vol_thread();
        self.wake_asset_thread();
        self.wake_saver_thread();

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
        if let Some(handle) = self.asset_thread.lock().take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.saver_thread.lock().take() {
            let _ = handle.join();
        }

        // Flush any unsaved debounced config edits synchronously before exit
        if self.save_dirty.swap(false, Ordering::AcqRel) {
            let cfg_snap = self.config.read().clone();
            let _ = store::save_default_config(&cfg_snap);
        }

        {
            let cfg = self.config.read();
            let prim_opt = self.rt_state.lock().primary_device_id.clone();
            if cfg.engine_mode == EngineMode::ActiveVirtualSink
                && let (Some(sink), Some(phys)) = (&cfg.virtual_sink_id, &prim_opt)
            {
                let _ = copy_endpoint_volume_mta(sink, phys);
            }
        }
        {
            let mut rt = self.rt_state.lock();
            rt.passive_capture = None;
            rt.app_captures.clear();
            rt.render_workers.clear();
        }
        if let Some(mut mic) = self.mic_worker.lock().take() {
            mic.stop();
        }
        let _ = self.watchdog.lock().disarm_and_restore();
    }

    /// Background debounced atomic configuration persistence thread (`ENG-M2`, `CT-H3`).
    fn config_saver_loop(self: Arc<Self>) {
        while !self.stop_flag.load(Ordering::Relaxed) {
            if !self.save_dirty.load(Ordering::Acquire) {
                thread::park_timeout(Duration::from_millis(500));
                continue;
            }
            // 250 ms debounce coalesces rapid slider drags into one atomic write
            thread::sleep(Duration::from_millis(250));
            if self.stop_flag.load(Ordering::Relaxed) {
                break;
            }
            if self.save_dirty.swap(false, Ordering::AcqRel) {
                let cfg = self.config.read().clone();
                match store::save_default_config(&cfg) {
                    Ok(()) => {
                        let clear_save_warn = self
                            .last_warning
                            .read()
                            .as_deref()
                            .is_some_and(|w| w.starts_with("Failed saving configuration"));
                        if clear_save_warn {
                            self.set_warning(None);
                        }
                    }
                    Err(e) => {
                        log::error!("Config save failed: {e}");
                        self.set_warning(Some(format!("Failed saving configuration: {e}")));
                    }
                }
            }
        }
    }

    /// Background non-RT heavy DSP asset compiler (`ENG-H1`, `DSP-H1`):
    /// Loads & resamples WAV convolution IRs, custom `.wav`/`.sofa` HRIRs, and synthesizes
    /// 1025-tap Linear-Phase FIR kernels completely off audio threads, caching results by key.
    fn asset_loader_loop(self: Arc<Self>) {
        let conv_compiler = StereoConvolver::new(INTERNAL_SAMPLE_RATE);
        let mut conv_cache: HashMap<String, Option<Arc<LoadedImpulse>>> = HashMap::new();
        let mut hrtf_cache: HashMap<String, Option<Arc<LoadedImpulse>>> = HashMap::new();
        let mut fir_cache: HashMap<String, (EqProfile, Arc<LoadedImpulse>)> = HashMap::new();

        while !self.stop_flag.load(Ordering::Relaxed) {
            if !self.asset_dirty.swap(false, Ordering::AcqRel) {
                thread::park_timeout(Duration::from_millis(400));
                continue;
            }

            let cfg = self.config.read().clone();
            let matched = self.matched_autoswitch.read().clone();
            let all_presets = self.all_presets_for(&cfg);
            let primary_id = self.rt_state.lock().primary_device_id.clone();

            let mut compile_for_profile = |cache_id: &str, prof: &DeviceProfile| -> PreparedDeviceAssets {
                // 1. Convolution IR (cached — failed paths cached as `None` so never retried per tick!)
                let (conv_key, conv_ir) = if prof.convolution.enabled {
                    let desired = StereoConvolver::desired_key_for(&prof.convolution);
                    let ir = desired.as_ref().and_then(|key| {
                        conv_cache
                            .entry(key.clone())
                            .or_insert_with(|| {
                                if let Some(path) = key.strip_prefix("file:") {
                                    conv_compiler
                                        .load_wav_file(Path::new(path))
                                        .ok()
                                        .map(Arc::new)
                                } else {
                                    key.strip_prefix("preset:")
                                        .map(|p| Arc::new(conv_compiler.build_builtin_preset(p)))
                                }
                            })
                            .clone()
                    });
                    (desired, ir)
                } else {
                    (None, None)
                };

                // 2. Custom HRTF / SOFA HRIR
                let (hrtf_path, hrtf_ir) = if prof.binaural.enabled
                    && prof.binaural.profile == HrtfProfile::CustomSofa
                {
                    let desired = prof
                        .binaural
                        .sofa_file_path
                        .as_ref()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let ir = desired.as_ref().and_then(|p| {
                        hrtf_cache
                            .entry(p.clone())
                            .or_insert_with(|| {
                                let (ir_l, ir_r, _) = nada_dsp::hrtf::load_hrtf_impulses(
                                    Path::new(p),
                                    INTERNAL_SAMPLE_RATE,
                                )
                                .ok()?;
                                conv_compiler
                                    .compile_impulse_from_stereo("CustomHRTF", &ir_l, &ir_r, true)
                                    .ok()
                                    .map(Arc::new)
                            })
                            .clone()
                    });
                    (desired, ir)
                } else {
                    (None, None)
                };

                // 3. Linear-Phase 1025-tap FIR kernel
                let active_eq = prof.active_eq();
                let fir_ir = if active_eq.phase_mode == PhaseMode::LinearPhase {
                    let cached_match = fir_cache
                        .get(cache_id)
                        .filter(|(p, _)| p == active_eq)
                        .map(|(_, ir)| Arc::clone(ir));
                    if let Some(ir) = cached_match {
                        Some(ir)
                    } else {
                        let fir = nada_dsp::eq::synthesize_linear_phase_fir(
                            active_eq,
                            INTERNAL_SAMPLE_RATE as f32,
                        );
                        if let Ok(compiled) = conv_compiler
                            .compile_impulse_from_stereo("LinearPhaseEQ", &fir, &fir, false)
                        {
                            let arc = Arc::new(compiled);
                            fir_cache.insert(
                                cache_id.to_string(),
                                (active_eq.clone(), Arc::clone(&arc)),
                            );
                            Some(arc)
                        } else {
                            None
                        }
                    }
                } else {
                    None
                };

                PreparedDeviceAssets {
                    conv_key,
                    conv_ir,
                    hrtf_path,
                    hrtf_ir,
                    fir_ir,
                }
            };

            // Compile for every device profile in config (and update preview slot for primary device)
            let p_key = primary_id.as_deref().unwrap_or("master_preview");
            for (dev_id, base_prof) in &cfg.devices {
                let (eff_prof, _) = compute_effective_profile(
                    base_prof,
                    &cfg.master_autoeq,
                    matched.as_ref(),
                    &all_presets,
                );
                let prepared = compile_for_profile(dev_id, &eff_prof);
                let slot = self.get_or_create_device_assets_slot(dev_id);
                slot.publish(prepared.clone());
                if dev_id == p_key {
                    self.preview_assets_slot.publish(prepared);
                }
            }
        }
    }

    /// Background Discovery Thread (`nada-discovery`):
    /// Handles COM enumeration, `sysinfo`, foreground auto-switch, OS volume sync,
    /// exponential worker backoff (`ENG-H3`), and spawning/reaping stream workers off RT threads.
    fn discovery_loop(self: Arc<Self>) {
        let _ = wasapi::initialize_mta();

        let enumerator = DeviceEnumerator::new().ok();
        let dirty_a = Arc::clone(&self.device_dirty);
        let dirty_b = Arc::clone(&self.device_dirty);
        let dirty_c = Arc::clone(&self.device_dirty);
        let dirty_d = Arc::clone(&self.device_dirty);
        let reset_a = Arc::clone(&self.backoff_reset);
        let reset_b = Arc::clone(&self.backoff_reset);
        let reset_c = Arc::clone(&self.backoff_reset);
        let _event_reg = enumerator.as_ref().and_then(|en| {
            let mut cbs = DeviceEventCallbacks::new();
            cbs.set_device_added_callback(move |_| {
                dirty_a.store(true, Ordering::Relaxed);
                reset_a.store(true, Ordering::Relaxed);
            });
            cbs.set_device_removed_callback(move |_| {
                dirty_b.store(true, Ordering::Relaxed);
                reset_b.store(true, Ordering::Relaxed);
            });
            cbs.set_device_state_callback(move |_, _| {
                dirty_c.store(true, Ordering::Relaxed);
                reset_c.store(true, Ordering::Relaxed);
            });
            cbs.set_default_device_callback(move |_, _, _| dirty_d.store(true, Ordering::Relaxed));
            en.register_notification_callback(cbs).ok()
        });

        let mut scanner = SessionScanner::new();
        let unmasking_bus = Arc::new(UnmaskingBus::new());
        let mut discovered_render: Vec<DiscoveredDevice> = Vec::new();
        let mut discovered_capture: Vec<DiscoveredDevice> = Vec::new();
        let mut last_device_scan = Instant::now() - Duration::from_secs(30);
        let mut last_applied_passive_default: Option<String> = None;
        let mut passive_capture_dev: Option<String> = None;
        let mut passive_capture_alive = false;
        let mut last_mode = EngineMode::PassiveMonitor;
        let mut last_foreground_exe: Option<String> = None;
        let mut worker_backoff: HashMap<String, (u32, Instant)> = HashMap::new();
        let mut app_last_active: HashMap<u32, Instant> = HashMap::new();

        while !self.stop_flag.load(Ordering::Relaxed) {
            let now = Instant::now();
            if self.backoff_reset.swap(false, Ordering::Relaxed) {
                worker_backoff.clear();
            }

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
                                DeviceProfile::new(
                                    "master_preview",
                                    "Studio DSP Bus (Virtual Preview)",
                                )
                            });
                    }
                }
                last_device_scan = now;
            }

            let cfg_snap = self.config.read().clone();
            let primary_decision = resolve_primary_and_mirrors(&discovered_render, &cfg_snap);
            let active_procs = scanner.scan_active_processes(None);
            if let Some(map) = scanner.take_updated_pid_root_map() {
                *self.pid_root_map.write() = map;
            }

            // Query foreground exe AND expire it if the matched game/app closed (`AUX-M8`)
            if let Some(fg) = foreground_watcher::query_foreground_exe(&scanner) {
                last_foreground_exe = Some(fg);
            } else if let Some(ref prev_fg) = last_foreground_exe
                && !scanner.is_exe_running(prev_fg)
            {
                last_foreground_exe = None;
            }

            let matched_rule = if cfg_snap.foreground_autoswitch_enabled {
                last_foreground_exe
                    .as_deref()
                    .and_then(|fg| {
                        foreground_watcher::match_autoswitch_rule(fg, &cfg_snap.foreground_rules)
                    })
                    .cloned()
            } else {
                None
            };
            {
                let mut m_guard = self.matched_autoswitch.write();
                if *m_guard != matched_rule {
                    *m_guard = matched_rule.clone();
                    self.wake_asset_thread();
                }
            }
            let active_autoswitch_label = matched_rule.as_ref().map(|r| {
                let label = if r.display_name.trim().is_empty() {
                    &r.exe_name
                } else {
                    &r.display_name
                };
                format!("Auto-Switch: {label}")
            });

            let all_presets = self.all_presets_for(&cfg_snap);

            if cfg_snap.engine_mode == EngineMode::PassiveMonitor {
                scanner.sync_os_session_volumes(&cfg_snap.app_rules, false);
            } else if last_mode == EngineMode::PassiveMonitor {
                scanner.sync_os_session_volumes(&cfg_snap.app_rules, true);
            }
            last_mode = cfg_snap.engine_mode;

            let any_solo = cfg_snap.app_rules.values().any(|r| r.solo);
            let mut live_apps = Vec::with_capacity(active_procs.len());
            let mut active_pids = HashSet::new();
            let mut new_app_routing: HashMap<u32, (bool, Vec<String>)> = HashMap::new();
            let mut needed_app_spawns: Vec<(u32, String, AppRule, bool)> = Vec::new();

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
                    .unwrap_or_else(|| {
                        AppRule::new(proc.exe_name.clone(), proc.display_name.clone())
                    });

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
                    if app_is_playing {
                        app_last_active.insert(rpid, now);
                    }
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
            app_last_active.retain(|pid, _| active_pids.contains(pid));

            let preview_key = primary_decision
                .primary_device_id
                .as_deref()
                .unwrap_or("master_preview");
            let base_preview = cfg_snap
                .devices
                .get(preview_key)
                .cloned()
                .unwrap_or_else(|| DeviceProfile::new(preview_key, "Studio DSP Bus"));
            let (eff_preview_prof, eff_preview_autoeq) = compute_effective_profile(
                &base_preview,
                &cfg_snap.master_autoeq,
                matched_rule.as_ref(),
                &all_presets,
            );
            self.preview_profile_slot
                .publish_if_changed(&eff_preview_prof);
            self.preview_autoeq_slot
                .publish_if_changed(&eff_preview_autoeq);

            let mut drop_captures: Vec<CaptureStreamWorker> = Vec::new();
            let mut drop_renders: Vec<OutputRenderWorker> = Vec::new();

            let can_retry = |backoff_map: &HashMap<String, (u32, Instant)>, bk: &str| -> bool {
                backoff_map.get(bk).is_none_or(|&(_, next_at)| now >= next_at)
            };
            let record_fail = |backoff_map: &mut HashMap<String, (u32, Instant)>, bk: String| {
                let entry = backoff_map.entry(bk).or_insert((0, now));
                entry.0 = entry.0.saturating_add(1);
                let delay_ms = 500u64.saturating_mul(1u64 << entry.0.min(6)).min(32_000);
                entry.1 = now + Duration::from_millis(delay_ms);
            };

            match cfg_snap.engine_mode {
                EngineMode::PassiveMonitor => {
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
                    let passive_bk = format!(
                        "passive:{}",
                        desired_cap.as_deref().unwrap_or("default")
                    );
                    let passive_failed = self
                        .rt_state
                        .lock()
                        .passive_capture
                        .as_ref()
                        .is_some_and(|c| c.is_failed());
                    if passive_failed {
                        record_fail(&mut worker_backoff, passive_bk.clone());
                    }
                    let new_passive = if (passive_capture_dev != desired_cap
                        || !passive_capture_alive
                        || passive_failed)
                        && can_retry(&worker_backoff, &passive_bk)
                    {
                        passive_capture_dev = desired_cap.clone();
                        passive_capture_alive = true;
                        Some(CaptureStreamWorker::spawn_endpoint_loopback(desired_cap))
                    } else {
                        None
                    };

                    {
                        let mut rt = self.rt_state.lock();
                        rt.engine_mode = EngineMode::PassiveMonitor;
                        rt.global_bypass = cfg_snap.global_bypass;
                        rt.primary_device_id = primary_decision.primary_device_id.clone();
                        rt.mirror_device_ids = primary_decision.mirror_device_ids.clone();
                        rt.app_routing = new_app_routing;
                        if let Some(cap) = new_passive
                            && let Some(old) = rt.passive_capture.replace(cap)
                        {
                            drop_captures.push(old);
                        } else if passive_failed && let Some(old) = rt.passive_capture.take() {
                            passive_capture_alive = false;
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

                    // Strict Watchdog Invariant (`AUX-H4`): NEVER switch default audio to sink unless watchdog armed!
                    if let Some(ref sink_id) = cfg_snap.virtual_sink_id {
                        let vmic_id = cfg_snap.mic.output_virtual_mic_id.as_deref();
                        let sink_is_active = discovered_render
                            .iter()
                            .any(|d| d.is_active && d.device_id == *sink_id);
                        if sink_is_active {
                            let mut armed_ok = self.watchdog.lock().is_armed();
                            if !armed_ok {
                                if let Some(ref phys_id) = primary_decision.primary_device_id {
                                    let roles =
                                        Self::build_safe_restore_roles(sink_id, vmic_id, phys_id);
                                    match self.watchdog.lock().arm(sink_id, vmic_id, roles) {
                                        Ok(()) => armed_ok = true,
                                        Err(e) => {
                                            log::error!(
                                                "Watchdog arm failed in discovery; reverting to PassiveMonitor: {e}"
                                            );
                                            self.set_warning(Some(format!(
                                                "Safety Watchdog could not arm ({e}); stayed in safe Monitor mode"
                                            )));
                                            let _ = self.set_engine_mode(
                                                EngineMode::PassiveMonitor,
                                                None,
                                            );
                                        }
                                    }
                                } else {
                                    self.set_warning(Some(
                                        "No active physical playback device for Watchdog fallback; staying safe in Monitor mode"
                                            .into(),
                                    ));
                                }
                            }

                            if armed_ok {
                                let cur_default = discovered_render
                                    .iter()
                                    .find(|d| d.is_system_default)
                                    .map(|d| d.device_id.as_str());
                                if cur_default != Some(sink_id.as_str()) {
                                    let src_phys = cur_default
                                        .filter(|id| {
                                            !is_forbidden_output_device(id, Some(sink_id), vmic_id)
                                        })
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
                                        thread::sleep(Duration::from_millis(100));
                                    }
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

                    // Record exponential backoff for any newly failed workers (`ENG-H3`)
                    // and reap per-app capture threads that stayed silent beyond IDLE_APP_CAPTURE_TIMEOUT.
                    let mut failed_pids: Vec<u32> = Vec::new();
                    let mut idle_expired_pids: HashSet<u32> = HashSet::new();
                    for (&pid, &failed) in &existing_apps {
                        if failed {
                            failed_pids.push(pid);
                            record_fail(&mut worker_backoff, format!("pid:{pid}"));
                        } else if app_last_active
                            .get(&pid)
                            .is_none_or(|&t| now.duration_since(t) >= IDLE_APP_CAPTURE_TIMEOUT)
                        {
                            idle_expired_pids.insert(pid);
                        }
                    }
                    let mut failed_render_ids: Vec<String> = Vec::new();
                    for (id, &(failed, _, _)) in &existing_renders {
                        if failed {
                            failed_render_ids.push(id.clone());
                            record_fail(&mut worker_backoff, format!("render:{id}"));
                        }
                    }

                    let mut newly_spawned_apps = Vec::new();
                    for (pid, key, rule, is_playing) in &needed_app_spawns {
                        let bk = format!("pid:{pid}");
                        let needs_spawn = match existing_apps.get(pid) {
                            None => *is_playing,
                            Some(&failed) => failed,
                        };
                        if needs_spawn && can_retry(&worker_backoff, &bk) {
                            app_last_active.insert(*pid, now);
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
                        let (eff_prof, eff_autoeq) = compute_effective_profile(
                            &base_prof,
                            &cfg_snap.master_autoeq,
                            matched_rule.as_ref(),
                            &all_presets,
                        );

                        let bk = format!("render:{out_id}");
                        let (needs_spawn, config_changed) = match existing_renders.get(out_id) {
                            None => (true, false),
                            Some(&(failed, req_excl, q)) => {
                                let changed = req_excl != eff_prof.exclusive_mode
                                    || q != cfg_snap.resampler_quality;
                                (failed || changed, changed)
                            }
                        };
                        if needs_spawn && (config_changed || can_retry(&worker_backoff, &bk)) {
                            let assets_slot = self.get_or_create_device_assets_slot(out_id);
                            newly_spawned_renders.push((
                                out_id.clone(),
                                OutputRenderWorker::spawn(
                                    out_id.clone(),
                                    eff_prof,
                                    Arc::clone(&self.global_bypass),
                                    Arc::new(VersionedSlot::new(eff_autoeq)),
                                    assets_slot,
                                    cfg_snap.resampler_quality,
                                    Arc::clone(&self.shared_sys_vol),
                                ),
                            ));
                        } else if existing_renders.contains_key(out_id) {
                            render_updates.insert(out_id.clone(), (eff_prof, eff_autoeq));
                        }
                    }

                    let spawned_any_render = !newly_spawned_renders.is_empty();
                    {
                        let mut rt = self.rt_state.lock();
                        rt.engine_mode = EngineMode::ActiveVirtualSink;
                        rt.global_bypass = cfg_snap.global_bypass;
                        rt.primary_device_id = primary_decision.primary_device_id.clone();
                        rt.mirror_device_ids = primary_decision.mirror_device_ids.clone();
                        rt.app_routing = new_app_routing;

                        if let Some(old_passive) = rt.passive_capture.take() {
                            drop_captures.push(old_passive);
                        }

                        // Remove exited, failed, OR idle-expired app captures
                        // (so silent background chat apps release threads & buffers until audio returns)
                        let stale_pids: Vec<u32> = rt
                            .app_captures
                            .keys()
                            .copied()
                            .filter(|p| {
                                !active_pids.contains(p)
                                    || failed_pids.contains(p)
                                    || idle_expired_pids.contains(p)
                            })
                            .collect();
                        for sp in stale_pids {
                            if let Some((_, w)) = rt.app_captures.remove(&sp) {
                                drop_captures.push(w);
                            }
                            if failed_pids.contains(&sp) || idle_expired_pids.contains(&sp) {
                                app_last_active.remove(&sp);
                            }
                        }
                        for (pid, _, rule, _) in needed_app_spawns {
                            if let Some((_, w)) = rt.app_captures.get(&pid) {
                                w.target_rule.publish_if_changed(&rule);
                            }
                        }
                        for (pid, key, w) in newly_spawned_apps {
                            if let Some((_, old)) = rt.app_captures.insert(pid, (key, w)) {
                                drop_captures.push(old);
                            }
                        }

                        let stale_renders: Vec<String> = rt
                            .render_workers
                            .keys()
                            .filter(|id| {
                                !needed_outputs.contains(*id)
                                    || failed_render_ids.contains(*id)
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
                                w.profile.publish_if_changed(&prof);
                                w.master_autoeq.publish_if_changed(&aeq);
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
                        self.wake_asset_thread();
                    }
                }
            }

            // Reap/join stopped workers on a background reaper thread so discovery never stalls (`ENG-H3`)
            if !drop_captures.is_empty() || !drop_renders.is_empty() {
                let _ = thread::Builder::new()
                    .name("nada-worker-reaper".into())
                    .spawn(move || {
                        drop(drop_captures);
                        drop(drop_renders);
                    });
            }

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
                config_rev: self.config_rev(),
                last_warning: self.last_warning.read().clone(),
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

            for _ in 0..4 {
                if self.stop_flag.load(Ordering::Relaxed)
                    || self.device_dirty.load(Ordering::Relaxed)
                {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Dedicated Real-Time Audio & Visualizer Pump (`nada-rt-pump`, MMCSS `"Pro Audio"`):
    /// Runs on a rock-steady 3.0 ms High-Resolution Waitable Timer with revision-gated updates
    /// (ZERO per-tick cloning, ZERO file I/O, ZERO HashMap cloning, ZERO telemetry heap reallocs!).
    fn rt_pump_loop(self: Arc<Self>) {
        let _mmcss = RtAudioThreadGuard::enter_pro_audio();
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

        const MAX_DRAIN_FRAMES: usize = 4096;
        let mut pre_buf = vec![0.0f32; MAX_DRAIN_FRAMES * 2];
        let mut post_buf = vec![0.0f32; MAX_DRAIN_FRAMES * 2];
        let mut device_mix_buffers: HashMap<String, Vec<f32>> = HashMap::new();
        let mut active_output_devs: HashSet<String> = HashSet::new();
        let mut app_mix_states: HashMap<u32, AppMixStreamState> = HashMap::new();
        let mut active_meter_vec: AppMeterList = Vec::with_capacity(32);
        let mut mix_frame_accum: f64 = 0.0;
        let mut synth_sample_clock: u64 = 0;

        let mut preview_prof_rev = 0u64;
        let mut preview_aeq_rev = 0u64;
        let mut preview_assets_rev = 0u64;
        let mut learning_reference = false;

        let mut last_tick = Instant::now();
        let mut last_audio_rx = Instant::now();
        let mut last_vis_publish = Instant::now() - Duration::from_millis(20);
        let mut last_hearing_sync = Instant::now() - Duration::from_secs(1);

        while !self.stop_flag.load(Ordering::Relaxed) {
            let now = Instant::now();
            let dt_sec_f64 = now
                .duration_since(last_tick)
                .as_secs_f64()
                .clamp(0.0005, 0.045);
            let dt_sec = dt_sec_f64 as f32;
            last_tick = now;

            if now.duration_since(last_hearing_sync) >= Duration::from_millis(500) {
                let h_cfg = self.config.read().hearing_safety.clone();
                analyzer.update_hearing_config(h_cfg);
                last_hearing_sync = now;
            }
            if self.reset_dose_flag.swap(false, Ordering::Relaxed) {
                analyzer.reset_hearing_dose();
            }

            // Revision-gated zero-clone preview DSP updates (`ENG-H1`)
            if let Some(prof) = self.preview_profile_slot.get_if_newer(&mut preview_prof_rev) {
                passive_preview_dsp.update_profile_rt(&prof);
            }
            if let Some(assets) = self
                .preview_assets_slot
                .get_if_newer(&mut preview_assets_rev)
            {
                passive_preview_dsp.install_prepared_assets(
                    assets.conv_key.clone(),
                    assets.conv_ir.clone(),
                    assets.hrtf_path.clone(),
                    assets.hrtf_ir.clone(),
                    assets.fir_ir.as_ref(),
                );
            }
            if let Some(aeq) = self.preview_autoeq_slot.get_if_newer(&mut preview_aeq_rev) {
                learning_reference = aeq.learning_reference;
                passive_preview_dsp.update_master_autoeq((*aeq).clone());
            }
            let bypass = self.global_bypass.load(Ordering::Relaxed);
            passive_preview_dsp.set_global_bypass(bypass);

            let mut pushed_audio = false;
            let mut sleep_ms = 3.0f32;
            let vis_on = self.visualizer_active.load(Ordering::Relaxed);
            let (sys_vol, sys_muted) = (
                self.shared_sys_vol.volume(),
                self.shared_sys_vol.is_muted(),
            );
            passive_preview_dsp.update_system_volume(sys_vol, sys_muted, true);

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

                {
                    let mut rt = self.rt_state.lock();
                    if rt.engine_mode == EngineMode::ActiveVirtualSink {
                        for worker in rt.render_workers.values_mut() {
                            for &s in &pre_buf[..sample_count] {
                                let _ = worker.producer.push(s);
                            }
                        }
                    }
                }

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
                if learning_reference {
                    *self.learned_reference.write() = passive_preview_dsp.learned_reference_db();
                }
                pushed_audio = true;
                last_audio_rx = now;
            } else {
                let mut rt = self.rt_state.lock();
                match rt.engine_mode {
                    EngineMode::PassiveMonitor => {
                        mix_frame_accum = 0.0;
                        app_mix_states.clear();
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
                        drop(rt);

                        if total_avail > 0 {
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
                            if learning_reference {
                                *self.learned_reference.write() =
                                    passive_preview_dsp.learned_reference_db();
                            }
                            pushed_audio = true;
                            last_audio_rx = now;
                        } else if !vis_on
                            && now.duration_since(last_audio_rx) >= Duration::from_millis(500)
                        {
                            sleep_ms = 12.0;
                        } else if now.duration_since(last_audio_rx) >= Duration::from_millis(24) {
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
                        mix_frame_accum += dt_sec_f64 * (INTERNAL_SAMPLE_RATE as f64);
                        let mix_frames = (mix_frame_accum.floor() as usize).min(MAX_DRAIN_FRAMES);
                        mix_frame_accum -= mix_frames as f64;
                        let mix_samples = mix_frames * 2;

                        // Struct split-borrow eliminates `rt.app_routing.clone()` on every 3ms tick (`ENG-H2`)!
                        let RtAudioState {
                            app_captures,
                            app_routing,
                            render_workers,
                            primary_device_id,
                            ..
                        } = &mut *rt;

                        app_mix_states.retain(|pid, _| app_captures.contains_key(pid));
                        active_meter_vec.clear();
                        let mut mixed_any = false;
                        active_output_devs.clear();

                        if mix_frames > 0 && !app_captures.is_empty() {
                            pre_buf[..mix_samples].fill(0.0);
                            post_buf[..mix_samples].fill(0.0);
                            for buf in device_mix_buffers.values_mut() {
                                if buf.len() < mix_samples {
                                    buf.resize(mix_samples, 0.0);
                                }
                                buf[..mix_samples].fill(0.0);
                            }

                            for (&pid, (_, worker)) in app_captures.iter_mut() {
                                let p_peak =
                                    f32::from_bits(worker.peak_bits.load(Ordering::Relaxed));
                                let p_duck =
                                    f32::from_bits(worker.duck_bits.load(Ordering::Relaxed));
                                active_meter_vec.push((pid, p_peak, p_peak, p_duck));

                                let (muted_by_solo, targets) = app_routing
                                    .get(&pid)
                                    .map(|(m, t)| (*m, t.as_slice()))
                                    .unwrap_or((false, &[]));
                                let st = app_mix_states.entry(pid).or_default();
                                if drain_app_into_mix(
                                    st,
                                    &mut worker.consumer,
                                    mix_frames,
                                    muted_by_solo,
                                    &mut pre_buf[..mix_samples],
                                    &mut post_buf[..mix_samples],
                                    targets,
                                    &mut device_mix_buffers,
                                    &mut active_output_devs,
                                ) {
                                    mixed_any = true;
                                }
                            }

                            if mixed_any {
                                for (dev_id, worker) in render_workers.iter_mut() {
                                    if active_output_devs.contains(dev_id.as_str())
                                        && let Some(mix) = device_mix_buffers.get(dev_id.as_str())
                                    {
                                        for &s in &mix[..mix_samples] {
                                            let _ = worker.producer.push(s);
                                        }
                                    }
                                }
                            }
                        }

                        let app_captures_empty = app_captures.is_empty();
                        let primary_telemetry = if mixed_any {
                            primary_device_id
                                .as_ref()
                                .and_then(|pid| render_workers.get(pid))
                                .map(|w| {
                                    (
                                        f32::from_bits(w.live_lufs_bits.load(Ordering::Relaxed)),
                                        *w.live_autoeq_gains.lock(),
                                        w.live_freeze.load(Ordering::Relaxed),
                                        *w.learned_ref_db.lock(),
                                    )
                                })
                        } else {
                            None
                        };
                        drop(rt);

                        {
                            let mut dst = self.app_meters.write();
                            dst.clear();
                            dst.extend_from_slice(&active_meter_vec);
                        }

                        if mixed_any {
                            passive_preview_dsp
                                .process_interleaved_stereo(&mut post_buf[..mix_samples]);
                            analyzer.ingest_stereo_samples(
                                &pre_buf[..mix_samples],
                                &post_buf[..mix_samples],
                            );
                            if let Some((lufs, gains, freeze, learned)) = primary_telemetry {
                                analyzer.set_short_term_lufs(lufs);
                                analyzer.set_autoeq_gains(gains, freeze);
                                if learning_reference {
                                    *self.learned_reference.write() = learned;
                                }
                            }
                            pushed_audio = true;
                            last_audio_rx = now;
                        } else if !vis_on
                            && app_captures_empty
                            && now.duration_since(last_audio_rx) >= Duration::from_millis(500)
                        {
                            sleep_ms = 12.0;
                        } else if now.duration_since(last_audio_rx) >= Duration::from_millis(24) {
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

            if pushed_audio
                && vis_on
                && now.duration_since(last_vis_publish) >= Duration::from_millis(12)
            {
                analyzer.refresh_spectrum_and_scope();
                let mut tel_guard = self.telemetry.write();
                analyzer.snapshot().clone_into(&mut tel_guard);
                tel_guard.system_volume = sys_vol;
                tel_guard.system_muted = sys_muted;
                last_vis_publish = now;
            }

            timer.sleep_ms(sleep_ms);
        }
    }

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
                {
                    let mut dst = self.app_meters.write();
                    dst.clear();
                    dst.extend_from_slice(&scratch);
                }
                timer.sleep_ms(15.0);
            } else {
                thread::sleep(Duration::from_millis(60));
            }
        }
    }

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
        || a.config_rev != b.config_rev
        || a.last_warning != b.last_warning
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

fn synthesize_studio_test_signal(buf: &mut [f32], clock: &mut u64, sr: f32) {
    use std::f32::consts::TAU;
    let mut noise_state = (*clock as u32)
        .wrapping_mul(1664525)
        .wrapping_add(1013904223);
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
