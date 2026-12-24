use nada_core::AppRule;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};
use wasapi::{DeviceEnumerator, Direction, SessionState};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::Interface;

#[derive(Debug, Clone)]
pub struct ActiveAudioProcess {
    /// Root application PID (used for `new_application_loopback_client(root_pid, true)` to capture child trees like Chrome/Electron)
    pub root_pid: u32,
    /// All distinct root PIDs belonging to this executable (handles multi-tree browsers/WebView2 cleanly)
    pub root_pids: Vec<u32>,
    pub session_pid: u32,
    pub exe_name: String,
    pub display_name: String,
    pub is_playing: bool,
    pub peak_level: f32,
}

const PROC_REFRESH_INTERVAL: Duration = Duration::from_millis(2000);

/// Scans all active Windows WASAPI playback sessions and resolves each session's PID to its
/// root process PID + persistent `.exe` executable name (excluding NadaEQ itself and PID 0).
pub struct SessionScanner {
    sys: Option<System>,
    self_pid: u32,
    last_audible: HashMap<String, Instant>,
    last_proc_refresh: Option<Instant>,
    cached_pid_root_map: HashMap<u32, u32>,
    pid_map_dirty: bool,
    /// Saved baseline `(orig_volume, orig_muted)` per PID before PassiveMonitor touches Windows Mixer (`AUX-M7`)
    os_baselines: HashMap<u32, (f32, bool)>,
}

