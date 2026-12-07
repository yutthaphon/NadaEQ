use crate::device_router::enumerate_wasapi_devices;
use nada_core::sha256::sha256_file_hex;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use wasapi::Direction;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DICD_GENERATE_ID, DIF_REGISTERDEVICE, DIF_REMOVE, DIGCF_ALLCLASSES, HDEVINFO,
    INSTALLFLAG_FORCE, SP_DEVINFO_DATA, SPDRP_HARDWAREID, SetupDiCallClassInstaller,
    SetupDiCreateDeviceInfoList, SetupDiCreateDeviceInfoW, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW,
    SetupDiGetINFClassW, SetupDiSetDeviceRegistryPropertyW, UPDATEDRIVERFORPLUGANDPLAYDEVICES_FLAGS,
    UpdateDriverForPlugAndPlayDevicesW,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{BOOL, GUID, PCWSTR, w};

/// Default Hardware ID for VB-Audio Virtual Cable WDM driver.
pub const DEFAULT_VBCABLE_HWID: &str = "VBAudioVACWDM";

/// Pinned SHA-256 digests of the Microsoft WHQL-signed VB-Audio Virtual Cable Pack45 files.
/// Because `vbaudio_cable64_win10.cat` is signed directly by
/// `CN=Microsoft Windows Hardware Compatibility Publisher`, Windows trusts it natively
/// without ever adding certificates to `TrustedPublisher`.
pub const PINNED_VBCABLE_FILES: &[(&str, &str)] = &[
    (
        "vbMmeCable64_win10.inf",
        "61c857be74831cc299d9be62f8d49d137f14063454fc54f859d5bc9b4b813daf",
    ),
    (
        "vbaudio_cable64_win10.cat",
        "0a921ebadbe39cf3fa7c14ff37d1ca22565a9651244bd3ac177dc810bc99072e",
    ),
    (
        "vbaudio_cable64_win10.sys",
        "f01344602472f1b527de5ee98f18987c03db48fea444e457d061e937f1d531d5",
    ),
];

const OPTIONAL_PINNED_ARM64_SYS: (&str, &str) = (
    "vbaudio_cable64arm_win10.sys",
    "2dc35db3dfad0f25771a3e59af38e8b1268878ebe127476ea75fee109f2927dd",
);

struct DevInfoListGuard(HDEVINFO);

impl Drop for DevInfoListGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

