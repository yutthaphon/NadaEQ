#![allow(non_upper_case_globals)]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::mem::zeroed;
use windows::Devices::Custom::DeviceSharingMode;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, ERole, WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Param, Result};
use windows::core::imp::CanInto;

pub const CLSID_POLICY_CONFIG_CLIENT: GUID =
    GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[repr(transparent)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IPolicyConfig(IUnknown);

impl CanInto<IUnknown> for IPolicyConfig {}

impl IPolicyConfig {
    /// # Safety
    /// Caller must have initialized COM and pass a valid null-terminated UTF-16 `device_name`.
    pub unsafe fn SetDefaultEndpoint(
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

    /// # Safety
    /// Caller must have initialized COM and free any returned `WAVEFORMATEX` via `CoTaskMemFree`.
    pub unsafe fn GetMixFormat(
        &self,
        device_name: impl Param<PCWSTR>,
    ) -> Result<*mut WAVEFORMATEX> {
        unsafe {
            let mut result__ = zeroed::<*mut WAVEFORMATEX>();
            (Interface::vtable(self).GetMixFormat)(
                Interface::as_raw(self),
                device_name.param().abi(),
                &mut result__,
            )
            .map(|| result__)
        }
    }
}

unsafe impl Interface for IPolicyConfig {
    type Vtable = IPolicyConfig_Vtbl;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}

#[repr(C)]
#[doc(hidden)]
#[allow(non_camel_case_types)]
pub struct IPolicyConfig_Vtbl {
    pub base__: windows::core::IUnknown_Vtbl,
    pub GetMixFormat:
        unsafe extern "system" fn(this: *mut c_void, PCWSTR, *mut *mut WAVEFORMATEX) -> HRESULT,
    pub GetDeviceFormat: unsafe extern "system" fn(
        this: *mut c_void,
        PCWSTR,
        i32,
        *mut *mut WAVEFORMATEX,
    ) -> HRESULT,
    pub ResetDeviceFormat: unsafe extern "system" fn(this: *mut c_void, PCWSTR) -> HRESULT,
    pub SetDeviceFormat: unsafe extern "system" fn(
        this: *mut c_void,
        PCWSTR,
        *mut WAVEFORMATEX,
        *mut WAVEFORMATEX,
    ) -> HRESULT,
    pub GetProcessingPeriod:
        unsafe extern "system" fn(this: *mut c_void, PCWSTR, i32, *mut i64, *mut i64) -> HRESULT,
    pub SetProcessingPeriod:
        unsafe extern "system" fn(this: *mut c_void, PCWSTR, *mut i64) -> HRESULT,
    pub GetShareMode:
        unsafe extern "system" fn(this: *mut c_void, PCWSTR, *mut DeviceSharingMode) -> HRESULT,
    pub SetShareMode:
        unsafe extern "system" fn(this: *mut c_void, PCWSTR, *mut DeviceSharingMode) -> HRESULT,
    pub GetPropertyValue: unsafe extern "system" fn(
        this: *mut c_void,
        PCWSTR,
        i32,
        *const PROPERTYKEY,
        *mut PROPVARIANT,
    ) -> HRESULT,
    pub SetPropertyValue: unsafe extern "system" fn(
        this: *mut c_void,
        PCWSTR,
        i32,
        *const PROPERTYKEY,
        *mut PROPVARIANT,
    ) -> HRESULT,
    pub SetDefaultEndpoint: unsafe extern "system" fn(this: *mut c_void, PCWSTR, ERole) -> HRESULT,
    pub SetEndpointVisibility: unsafe extern "system" fn(this: *mut c_void, PCWSTR, i32) -> HRESULT,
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

/// Helper to query current default playback endpoint ID safely.
pub fn get_current_default_render_id() -> Option<String> {
    let _ = wasapi::initialize_mta();
    let enumerator = wasapi::DeviceEnumerator::new().ok()?;
    let dev = enumerator
        .get_default_device(wasapi::Direction::Render)
        .ok()?;
    dev.get_id().ok()
}

/// Keep `BOOL` import used cleanly on all builds.
#[allow(dead_code)]
fn _keep_bool_import(_: BOOL) {}
