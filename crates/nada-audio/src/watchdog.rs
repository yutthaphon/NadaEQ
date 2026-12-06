use crate::policy_config;
use nada_core::store::watchdog_state_path;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WatchdogState {
    pub armed_by_pid: u32,
    pub virtual_sink_id: String,
    pub restore_device_id: String,
}

/// Anti-Feedback Loop Guard: checks whether a candidate output endpoint is forbidden
/// because it is the designated virtual playback sink or virtual mic capture sink.
pub fn is_forbidden_output_device(
    candidate_id: &str,
    virtual_sink_id: Option<&str>,
    virtual_mic_id: Option<&str>,
) -> bool {
    if candidate_id.is_empty() {
        return true;
    }
    if let Some(sink) = virtual_sink_id
        && candidate_id.eq_ignore_ascii_case(sink) {
            return true;
        }
    if let Some(vmic) = virtual_mic_id
        && candidate_id.eq_ignore_ascii_case(vmic) {
            return true;
        }
    false
}

/// Heuristic detection for virtual audio endpoints (VB-Cable, Virtual Audio Driver, Sonar, VoiceMeeter).
pub fn looks_like_virtual_audio_device(friendly_name: &str) -> bool {
    let lower = friendly_name.to_ascii_lowercase();
    lower.contains("virtual")
        || lower.contains("vb-audio")
        || lower.contains("cable input")
        || lower.contains("cable output")
        || lower.contains("voicemeeter")
        || lower.contains("sonar")
        || lower.contains("nadaeq")
        || lower.contains("steam streaming")
}

/// Manages the Safe Exit & Crash Recovery watchdog lifecycle.
pub struct SafeExitWatchdog {
    armed_state: Option<WatchdogState>,
    helper_child: Option<Child>,
}

impl Default for SafeExitWatchdog {
    fn default() -> Self {
        Self::new()
    }
}

impl SafeExitWatchdog {
    pub fn new() -> Self {
        Self {
            armed_state: None,
            helper_child: None,
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed_state.is_some()
    }

    /// Check at startup if a previous run crashed or lost power while holding a virtual sink default,
    /// and immediately restore the physical default audio endpoint.
    pub fn recover_orphaned_state_on_startup() -> Option<String> {
        let path = watchdog_state_path();
        if !path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&path).ok()?;
        let state: WatchdogState = serde_json::from_str(&raw).ok()?;
        let _ = fs::remove_file(&path);
        if !state.restore_device_id.is_empty() {
            log::warn!(
                "NadaEQ Watchdog: recovering orphaned default audio endpoint -> {}",
                state.restore_device_id
            );
            let _ = policy_config::set_system_default_endpoint(&state.restore_device_id);
            return Some(state.restore_device_id);
        }
        None
    }

    /// Arm the watchdog BEFORE switching Windows Default Playback to `virtual_sink_id`.
    /// Persists `watchdog_state.json` and spawns `nada-eq.exe --watchdog <pid> <restore_id>`.
    pub fn arm(
        &mut self,
        virtual_sink_id: &str,
        restore_device_id: &str,
    ) -> Result<(), String> {
        if is_forbidden_output_device(restore_device_id, Some(virtual_sink_id), None) {
            return Err("Anti-Loop Guard: restore_device_id cannot be the virtual sink itself".into());
        }

        let pid = std::process::id();
        let state = WatchdogState {
            armed_by_pid: pid,
            virtual_sink_id: virtual_sink_id.to_string(),
            restore_device_id: restore_device_id.to_string(),
        };

        let state_path = watchdog_state_path();
        if let Some(parent) = state_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&state)
            .map_err(|e| format!("Watchdog serialize failed: {e}"))?;
        fs::write(&state_path, json).map_err(|e| format!("Watchdog write failed: {e}"))?;

        // Spawn self in lightweight `--watchdog` mode (0% CPU WaitForSingleObject)
        if let Ok(exe_path) = std::env::current_exe() {
            let child = Command::new(exe_path)
                .args(["--watchdog", &pid.to_string(), restore_device_id])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
            match child {
                Ok(c) => self.helper_child = Some(c),
                Err(e) => log::warn!("Watchdog helper spawn warning: {e}"),
            }
        }

        self.armed_state = Some(state);
        Ok(())
    }

    /// Gracefully restore Windows Default Playback back to physical hardware and disarm watchdog.
    pub fn disarm_and_restore(&mut self) {
        let state_path = watchdog_state_path();
        if let Some(state) = self.armed_state.take() {
            let _ = fs::remove_file(&state_path);
            if !state.restore_device_id.is_empty() {
                log::info!(
                    "NadaEQ Safe Exit: restoring default playback endpoint -> {}",
                    state.restore_device_id
                );
                if let Err(e) = policy_config::set_system_default_endpoint(&state.restore_device_id)
                {
                    log::error!("Failed restoring default playback endpoint: {e}");
                }
            }
        } else {
            let _ = fs::remove_file(&state_path);
        }

        if let Some(mut child) = self.helper_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for SafeExitWatchdog {
    fn drop(&mut self) {
        self.disarm_and_restore();
    }
}

/// Entrypoint executed when invoked as `nada-eq.exe --watchdog <parent_pid> <restore_device_id>`.
/// Blocks in the OS kernel with 0% CPU until the parent PID exits. If `watchdog_state.json`
/// was not cleanly cleared by a normal shutdown, immediately restores the physical default audio device.
pub fn run_watchdog_process(parent_pid: u32, restore_device_id: &str) {
    let state_path = watchdog_state_path();
    // Fast-path: if no armed state file exists and restore_device_id is empty, exit immediately.
    if restore_device_id.trim().is_empty() && !state_path.exists() {
        return;
    }

    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) {
            let wait_res = WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
            if wait_res != WAIT_OBJECT_0 {
                return;
            }
        }
    }

    // Parent has exited! Only restore if state file still exists (meaning parent crashed/killed).
    restore_if_state_present(&state_path, parent_pid, restore_device_id);
}

fn restore_if_state_present(state_path: &Path, parent_pid: u32, fallback_restore_id: &str) {
    if !state_path.exists() {
        return;
    }
    let target_id = fs::read_to_string(state_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<WatchdogState>(&raw).ok())
        .filter(|s| s.armed_by_pid == parent_pid)
        .map(|s| s.restore_device_id)
        .unwrap_or_else(|| fallback_restore_id.to_string());

    let _ = fs::remove_file(state_path);

    if !target_id.trim().is_empty() {
        let _ = policy_config::set_system_default_endpoint(&target_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anti_loop_guard_blocks_virtual_sinks() {
        assert!(is_forbidden_output_device(
            "{sink-1}",
            Some("{sink-1}"),
            None
        ));
        assert!(is_forbidden_output_device(
            "{SINK-1}",
            Some("{sink-1}"),
            None
        ));
        assert!(is_forbidden_output_device(
            "{vmic-1}",
            Some("{sink-1}"),
            Some("{vmic-1}")
        ));
        assert!(!is_forbidden_output_device(
            "{realtek-speakers}",
            Some("{sink-1}"),
            Some("{vmic-1}")
        ));
        assert!(is_forbidden_output_device("", Some("{sink-1}"), None));
    }

    #[test]
    fn virtual_device_name_heuristics() {
        assert!(looks_like_virtual_audio_device(
            "SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)"
        ));
        assert!(looks_like_virtual_audio_device("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(!looks_like_virtual_audio_device("Speakers (Realtek(R) Audio)"));
        assert!(!looks_like_virtual_audio_device("Headphones (Tronsmart Element T6 Mini)"));
    }
}
