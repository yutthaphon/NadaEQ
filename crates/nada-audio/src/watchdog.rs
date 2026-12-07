use crate::device_router::enumerate_wasapi_devices;
use crate::policy_config::{self, RoleDefaults};
use nada_core::store::{atomic_write_bytes, watchdog_state_path};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use wasapi::Direction;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
static WATCHDOG_GEN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WatchdogState {
    pub armed_by_pid: u32,
    pub generation: u64,
    pub virtual_sink_id: String,
    pub virtual_mic_id: Option<String>,
    /// Legacy single-ID fallback preserved for compatibility with v1.2.x journals.
    pub restore_device_id: String,
    /// Full per-role (`Console`, `Multimedia`, `Communications`) physical default snapshot.
    pub restore_roles: Option<RoleDefaults>,
}

impl WatchdogState {
    pub fn effective_roles(&self) -> RoleDefaults {
        if let Some(ref r) = self.restore_roles
            && !r.is_empty()
        {
            return r.clone();
        }
        RoleDefaults::single(self.restore_device_id.clone())
    }
}

/// Abstract policy backend so watchdog transaction recovery can be deterministically unit-tested
/// without mutating host Windows audio endpoints.
pub trait EndpointPolicyBackend: Send + Sync {
    fn restore_roles_from_sink(
        &self,
        roles: &RoleDefaults,
        sink_id: Option<&str>,
    ) -> Result<(), String>;
    fn find_fallback_physical_device(
        &self,
        virtual_sink_id: Option<&str>,
        virtual_mic_id: Option<&str>,
    ) -> Option<String>;
    fn current_roles(&self) -> Option<RoleDefaults>;
}

pub struct Win32PolicyBackend;

impl EndpointPolicyBackend for Win32PolicyBackend {
    fn restore_roles_from_sink(
        &self,
        roles: &RoleDefaults,
        sink_id: Option<&str>,
    ) -> Result<(), String> {
        policy_config::restore_render_roles_from_sink(roles, sink_id)
    }

    fn find_fallback_physical_device(
        &self,
        virtual_sink_id: Option<&str>,
        virtual_mic_id: Option<&str>,
    ) -> Option<String> {
        let render = enumerate_wasapi_devices(Direction::Render);
        render
            .iter()
            .find(|d| {
                d.is_active
                    && !is_forbidden_output_device(&d.device_id, virtual_sink_id, virtual_mic_id)
                    && !looks_like_virtual_audio_device(&d.friendly_name)
                    && !looks_like_handsfree_telephony(&d.friendly_name)
            })
            .or_else(|| {
                render.iter().find(|d| {
                    d.is_active
                        && !is_forbidden_output_device(
                            &d.device_id,
                            virtual_sink_id,
                            virtual_mic_id,
                        )
                        && !looks_like_virtual_audio_device(&d.friendly_name)
                })
            })
            .map(|d| d.device_id.clone())
    }

    fn current_roles(&self) -> Option<RoleDefaults> {
        policy_config::get_current_default_render_roles()
    }
}