impl Default for SessionScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionScanner {
    pub fn new() -> Self {
        let refresh = RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing());
        Self {
            sys: System::new_with_specifics(refresh).ok(),
            self_pid: std::process::id(),
            last_audible: HashMap::new(),
            last_proc_refresh: None,
            cached_pid_root_map: HashMap::new(),
            pid_map_dirty: false,
            os_baselines: HashMap::new(),
        }
    }

    fn refresh_sys_and_map(&mut self, now: Instant) {
        if let Some(ref mut sys) = self.sys {
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing(),
            );
        }
        self.cached_pid_root_map = self.compute_pid_root_map();
        self.last_proc_refresh = Some(now);
        self.pid_map_dirty = true;
    }

    /// Scan active sessions on a specific endpoint ID (or all active render endpoints if `None`).
    pub fn scan_active_processes(&mut self, target_device_id: Option<&str>) -> Vec<ActiveAudioProcess> {
        let _ = wasapi::initialize_mta();
        let now = Instant::now();
        let mut refreshed_this_tick = false;
        if self
            .last_proc_refresh
            .is_none_or(|t| now.duration_since(t) >= PROC_REFRESH_INTERVAL)
        {
            self.refresh_sys_and_map(now);
            refreshed_this_tick = true;
        }

        let Ok(enumerator) = DeviceEnumerator::new() else {
            return Vec::new();
        };

        let devices = if let Some(id) = target_device_id {
            match enumerator.get_device(id) {
                Ok(dev) => vec![dev],
                Err(_) => return Vec::new(),
            }
        } else {
            let Ok(col) = enumerator.get_device_collection(Direction::Render) else {
                return Vec::new();
            };
            col.into_iter().filter_map(Result::ok).collect()
        };

        // Deduplicate by lowercase exe_name (merging multiple browser tabs / subprocesses into one root app)
        self.last_audible
            .retain(|_, t| now.duration_since(*t) < Duration::from_secs(10));
        let mut by_exe: HashMap<String, ActiveAudioProcess> = HashMap::new();

        for dev in devices {
            let Ok(manager) = dev.get_iaudiosessionmanager() else {
                continue;
            };
            let Ok(sessions) = manager.get_audiosessionenumerator() else {
                continue;
            };

            for ctrl_res in &sessions {
                let Ok(ctrl) = ctrl_res else {
                    continue;
                };
                let state = ctrl.get_state().unwrap_or(SessionState::Expired);
                if state == SessionState::Expired {
                    continue;
                }
                let session_pid = ctrl.get_process_id().unwrap_or(0);
                if session_pid == 0 || session_pid == self_pid_guard(self.self_pid) {
                    continue;
                }
                if !refreshed_this_tick
                    && self
                        .sys
                        .as_ref()
                        .is_some_and(|sys| sys.process(Pid::from_u32(session_pid)).is_none())
                {
                    self.refresh_sys_and_map(now);
                    refreshed_this_tick = true;
                }
                let peak = ctrl
                    .get_audiometerinformation()
                    .ok()
                    .and_then(|m| m.get_peak_value().ok())
                    .unwrap_or(0.0);

                let (root_pid, exe_name, display_name) = self.resolve_root_process(session_pid);
                let lower_exe = exe_name.to_ascii_lowercase();
                // Always exclude NadaEQ itself, audiodg.exe, and OEM/system background audio services
                if root_pid == self.self_pid
                    || matches!(
                        lower_exe.as_str(),
                        "nada-eq.exe"
                            | "audiodg.exe"
                            | "rtkauduservice64.exe"
                            | "rtkuwp.exe"
                            | "acerpurifiedvoiceapp.exe"
                            | "nahimicservice.exe"
                            | "wavesmaxxaudioprocess.exe"
                            | "steelseriesggclient.exe"
                    )
                {
                    continue;
                }

                let audible_now = peak > 1e-4;
                if audible_now {
                    self.last_audible.insert(lower_exe.clone(), now);
                }
                let is_playing = audible_now
                    || self
                        .last_audible
                        .get(&lower_exe)
                        .is_some_and(|t| now.duration_since(*t) < Duration::from_millis(1500));
                // Keep active user sessions & paused user apps while hiding idle OS/background helpers
                if !is_playing
                    && matches!(
                        lower_exe.as_str(),
                        "svchost.exe"
                            | "system"
                            | "explorer.exe"
                            | "shellexperiencehost.exe"
                            | "copilotapphost.exe"
                            | "steelseriessonar.exe"
                    )
                {
                    continue;
                }

                by_exe
                    .entry(lower_exe)
                    .and_modify(|existing| {
                        if !existing.root_pids.contains(&root_pid) {
                            existing.root_pids.push(root_pid);
                        }
                        if peak > existing.peak_level {
                            existing.root_pid = root_pid;
                            existing.session_pid = session_pid;
                            existing.peak_level = peak;
                        }
                        existing.is_playing = existing.is_playing || is_playing;
                    })
                    .or_insert(ActiveAudioProcess {
                        root_pid,
                        root_pids: vec![root_pid],
                        session_pid,
                        exe_name,
                        display_name,
                        is_playing,
                        peak_level: peak,
                    });
            }
        }

        let mut list: Vec<ActiveAudioProcess> = by_exe.into_values().collect();
        list.sort_by(|a, b| {
            b.is_playing
                .cmp(&a.is_playing)
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        list
    }

    /// Return the updated `session_pid -> root_pid` map if refreshed since the last call.
    pub fn take_updated_pid_root_map(&mut self) -> Option<HashMap<u32, u32>> {
        if self.pid_map_dirty {
            self.pid_map_dirty = false;
            Some(self.cached_pid_root_map.clone())
        } else {
            None
        }
    }

    /// Build a lightweight `session_pid -> root_pid` map for the 60 Hz `FastMeterPoller`
    /// so high-FPS per-app metering never has to invoke `sysinfo` process refreshes.
    pub fn build_pid_root_map(&self) -> HashMap<u32, u32> {
        if !self.cached_pid_root_map.is_empty() {
            self.cached_pid_root_map.clone()
        } else {
            self.compute_pid_root_map()
        }
    }

    fn compute_pid_root_map(&self) -> HashMap<u32, u32> {
        let mut map = HashMap::new();
        let Some(ref sys) = self.sys else {
            return map;
        };
        for &pid in sys.processes().keys() {
            let pid_u32 = pid.as_u32();
            if pid_u32 == 0 || pid_u32 == self.self_pid {
                continue;
            }
            let (root, exe, _) = self.resolve_root_process(pid_u32);
            if root != self.self_pid
                && !exe.eq_ignore_ascii_case("nada-eq.exe")
                && !exe.eq_ignore_ascii_case("audiodg.exe")
            {
                map.insert(pid_u32, root);
            }
        }
        map
    }

    /// Resolve any Windows PID to its root executable name (used by Foreground Watcher & OS Volume Sync).
    pub fn resolve_process_exe(&self, pid: u32) -> Option<String> {
        let sys = self.sys.as_ref()?;
        let mut current = Pid::from_u32(pid);
        let proc_info = sys.process(current)?;
        let exe_name = proc_info.name().to_string_lossy().to_string();
        for _ in 0..8 {
            if let Some(parent_pid) = sys.process(current).and_then(|p| p.parent())
                && let Some(parent_proc) = sys.process(parent_pid)
                && parent_proc
                    .name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&exe_name)
            {
                current = parent_pid;
                continue;
            }
            break;
        }
        Some(exe_name)
    }

    /// Check whether an executable name currently has at least one running process (`AUX-M8`).
    pub fn is_exe_running(&self, exe_lower: &str) -> bool {
        let Some(ref sys) = self.sys else {
            return false;
        };
        sys.processes()
            .values()
            .any(|p| p.name().to_string_lossy().eq_ignore_ascii_case(exe_lower))
    }

    /// Sync per-app Volume (0..=1.0) and Mute/Solo to Windows WASAPI `ISimpleAudioVolume`
    /// in `PassiveMonitor` while recording each PID's original baseline (`AUX-M7`), restoring
    /// baselines when rules/solo clear or unity when entering `ActiveVirtualSink`.
    pub fn sync_os_session_volumes(
        &mut self,
        app_rules: &HashMap<String, AppRule>,
        restore_unity: bool,
    ) {
        if app_rules.is_empty() && !restore_unity && self.os_baselines.is_empty() {
            return;
        }
        let _ = wasapi::initialize_mta();
        let any_solo = !restore_unity && app_rules.values().any(|r| r.solo);
        let mut seen_pids = std::collections::HashSet::new();

        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            let Ok(col) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return;
            };
            let count = col.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = col.Item(i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(ses_enum) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let scount = ses_enum.GetCount().unwrap_or(0);
                for s in 0..scount {
                    let Ok(ctrl) = ses_enum.GetSession(s) else {
                        continue;
                    };
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if pid == 0 || pid == self.self_pid {
                        continue;
                    }
                    seen_pids.insert(pid);
                    let Some(exe) = self.resolve_process_exe(pid) else {
                        continue;
                    };
                    let key = exe.to_ascii_lowercase();
                    if key == "nada-eq.exe" {
                        continue;
                    }
                    let Ok(vol_ctrl) = ctrl.cast::<ISimpleAudioVolume>() else {
                        continue;
                    };

                    if restore_unity {
                        if self.os_baselines.remove(&pid).is_some() || app_rules.contains_key(&key)
                        {
                            let _ = vol_ctrl.SetMasterVolume(1.0, std::ptr::null());
                            let _ = vol_ctrl.SetMute(false, std::ptr::null());
                        }
                        continue;
                    }

                    if let Some(rule) = app_rules.get(&key) {
                        if !self.os_baselines.contains_key(&pid)
                            && let (Ok(cv), Ok(cm)) =
                                (vol_ctrl.GetMasterVolume(), vol_ctrl.GetMute())
                        {
                            self.os_baselines.insert(pid, (cv, cm.as_bool()));
                        }
                        let target_vol = rule.volume.clamp(0.0, 1.0);
                        let target_mute = rule.muted || (any_solo && !rule.solo);
                        if let Ok(cur_vol) = vol_ctrl.GetMasterVolume()
                            && (cur_vol - target_vol).abs() > 0.01
                        {
                            let _ = vol_ctrl.SetMasterVolume(target_vol, std::ptr::null());
                        }
                        if let Ok(cur_mute) = vol_ctrl.GetMute()
                            && cur_mute.as_bool() != target_mute
                        {
                            let _ = vol_ctrl.SetMute(target_mute, std::ptr::null());
                        }
                    } else if any_solo {
                        // Solo must mute unruled sessions too, preserving their original baseline (`AUX-M7`)
                        if !self.os_baselines.contains_key(&pid)
                            && let (Ok(cv), Ok(cm)) =
                                (vol_ctrl.GetMasterVolume(), vol_ctrl.GetMute())
                        {
                            self.os_baselines.insert(pid, (cv, cm.as_bool()));
                        }
                        if let Ok(cur_mute) = vol_ctrl.GetMute()
                            && !cur_mute.as_bool()
                        {
                            let _ = vol_ctrl.SetMute(true, std::ptr::null());
                        }
                    } else if let Some((orig_v, orig_m)) = self.os_baselines.remove(&pid) {
                        // Rule was removed or Solo turned off -> restore original OS mixer baseline!
                        let _ = vol_ctrl.SetMasterVolume(orig_v.clamp(0.0, 1.0), std::ptr::null());
                        let _ = vol_ctrl.SetMute(orig_m, std::ptr::null());
                    }
                }
            }
        }
        self.os_baselines.retain(|pid, _| seen_pids.contains(pid));
    }

    /// Walk up the parent chain while the parent has the exact same executable name
    /// (critical for Chrome, Edge, Discord, Spotify, Firefox audio subprocesses!).
    fn resolve_root_process(&self, pid: u32) -> (u32, String, String) {
        let Some(ref sys) = self.sys else {
            let fallback = format!("app_{pid}.exe");
            return (pid, fallback.clone(), fallback);
        };
        let mut current = Pid::from_u32(pid);
        let Some(proc_info) = sys.process(current) else {
            let fallback = format!("app_{pid}.exe");
            return (pid, fallback.clone(), fallback);
        };

        let exe_name = proc_info.name().to_string_lossy().to_string();

        // Walk upward to top-most ancestor with identical executable name
        for _ in 0..8 {
            if let Some(parent_pid) = sys.process(current).and_then(|p| p.parent())
                && let Some(parent_proc) = sys.process(parent_pid)
                    && parent_proc
                        .name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&exe_name)
                    {
                        current = parent_pid;
                        continue;
                    }
            break;
        }

        let display_name = prettify_exe_name(&exe_name);
        (current.as_u32(), exe_name, display_name)
    }
}

