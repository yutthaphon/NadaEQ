use crate::watchdog::{
    is_forbidden_output_device, looks_like_handsfree_telephony, looks_like_virtual_audio_device,
};
use nada_core::{DeviceProfile, DeviceStatus, GlobalConfig, LiveDeviceInfo, OutputTarget};
use std::collections::{HashMap, HashSet};
use wasapi::{DeviceEnumerator, DeviceState, Direction, Role};

/// Snapshot of an enumerated Windows audio endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    pub device_id: String,
    pub friendly_name: String,
    pub is_active: bool,
    pub is_system_default: bool,
    pub sample_rate: u32,
}

/// Pure, unit-testable routing decision state machine that implements:
/// - Ordered Device Priority List (index 0 = highest priority)
/// - Friendly-name fallback matching if Windows changes USB endpoint GUID across ports
/// - Anti-Feedback Loop Guard (strictly excludes designated virtual sink / virtual mic)
/// - Seamless Fallback on disconnect without losing the user's preferred/pinned target
/// - Automatic Reconnect promotion when preferred/higher-priority external device returns
/// - Multi-Output Mirroring list resolution
#[derive(Debug, Clone)]
pub struct RoutingDecision {
    pub primary_device_id: Option<String>,
    pub primary_device_name: String,
    pub mirror_device_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AppRouteResolution {
    pub active_device_id: Option<String>,
    pub active_device_name: String,
    pub is_fallback: bool,
}

pub fn resolve_primary_and_mirrors(
    discovered: &[DiscoveredDevice],
    config: &GlobalConfig,
) -> RoutingDecision {
    let sink_id = config.virtual_sink_id.as_deref();
    let vmic_id = config.mic.output_virtual_mic_id.as_deref();

    let active_physical: Vec<&DiscoveredDevice> = discovered
        .iter()
        .filter(|d| {
            d.is_active && !is_forbidden_output_device(&d.device_id, sink_id, vmic_id)
        })
        .collect();

    // 1. Walk user's ordered Priority List first (exact ID match, then friendly-name fallback match)
    let mut chosen_primary: Option<&DiscoveredDevice> = None;
    for prio_id in &config.device_priority {
        if is_forbidden_output_device(prio_id, sink_id, vmic_id) {
            continue;
        }
        if let Some(dev) = active_physical.iter().find(|d| d.device_id == *prio_id) {
            chosen_primary = Some(*dev);
            break;
        }
        if let Some(saved_name) = config.device_name_memory.get(prio_id)
            && let Some(dev) = active_physical.iter().find(|d| {
                d.friendly_name.eq_ignore_ascii_case(saved_name)
                    && !is_forbidden_output_device(&d.device_id, sink_id, vmic_id)
            })
        {
            chosen_primary = Some(*dev);
            break;
        }
    }

    // 2. If none from Priority List is active, pick non-virtual, non-handsfree physical active device
    if chosen_primary.is_none() {
        chosen_primary = active_physical
            .iter()
            .copied()
            .find(|d| {
                d.is_system_default
                    && !looks_like_virtual_audio_device(&d.friendly_name)
                    && !looks_like_handsfree_telephony(&d.friendly_name)
            })
            .or_else(|| {
                active_physical.iter().copied().find(|d| {
                    !looks_like_virtual_audio_device(&d.friendly_name)
                        && !looks_like_handsfree_telephony(&d.friendly_name)
                })
            })
            .or_else(|| {
                active_physical
                    .iter()
                    .copied()
                    .find(|d| !looks_like_virtual_audio_device(&d.friendly_name))
            })
            .or_else(|| active_physical.first().copied());
    }

    let (primary_id, primary_name) = match chosen_primary {
        Some(d) => (Some(d.device_id.clone()), d.friendly_name.clone()),
        None => (None, "No Active Physical Output".to_string()),
    };

    // 3. Gather any active physical devices flagged with `mirror_enabled = true` (excluding primary)
    let mut mirrors = Vec::new();
    for dev in &active_physical {
        if primary_id.as_deref() == Some(dev.device_id.as_str()) {
            continue;
        }
        if let Some(prof) = config.devices.get(&dev.device_id)
            && prof.mirror_enabled {
                mirrors.push(dev.device_id.clone());
            }
    }

    RoutingDecision {
        primary_device_id: primary_id,
        primary_device_name: primary_name,
        mirror_device_ids: mirrors,
    }
}

/// Resolve the active output device for a specific app rule, cleanly falling back to the
/// Priority List primary device when a pinned external device is disconnected, and
/// automatically switching back once the pinned device reconnects.
pub fn resolve_app_output(
    target: &OutputTarget,
    discovered: &[DiscoveredDevice],
    config: &GlobalConfig,
    primary_decision: &RoutingDecision,
) -> AppRouteResolution {
    let sink_id = config.virtual_sink_id.as_deref();
    let vmic_id = config.mic.output_virtual_mic_id.as_deref();

    match target {
        OutputTarget::AutoPriority => AppRouteResolution {
            active_device_id: primary_decision.primary_device_id.clone(),
            active_device_name: primary_decision.primary_device_name.clone(),
            is_fallback: false,
        },
        OutputTarget::Pinned(pinned_id) => {
            if !is_forbidden_output_device(pinned_id, sink_id, vmic_id) {
                if let Some(dev) = discovered
                    .iter()
                    .find(|d| d.is_active && d.device_id == *pinned_id)
                {
                    return AppRouteResolution {
                        active_device_id: Some(dev.device_id.clone()),
                        active_device_name: dev.friendly_name.clone(),
                        is_fallback: false,
                    };
                }
                // Friendly-name recovery if USB port changed (re-checking Anti-Loop Guard on resolved ID!)
                if let Some(saved_name) = config.device_name_memory.get(pinned_id)
                    && let Some(dev) = discovered.iter().find(|d| {
                        d.is_active
                            && d.friendly_name.eq_ignore_ascii_case(saved_name)
                            && !is_forbidden_output_device(&d.device_id, sink_id, vmic_id)
                    })
                {
                    return AppRouteResolution {
                        active_device_id: Some(dev.device_id.clone()),
                        active_device_name: dev.friendly_name.clone(),
                        is_fallback: false,
                    };
                }
            }
            // Pinned device is unplugged -> fallback cleanly to highest-priority active physical device
            AppRouteResolution {
                active_device_id: primary_decision.primary_device_id.clone(),
                active_device_name: format!("{} (Fallback)", primary_decision.primary_device_name),
                is_fallback: true,
            }
        }
    }
}

/// Read device sample rate from Windows' read-only `PKEY_AudioEngine_DeviceFormat` registry
/// property store without ever activating `IAudioClient` (prevents poking Bluetooth HFP drivers!).
fn read_sample_rate_from_property_store(device_id: &str) -> Option<u32> {
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEngine_DeviceFormat, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
    use windows::Win32::System::Variant::VT_BLOB;
    use windows::core::HSTRING;

    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let wid = HSTRING::from(device_id);
        let dev = enumerator.GetDevice(&wid).ok()?;
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let prop = store.GetValue(&PKEY_AudioEngine_DeviceFormat).ok()?;
        let inner = &prop.Anonymous.Anonymous;
        if inner.vt == VT_BLOB {
            let blob = inner.Anonymous.blob;
            if (blob.cbSize as usize) >= std::mem::size_of::<WAVEFORMATEX>()
                && !blob.pBlobData.is_null()
            {
                let wf = std::ptr::read_unaligned(blob.pBlobData as *const WAVEFORMATEX);
                let sr = wf.nSamplesPerSec;
                if (8_000..=384_000).contains(&sr) {
                    return Some(sr);
                }
            }
        }
        None
    }
}

