use crate::device_router::enumerate_wasapi_devices;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use wasapi::Direction;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DICD_GENERATE_ID, DIF_REGISTERDEVICE, DIF_REMOVE, HDEVINFO, INSTALLFLAG_FORCE,
    SP_DEVINFO_DATA, SPDRP_HARDWAREID, SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList,
    SetupDiCreateDeviceInfoW, SetupDiDestroyDeviceInfoList, SetupDiGetINFClassW,
    SetupDiSetDeviceRegistryPropertyW, UpdateDriverForPlugAndPlayDevicesW,
};
use windows::core::{BOOL, GUID, PCWSTR};

/// Official Microsoft WHQL-signed VB-Audio Virtual Cable Driver Pack (Windows 10/11 x64).
pub const VBCABLE_PACK_URL: &str =
    "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip";

/// Default fallback Hardware ID for VB-Audio Virtual Cable WDM driver.
pub const DEFAULT_VBCABLE_HWID: &str = "VBAudioVACWDM";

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
pub fn extract_hwid_from_inf_text(text: &str) -> String {
    let mut strings_map = std::collections::HashMap::<String, String>::new();
    let mut in_strings = false;
    for raw_line in text.lines() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_strings = line[1..line.len() - 1].trim().eq_ignore_ascii_case("strings");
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

        // Skip non-model sections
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
            return hwid;
        }
        if (current_section.contains("ntamd64") || current_section.contains("model"))
            && fallback_candidate.is_none()
        {
            fallback_candidate = Some(hwid);
        }
    }

    fallback_candidate.unwrap_or_else(|| DEFAULT_VBCABLE_HWID.to_string())
}

/// Locate the 64-bit Windows 10/11 VB-Cable `.inf` file inside an extracted directory and parse its HWID.
pub fn find_vbcable_inf_and_hwid(dir: &Path) -> Result<(PathBuf, String), String> {
    let mut inf_files = Vec::new();
    collect_inf_files_recursive(dir, &mut inf_files);
    if inf_files.is_empty() {
        return Err(format!("No .inf driver files found under {}", dir.display()));
    }

    // Prefer `*64*win10*.inf`, then `*64*.inf`, then any `.inf`
    inf_files.sort_by_key(|p| {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if name.contains("64") && name.contains("win10") {
            0
        } else if name.contains("64") {
            1
        } else {
            2
        }
    });

    let chosen = inf_files[0].clone();
    let bytes = std::fs::read(&chosen)
        .map_err(|e| format!("Failed to read INF {}: {e}", chosen.display()))?;
    let text = decode_inf_bytes(&bytes);
    let hwid = extract_hwid_from_inf_text(&text);
    Ok((chosen, hwid))
}

