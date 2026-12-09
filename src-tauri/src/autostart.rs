use nada_core::GlobalConfig;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

pub const APP_RUN_VALUE_NAME: &str = "NadaEQ";
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const STARTUP_APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const AUTOSTART_ARG: &str = "--autostart";

const STARTUP_APPROVED_ENABLED: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_to_le_bytes(wide: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(wide.len() * 2);
    for &u in wide {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    bytes
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartInspection {
    pub run_command: Option<String>,
    pub registered_exe: Option<PathBuf>,
    pub disabled_by_task_manager: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileOutcome {
    pub config_changed: bool,
    pub warning: Option<String>,
}

/// Normalize an executable path for Windows `Run` registry values, stripping any `\\?\`
/// verbatim prefix and rejecting empty/relative/invalid paths.
pub fn normalize_exe_path_str(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path.to_string_lossy();
    let trimmed = raw.trim();
    let cleaned = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    if cleaned.is_empty() || cleaned.contains(['\0', '"']) {
        return Err("Executable path is empty or contains invalid characters".to_string());
    }
    if !Path::new(cleaned).is_absolute() {
        return Err(format!("Executable path must be absolute: {cleaned}"));
    }
    Ok(cleaned.to_string())
}

/// Format the exact Windows `Run` command line with quoted executable path and `--autostart`.
pub fn format_run_command(exe_path: &Path) -> Result<String, String> {
    let normalized = normalize_exe_path_str(exe_path)?;
    Ok(format!("\"{normalized}\" {AUTOSTART_ARG}"))
}

/// Extract the executable path from a Windows `Run` registry command string (quoted or unquoted).
pub fn extract_exe_from_run_command(cmd: &str) -> Option<PathBuf> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let inner = rest[..end].trim();
        return if inner.is_empty() {
            None
        } else {
            Some(PathBuf::from(inner))
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel_idx) = lower[search_from..].find(".exe") {
        let end = search_from + rel_idx + 4;
        let next_is_boundary = trimmed
            .as_bytes()
            .get(end)
            .is_none_or(|b| b.is_ascii_whitespace());
        if next_is_boundary {
            let candidate = trimmed[..end].trim();
            if !candidate.is_empty() {
                return Some(PathBuf::from(candidate));
            }
        }
        search_from = end;
    }

    trimmed
        .split_ascii_whitespace()
        .next()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Detect debug/test/transient binaries so dev sessions do not overwrite installed startup paths.
pub fn is_dev_or_transient_binary(exe_path: &Path) -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    let normalized = exe_path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    normalized.contains(r"\target\debug\") || normalized.contains(r"\deps\")
}

/// Windows 10/11 `StartupApproved\Run` marks entries disabled when byte 0 is odd (`0x01`, `0x03`, ...),
/// regardless of whether the trailing 8-byte FILETIME timestamp is zero or non-zero.
pub fn is_startup_approved_disabled(bytes: &[u8]) -> bool {
    !bytes.is_empty() && (bytes[0] & 0x01) == 1
}

fn format_win32_err(action: &str, err: WIN32_ERROR) -> String {
    format!("{action} failed (Win32 error {})", err.0)
}

fn query_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Result<Option<String>, String> {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);
    let mut hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open_err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if open_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegOpenKeyExW", open_err));
    }
    let _guard = RegKeyGuard(hkey);

    let mut val_type = REG_VALUE_TYPE(0);
    let mut cb_data: u32 = 0;
    let size_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut cb_data),
        )
    };
    if size_err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if size_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegQueryValueExW(size)", size_err));
    }
    if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
        return Ok(None);
    }
    if cb_data == 0 {
        return Ok(Some(String::new()));
    }

    let mut buf = vec![0u8; cb_data as usize];
    let read_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut cb_data),
        )
    };
    if read_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegQueryValueExW(data)", read_err));
    }
    buf.truncate(cb_data as usize);

    let words: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let nul_pos = words.iter().position(|&w| w == 0).unwrap_or(words.len());
    Ok(Some(String::from_utf16_lossy(&words[..nul_pos])))
}