/// Convert an OS string / str into a null-terminated UTF-16 vector.
fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Strip Windows extended-length path prefix (`\\?\`) which SetupAPI APIs reject.
fn normalize_win32_path(path: &Path) -> PathBuf {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        abs
    }
}

/// Decode an INF file that may be encoded in UTF-8, ANSI, or UTF-16LE (with or without BOM).
pub fn decode_inf_bytes(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Extract the driver Hardware ID from INF text (e.g. `VBAudioVACWDM` or `ROOT\...`),
/// resolving `%Token%` substitutions from the `[Strings]` section if present.
pub fn extract_hwid_from_inf_text(text: &str) -> Result<String, String> {
    let mut strings_map = std::collections::HashMap::<String, String>::new();
    let mut in_strings = false;
    for raw_line in text.lines() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_strings = line[1..line.len() - 1]
                .trim()
                .eq_ignore_ascii_case("strings");
            continue;
        }
        if in_strings
            && let Some((k, v)) = line.split_once('=')
        {
            strings_map.insert(
                k.trim().to_ascii_lowercase(),
                v.trim().trim_matches('"').to_string(),
            );
        }
    }

    let mut current_section = String::new();
    let mut fallback_candidate: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current_section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }

        if current_section.is_empty()
            || current_section == "version"
            || current_section == "strings"
            || current_section == "manufacturer"
            || current_section.starts_with("sourcedisks")
            || current_section.starts_with("destinationdirs")
            || current_section.contains("addreg")
            || current_section.contains("delreg")
            || current_section.contains("copyfiles")
            || current_section.contains("services")
            || current_section.contains("interfaces")
        {
            continue;
        }

        let Some((_lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        let mut parts = rhs.split(',');
        let _install_sec = parts.next();
        let Some(raw_hwid) = parts.next() else {
            continue;
        };
        let mut hwid = raw_hwid.trim().trim_matches('"').to_string();
        if hwid.starts_with('%') && hwid.ends_with('%') && hwid.len() > 2 {
            let key = hwid[1..hwid.len() - 1].to_ascii_lowercase();
            if let Some(resolved) = strings_map.get(&key) {
                hwid = resolved.clone();
            }
        }
        if hwid.is_empty() || hwid.contains('%') || hwid.contains(' ') {
            continue;
        }

        let lower = hwid.to_ascii_lowercase();
        if lower.contains("vbaudio") || lower.starts_with("root\\") {
            return Ok(hwid);
        }
        if (current_section.contains("ntamd64") || current_section.contains("model"))
            && fallback_candidate.is_none()
        {
            fallback_candidate = Some(hwid);
        }
    }

    fallback_candidate.ok_or_else(|| "Could not extract Hardware ID from INF".to_string())
}

/// Strictly verify SHA-256 digests of the bundled Microsoft WHQL VB-Cable driver package in `dir`.
pub fn verify_vbcable_bundle(dir: &Path) -> Result<(PathBuf, String), String> {
    if !dir.is_dir() {
        return Err(format!(
            "Bundled VB-Cable driver directory does not exist: {}",
            dir.display()
        ));
    }

    for &(name, expected_sha256) in PINNED_VBCABLE_FILES {
        let file_path = dir.join(name);
        let actual = sha256_file_hex(&file_path)
            .map_err(|e| format!("Missing or unreadable driver file {}: {e}", file_path.display()))?;
        if !actual.eq_ignore_ascii_case(expected_sha256) {
            return Err(format!(
                "Driver integrity check failed for {name}: expected SHA-256 {expected_sha256}, got {actual}"
            ));
        }
    }

    let arm_path = dir.join(OPTIONAL_PINNED_ARM64_SYS.0);
    if arm_path.exists() {
        let actual = sha256_file_hex(&arm_path).map_err(|e| {
            format!(
                "Unreadable optional ARM64 driver file {}: {e}",
                arm_path.display()
            )
        })?;
        if !actual.eq_ignore_ascii_case(OPTIONAL_PINNED_ARM64_SYS.1) {
            return Err(format!(
                "Driver integrity check failed for {}: expected SHA-256 {}, got {actual}",
                OPTIONAL_PINNED_ARM64_SYS.0, OPTIONAL_PINNED_ARM64_SYS.1
            ));
        }
    }

    let inf_path = dir.join("vbMmeCable64_win10.inf");
    let bytes = std::fs::read(&inf_path)
        .map_err(|e| format!("Failed reading verified INF {}: {e}", inf_path.display()))?;
    let text = decode_inf_bytes(&bytes);
    let hwid = extract_hwid_from_inf_text(&text)?;
    Ok((inf_path, hwid))
}

/// Locate the bundled `resources/vbcable` directory adjacent to the current executable.
fn resolve_bundled_vbcable_dir() -> Result<PathBuf, String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed locating current executable: {e}"))?;
    if let Some(parent) = exe_path.parent() {
        let bundled = parent.join("resources").join("vbcable");
        if bundled.is_dir() {
            return Ok(bundled);
        }
        // Development tree fallback (`target/debug` -> `src-tauri/resources/vbcable`)
        #[cfg(debug_assertions)]
        {
            let dev_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("src-tauri")
                .join("resources")
                .join("vbcable");
            if dev_dir.is_dir() {
                return Ok(dev_dir);
            }
        }
    }
    Err(
        "Bundled WHQL VB-Cable driver package (resources/vbcable) was not found next to nada-eq.exe. Please reinstall NadaEQ."
            .to_string(),
    )
}

/// Returns `(device_id, friendly_name)` if an active VB-Audio Virtual Cable render endpoint exists.
pub fn find_active_vbcable_render_endpoint() -> Option<(String, String)> {
    let render_devices = enumerate_wasapi_devices(Direction::Render);
    render_devices
        .into_iter()
        .find(|d| {
            let lower = d.friendly_name.to_ascii_lowercase();
            d.is_active && (lower.contains("vb-audio") || lower.contains("cable input"))
        })
        .map(|d| (d.device_id, d.friendly_name))
}

/// Check if a PnP devnode with matching `hardware_id` already exists on the system
/// so repeated installs never create duplicate ghost root-enumerated devnodes (`AUX-M3`).
fn devnode_exists_for_hwid(hardware_id: &str) -> bool {
    let target_lower = hardware_id.to_ascii_lowercase();
    unsafe {
        let Ok(hdevinfo) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES)
        else {
            return false;
        };
        let _guard = DevInfoListGuard(hdevinfo);
        let mut idx = 0u32;
        let mut buf = [0u8; 1024];
        loop {
            let mut data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(hdevinfo, idx, &mut data).is_err() {
                break;
            }
            idx += 1;
            let mut required = 0u32;
            if SetupDiGetDeviceRegistryPropertyW(
                hdevinfo,
                &data,
                SPDRP_HARDWAREID,
                None,
                Some(&mut buf),
                Some(&mut required),
            )
            .is_ok()
            {
                let byte_len = (required as usize).min(buf.len()) & !1;
                let units: Vec<u16> = buf[..byte_len]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                for entry in units.split(|&u| u == 0) {
                    if !entry.is_empty()
                        && String::from_utf16_lossy(entry).eq_ignore_ascii_case(&target_lower)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Pure-Rust Win32 SetupAPI installer for the SHA-256 verified WHQL VB-Audio Virtual Cable INF.
/// Never modifies machine certificate stores (`TrustedPublisher`) and avoids duplicate devnodes.
///
/// Returns `Ok((fresh_installed, reboot_required))`.
pub fn install_root_enumerated_inf(
    inf_path: &Path,
    hardware_id: &str,
) -> Result<(bool, bool), String> {
    if find_active_vbcable_render_endpoint().is_some() {
        return Ok((false, false));
    }

    let full_inf = normalize_win32_path(inf_path);
    if !full_inf.exists() {
        return Err(format!("INF file does not exist: {}", full_inf.display()));
    }

    // 1. Stage the Microsoft WHQL-signed driver package into the Windows Driver Store
    let _ = Command::new("pnputil.exe")
        .args(["/add-driver", &full_inf.to_string_lossy(), "/install"])
        .output();

    if find_active_vbcable_render_endpoint().is_some() {
        return Ok((true, false));
    }

    let inf_w = to_wide_null(full_inf.as_os_str());
    let hwid_w = to_wide_null(OsStr::new(hardware_id));

    // If a devnode for this HWID already exists (e.g. disabled/unstarted), update it directly
    // without creating a duplicate root-enumerated device node.
    if devnode_exists_for_hwid(hardware_id) {
        let mut reboot_required = BOOL(0);
        let updated = unsafe {
            UpdateDriverForPlugAndPlayDevicesW(
                None,
                PCWSTR(hwid_w.as_ptr()),
                PCWSTR(inf_w.as_ptr()),
                UPDATEDRIVERFORPLUGANDPLAYDEVICES_FLAGS(0),
                Some(&mut reboot_required),
            )
            .or_else(|_| {
                UpdateDriverForPlugAndPlayDevicesW(
                    None,
                    PCWSTR(hwid_w.as_ptr()),
                    PCWSTR(inf_w.as_ptr()),
                    INSTALLFLAG_FORCE,
                    Some(&mut reboot_required),
                )
            })
        };
        updated.map_err(|e| format!("UpdateDriverForPlugAndPlayDevicesW(existing) failed: {e}"))?;
        return Ok((true, reboot_required.as_bool()));
    }

    // 2. Create root-enumerated devnode & bind verified WHQL driver via SetupAPI + Newdev
    let mut hwid_multi_sz_u16: Vec<u16> = OsStr::new(hardware_id).encode_wide().collect();
    hwid_multi_sz_u16.push(0);
    hwid_multi_sz_u16.push(0);
    let mut hwid_multi_sz_bytes = Vec::with_capacity(hwid_multi_sz_u16.len() * 2);
    for unit in &hwid_multi_sz_u16 {
        hwid_multi_sz_bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let mut class_guid = GUID::zeroed();
    let mut class_name_buf = [0u16; 64];
    let mut reboot_required = BOOL(0);

    unsafe {
        SetupDiGetINFClassW(
            PCWSTR(inf_w.as_ptr()),
            &mut class_guid,
            &mut class_name_buf,
            None,
        )
        .map_err(|e| format!("SetupDiGetINFClassW failed: {e}"))?;

        let hdevinfo = SetupDiCreateDeviceInfoList(Some(&class_guid), None)
            .map_err(|e| format!("SetupDiCreateDeviceInfoList failed: {e}"))?;
        let _guard = DevInfoListGuard(hdevinfo);

        let mut dev_info_data = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };

        SetupDiCreateDeviceInfoW(
            hdevinfo,
            PCWSTR(class_name_buf.as_ptr()),
            &class_guid,
            PCWSTR::null(),
            None,
            DICD_GENERATE_ID,
            Some(&mut dev_info_data),
        )
        .map_err(|e| format!("SetupDiCreateDeviceInfoW failed: {e}"))?;

        SetupDiSetDeviceRegistryPropertyW(
            hdevinfo,
            &mut dev_info_data,
            SPDRP_HARDWAREID,
            Some(&hwid_multi_sz_bytes),
        )
        .map_err(|e| format!("SetupDiSetDeviceRegistryPropertyW(HARDWAREID) failed: {e}"))?;

        SetupDiCallClassInstaller(DIF_REGISTERDEVICE, hdevinfo, Some(&dev_info_data))
            .map_err(|e| format!("SetupDiCallClassInstaller(DIF_REGISTERDEVICE) failed: {e}"))?;

        let bind_res = UpdateDriverForPlugAndPlayDevicesW(
            None,
            PCWSTR(hwid_w.as_ptr()),
            PCWSTR(inf_w.as_ptr()),
            UPDATEDRIVERFORPLUGANDPLAYDEVICES_FLAGS(0),
            Some(&mut reboot_required),
        )
        .or_else(|_| {
            UpdateDriverForPlugAndPlayDevicesW(
                None,
                PCWSTR(hwid_w.as_ptr()),
                PCWSTR(inf_w.as_ptr()),
                INSTALLFLAG_FORCE,
                Some(&mut reboot_required),
            )
        });

        if let Err(e) = bind_res {
            let _ = SetupDiCallClassInstaller(DIF_REMOVE, hdevinfo, Some(&dev_info_data));
            return Err(format!("UpdateDriverForPlugAndPlayDevicesW failed: {e}"));
        }
    }

    Ok((true, reboot_required.as_bool()))
}

/// Elevated CLI fast-path (`nada-eq.exe --install-driver`).
/// Strictly loads ONLY from `<exe_dir>\resources\vbcable` after verifying every pinned SHA-256
/// digest against the Microsoft WHQL VB-Cable manifest. Never touches `TrustedPublisher`.
pub fn run_install_driver_cli() -> Result<(), String> {
    let log_path = std::env::temp_dir().join("NadaEQ_driver_install.log");
    let mut log_lines = vec!["NadaEQ WHQL Driver Installer starting (SHA-256 verified, no certutil)".to_string()];

    let bundle_dir = match resolve_bundled_vbcable_dir() {
        Ok(d) => d,
        Err(e) => {
            log_lines.push(format!("resolve_bundled_vbcable_dir ERR: {e}"));
            let _ = std::fs::write(&log_path, log_lines.join("\r\n"));
            return Err(e);
        }
    };

    let (inf_path, hwid) = match verify_vbcable_bundle(&bundle_dir) {
        Ok(v) => {
            log_lines.push(format!(
                "SHA-256 manifest verified OK: inf={} hwid={}",
                v.0.display(),
                v.1
            ));
            v
        }
        Err(e) => {
            log_lines.push(format!("verify_vbcable_bundle ERR: {e}"));
            let _ = std::fs::write(&log_path, log_lines.join("\r\n"));
            return Err(e);
        }
    };

    let res = install_root_enumerated_inf(&inf_path, &hwid);
    match &res {
        Ok((fresh, reboot)) => log_lines.push(format!(
            "install_root_enumerated_inf OK (fresh={fresh}, reboot_required={reboot})"
        )),
        Err(e) => log_lines.push(format!("install_root_enumerated_inf ERR: {e}")),
    }
    let _ = std::fs::write(&log_path, log_lines.join("\r\n"));

    res.map(|_| ())
}

/// Full 1-Click UX flow triggered from the NadaEQ GUI:
/// 1. Returns immediately if VB-Audio Virtual Cable is already active.
/// 2. Pre-verifies bundled WHQL driver SHA-256 hashes before requesting UAC.
/// 3. Launches `nada-eq.exe --install-driver` directly via Win32 `ShellExecuteExW` (`runas`) —
///    immune to PowerShell argument-splitting on paths with spaces (`AUX-M2`, `CT-M10`).
/// 4. Waits up to 6 seconds for Windows Audio Service (`Audiosrv`) to publish the endpoint.
pub fn install_vbcable_with_elevation() -> Result<(String, String), String> {
    if let Some(existing) = find_active_vbcable_render_endpoint() {
        return Ok(existing);
    }

    let bundle_dir = resolve_bundled_vbcable_dir()?;
    let _ = verify_vbcable_bundle(&bundle_dir)?;

    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed locating current executable: {e}"))?;
    let exe_w = to_wide_null(exe_path.as_os_str());
    let params_w = to_wide_null(OsStr::new("--install-driver"));

    let exit_code = unsafe {
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut sei)
            .map_err(|e| format!("UAC elevation cancelled or failed: {e}"))?;
        let proc_h = sei.hProcess;
        if proc_h.is_invalid() {
            return Err("Elevated installer process handle was invalid".into());
        }
        let _ = WaitForSingleObject(proc_h, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(proc_h, &mut code);
        let _ = CloseHandle(proc_h);
        code
    };

    if exit_code != 0 {
        return Err(format!(
            "Virtual Audio Driver installation failed (exit code {exit_code}). See %TEMP%\\NadaEQ_driver_install.log"
        ));
    }

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if let Some(found) = find_active_vbcable_render_endpoint() {
            return Ok(found);
        }
        thread::sleep(Duration::from_millis(250));
    }

    Err(
        "Driver installed, but Windows Audio endpoint 'CABLE Input' did not appear within 6 seconds"
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_vbcable_inf_hwid() {
        let sample_inf = r#"
[Version]
Signature="$WINDOWS NT$"
Class=MEDIA

[Manufacturer]
%MfgName%=VBAudio,NTamd64

[VBAudio.NTamd64]
%VBAudioVACWDM.DeviceDesc%=VBAudioVACWDM, VBAudioVACWDM

[Strings]
MfgName="VB-Audio Software"
"#;
        assert_eq!(
            extract_hwid_from_inf_text(sample_inf).expect("hwid parsed"),
            "VBAudioVACWDM"
        );
    }

    #[test]
    fn rejects_inf_without_hwid() {
        assert!(extract_hwid_from_inf_text("[Version]\nClass=MEDIA\n").is_err());
    }

    #[test]
    fn bundled_vbcable_whql_resources_match_pinned_sha256() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("src-tauri")
            .join("resources")
            .join("vbcable");
        let (inf, hwid) = verify_vbcable_bundle(&dir).expect("bundled WHQL files match SHA-256");
        assert!(inf.ends_with("vbMmeCable64_win10.inf"));
        assert_eq!(hwid, DEFAULT_VBCABLE_HWID);
        assert!(
            !dir.join("vbaudio.cer").exists(),
            "legacy vbaudio.cer should not be bundled"
        );
    }
}
