use nada_core::EngineMode;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::thread;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, HSTRING};

/// Custom COM event context GUID stamped on all `IAudioEndpointVolume` writes made by NadaEQ.
pub const NADA_VOLUME_EVENT_GUID: GUID = GUID::from_u128(0x6e616461_6571_4d53_966f_6c53796e6301);

const ENDPOINT_HARDWARE_SUPPORT_VOLUME: u32 = 0x0000_0001;
const VOL_EPSILON: f32 = 0.002;
/// Tolerance for detecting external OS/hardware volume changes after quantization readback (`AUX-H7`).
const VOL_STEP_EPSILON: f32 = 0.012;
const NO_PENDING_VOL_SENTINEL: u32 = u32::MAX;

/// Lock-free shared Windows System Volume & Mute state consumed by real-time audio threads
/// (`rt_pump_loop`, `OutputRenderWorker`), UI telemetry (`encode_visualizer_binary`), and
/// written by the dedicated MTA `"nada-sys-vol"` synchronization thread.
#[derive(Debug)]
pub struct SharedSystemVolume {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    pending_user_vol_bits: AtomicU32,
    /// `0` = none, `1` = unmute (`false`), `2` = mute (`true`)
    pending_user_mute: AtomicU8,
    rebind_epoch: AtomicU64,
}