fn collect_inf_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_inf_files_recursive(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("inf"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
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

/// Pure-Rust Win32 `devcon install` equivalent: creates a root-enumerated MEDIA device node
/// for `hardware_id` and binds the WHQL-signed `.inf` via `UpdateDriverForPlugAndPlayDevicesW`.
///
/// Returns `Ok(true)` if freshly installed, `Ok(false)` if VB-Audio Virtual Cable is already active.
pub fn install_root_enumerated_inf(inf_path: &Path, hardware_id: &str) -> Result<bool, String> {
    if find_active_vbcable_render_endpoint().is_some() {
        return Ok(false);
    }

    let full_inf = normalize_win32_path(inf_path);
    if !full_inf.exists() {
        return Err(format!("INF file does not exist: {}", full_inf.display()));
    }

    // 1. Stage the WHQL package into Windows Driver Store first (best-effort; SetupAPI binds below)
    let _ = Command::new("pnputil.exe")
        .args(["/add-driver", &full_inf.to_string_lossy(), "/install"])
        .output();

    if find_active_vbcable_render_endpoint().is_some() {
        return Ok(true);
    }

    // 2. Create root-enumerated devnode & bind driver via SetupAPI + Newdev
    let inf_w = to_wide_null(full_inf.as_os_str());
    let hwid_w = to_wide_null(OsStr::new(hardware_id));

    // REG_MULTI_SZ requires double null termination (`\0\0`) encoded as raw UTF-16LE bytes.
    let mut hwid_multi_sz_u16: Vec<u16> = OsStr::new(hardware_id).encode_wide().collect();
    hwid_multi_sz_u16.push(0);
    hwid_multi_sz_u16.push(0);
    let mut hwid_multi_sz_bytes = Vec::with_capacity(hwid_multi_sz_u16.len() * 2);
    for unit in &hwid_multi_sz_u16 {
        hwid_multi_sz_bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let mut class_guid = GUID::zeroed();
    let mut class_name_buf = [0u16; 64];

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

        let mut reboot_required = BOOL(0);
        if let Err(e) = UpdateDriverForPlugAndPlayDevicesW(
            None,
            PCWSTR(hwid_w.as_ptr()),
            PCWSTR(inf_w.as_ptr()),
            INSTALLFLAG_FORCE,
            Some(&mut reboot_required),
        ) {
            // Roll back the phantom root devnode on failure so Device Manager stays clean
            let _ = SetupDiCallClassInstaller(DIF_REMOVE, hdevinfo, Some(&dev_info_data));
            return Err(format!("UpdateDriverForPlugAndPlayDevicesW failed: {e}"));
        }
    }

    Ok(true)
}

/// Download & extract official WHQL VB-Audio Virtual Cable pack into `target_dir`,
/// locate the 64-bit Win10/11 INF + HWID, and export its Authenticode `.cat` signer cert (if present).
pub fn stage_vbcable_package(
    target_dir: &Path,
) -> Result<(PathBuf, String, Option<PathBuf>), String> {
    std::fs::create_dir_all(target_dir)
        .map_err(|e| format!("Failed creating staging dir {}: {e}", target_dir.display()))?;

    let zip_path = target_dir.join("VBCABLE_Driver_Pack45.zip");
    let extract_dir = target_dir.join("extracted");
    let cer_path = target_dir.join("vbaudio_signer.cer");

    let zip_str = zip_path.to_string_lossy().replace('\'', "''");
    let extract_str = extract_dir.to_string_lossy().replace('\'', "''");
    let cer_str = cer_path.to_string_lossy().replace('\'', "''");

    let ps_script = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         if (-not (Test-Path '{zip_str}') -or (Get-Item '{zip_str}').Length -lt 100000) {{ \
             Invoke-WebRequest -UseBasicParsing -Uri '{VBCABLE_PACK_URL}' -Headers @{{'User-Agent'='NadaEQ/1.1'}} -OutFile '{zip_str}'; \
         }}; \
         if (Test-Path '{extract_str}') {{ Remove-Item -Recurse -Force '{extract_str}'; }}; \
         Expand-Archive -Path '{zip_str}' -DestinationPath '{extract_str}' -Force; \
         $cat = Get-ChildItem -Path '{extract_str}' -Recurse -Filter '*64*win10*.cat' | Select-Object -First 1; \
         if (-not $cat) {{ $cat = Get-ChildItem -Path '{extract_str}' -Recurse -Filter '*64*.cat' | Select-Object -First 1; }}; \
         if (-not $cat) {{ $cat = Get-ChildItem -Path '{extract_str}' -Recurse -Filter '*.cat' | Select-Object -First 1; }}; \
         if ($cat) {{ \
             $sig = Get-AuthenticodeSignature -FilePath $cat.FullName; \
             if ($sig -and $sig.SignerCertificate) {{ \
                 [System.IO.File]::WriteAllBytes('{cer_str}', $sig.SignerCertificate.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert)); \
             }} \
         }}"
    );

    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &ps_script,
        ])
        .output()
        .map_err(|e| format!("Failed invoking PowerShell to download VB-Cable: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(format!(
            "Failed downloading/extracting VB-Cable package: {} {}",
            stderr.trim(),
            stdout.trim()
        ));
    }

    let (inf_path, hwid) = find_vbcable_inf_and_hwid(&extract_dir)?;
    let cer = if cer_path.exists() {
        Some(cer_path)
    } else {
        None
    };

    Ok((inf_path, hwid, cer))
}

/// Elevated CLI fast-path (`nada-eq.exe --install-driver <inf> <hwid> [cer]`).
/// Trusts the WHQL `.cat` Authenticode signer certificate (when provided) to suppress
/// any legacy driver trust prompt, then installs the root-enumerated virtual audio device.
pub fn run_install_driver_cli(
    inf_path: &str,
    hardware_id: &str,
    cer_path: Option<&str>,
) -> Result<(), String> {
    let log_path = std::env::temp_dir().join("NadaEQ_driver_install.log");
    let mut log_lines = vec![format!(
        "NadaEQ Driver Installer starting: inf={inf_path} hwid={hardware_id} cer={cer_path:?}"
    )];

    if let Some(cer) = cer_path
        && !cer.is_empty()
        && Path::new(cer).exists()
    {
        match Command::new("certutil.exe")
            .args(["-addstore", "-f", "TrustedPublisher", cer])
            .output()
        {
            Ok(out) => log_lines.push(format!(
                "certutil TrustedPublisher status={:?} stdout={}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).trim()
            )),
            Err(e) => log_lines.push(format!("certutil error: {e}")),
        }
    }

    let res = install_root_enumerated_inf(Path::new(inf_path), hardware_id);
    match &res {
        Ok(fresh) => log_lines.push(format!("install_root_enumerated_inf OK (fresh={fresh})")),
        Err(e) => log_lines.push(format!("install_root_enumerated_inf ERR: {e}")),
    }
    let _ = std::fs::write(&log_path, log_lines.join("\r\n"));

    res.map(|_| ())
}