fn query_reg_binary(root: HKEY, subkey: &str, value_name: &str) -> Result<Option<Vec<u8>>, String> {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);
    let mut hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if open_err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if open_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegOpenKeyExW(approved)", open_err));
    }
    let _guard = RegKeyGuard(hkey);

    let mut val_type = REG_VALUE_TYPE(0);
    let mut cb_data: u32 = 0;
    let size_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut cb_data),
        )
    };
    if size_err == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if size_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegQueryValueExW(approved size)", size_err));
    }
    if cb_data == 0 {
        return Ok(Some(Vec::new()));
    }

    let mut buf = vec![0u8; cb_data as usize];
    let read_err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut cb_data),
        )
    };
    if read_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegQueryValueExW(approved data)", read_err));
    }
    buf.truncate(cb_data as usize);
    Ok(Some(buf))
}

fn inspect_in(
    root: HKEY,
    run_subkey: &str,
    approved_subkey: &str,
    value_name: &str,
) -> Result<AutostartInspection, String> {
    let run_command = query_reg_string(root, run_subkey, value_name)?;
    let registered_exe = run_command
        .as_deref()
        .and_then(extract_exe_from_run_command);
    let approved_bytes = query_reg_binary(root, approved_subkey, value_name)?;
    let disabled_by_task_manager = approved_bytes
        .as_deref()
        .is_some_and(is_startup_approved_disabled);

    Ok(AutostartInspection {
        run_command,
        registered_exe,
        disabled_by_task_manager,
    })
}

fn enable_in(
    root: HKEY,
    run_subkey: &str,
    approved_subkey: &str,
    value_name: &str,
    exe_path: &Path,
) -> Result<(), String> {
    let expected_cmd = format_run_command(exe_path)?;
    let run_subkey_w = to_wide_null(run_subkey);
    let val_w = to_wide_null(value_name);
    let cmd_bytes = wide_to_le_bytes(&to_wide_null(&expected_cmd));

    let mut run_hkey = HKEY::default();
    let create_err = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(run_subkey_w.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut run_hkey,
            None,
        )
    };
    if create_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegCreateKeyExW(Run)", create_err));
    }
    {
        let _guard = RegKeyGuard(run_hkey);
        let set_err = unsafe {
            RegSetValueExW(
                run_hkey,
                PCWSTR(val_w.as_ptr()),
                Some(0),
                REG_SZ,
                Some(&cmd_bytes),
            )
        };
        if set_err != ERROR_SUCCESS {
            return Err(format_win32_err("RegSetValueExW(Run)", set_err));
        }
    }

    // Reset StartupApproved override to Enabled when the key exists so re-enabling in Settings
    // overrides any prior Windows Task Manager disable state.
    let approved_subkey_w = to_wide_null(approved_subkey);
    let mut approved_hkey = HKEY::default();
    let approved_open_err = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(approved_subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut approved_hkey,
        )
    };
    if approved_open_err == ERROR_SUCCESS {
        let _guard = RegKeyGuard(approved_hkey);
        let set_approved_err = unsafe {
            RegSetValueExW(
                approved_hkey,
                PCWSTR(val_w.as_ptr()),
                Some(0),
                REG_BINARY,
                Some(&STARTUP_APPROVED_ENABLED),
            )
        };
        if set_approved_err != ERROR_SUCCESS {
            return Err(format_win32_err(
                "RegSetValueExW(StartupApproved)",
                set_approved_err,
            ));
        }
    } else if approved_open_err != ERROR_FILE_NOT_FOUND {
        return Err(format_win32_err(
            "RegOpenKeyExW(StartupApproved)",
            approved_open_err,
        ));
    }

    // Immediately verify read-back to catch AV/HIPS silent blocking.
    let persisted = query_reg_string(root, run_subkey, value_name)?;
    if persisted.as_deref() != Some(expected_cmd.as_str()) {
        return Err(format!(
            "Windows Startup registry write did not persist (expected `{expected_cmd}`, found {:?})",
            persisted
        ));
    }

    Ok(())
}