impl Default for SharedSystemVolume {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedSystemVolume {
    pub fn new() -> Self {
        Self {
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
            pending_user_vol_bits: AtomicU32::new(NO_PENDING_VOL_SENTINEL),
            pending_user_mute: AtomicU8::new(0),
            rebind_epoch: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    /// Store an OS-observed `(volume, muted)` pair. Returns `true` if either changed meaningfully.
    pub fn store_observed(&self, vol: f32, muted: bool) -> bool {
        let clamped = vol.clamp(0.0, 1.0);
        let prev_vol = self.volume();
        let prev_muted = self.is_muted();
        let changed = (prev_vol - clamped).abs() > VOL_EPSILON || prev_muted != muted;
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
        self.muted.store(muted, Ordering::Relaxed);
        changed
    }

    /// Queue a user-initiated Master volume change from NadaEQ's UI.
    /// Automatically unmutes if raising volume above 0 while muted (matches Windows 11 taskbar).
    pub fn request_user_volume(&self, vol: f32) {
        let clamped = vol.clamp(0.0, 1.0);
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
        self.pending_user_vol_bits
            .store(clamped.to_bits(), Ordering::Release);
        if clamped > 0.001 && self.is_muted() {
            self.muted.store(false, Ordering::Relaxed);
            self.pending_user_mute.store(1, Ordering::Release);
        }
    }

    /// Queue a user-initiated Master mute toggle from NadaEQ's UI.
    pub fn request_user_mute(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
        self.pending_user_mute
            .store(if muted { 2 } else { 1 }, Ordering::Release);
    }

    pub fn take_pending_user_request(&self) -> (Option<f32>, Option<bool>) {
        let raw_vol = self
            .pending_user_vol_bits
            .swap(NO_PENDING_VOL_SENTINEL, Ordering::AcqRel);
        let vol = if raw_vol == NO_PENDING_VOL_SENTINEL {
            None
        } else {
            Some(f32::from_bits(raw_vol).clamp(0.0, 1.0))
        };
        let mute = match self.pending_user_mute.swap(0, Ordering::AcqRel) {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        (vol, mute)
    }

    pub fn bump_rebind_epoch(&self) {
        self.rebind_epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn rebind_epoch(&self) -> u64 {
        self.rebind_epoch.load(Ordering::Acquire)
    }
}

/// Snapshot of active routing & render-worker atomic handles passed into `SystemVolumePoller::poll_tick`.
pub struct RenderVolTarget {
    pub device_id: String,
    pub exclusive_active: bool,
    pub apply_sys_vol_in_dsp: Arc<AtomicBool>,
    pub endpoint_self_muted: Arc<AtomicBool>,
}

pub struct SyncRoutingInfo {
    pub mode: EngineMode,
    pub sink_id: Option<String>,
    pub primary_id: Option<String>,
    pub mirror_ids: Vec<String>,
    pub render_targets: Vec<RenderVolTarget>,
}

fn activate_endpoint_volume(
    enumerator: &IMMDeviceEnumerator,
    device_id: Option<&str>,
) -> Option<(String, IAudioEndpointVolume)> {
    unsafe {
        let dev: IMMDevice = match device_id {
            Some(id) if !id.is_empty() => {
                let wid = HSTRING::from(id);
                enumerator.GetDevice(&wid).ok()?
            }
            _ => enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?,
        };
        let resolved_id = match device_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => dev
                .GetId()
                .ok()
                .and_then(|pw| {
                    let s = pw.to_string().ok();
                    windows::Win32::System::Com::CoTaskMemFree(Some(pw.0 as *const _));
                    s
                })
                .unwrap_or_default(),
        };
        let ep = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()?;
        Some((resolved_id, ep))
    }
}

/// Read `(scalar_volume, muted)` from a specific endpoint ID (or default render endpoint if `None`)
/// on the caller's existing MTA thread.
pub fn read_endpoint_volume_current_thread(device_id: Option<&str>) -> Option<(f32, bool)> {
    let _ = wasapi::initialize_mta();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let (_, ep) = activate_endpoint_volume(&enumerator, device_id)?;
        let vol = ep.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
        let muted = ep.GetMute().ok()?.as_bool();
        Some((vol, muted))
    }
}

/// Read `(scalar_volume, muted)` on an isolated MTA worker thread so STA GUI threads stay clean.
pub fn read_endpoint_volume_mta(device_id: Option<String>) -> Option<(f32, bool)> {
    thread::spawn(move || read_endpoint_volume_current_thread(device_id.as_deref()))
        .join()
        .ok()
        .flatten()
}

/// Copy `(scalar_volume, muted)` from `from_device_id` to `to_device_id` on the caller's MTA thread.
pub fn copy_endpoint_volume_current_thread(
    from_device_id: &str,
    to_device_id: &str,
) -> Option<(f32, bool)> {
    if from_device_id.is_empty() || to_device_id.is_empty() {
        return None;
    }
    let _ = wasapi::initialize_mta();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let (_, src_ep) = activate_endpoint_volume(&enumerator, Some(from_device_id))?;
        let vol = src_ep.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
        let muted = src_ep.GetMute().ok()?.as_bool();
        let (_, dst_ep) = activate_endpoint_volume(&enumerator, Some(to_device_id))?;
        let ok_v = dst_ep
            .SetMasterVolumeLevelScalar(vol, &NADA_VOLUME_EVENT_GUID)
            .is_ok();
        let ok_m = dst_ep.SetMute(muted, &NADA_VOLUME_EVENT_GUID).is_ok();
        if !ok_v && !ok_m {
            return None;
        }
        Some((vol, muted))
    }
}

/// Copy `(scalar_volume, muted)` on an isolated MTA worker thread (safe to call from STA Tauri IPC).
pub fn copy_endpoint_volume_mta(from_device_id: &str, to_device_id: &str) -> Option<(f32, bool)> {
    let from = from_device_id.to_string();
    let to = to_device_id.to_string();
    thread::spawn(move || copy_endpoint_volume_current_thread(&from, &to))
        .join()
        .ok()
        .flatten()
}

struct EndpointVolHandle {
    device_id: String,
    ep: IAudioEndpointVolume,
    hw_support: u32,
    valid_db_range: bool,
    last_write_ok: bool,
}

impl EndpointVolHandle {
    fn open(enumerator: &IMMDeviceEnumerator, device_id: Option<&str>) -> Option<Self> {
        let (resolved_id, ep) = activate_endpoint_volume(enumerator, device_id)?;
        let hw_support = unsafe { ep.QueryHardwareSupport().unwrap_or(0) };
        let mut min_db = 0.0f32;
        let mut max_db = 0.0f32;
        let mut step_db = 0.0f32;
        let valid_db_range = unsafe {
            ep.GetVolumeRange(&mut min_db, &mut max_db, &mut step_db)
                .is_ok()
                && (max_db - min_db).abs() >= 1.0
        };
        Some(Self {
            device_id: resolved_id,
            ep,
            hw_support,
            valid_db_range,
            last_write_ok: true,
        })
    }

    fn read(&self) -> Option<(f32, bool)> {
        unsafe {
            let vol = self.ep.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
            let muted = self.ep.GetMute().ok()?.as_bool();
            Some((vol, muted))
        }
    }

    fn write_and_readback(&mut self, vol: f32, muted: bool) -> (f32, bool) {
        let clamped = vol.clamp(0.0, 1.0);
        let ok_vol = unsafe {
            self.ep
                .SetMasterVolumeLevelScalar(clamped, &NADA_VOLUME_EVENT_GUID)
                .is_ok()
        };
        let ok_mute = unsafe { self.ep.SetMute(muted, &NADA_VOLUME_EVENT_GUID).is_ok() };
        self.last_write_ok = ok_vol && ok_mute;
        self.read().unwrap_or((clamped, muted))
    }