/// Anti-Feedback Loop Guard: checks whether a candidate output endpoint is forbidden
/// because it is empty, the designated virtual playback sink, or the virtual mic capture sink.
pub fn is_forbidden_output_device(
    candidate_id: &str,
    virtual_sink_id: Option<&str>,
    virtual_mic_id: Option<&str>,
) -> bool {
    if candidate_id.trim().is_empty() {
        return true;
    }
    if let Some(sink) = virtual_sink_id
        && !sink.trim().is_empty()
        && candidate_id.eq_ignore_ascii_case(sink)
    {
        return true;
    }
    if let Some(vmic) = virtual_mic_id
        && !vmic.trim().is_empty()
        && candidate_id.eq_ignore_ascii_case(vmic)
    {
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

/// Heuristic detection for Bluetooth Hands-Free Profile (HFP / 8–16 kHz mono telephony) endpoints.
pub fn looks_like_handsfree_telephony(friendly_name: &str) -> bool {
    let lower = friendly_name.to_ascii_lowercase();
    lower.contains("hands-free") || lower.contains("handsfree")
}

fn next_generation() -> u64 {
    let ts_part = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let seq = WATCHDOG_GEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    ts_part.wrapping_add(seq).max(1)
}

/// Perform transactional restore of a `WatchdogState`:
/// 1. Restores saved per-role endpoints for roles pointing to `virtual_sink_id`.
/// 2. If any saved device was unplugged, retries using the best active physical non-virtual fallback.
/// 3. Deletes `state_path` **ONLY** after restore succeeds (preserving journal on failure for retry).
fn restore_state_transactionally(
    state: &WatchdogState,
    state_path: &Path,
    backend: &dyn EndpointPolicyBackend,
) -> Result<RoleDefaults, String> {
    let sink_opt = if state.virtual_sink_id.trim().is_empty() {
        None
    } else {
        Some(state.virtual_sink_id.as_str())
    };
    let vmic_opt = state.virtual_mic_id.as_deref();
    let saved_roles = state.effective_roles();

    // Filter out any forbidden role IDs using live physical fallback if needed
    let fallback_phys =
        backend.find_fallback_physical_device(sink_opt, vmic_opt);
    let sanitize_role = |id: &str| -> String {
        if !is_forbidden_output_device(id, sink_opt, vmic_opt) {
            id.to_string()
        } else {
            fallback_phys.clone().unwrap_or_default()
        }
    };
    let target_roles = RoleDefaults {
        console: sanitize_role(&saved_roles.console),
        multimedia: sanitize_role(&saved_roles.multimedia),
        communications: sanitize_role(&saved_roles.communications),
    };

    let primary_res = backend.restore_roles_from_sink(&target_roles, sink_opt);
    match primary_res {
        Ok(()) => {
            let _ = fs::remove_file(state_path);
            Ok(target_roles)
        }
        Err(first_err) => {
            // Saved physical device may have been unplugged while Active -> try best active physical device
            if let Some(fb) = fallback_phys {
                let fb_roles = RoleDefaults::single(fb);
                if backend.restore_roles_from_sink(&fb_roles, sink_opt).is_ok() {
                    let _ = fs::remove_file(state_path);
                    return Ok(fb_roles);
                }
            }
            // KEEP `state_path` on disk so startup / `--restore-default` can retry once hardware returns!
            Err(first_err)
        }
    }
}

/// Manages the transactional 3-Role Safe Exit & Crash Recovery watchdog lifecycle.
pub struct SafeExitWatchdog {
    state_path: PathBuf,
    backend: Arc<dyn EndpointPolicyBackend>,
    spawn_helper: bool,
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
            state_path: watchdog_state_path(),
            backend: Arc::new(Win32PolicyBackend),
            spawn_helper: true,
            armed_state: None,
            helper_child: None,
        }
    }

    pub fn with_backend(
        state_path: PathBuf,
        backend: Arc<dyn EndpointPolicyBackend>,
        spawn_helper: bool,
    ) -> Self {
        Self {
            state_path,
            backend,
            spawn_helper,
            armed_state: None,
            helper_child: None,
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed_state.is_some()
    }

    pub fn armed_generation(&self) -> Option<u64> {
        self.armed_state.as_ref().map(|s| s.generation)
    }

    /// Check at startup if a previous run crashed or lost power while holding a virtual sink default,
    /// and restore all 3 physical default audio roles BEFORE deleting the journal.
    pub fn recover_orphaned_state_on_startup() -> Option<String> {
        Self::recover_orphaned_state_with(&watchdog_state_path(), &Win32PolicyBackend)
    }

    pub fn recover_orphaned_state_with(
        state_path: &Path,
        backend: &dyn EndpointPolicyBackend,
    ) -> Option<String> {
        if !state_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(state_path).ok()?;
        let state: WatchdogState = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
        if state.effective_roles().is_empty() {
            let _ = fs::remove_file(state_path);
            return None;
        }
        log::warn!(
            "NadaEQ Watchdog: recovering orphaned default audio endpoints (gen={})",
            state.generation
        );
        match restore_state_transactionally(&state, state_path, backend) {
            Ok(restored) => Some(restored.console),
            Err(e) => {
                log::error!("NadaEQ Watchdog: orphaned recovery failed (journal retained): {e}");
                None
            }
        }
    }

    /// Arm the watchdog BEFORE switching Windows Default Playback to `virtual_sink_id`.
    /// 1. Validates all 3 role restore targets against Anti-Loop Guard (`virtual_sink_id` + `virtual_mic_id`).
    /// 2. Terminates any stale helper process from a previous arm.
    /// 3. Atomically writes `watchdog_state.json` with a monotonic generation nonce.
    /// 4. Spawns `nada-eq.exe --watchdog <pid> <generation> <console_restore_id>`; returns `Err` on spawn failure.
    pub fn arm(
        &mut self,
        virtual_sink_id: &str,
        virtual_mic_id: Option<&str>,
        restore_roles: RoleDefaults,
    ) -> Result<(), String> {
        if virtual_sink_id.trim().is_empty() {
            return Err("Anti-Loop Guard: virtual_sink_id cannot be empty".into());
        }
        for (label, id) in [
            ("console", &restore_roles.console),
            ("multimedia", &restore_roles.multimedia),
            ("communications", &restore_roles.communications),
        ] {
            if is_forbidden_output_device(id, Some(virtual_sink_id), virtual_mic_id) {
                return Err(format!(
                    "Anti-Loop Guard: restore {label} device cannot be virtual sink or virtual mic"
                ));
            }
        }

        // Terminate any prior helper process before replacing the journal generation
        if let Some(mut old_child) = self.helper_child.take() {
            let _ = old_child.kill();
            let _ = old_child.wait();
        }

        let pid = std::process::id();
        let generation = next_generation();
        let state = WatchdogState {
            armed_by_pid: pid,
            generation,
            virtual_sink_id: virtual_sink_id.to_string(),
            virtual_mic_id: virtual_mic_id.map(str::to_string),
            restore_device_id: restore_roles.console.clone(),
            restore_roles: Some(restore_roles.clone()),
        };

        let json = serde_json::to_string_pretty(&state)
            .map_err(|e| format!("Watchdog serialize failed: {e}"))?;
        atomic_write_bytes(&self.state_path, json.as_bytes())
            .map_err(|e| format!("Watchdog atomic write failed: {e}"))?;

        if self.spawn_helper {
            let exe_path = std::env::current_exe().map_err(|e| {
                let _ = fs::remove_file(&self.state_path);
                format!("Watchdog failed locating current executable: {e}")
            })?;
            let child = Command::new(exe_path)
                .args([
                    "--watchdog",
                    &pid.to_string(),
                    &generation.to_string(),
                    &restore_roles.console,
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| {
                    let _ = fs::remove_file(&self.state_path);
                    format!("Watchdog helper spawn failed: {e}")
                })?;
            self.helper_child = Some(child);
        }

        self.armed_state = Some(state);
        Ok(())
    }

    /// Gracefully restore all 3 Windows Default Playback roles back to physical hardware,
    /// deleting `watchdog_state.json` ONLY after restore succeeds, then stops the helper.
    pub fn disarm_and_restore(&mut self) -> Result<(), String> {
        let mut restore_res = Ok(());
        if let Some(state) = self.armed_state.take() {
            log::info!(
                "NadaEQ Safe Exit: restoring physical default playback roles (gen={})",
                state.generation
            );
            if let Err(e) =
                restore_state_transactionally(&state, &self.state_path, self.backend.as_ref())
            {
                log::error!("Failed restoring default playback endpoints (journal retained): {e}");
                restore_res = Err(e);
            }
        } else if self.state_path.exists() {
            // Only remove if not actually holding an unrecovered virtual sink
            let _ = Self::recover_orphaned_state_with(&self.state_path, self.backend.as_ref());
        }

        if let Some(mut child) = self.helper_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        restore_res
    }
}

impl Drop for SafeExitWatchdog {
    fn drop(&mut self) {
        let _ = self.disarm_and_restore();
    }
}

/// Synchronous CLI safety net (`nada-eq.exe --restore-default` and post-`--quit` NSIS hook).
/// Restores any orphaned journal, AND if Windows default playback still points to a virtual sink
/// (e.g. VB-Audio Cable), switches it back to the top active physical non-virtual audio device.
pub fn force_restore_physical_default() -> Result<(), String> {
    let _ = wasapi::initialize_mta();
    let backend = Win32PolicyBackend;
    let _ = SafeExitWatchdog::recover_orphaned_state_with(&watchdog_state_path(), &backend);

    // Belt-and-suspenders: if any role is still pointing to a virtual audio endpoint (e.g. VB-Cable),
    // switch it back to the best available physical render device.
    let render_devices = enumerate_wasapi_devices(Direction::Render);
    if let Some(cur) = backend.current_roles() {
        let is_virtual_id = |id: &str| -> bool {
            render_devices
                .iter()
                .find(|d| d.device_id.eq_ignore_ascii_case(id))
                .is_some_and(|d| looks_like_virtual_audio_device(&d.friendly_name))
        };
        if (is_virtual_id(&cur.console)
            || is_virtual_id(&cur.multimedia)
            || is_virtual_id(&cur.communications))
            && let Some(phys) = backend.find_fallback_physical_device(None, None)
        {
            let target = RoleDefaults {
                console: if is_virtual_id(&cur.console) {
                    phys.clone()
                } else {
                    cur.console.clone()
                },
                multimedia: if is_virtual_id(&cur.multimedia) {
                    phys.clone()
                } else {
                    cur.multimedia.clone()
                },
                communications: if is_virtual_id(&cur.communications) {
                    phys
                } else {
                    cur.communications.clone()
                },
            };
            policy_config::restore_render_roles_from_sink(&target, None)?;
        }
    }
    Ok(())
}

/// Entrypoint executed when invoked as:
/// - `nada-eq.exe --watchdog <parent_pid> <generation> <restore_console_id>` (v1.3+)
/// - `nada-eq.exe --watchdog <parent_pid> <restore_console_id>` (legacy fallback)
///
/// Blocks in the OS kernel with 0% CPU until the parent PID exits. If `watchdog_state.json`
/// still exists AND matches `(parent_pid, generation)`, restores all 3 physical roles before deleting it.
pub fn run_watchdog_process(parent_pid: u32, expected_generation: u64, restore_device_id: &str) {
    let state_path = watchdog_state_path();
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

    let _ = handle_helper_wakeup(
        &state_path,
        parent_pid,
        expected_generation,
        restore_device_id,
        &Win32PolicyBackend,
    );
}

pub fn handle_helper_wakeup(
    state_path: &Path,
    parent_pid: u32,
    expected_generation: u64,
    fallback_restore_id: &str,
    backend: &dyn EndpointPolicyBackend,
) -> Result<bool, String> {
    if !state_path.exists() {
        return Ok(false);
    }
    let raw = match fs::read_to_string(state_path) {
        Ok(r) => r,
        Err(_) => return Ok(false),
    };
    let Ok(state) = serde_json::from_str::<WatchdogState>(raw.trim_start_matches('\u{feff}'))
    else {
        // Corrupt journal while parent died -> try fallback ID without deleting if restore fails
        if !fallback_restore_id.trim().is_empty() {
            let fb = RoleDefaults::single(fallback_restore_id);
            backend.restore_roles_from_sink(&fb, None)?;
            let _ = fs::remove_file(state_path);
            return Ok(true);
        }
        return Ok(false);
    };

    // Stale-helper protection (AUX-H3): never interfere with a newer arm or a different parent PID!
    if state.armed_by_pid != parent_pid {
        return Ok(false);
    }
    if expected_generation != 0 && state.generation != expected_generation {
        return Ok(false);
    }

    restore_state_transactionally(&state, state_path, backend)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;

    struct MockPolicyBackend {
        current: Mutex<RoleDefaults>,
        fail_restore: Mutex<bool>,
        fallback_device: Mutex<Option<String>>,
    }

    impl MockPolicyBackend {
        fn new(initial: RoleDefaults) -> Self {
            Self {
                current: Mutex::new(initial),
                fail_restore: Mutex::new(false),
                fallback_device: Mutex::new(None),
            }
        }
    }

    impl EndpointPolicyBackend for MockPolicyBackend {
        fn restore_roles_from_sink(
            &self,
            roles: &RoleDefaults,
            sink_id: Option<&str>,
        ) -> Result<(), String> {
            if *self.fail_restore.lock() {
                return Err("mock COM restore failure".into());
            }
            let mut cur = self.current.lock();
            if sink_id.is_none_or(|s| cur.console.eq_ignore_ascii_case(s)) {
                cur.console = roles.console.clone();
            }
            if sink_id.is_none_or(|s| cur.multimedia.eq_ignore_ascii_case(s)) {
                cur.multimedia = roles.multimedia.clone();
            }
            if sink_id.is_none_or(|s| cur.communications.eq_ignore_ascii_case(s)) {
                cur.communications = roles.communications.clone();
            }
            Ok(())
        }

        fn find_fallback_physical_device(
            &self,
            _virtual_sink_id: Option<&str>,
            _virtual_mic_id: Option<&str>,
        ) -> Option<String> {
            self.fallback_device.lock().clone()
        }

        fn current_roles(&self) -> Option<RoleDefaults> {
            Some(self.current.lock().clone())
        }
    }

    #[test]
    fn anti_loop_guard_blocks_virtual_sinks() {
        assert!(is_forbidden_output_device("{sink-1}", Some("{sink-1}"), None));
        assert!(is_forbidden_output_device("{SINK-1}", Some("{sink-1}"), None));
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
        assert!(looks_like_virtual_audio_device(
            "CABLE Input (VB-Audio Virtual Cable)"
        ));
        assert!(!looks_like_virtual_audio_device(
            "Speakers (Realtek(R) Audio)"
        ));
        assert!(!looks_like_virtual_audio_device(
            "Headphones (Tronsmart Element T6 Mini)"
        ));
    }

    #[test]
    fn handsfree_telephony_heuristics() {
        assert!(looks_like_handsfree_telephony(
            "Headset (EDIFIER NeoBuds Pro 3 Hands-Free)"
        ));
        assert!(looks_like_handsfree_telephony(
            "Headset (Sony WH-1000XM5 Hands-Free AG Audio)"
        ));
        assert!(!looks_like_handsfree_telephony(
            "Headphones (EDIFIER NeoBuds Pro 3)"
        ));
        assert!(!looks_like_handsfree_telephony(
            "Speakers (Realtek(R) Audio)"
        ));
    }

    #[test]
    fn watchdog_snapshots_and_restores_three_distinct_roles() {
        let dir = std::env::temp_dir().join(format!("nada_wd_3role_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let state_path = dir.join("watchdog_state.json");

        let original = RoleDefaults {
            console: "{speakers-realtek}".into(),
            multimedia: "{dac-fiio}".into(),
            communications: "{headset-discord}".into(),
        };
        let backend = Arc::new(MockPolicyBackend::new(original.clone()));
        let mut wd = SafeExitWatchdog::with_backend(state_path.clone(), backend.clone(), false);

        wd.arm("{vb-sink}", Some("{vmic}"), original.clone())
            .expect("arm succeeds");
        assert!(state_path.exists());
        // Simulate OS switching all 3 roles to virtual sink
        *backend.current.lock() = RoleDefaults::single("{vb-sink}");

        wd.disarm_and_restore().expect("restore succeeds");
        assert!(!state_path.exists(), "journal removed only after restore");
        assert_eq!(*backend.current.lock(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watchdog_retains_journal_when_restore_fails_and_blocks_stale_helper_generation() {
        let dir = std::env::temp_dir().join(format!("nada_wd_stale_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let state_path = dir.join("watchdog_state.json");

        let roles = RoleDefaults::single("{speakers}");
        let backend = Arc::new(MockPolicyBackend::new(RoleDefaults::single("{vb-sink}")));
        let mut wd = SafeExitWatchdog::with_backend(state_path.clone(), backend.clone(), false);

        // Arm gen 1
        wd.arm("{vb-sink}", None, roles.clone()).expect("arm 1");
        let gen1 = wd.armed_generation().unwrap();

        // Re-arm gen 2 -> gen1 helper waking up later must NOT touch endpoints or delete gen2 journal!
        wd.arm("{vb-sink}", None, roles.clone()).expect("arm 2");
        let gen2 = wd.armed_generation().unwrap();
        assert_ne!(gen1, gen2);

        let acted = handle_helper_wakeup(
            &state_path,
            std::process::id(),
            gen1,
            "{speakers}",
            backend.as_ref(),
        )
        .expect("stale wakeup returns Ok(false)");
        assert!(!acted, "stale helper must be ignored");
        assert!(state_path.exists(), "gen2 journal must stay intact");
        assert_eq!(backend.current.lock().console, "{vb-sink}");

        // If restore fails on disarm, journal must remain on disk for next startup recovery
        *backend.fail_restore.lock() = true;
        assert!(wd.disarm_and_restore().is_err());
        assert!(
            state_path.exists(),
            "journal must be retained when restore fails"
        );

        // Once hardware returns, startup recovery succeeds and removes journal
        *backend.fail_restore.lock() = false;
        let recovered =
            SafeExitWatchdog::recover_orphaned_state_with(&state_path, backend.as_ref());
        assert_eq!(recovered.as_deref(), Some("{speakers}"));
        assert!(!state_path.exists());
        assert_eq!(backend.current.lock().console, "{speakers}");
        let _ = fs::remove_dir_all(&dir);
    }
}