/// High-frequency (60+ Hz) lightweight per-app peak meter poller for `PassiveMonitor` mode.
/// Caches WASAPI `IAudioMeterInformation` COM handles on a dedicated MTA thread and reads
/// shared-memory peak floats (`< 2 µs` per app) without ever touching `sysinfo`.
#[derive(Default)]
pub struct FastMeterPoller {
    handles: Vec<(u32, IAudioMeterInformation)>,
    smoothed: HashMap<u32, f32>,
}

impl FastMeterPoller {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn refresh_handles(&mut self, session_to_root: &HashMap<u32, u32>, self_pid: u32) {
        self.handles.clear();
        let _ = wasapi::initialize_mta();
        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            let Ok(col) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return;
            };
            let count = col.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = col.Item(i) else { continue };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(ses_enum) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let scount = ses_enum.GetCount().unwrap_or(0);
                for s in 0..scount {
                    let Ok(ctrl) = ses_enum.GetSession(s) else {
                        continue;
                    };
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if pid == 0 || pid == self_pid {
                        continue;
                    }
                    let Some(&root_pid) = session_to_root.get(&pid) else {
                        continue;
                    };
                    if let Ok(meter) = ctrl.cast::<IAudioMeterInformation>() {
                        self.handles.push((root_pid, meter));
                    }
                }
            }
        }
        let active_roots: std::collections::HashSet<u32> =
            self.handles.iter().map(|(r, _)| *r).collect();
        self.smoothed.retain(|k, _| active_roots.contains(k));
    }

    /// Poll all cached `IAudioMeterInformation` endpoints (~66 Hz) with smooth fast-attack / exponential release.
    pub fn poll_peaks(&mut self, out: &mut Vec<(u32, f32, f32, f32)>) {
        out.clear();
        if self.handles.is_empty() {
            return;
        }
        let mut frame_max: HashMap<u32, f32> = HashMap::with_capacity(self.handles.len());
        for (root_pid, meter) in &self.handles {
            if let Ok(p) = unsafe { meter.GetPeakValue() } {
                let entry = frame_max.entry(*root_pid).or_insert(0.0);
                if p > *entry {
                    *entry = p;
                }
            }
        }
        for (root_pid, raw) in frame_max {
            let prev = self.smoothed.get(&root_pid).copied().unwrap_or(0.0);
            let next = if raw >= prev {
                raw
            } else {
                prev * 0.84 + raw * 0.16
            };
            let clamped = if next < 1e-4 { 0.0 } else { next.min(1.0) };
            self.smoothed.insert(root_pid, clamped);
            out.push((root_pid, clamped, clamped, 0.0));
        }
    }
}

fn self_pid_guard(pid: u32) -> u32 {
    pid
}

pub fn prettify_exe_name(exe: &str) -> String {
    let stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    match stem.to_ascii_lowercase().as_str() {
        "spotify" => "Spotify".into(),
        "discord" | "discordptb" | "discordcanary" => "Discord".into(),
        "chrome" => "Google Chrome".into(),
        "msedge" => "Microsoft Edge".into(),
        "firefox" => "Mozilla Firefox".into(),
        "brave" => "Brave Browser".into(),
        "valorant-win64-shipping" => "VALORANT".into(),
        "cs2" => "Counter-Strike 2".into(),
        "obs64" => "OBS Studio".into(),
        "vlc" => "VLC Media Player".into(),
        "foobar2000" => "foobar2000".into(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                None => "Unknown App".into(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prettify_known_and_generic_exes() {
        assert_eq!(prettify_exe_name("Spotify.exe"), "Spotify");
        assert_eq!(prettify_exe_name("VALORANT-Win64-Shipping.exe"), "VALORANT");
        assert_eq!(prettify_exe_name("chrome.exe"), "Google Chrome");
        assert_eq!(prettify_exe_name("mygame.exe"), "Mygame");
    }
}