    fn os_attenuates(&self, exclusive_active: bool) -> bool {
        self.last_write_ok
            && self.valid_db_range
            && (!exclusive_active || (self.hw_support & ENDPOINT_HARDWARE_SUPPORT_VOLUME) != 0)
    }
}

/// Strictly single-thread MTA COM poller & bidirectional Virtual-Sink <-> Physical-Endpoint
/// volume synchronizer owned by `"nada-sys-vol"`.
#[derive(Default)]
pub struct SystemVolumePoller {
    enumerator: Option<IMMDeviceEnumerator>,
    sink_ep: Option<EndpointVolHandle>,
    primary_ep: Option<EndpointVolHandle>,
    mirror_eps: Vec<EndpointVolHandle>,
    pinned_eps: HashMap<String, EndpointVolHandle>,
    last_mode: Option<EngineMode>,
    last_sink_id: Option<String>,
    last_primary_id: Option<String>,
    last_epoch: u64,
    last_sink_state: Option<(f32, bool)>,
    last_primary_state: Option<(f32, bool)>,
}

impl SystemVolumePoller {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_enumerator(&mut self) -> Option<IMMDeviceEnumerator> {
        if self.enumerator.is_none() {
            self.enumerator =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
        }
        self.enumerator.clone()
    }

    fn ensure_handle(
        enumerator: &IMMDeviceEnumerator,
        slot: &mut Option<EndpointVolHandle>,
        desired_id: Option<&str>,
    ) {
        let matches = match (slot.as_ref(), desired_id) {
            (Some(h), Some(id)) => h.device_id == id,
            (Some(_), None) => true,
            _ => false,
        };
        if !matches {
            *slot = EndpointVolHandle::open(enumerator, desired_id);
        }
    }

