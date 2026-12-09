#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // CRITICAL FAST-PATH 1: Crash-Recovery Watchdog helper (`--watchdog <pid> <gen> <restore_id>`
    // or legacy `--watchdog <pid> <restore_id>`). Runs with ~2 MB RAM & 0% CPU until parent exits.
    if args.len() >= 4 && args[1] == "--watchdog" {
        if let Ok(parent_pid) = args[2].parse::<u32>() {
            if args.len() >= 5
                && let Ok(generation) = args[3].parse::<u64>()
            {
                nada_audio::watchdog::run_watchdog_process(parent_pid, generation, &args[4]);
            } else {
                nada_audio::watchdog::run_watchdog_process(parent_pid, 0, &args[3]);
            }
        }
        return;
    }

    // CRITICAL FAST-PATH 2: Elevated SHA-256 Verified WHQL Virtual Audio Driver Installer (`--install-driver`)
    if args.get(1).map(String::as_str) == Some("--install-driver") {
        match nada_audio::driver_installer::run_install_driver_cli() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("NadaEQ virtual driver install failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // CRITICAL FAST-PATH 3: Graceful Quit for NSIS Upgrade/Uninstall (`--quit`)
    if args.get(1).map(String::as_str) == Some("--quit") {
        nada_eq_lib::request_graceful_quit_existing();
        let _ = nada_audio::watchdog::force_restore_physical_default();
        std::process::exit(0);
    }

    // CRITICAL FAST-PATH 4: Synchronous Physical Default Audio Restore (`--restore-default`)
    if args.get(1).map(String::as_str) == Some("--restore-default") {
        match nada_audio::watchdog::force_restore_physical_default() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("NadaEQ restore default audio failed: {e}");
                std::process::exit(1);
            }
        }
    }

    // CRITICAL FAST-PATH 5: Headless Windows Startup Registry Sync for NSIS Post-Install (`--sync-autostart`)
    if args.get(1).map(String::as_str) == Some("--sync-autostart") {
        match nada_eq_lib::sync_autostart_cli() {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("NadaEQ autostart sync warning: {e}");
                std::process::exit(1);
            }
        }
    }

    nada_eq_lib::run();
}
