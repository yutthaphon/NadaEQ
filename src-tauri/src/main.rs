#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // CRITICAL FAST-PATH 1: Check `--watchdog <parent_pid> <restore_device_id>` BEFORE initializing Tauri!
    // Runs with ~2 MB RAM and 0% CPU blocked in WaitForSingleObject until parent exits/crashes.
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 4 && args[1] == "--watchdog" {
        if let Ok(parent_pid) = args[2].parse::<u32>() {
            nada_audio::watchdog::run_watchdog_process(parent_pid, &args[3]);
        }
        return;
    }

    // CRITICAL FAST-PATH 2: Elevated WHQL Virtual Audio Driver Installer (`--install-driver <inf> <hwid> [cer]`)
    if args.len() >= 4 && args[1] == "--install-driver" {
        let cer = args.get(4).map(String::as_str);
        match nada_audio::driver_installer::run_install_driver_cli(&args[2], &args[3], cer) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("NadaEQ virtual driver install failed: {e}");
                std::process::exit(1);
            }
        }
    }

    nada_eq_lib::run();
}