fn disable_in(root: HKEY, run_subkey: &str, value_name: &str) -> Result<(), String> {
    let subkey_w = to_wide_null(run_subkey);
    let val_w = to_wide_null(value_name);
    let mut hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_err == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if open_err != ERROR_SUCCESS {
        return Err(format_win32_err("RegOpenKeyExW(disable)", open_err));
    }
    let _guard = RegKeyGuard(hkey);

    let del_err = unsafe { RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr())) };
    if del_err == ERROR_SUCCESS || del_err == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format_win32_err("RegDeleteValueW", del_err))
    }
}

fn reconcile_in(
    root: HKEY,
    run_subkey: &str,
    approved_subkey: &str,
    value_name: &str,
    config: &mut GlobalConfig,
    current_exe: &Path,
    is_dev_binary: bool,
) -> ReconcileOutcome {
    let inspection = match inspect_in(root, run_subkey, approved_subkey, value_name) {
        Ok(insp) => insp,
        Err(e) => {
            return ReconcileOutcome {
                config_changed: false,
                warning: Some(format!("Could not inspect Windows Startup registry: {e}")),
            };
        }
    };

    if config.start_with_windows {
        if inspection.run_command.is_some() && inspection.disabled_by_task_manager {
            config.start_with_windows = false;
            return ReconcileOutcome {
                config_changed: true,
                warning: Some(
                    "Start with Windows is disabled in Windows Task Manager — re-enable it in Settings to launch at login."
                        .to_string(),
                ),
            };
        }

        if !is_dev_binary {
            let expected = match format_run_command(current_exe) {
                Ok(cmd) => cmd,
                Err(e) => {
                    return ReconcileOutcome {
                        config_changed: false,
                        warning: Some(format!("Could not prepare Windows Startup entry: {e}")),
                    };
                }
            };
            if inspection.run_command.as_deref() != Some(expected.as_str())
                && let Err(e) =
                    enable_in(root, run_subkey, approved_subkey, value_name, current_exe)
            {
                return ReconcileOutcome {
                    config_changed: false,
                    warning: Some(format!("Could not repair Windows Startup entry: {e}")),
                };
            }
        }
    } else if !is_dev_binary && inspection.run_command.is_some() {
        let _ = disable_in(root, run_subkey, value_name);
    }

    ReconcileOutcome::default()
}

pub fn inspect_current_user() -> Result<AutostartInspection, String> {
    inspect_in(
        HKEY_CURRENT_USER,
        RUN_SUBKEY,
        STARTUP_APPROVED_SUBKEY,
        APP_RUN_VALUE_NAME,
    )
}

pub fn enable_for_exe(exe_path: &Path) -> Result<(), String> {
    enable_in(
        HKEY_CURRENT_USER,
        RUN_SUBKEY,
        STARTUP_APPROVED_SUBKEY,
        APP_RUN_VALUE_NAME,
        exe_path,
    )
}

pub fn enable_for_current_exe() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed locating current executable for autostart: {e}"))?;
    enable_for_exe(&exe)
}

pub fn disable_autostart() -> Result<(), String> {
    // Best-effort cleanup of any legacy HKLM Run entry left by older elevated auto-launch runs.
    let subkey_w = to_wide_null(RUN_SUBKEY);
    let val_w = to_wide_null(APP_RUN_VALUE_NAME);
    let mut hklm_hkey = HKEY::default();
    let hklm_open = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hklm_hkey,
        )
    };
    if hklm_open == ERROR_SUCCESS {
        let _guard = RegKeyGuard(hklm_hkey);
        let _ = unsafe { RegDeleteValueW(hklm_hkey, PCWSTR(val_w.as_ptr())) };
    } else if hklm_open != ERROR_ACCESS_DENIED && hklm_open != ERROR_FILE_NOT_FOUND {
        log::debug!("HKLM autostart cleanup skipped (Win32 error {})", hklm_open.0);
    }

    disable_in(HKEY_CURRENT_USER, RUN_SUBKEY, APP_RUN_VALUE_NAME)
}

