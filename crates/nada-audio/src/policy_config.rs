#![allow(non_upper_case_globals)]
#![allow(non_snake_case)]

use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use windows::Win32::Media::Audio::{ERole, eCommunications, eConsole, eMultimedia};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::imp::CanInto;
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Param, Result};

const CLSID_POLICY_CONFIG_CLIENT: GUID =
    GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Snapshot of Windows default playback endpoint IDs across all three audio roles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleDefaults {
    pub console: String,
    pub multimedia: String,
    pub communications: String,
}

impl RoleDefaults {
    pub fn single(device_id: impl Into<String>) -> Self {
        let id = device_id.into();
        Self {
            console: id.clone(),
            multimedia: id.clone(),
            communications: id,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.console.trim().is_empty()
            && self.multimedia.trim().is_empty()
            && self.communications.trim().is_empty()
    }

    pub fn any_matches_ignore_case(&self, target: &str) -> bool {
        if target.trim().is_empty() {
            return false;
        }
        self.console.eq_ignore_ascii_case(target)
            || self.multimedia.eq_ignore_ascii_case(target)
            || self.communications.eq_ignore_ascii_case(target)
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct IPolicyConfig(IUnknown);

impl CanInto<IUnknown> for IPolicyConfig {}

impl IPolicyConfig {
    /// # Safety
    /// Caller must have initialized COM and pass a valid null-terminated UTF-16 `device_name`.
    unsafe fn SetDefaultEndpoint(
        &self,
        device_name: impl Param<PCWSTR>,
        role: ERole,
    ) -> Result<()> {
        unsafe {
            (Interface::vtable(self).SetDefaultEndpoint)(
                Interface::as_raw(self),
                device_name.param().abi(),
                role,
            )
            .ok()
        }
    }
}

unsafe impl Interface for IPolicyConfig {
    type Vtable = IPolicyConfig_Vtbl;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}

/// Private COM vtable matching undocumented Windows `IPolicyConfig`.
/// Unused slots are kept strictly opaque (`*const c_void`) so only verified slot 13
/// (`SetDefaultEndpoint`, index 10 past `IUnknown`) is ever callable.
#[repr(C)]
#[allow(non_camel_case_types)]
struct IPolicyConfig_Vtbl {
    base__: windows::core::IUnknown_Vtbl,
    _slot3_get_mix_format: *const c_void,
    _slot4_get_device_format: *const c_void,
    _slot5_reset_device_format: *const c_void,
    _slot6_set_device_format: *const c_void,
    _slot7_get_processing_period: *const c_void,
    _slot8_set_processing_period: *const c_void,
    _slot9_get_share_mode: *const c_void,
    _slot10_set_share_mode: *const c_void,
    _slot11_get_property_value: *const c_void,
    _slot12_set_property_value: *const c_void,
    SetDefaultEndpoint: unsafe extern "system" fn(this: *mut c_void, PCWSTR, ERole) -> HRESULT,
    _slot14_set_endpoint_visibility: *const c_void,
}

/// Set a single Windows system default audio role (`eConsole`, `eMultimedia`, or `eCommunications`).
pub fn set_default_endpoint_for_role(
    device_id: &str,
    role: ERole,
) -> std::result::Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Empty device_id".into());
    }
    let _ = wasapi::initialize_mta();
    let policy: IPolicyConfig = unsafe {
        CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(PolicyConfigClient) failed: {e}"))?
    };
    let wid = HSTRING::from(device_id);
    unsafe {
        policy
            .SetDefaultEndpoint(&wid, role)
            .map_err(|e| format!("SetDefaultEndpoint({device_id}, {role:?}) failed: {e}"))
    }
}

/// Set the Windows system default audio endpoint across all three roles
/// (`Console`, `Multimedia`, and `Communications`).
pub fn set_system_default_endpoint(device_id: &str) -> std::result::Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Empty device_id".into());
    }
    let _ = wasapi::initialize_mta();
    let policy: IPolicyConfig = unsafe {
        CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(PolicyConfigClient) failed: {e}"))?
    };

    let wid = HSTRING::from(device_id);
    for role in [eConsole, eMultimedia, eCommunications] {
        unsafe {
            policy
                .SetDefaultEndpoint(&wid, role)
                .map_err(|e| format!("SetDefaultEndpoint({device_id}, {role:?}) failed: {e}"))?;
        }
    }
    Ok(())
}