/// Full 1-Click UX flow triggered from the NadaEQ GUI:
/// 1. If VB-Audio Virtual Cable is already active, returns its endpoint immediately.
/// 2. Checks for offline bundled WHQL driver resources in `<exe_dir>\resources\vbcable\` first,
///    falling back to downloading the official WHQL pack into `%TEMP%\NadaEQ_VBCable`.
/// 3. Launches `nada-eq.exe --install-driver ...` with a single UAC elevation prompt (`RunAs`).
/// 4. Waits up to 6 seconds for Windows Audio Service (`Audiosrv`) to publish the new endpoint.
pub fn install_vbcable_with_elevation() -> Result<(String, String), String> {
    if let Some(existing) = find_active_vbcable_render_endpoint() {
        return Ok(existing);
    }

    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Failed locating current executable: {e}"))?;

    // Prefer bundled offline WHQL resources next to the installed binary (`resources/vbcable/`)
    let bundled_dir = exe_path
        .parent()
        .map(|p| p.join("resources").join("vbcable"));

    let (inf_path, hwid, cer_path) = if let Some(ref bdir) = bundled_dir
        && bdir.exists()
        && let Ok((inf, hw)) = find_vbcable_inf_and_hwid(bdir)
    {
        let cer_candidate = bdir.join("vbaudio.cer");
        let cer = if cer_candidate.exists() {
            Some(cer_candidate)
        } else {
            None
        };
        (inf, hw, cer)
    } else {
        let staging_dir = std::env::temp_dir().join("NadaEQ_VBCable");
        stage_vbcable_package(&staging_dir)?
    };

    let exe_esc = exe_path.to_string_lossy().replace('\'', "''");
    let inf_esc = inf_path.to_string_lossy().replace('\'', "''");
    let hwid_esc = hwid.replace('\'', "''");
    let cer_arg = cer_path
        .as_ref()
        .map(|p| format!(", '{}'", p.to_string_lossy().replace('\'', "''")))
        .unwrap_or_default();

    let elevate_ps = format!(
        "$ErrorActionPreference='Stop'; \
         $p = Start-Process -FilePath '{exe_esc}' -ArgumentList @('--install-driver', '{inf_esc}', '{hwid_esc}'{cer_arg}) -Verb RunAs -Wait -PassThru; \
         exit $p.ExitCode"
    );

    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &elevate_ps,
        ])
        .output()
        .map_err(|e| format!("Failed requesting UAC elevation: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Virtual Audio Driver installation was cancelled or failed (exit {:?}): {}",
            out.status.code(),
            stderr.trim()
        ));
    }

    // Poll up to 6 seconds for Audiosrv to surface the new WASAPI endpoint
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
%MfgName%=VB_Audio,NTamd64

[VB_Audio.NTamd64]
%VBCABLE_DeviceDesc%=VBCABLE_Device, VBAudioVACWDM ; comment

[Strings]
MfgName="VB-Audio Software"
VBCABLE_DeviceDesc="VB-Audio Virtual Cable"
"#;
        assert_eq!(extract_hwid_from_inf_text(sample_inf), "VBAudioVACWDM");
    }

    #[test]
    fn decodes_utf16le_inf_with_bom_and_finds_hwid() {
        let sample = "[Version]\r\nClass=MEDIA\r\n[Models.NTamd64]\r\n%Dev%=Inst, ROOT\\VBAudioVACWDM\r\n";
        let mut bytes = vec![0xFFu8, 0xFEu8];
        for unit in sample.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode_inf_bytes(&bytes);
        assert_eq!(extract_hwid_from_inf_text(&decoded), r"ROOT\VBAudioVACWDM");
    }

    #[test]
    fn resolves_strings_token_hardware_id() {
        let win10_inf = r#"
[Version]
Class=MEDIA
[VBAudioVACWDM.NTamd64.10.0...16299]
%DeviceName%=VBCableInst.NTamd64,%HardwareId%
[Strings]
HardwareId="VBAudioVACWDM"
"#;
        assert_eq!(extract_hwid_from_inf_text(win10_inf), "VBAudioVACWDM");
    }

    #[test]
    fn finds_win10_x64_inf_preferred_over_x86() {
        let tmp = std::env::temp_dir().join("nada_inf_selector_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(
            tmp.join("vbMmeCable_win7.inf"),
            "[Models]\n%A%=Inst, Wrong32\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("vbMmeCable64_win10.inf"),
            "[VB.NTamd64]\n%A%=Inst, VBAudioVACWDM\n",
        )
        .unwrap();

        let (inf, hwid) = find_vbcable_inf_and_hwid(&tmp).unwrap();
        assert!(
            inf.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("64_win10")
        );
        assert_eq!(hwid, "VBAudioVACWDM");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