/// Enumerate active Render or Capture devices from Windows WASAPI without activating `IAudioClient`.
pub fn enumerate_wasapi_devices(direction: Direction) -> Vec<DiscoveredDevice> {
    let _ = wasapi::initialize_mta();
    let Ok(enumerator) = DeviceEnumerator::new() else {
        return Vec::new();
    };

    let default_id = enumerator
        .get_default_device_for_role(direction, Role::Console)
        .ok()
        .and_then(|d| d.get_id().ok());

    let Ok(collection) = enumerator.get_device_collection(direction) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for dev_res in &collection {
        let Ok(dev) = dev_res else {
            continue;
        };
        let Ok(device_id) = dev.get_id() else {
            continue;
        };
        let friendly_name = dev
            .get_friendlyname()
            .unwrap_or_else(|_| "Audio Device".to_string());
        let is_active = dev
            .get_state()
            .map(|s| s == DeviceState::Active)
            .unwrap_or(false);
        let sample_rate = if direction == Direction::Render && is_active {
            read_sample_rate_from_property_store(&device_id).unwrap_or(48_000)
        } else {
            48_000
        };

        out.push(DiscoveredDevice {
            is_system_default: default_id.as_deref() == Some(device_id.as_str()),
            device_id,
            friendly_name,
            is_active,
            sample_rate,
        });
    }
    out
}