pub fn is_healthy_for_current_exe() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(expected) = format_run_command(&exe) else {
        return false;
    };
    match inspect_current_user() {
        Ok(insp) => {
            !insp.disabled_by_task_manager && insp.run_command.as_deref() == Some(expected.as_str())
        }
        Err(_) => false,
    }
}

pub fn is_registered_anywhere() -> bool {
    let hkcu_has = query_reg_string(HKEY_CURRENT_USER, RUN_SUBKEY, APP_RUN_VALUE_NAME)
        .ok()
        .flatten()
        .is_some();
    if hkcu_has {
        return true;
    }
    query_reg_string(HKEY_LOCAL_MACHINE, RUN_SUBKEY, APP_RUN_VALUE_NAME)
        .ok()
        .flatten()
        .is_some()
}

pub fn reconcile_on_startup(config: &mut GlobalConfig) -> ReconcileOutcome {
    let Ok(exe) = std::env::current_exe() else {
        return ReconcileOutcome {
            config_changed: false,
            warning: Some(
                "Could not locate NadaEQ executable to reconcile Windows Startup.".to_string(),
            ),
        };
    };
    let is_dev = is_dev_or_transient_binary(&exe);
    reconcile_in(
        HKEY_CURRENT_USER,
        RUN_SUBKEY,
        STARTUP_APPROVED_SUBKEY,
        APP_RUN_VALUE_NAME,
        config,
        &exe,
        is_dev,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::Win32::System::Registry::RegDeleteTreeW;

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TestRegSandbox {
        base_subkey: String,
        run_subkey: String,
        approved_subkey: String,
    }

    impl TestRegSandbox {
        fn new(label: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let base_subkey = format!(
                r"Software\NadaEQ_AutostartTest_{}_{}_{}",
                std::process::id(),
                seq,
                label
            );
            let run_subkey = format!(r"{base_subkey}\Run");
            let approved_subkey = format!(r"{base_subkey}\StartupApproved\Run");
            Self {
                base_subkey,
                run_subkey,
                approved_subkey,
            }
        }

        fn set_approved_bytes(&self, bytes: &[u8]) {
            let sub_w = to_wide_null(&self.approved_subkey);
            let val_w = to_wide_null(APP_RUN_VALUE_NAME);
            let mut hkey = HKEY::default();
            let err = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(sub_w.as_ptr()),
                    Some(0),
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                )
            };
            assert_eq!(err, ERROR_SUCCESS, "create test approved key");
            let _guard = RegKeyGuard(hkey);
            let set_err = unsafe {
                RegSetValueExW(
                    hkey,
                    PCWSTR(val_w.as_ptr()),
                    Some(0),
                    REG_BINARY,
                    Some(bytes),
                )
            };
            assert_eq!(set_err, ERROR_SUCCESS, "write test approved bytes");
        }
    }

    impl Drop for TestRegSandbox {
        fn drop(&mut self) {
            let base_w = to_wide_null(&self.base_subkey);
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(base_w.as_ptr()));
            }
        }
    }

    #[test]
    fn format_and_extract_handles_program_files_spaces_and_verbatim_prefix() {
        let exe = Path::new(r"\\?\C:\Program Files\NadaEQ\nada-eq.exe");
        let cmd = format_run_command(exe).expect("format run command");
        assert_eq!(cmd, r#""C:\Program Files\NadaEQ\nada-eq.exe" --autostart"#);
        assert_eq!(
            extract_exe_from_run_command(&cmd),
            Some(PathBuf::from(r"C:\Program Files\NadaEQ\nada-eq.exe"))
        );
        assert_eq!(
            extract_exe_from_run_command(r"C:\Program Files\NadaEQ\nada-eq.exe --minimized"),
            Some(PathBuf::from(r"C:\Program Files\NadaEQ\nada-eq.exe"))
        );
    }

    #[test]
    fn reconcile_self_heals_missing_run_key_after_nsis_upgrade() {
        let sb = TestRegSandbox::new("missing_run");
        // Simulate state left behind after NSIS upgrade: StartupApproved is 02 00..00,
        // Run\NadaEQ was wiped, and config.json still has start_with_windows = true.
        sb.set_approved_bytes(&STARTUP_APPROVED_ENABLED);

        let mut cfg = GlobalConfig {
            start_with_windows: true,
            ..GlobalConfig::default()
        };
        let installed_exe = Path::new(r"C:\Program Files\NadaEQ\nada-eq.exe");

        let outcome = reconcile_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            &mut cfg,
            installed_exe,
            false,
        );
        assert!(!outcome.config_changed);
        assert!(outcome.warning.is_none());
        assert!(cfg.start_with_windows);

        let insp = inspect_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
        )
        .expect("inspect after self-heal");
        assert_eq!(
            insp.run_command.as_deref(),
            Some(r#""C:\Program Files\NadaEQ\nada-eq.exe" --autostart"#)
        );
        assert!(!insp.disabled_by_task_manager);
    }

    #[test]
    fn reconcile_updates_stale_executable_path() {
        let sb = TestRegSandbox::new("stale_path");
        let old_exe = Path::new(r"D:\OldLocation\nada-eq.exe");
        enable_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            old_exe,
        )
        .expect("register old path");

        let mut cfg = GlobalConfig {
            start_with_windows: true,
            ..GlobalConfig::default()
        };
        let new_exe = Path::new(r"C:\Program Files\NadaEQ\nada-eq.exe");
        let outcome = reconcile_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            &mut cfg,
            new_exe,
            false,
        );
        assert!(!outcome.config_changed);
        assert!(outcome.warning.is_none());

        let insp = inspect_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
        )
        .expect("inspect updated path");
        assert_eq!(
            insp.run_command.as_deref(),
            Some(r#""C:\Program Files\NadaEQ\nada-eq.exe" --autostart"#)
        );
        assert_eq!(insp.registered_exe.as_deref(), Some(new_exe));
    }

    #[test]
    fn reconcile_respects_task_manager_disabled_even_with_zero_timestamp_and_explicit_enable_overrides() {
        let sb = TestRegSandbox::new("tm_disabled");
        let installed_exe = Path::new(r"C:\Program Files\NadaEQ\nada-eq.exe");
        enable_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            installed_exe,
        )
        .expect("initial enable");

        // Windows Task Manager / StartupApproved disabled byte 0x03 with all-zero FILETIME bytes
        // (regression test against auto-launch's flawed last_eight_bytes_all_zeros check).
        let tm_disabled_zero_ts: [u8; 12] = [0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        sb.set_approved_bytes(&tm_disabled_zero_ts);

        let mut cfg = GlobalConfig {
            start_with_windows: true,
            ..GlobalConfig::default()
        };
        let outcome = reconcile_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            &mut cfg,
            installed_exe,
            false,
        );
        assert!(outcome.config_changed);
        assert!(!cfg.start_with_windows);
        assert!(outcome.warning.is_some());

        // Explicit re-enable from Settings overrides StartupApproved back to 02 00..00.
        enable_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
            installed_exe,
        )
        .expect("explicit re-enable");
        let insp = inspect_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
        )
        .expect("inspect after re-enable");
        assert!(!insp.disabled_by_task_manager);
        assert_eq!(
            insp.run_command.as_deref(),
            Some(r#""C:\Program Files\NadaEQ\nada-eq.exe" --autostart"#)
        );

        // Disable removes the Run value cleanly.
        disable_in(HKEY_CURRENT_USER, &sb.run_subkey, APP_RUN_VALUE_NAME).expect("disable");
        let after_disable = inspect_in(
            HKEY_CURRENT_USER,
            &sb.run_subkey,
            &sb.approved_subkey,
            APP_RUN_VALUE_NAME,
        )
        .expect("inspect after disable");
        assert!(after_disable.run_command.is_none());
    }
}