    /// Execute one lightweight (<5 us steady-state) poll & bidirectional sync tick.
    /// Returns `true` if `shared`'s observed System Volume or Mute changed.
    pub fn poll_tick(&mut self, shared: &SharedSystemVolume, routing: &SyncRoutingInfo) -> bool {
        let Some(enumerator) = self.ensure_enumerator() else {
            return false;
        };

        let (req_vol, req_mute) = shared.take_pending_user_request();
        let cur_epoch = shared.rebind_epoch();
        let mut changed = false;

        match routing.mode {
            EngineMode::PassiveMonitor => {
                self.sink_ep = None;
                self.mirror_eps.clear();
                self.pinned_eps.clear();
                self.last_sink_state = None;
                self.last_sink_id = None;

                // In PassiveMonitor, Windows Default Render Endpoint is the active physical output.
                // Only re-open when epoch, mode, or primary_id changed (never re-activate every 20 ms, `AUX-M5`).
                if self.primary_ep.is_none()
                    || self.last_mode != Some(EngineMode::PassiveMonitor)
                    || self.last_primary_id != routing.primary_id
                    || cur_epoch != self.last_epoch
                {
                    self.primary_ep =
                        EndpointVolHandle::open(&enumerator, routing.primary_id.as_deref());
                }

                if req_vol.is_some() || req_mute.is_some() {
                    let v = req_vol.unwrap_or_else(|| shared.volume());
                    let m = req_mute.unwrap_or_else(|| shared.is_muted());
                    let actual = if let Some(ref mut ep) = self.primary_ep {
                        ep.write_and_readback(v, m)
                    } else {
                        (v, m)
                    };
                    self.last_primary_state = Some(actual);
                    changed |= shared.store_observed(actual.0, actual.1);
                } else if let Some((v, m)) = self.primary_ep.as_ref().and_then(|e| e.read()) {
                    self.last_primary_state = Some((v, m));
                    changed |= shared.store_observed(v, m);
                } else {
                    self.primary_ep = None;
                }

                self.last_mode = Some(EngineMode::PassiveMonitor);
                self.last_primary_id = routing.primary_id.clone();
                self.last_epoch = cur_epoch;
            }
            EngineMode::ActiveVirtualSink => {
                Self::ensure_handle(&enumerator, &mut self.sink_ep, routing.sink_id.as_deref());
                Self::ensure_handle(
                    &enumerator,
                    &mut self.primary_ep,
                    routing.primary_id.as_deref(),
                );

                // Reconcile mirror handles
                let mirror_set: HashSet<&str> =
                    routing.mirror_ids.iter().map(String::as_str).collect();
                self.mirror_eps
                    .retain(|h| mirror_set.contains(h.device_id.as_str()));
                for mid in &routing.mirror_ids {
                    if !self.mirror_eps.iter().any(|h| h.device_id == *mid)
                        && let Some(h) = EndpointVolHandle::open(&enumerator, Some(mid.as_str()))
                    {
                        self.mirror_eps.push(h);
                    }
                }

                let is_hotplug_primary_switch = self.last_mode
                    == Some(EngineMode::ActiveVirtualSink)
                    && self.last_primary_id.is_some()
                    && routing.primary_id.is_some()
                    && self.last_primary_id != routing.primary_id
                    && cur_epoch == self.last_epoch;

                let is_rebind = cur_epoch != self.last_epoch
                    || self.last_mode != Some(EngineMode::ActiveVirtualSink)
                    || self.last_sink_id != routing.sink_id
                    || self.last_sink_state.is_none();

                if req_vol.is_some() || req_mute.is_some() {
                    // 1. User adjusted Master Volume/Mute from NadaEQ UI -> write & readback quantized values (`AUX-H7`)
                    let v = req_vol.unwrap_or_else(|| shared.volume());
                    let m = req_mute.unwrap_or_else(|| shared.is_muted());
                    let sink_actual = self
                        .sink_ep
                        .as_mut()
                        .map(|ep| ep.write_and_readback(v, m))
                        .unwrap_or((v, m));
                    let prim_actual = self
                        .primary_ep
                        .as_mut()
                        .map(|ep| ep.write_and_readback(v, m))
                        .unwrap_or((v, m));
                    for m_ep in &mut self.mirror_eps {
                        let _ = m_ep.write_and_readback(v, m);
                    }
                    self.last_sink_state = Some(sink_actual);
                    self.last_primary_state = Some(prim_actual);
                    changed |= shared.store_observed(v, m);
                } else if is_hotplug_primary_switch {
                    let adopted = self
                        .primary_ep
                        .as_ref()
                        .and_then(|e| e.read())
                        .or_else(|| self.sink_ep.as_ref().and_then(|e| e.read()))
                        .unwrap_or((shared.volume(), shared.is_muted()));
                    let sink_actual = self
                        .sink_ep
                        .as_mut()
                        .map(|ep| ep.write_and_readback(adopted.0, adopted.1))
                        .unwrap_or(adopted);
                    for m_ep in &mut self.mirror_eps {
                        let _ = m_ep.write_and_readback(adopted.0, adopted.1);
                    }
                    self.last_sink_state = Some(sink_actual);
                    self.last_primary_state = Some(adopted);
                    changed |= shared.store_observed(adopted.0, adopted.1);
                } else if is_rebind {
                    let initial = self
                        .sink_ep
                        .as_ref()
                        .and_then(|e| e.read())
                        .or_else(|| self.primary_ep.as_ref().and_then(|e| e.read()))
                        .unwrap_or((shared.volume(), shared.is_muted()));
                    let prim_actual = self
                        .primary_ep
                        .as_mut()
                        .map(|ep| ep.write_and_readback(initial.0, initial.1))
                        .unwrap_or(initial);
                    for m_ep in &mut self.mirror_eps {
                        let _ = m_ep.write_and_readback(initial.0, initial.1);
                    }
                    self.last_sink_state = Some(initial);
                    self.last_primary_state = Some(prim_actual);
                    changed |= shared.store_observed(initial.0, initial.1);
                } else {
                    // 4. Steady-state 20ms bidirectional detection with quantized hardware readback (`AUX-H7`)
                    let sink_now = self.sink_ep.as_ref().and_then(|e| e.read());
                    let prim_now = self.primary_ep.as_ref().and_then(|e| e.read());

                    if sink_now.is_none() {
                        self.sink_ep = None;
                    }
                    if prim_now.is_none() {
                        self.primary_ep = None;
                    }

                    let sink_changed = match (sink_now, self.last_sink_state) {
                        (Some((v, m)), Some((lv, lm))) => {
                            (v - lv).abs() > VOL_STEP_EPSILON || m != lm
                        }
                        (Some(_), None) => true,
                        _ => false,
                    };
                    let prim_changed = match (prim_now, self.last_primary_state) {
                        (Some((v, m)), Some((lv, lm))) => {
                            (v - lv).abs() > VOL_STEP_EPSILON || m != lm
                        }
                        (Some(_), None) => true,
                        _ => false,
                    };

                    if sink_changed && let Some((v, m)) = sink_now {
                        let prim_actual = self
                            .primary_ep
                            .as_mut()
                            .map(|ep| ep.write_and_readback(v, m))
                            .unwrap_or((v, m));
                        for m_ep in &mut self.mirror_eps {
                            let _ = m_ep.write_and_readback(v, m);
                        }
                        self.last_sink_state = Some((v, m));
                        self.last_primary_state = Some(prim_actual);
                        changed |= shared.store_observed(v, m);
                    } else if prim_changed && let Some((v, m)) = prim_now {
                        let sink_actual = self
                            .sink_ep
                            .as_mut()
                            .map(|ep| ep.write_and_readback(v, m))
                            .unwrap_or((v, m));
                        for m_ep in &mut self.mirror_eps {
                            let _ = m_ep.write_and_readback(v, m);
                        }
                        self.last_primary_state = Some((v, m));
                        self.last_sink_state = Some(sink_actual);
                        changed |= shared.store_observed(v, m);
                    }
                }

                // 5. Update per-render-worker DSP attenuation & pinned-device self-mute flags
                let mut active_pinned_ids: HashSet<&str> = HashSet::new();
                for target in &routing.render_targets {
                    if routing.primary_id.as_deref() == Some(target.device_id.as_str()) {
                        let os_ok = self
                            .primary_ep
                            .as_ref()
                            .is_some_and(|e| e.os_attenuates(target.exclusive_active));
                        target.apply_sys_vol_in_dsp.store(!os_ok, Ordering::Relaxed);
                        target.endpoint_self_muted.store(false, Ordering::Relaxed);
                    } else if let Some(m_ep) = self
                        .mirror_eps
                        .iter()
                        .find(|e| e.device_id == target.device_id)
                    {
                        let os_ok = m_ep.os_attenuates(target.exclusive_active);
                        target.apply_sys_vol_in_dsp.store(!os_ok, Ordering::Relaxed);
                        target.endpoint_self_muted.store(false, Ordering::Relaxed);
                    } else {
                        // Secondary Pinned output device: scale proportionally in DSP + respect its own OS mute/0%
                        active_pinned_ids.insert(target.device_id.as_str());
                        target.apply_sys_vol_in_dsp.store(true, Ordering::Relaxed);
                        if !self.pinned_eps.contains_key(&target.device_id)
                            && let Some(h) =
                                EndpointVolHandle::open(&enumerator, Some(target.device_id.as_str()))
                        {
                            self.pinned_eps.insert(target.device_id.clone(), h);
                        }
                        let mut self_muted = false;
                        let mut stale_pinned = false;
                        if let Some(handle) = self.pinned_eps.get(&target.device_id) {
                            match handle.read() {
                                Some((pv, pm)) => self_muted = pm || pv <= 0.001,
                                None => stale_pinned = true,
                            }
                        }
                        if stale_pinned {
                            self.pinned_eps.remove(&target.device_id);
                        }
                        target
                            .endpoint_self_muted
                            .store(self_muted, Ordering::Relaxed);
                    }
                }
                self.pinned_eps
                    .retain(|id, _| active_pinned_ids.contains(id.as_str()));

                self.last_mode = Some(EngineMode::ActiveVirtualSink);
                self.last_sink_id = routing.sink_id.clone();
                self.last_primary_id = routing.primary_id.clone();
                self.last_epoch = cur_epoch;
            }
        }

        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_system_volume_tracks_requests_and_auto_unmutes_when_raised() {
        let shared = SharedSystemVolume::new();
        assert!((shared.volume() - 1.0).abs() < 1e-6);
        assert!(!shared.is_muted());

        // Mute from UI
        shared.request_user_mute(true);
        assert!(shared.is_muted());
        assert_eq!(shared.take_pending_user_request(), (None, Some(true)));
        assert_eq!(shared.take_pending_user_request(), (None, None));

        // Raising volume above 0 while muted automatically queues unmute
        shared.request_user_volume(0.35);
        assert!(!shared.is_muted());
        assert!((shared.volume() - 0.35).abs() < 1e-4);
        let (v, m) = shared.take_pending_user_request();
        assert!(v.is_some_and(|val| (val - 0.35).abs() < 1e-4));
        assert_eq!(m, Some(false));

        // Observed change threshold
        assert!(!shared.store_observed(0.351, false));
        assert!(shared.store_observed(0.0, false));
        assert!((shared.volume() - 0.0).abs() < 1e-6);
    }
}