/// Merge live discovered devices with saved disconnected devices from `config.device_priority`
/// so users can still inspect, reorder, and pre-configure unplugged external DACs/headsets.
pub fn build_live_device_list(
    discovered: &[DiscoveredDevice],
    config: &GlobalConfig,
    primary_id: Option<&str>,
) -> Vec<LiveDeviceInfo> {
    let sink_id = config.virtual_sink_id.as_deref();
    let mut rank_map: HashMap<&str, usize> = HashMap::new();
    for (idx, id) in config.device_priority.iter().enumerate() {
        rank_map.insert(id.as_str(), idx);
    }

    let mut seen = HashSet::new();
    let mut items = Vec::new();

    for d in discovered {
        seen.insert(d.device_id.clone());
        let is_designated_sink = sink_id == Some(d.device_id.as_str());
        let is_primary_active = primary_id == Some(d.device_id.as_str());
        let prof = config.devices.get(&d.device_id);
        let status = if is_primary_active || prof.map(|p| p.mirror_enabled).unwrap_or(false) {
            DeviceStatus::Active
        } else {
            DeviceStatus::Standby
        };

        items.push(LiveDeviceInfo {
            device_id: d.device_id.clone(),
            friendly_name: d.friendly_name.clone(),
            is_virtual_candidate: looks_like_virtual_audio_device(&d.friendly_name),
            is_designated_sink,
            is_system_default: d.is_system_default,
            status,
            priority_rank: rank_map.get(d.device_id.as_str()).copied(),
            is_primary_active,
            mirror_enabled: prof.map(|p| p.mirror_enabled).unwrap_or(false),
            delay_ms: prof.map(|p| p.delay_ms).unwrap_or(0.0),
            sample_rate: d.sample_rate,
            exclusive_active: false,
        });
    }

    // Include disconnected devices that exist in Priority List so hot-plug rules remain visible
    for (rank, id) in config.device_priority.iter().enumerate() {
        if seen.contains(id) {
            continue;
        }
        let name = config
            .device_name_memory
            .get(id)
            .cloned()
            .or_else(|| config.devices.get(id).map(|p| p.friendly_name.clone()))
            .unwrap_or_else(|| "Disconnected External Device".to_string());
        let prof = config.devices.get(id);
        items.push(LiveDeviceInfo {
            device_id: id.clone(),
            friendly_name: name.clone(),
            is_virtual_candidate: looks_like_virtual_audio_device(&name),
            is_designated_sink: sink_id == Some(id.as_str()),
            is_system_default: false,
            status: DeviceStatus::Disconnected,
            priority_rank: Some(rank),
            is_primary_active: false,
            mirror_enabled: prof.map(|p| p.mirror_enabled).unwrap_or(false),
            delay_ms: prof.map(|p| p.delay_ms).unwrap_or(0.0),
            sample_rate: 48_000,
            exclusive_active: false,
        });
    }

    // Sort: priority-ranked devices first (by rank), then unranked physical devices, then virtual candidates
    items.sort_by(|a, b| match (a.priority_rank, b.priority_rank) {
        (Some(ra), Some(rb)) => ra.cmp(&rb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a
            .is_virtual_candidate
            .cmp(&b.is_virtual_candidate)
            .then_with(|| a.friendly_name.cmp(&b.friendly_name)),
    });

    items
}

/// Ensure every active physical device has a `DeviceProfile` entry & remembered friendly name,
/// and auto-select an active VB-Audio Virtual Cable endpoint if `virtual_sink_id` is unset/missing.
pub fn sync_discovered_into_config(discovered: &[DiscoveredDevice], config: &mut GlobalConfig) {
    let sink_present = config.virtual_sink_id.as_deref().is_some_and(|sid| {
        discovered
            .iter()
            .any(|d| d.is_active && d.device_id == sid)
    });
    if !sink_present {
        let preferred_sink = discovered
            .iter()
            .find(|d| {
                let n = d.friendly_name.to_ascii_lowercase();
                d.is_active && n.contains("vb-audio") && !n.contains("16 ch")
            })
            .or_else(|| {
                discovered.iter().find(|d| {
                    let n = d.friendly_name.to_ascii_lowercase();
                    d.is_active && (n.contains("vb-audio") || n.contains("virtual sink"))
                })
            });
        if let Some(sink) = preferred_sink {
            config.virtual_sink_id = Some(sink.device_id.clone());
            config.virtual_sink_name = Some(sink.friendly_name.clone());
        }
    }

    let sink_id = config.virtual_sink_id.clone();
    for d in discovered {
        config
            .device_name_memory
            .insert(d.device_id.clone(), d.friendly_name.clone());
        config
            .devices
            .entry(d.device_id.clone())
            .or_insert_with(|| DeviceProfile::new(d.device_id.clone(), d.friendly_name.clone()));

        let is_sink = sink_id.as_deref() == Some(d.device_id.as_str());
        if !is_sink
            && !looks_like_virtual_audio_device(&d.friendly_name)
            && !looks_like_handsfree_telephony(&d.friendly_name)
            && !config.device_priority.contains(&d.device_id)
        {
            config.device_priority.push(d.device_id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dev(id: &str, name: &str, active: bool, default: bool) -> DiscoveredDevice {
        DiscoveredDevice {
            device_id: id.into(),
            friendly_name: name.into(),
            is_active: active,
            is_system_default: default,
            sample_rate: 48_000,
        }
    }

    #[test]
    fn priority_fallback_and_auto_reconnect() {
        let mut cfg = GlobalConfig {
            virtual_sink_id: Some("sink_virtual".into()),
            device_priority: vec!["usb_dac".into(), "bt_headset".into(), "realtek_spk".into()],
            ..GlobalConfig::default()
        };
        cfg.device_name_memory
            .insert("usb_dac".into(), "FiiO K7 USB DAC".into());

        // Step 1: All devices connected -> picks #1 usb_dac
        let all_online = vec![
            make_dev("sink_virtual", "NadaEQ Virtual Sink", true, true),
            make_dev("usb_dac", "FiiO K7 USB DAC", true, false),
            make_dev("bt_headset", "Tronsmart T6 Mini", true, false),
            make_dev("realtek_spk", "Realtek Speakers", true, false),
        ];
        let r1 = resolve_primary_and_mirrors(&all_online, &cfg);
        assert_eq!(r1.primary_device_id.as_deref(), Some("usb_dac"));

        // Step 2: Unplug USB DAC -> seamlessly falls back to #2 bt_headset
        let dac_unplugged = vec![
            make_dev("sink_virtual", "NadaEQ Virtual Sink", true, true),
            make_dev("bt_headset", "Tronsmart T6 Mini", true, false),
            make_dev("realtek_spk", "Realtek Speakers", true, false),
        ];
        let r2 = resolve_primary_and_mirrors(&dac_unplugged, &cfg);
        assert_eq!(r2.primary_device_id.as_deref(), Some("bt_headset"));

        // Pinned app to usb_dac falls back to bt_headset and marks is_fallback = true
        let app_fb = resolve_app_output(
            &OutputTarget::Pinned("usb_dac".into()),
            &dac_unplugged,
            &cfg,
            &r2,
        );
        assert_eq!(app_fb.active_device_id.as_deref(), Some("bt_headset"));
        assert!(app_fb.is_fallback);

        // Step 3: Turn off BT too -> falls back to #3 realtek_spk (NEVER sink_virtual!)
        let only_speakers = vec![
            make_dev("sink_virtual", "NadaEQ Virtual Sink", true, true),
            make_dev("realtek_spk", "Realtek Speakers", true, false),
        ];
        let r3 = resolve_primary_and_mirrors(&only_speakers, &cfg);
        assert_eq!(r3.primary_device_id.as_deref(), Some("realtek_spk"));

        // Step 4: Reconnect USB DAC on a different USB port GUID (matched via friendly_name!)
        let dac_reconnected_new_port = vec![
            make_dev("sink_virtual", "NadaEQ Virtual Sink", true, true),
            make_dev("usb_dac_port2", "FiiO K7 USB DAC", true, false),
            make_dev("realtek_spk", "Realtek Speakers", true, false),
        ];
        let r4 = resolve_primary_and_mirrors(&dac_reconnected_new_port, &cfg);
        assert_eq!(r4.primary_device_id.as_deref(), Some("usb_dac_port2"));

        let app_restored = resolve_app_output(
            &OutputTarget::Pinned("usb_dac".into()),
            &dac_reconnected_new_port,
            &cfg,
            &r4,
        );
        assert_eq!(app_restored.active_device_id.as_deref(), Some("usb_dac_port2"));
        assert!(!app_restored.is_fallback);
    }

    #[test]
    fn mirror_devices_resolved_excluding_primary_and_sink() {
        let mut cfg = GlobalConfig {
            virtual_sink_id: Some("sink_virtual".into()),
            device_priority: vec!["usb_dac".into(), "bt_headset".into()],
            ..GlobalConfig::default()
        };
        let mut bt_prof = DeviceProfile::new("bt_headset", "Tronsmart T6 Mini");
        bt_prof.mirror_enabled = true;
        bt_prof.delay_ms = 120.0;
        cfg.devices.insert("bt_headset".into(), bt_prof);

        let devs = vec![
            make_dev("sink_virtual", "Virtual Sink", true, true),
            make_dev("usb_dac", "USB DAC", true, false),
            make_dev("bt_headset", "Tronsmart T6 Mini", true, false),
        ];
        let r = resolve_primary_and_mirrors(&devs, &cfg);
        assert_eq!(r.primary_device_id.as_deref(), Some("usb_dac"));
        assert_eq!(r.mirror_device_ids, vec!["bt_headset".to_string()]);
    }

    #[test]
    fn name_fallback_never_routes_to_forbidden_sink_or_virtual_mic() {
        let mut cfg = GlobalConfig {
            virtual_sink_id: Some("sink_id".into()),
            device_priority: vec!["old_pinned_id".into(), "realtek_spk".into()],
            ..GlobalConfig::default()
        };
        cfg.mic.output_virtual_mic_id = Some("vmic_id".into());
        // Suppose Windows reused friendly name of an old pinned ID onto the virtual mic!
        cfg.device_name_memory
            .insert("old_pinned_id".into(), "Shared Cable Name".into());

        let devs = vec![
            make_dev("sink_id", "CABLE Input", true, true),
            make_dev("vmic_id", "Shared Cable Name", true, false),
            make_dev("realtek_spk", "Realtek Speakers", true, false),
        ];
        let primary = resolve_primary_and_mirrors(&devs, &cfg);
        assert_eq!(primary.primary_device_id.as_deref(), Some("realtek_spk"));

        let resolved = resolve_app_output(
            &OutputTarget::Pinned("old_pinned_id".into()),
            &devs,
            &cfg,
            &primary,
        );
        assert_eq!(resolved.active_device_id.as_deref(), Some("realtek_spk"));
        assert!(resolved.is_fallback);
    }
}