/// Query current default playback endpoint IDs across all three Windows roles.
pub fn get_current_default_render_roles() -> Option<RoleDefaults> {
    let _ = wasapi::initialize_mta();
    let enumerator = wasapi::DeviceEnumerator::new().ok()?;
    let console = enumerator
        .get_default_device_for_role(wasapi::Direction::Render, wasapi::Role::Console)
        .ok()
        .and_then(|d| d.get_id().ok())
        .unwrap_or_default();
    let multimedia = enumerator
        .get_default_device_for_role(wasapi::Direction::Render, wasapi::Role::Multimedia)
        .ok()
        .and_then(|d| d.get_id().ok())
        .unwrap_or_else(|| console.clone());
    let communications = enumerator
        .get_default_device_for_role(wasapi::Direction::Render, wasapi::Role::Communications)
        .ok()
        .and_then(|d| d.get_id().ok())
        .unwrap_or_else(|| console.clone());

    let roles = RoleDefaults {
        console,
        multimedia,
        communications,
    };
    if roles.is_empty() {
        None
    } else {
        Some(roles)
    }
}

/// Helper to query current default Console playback endpoint ID safely.
pub fn get_current_default_render_id() -> Option<String> {
    get_current_default_render_roles()
        .map(|r| r.console)
        .filter(|id| !id.is_empty())
}

/// Restore saved per-role default endpoints whenever a role currently points to `sink_id`
/// (or unconditionally when `sink_id` is `None` or current defaults cannot be queried).
/// Verifies via readback that no role remains stuck on `sink_id`.
pub fn restore_render_roles_from_sink(
    roles: &RoleDefaults,
    sink_id: Option<&str>,
) -> std::result::Result<(), String> {
    if roles.is_empty() {
        return Err("No saved physical default device IDs to restore".into());
    }
    let _ = wasapi::initialize_mta();
    let current = get_current_default_render_roles();
    let policy: IPolicyConfig = unsafe {
        CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(PolicyConfigClient) failed: {e}"))?
    };

    let targets = [
        (
            eConsole,
            roles.console.as_str(),
            current.as_ref().map(|c| c.console.as_str()),
        ),
        (
            eMultimedia,
            roles.multimedia.as_str(),
            current.as_ref().map(|c| c.multimedia.as_str()),
        ),
        (
            eCommunications,
            roles.communications.as_str(),
            current.as_ref().map(|c| c.communications.as_str()),
        ),
    ];

    let mut errors = Vec::new();
    for (role, desired_id, cur_id) in targets {
        if desired_id.trim().is_empty() {
            continue;
        }
        let should_restore = match (sink_id, cur_id) {
            (Some(sink), Some(cur)) if !sink.trim().is_empty() => cur.eq_ignore_ascii_case(sink),
            _ => true,
        };
        if !should_restore {
            continue;
        }
        let wid = HSTRING::from(desired_id);
        if let Err(e) = unsafe { policy.SetDefaultEndpoint(&wid, role) } {
            errors.push(format!("{role:?}->{desired_id}: {e}"));
        }
    }

    if !errors.is_empty() {
        return Err(errors.join("; "));
    }

    if let Some(sink) = sink_id
        && !sink.trim().is_empty()
        && let Some(after) = get_current_default_render_roles()
        && after.any_matches_ignore_case(sink)
    {
        return Err(format!(
            "Verification failed: Windows default audio still points to virtual sink {sink}"
        ));
    }

    Ok(())
}
