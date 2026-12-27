use std::path::Path;

const APP_COMMANDS: &[&str] = &[
    "get_initial_tab",
    "get_app_about_info",
    "open_external_url",
    "get_update_status",
    "check_for_updates",
    "set_update_preferences",
    "get_engine_snapshot",
    "get_engine_snapshot_delta",
    "get_global_config",
    "get_factory_presets",
    "set_engine_mode",
    "set_global_bypass",
    "set_system_master_volume",
    "set_system_master_mute",
    "set_device_priority",
    "update_device_profile",
    "update_app_rule",
    "update_master_autoeq",
    "commit_learned_reference",
    "update_mic_config",
    "search_headphone_catalog",
    "import_apo_txt",
    "export_apo_txt",
    "fit_fr_csv_to_harman",
    "eval_eq_response",
    "update_global_settings",
    "update_pro_audio_settings",
    "inspect_hrtf_file",
    "reset_hearing_dose",
    "set_visualizer_active",
    "set_rta_active",
    "set_test_signal",
    "install_virtual_driver",
    "set_language",
    "get_visualizer_binary",
    "minimize_to_tray",
];

fn main() {
    println!("cargo:rerun-if-changed=../ui/dist");
    println!("cargo:rerun-if-changed=../ui/src/locales");
    if std::env::var_os("CARGO_FEATURE_CUSTOM_PROTOCOL").is_some() {
        let dist_index = Path::new("../ui/dist/index.html");
        assert!(
            dist_index.exists(),
            "Frontend production build missing ({}). Run `bun run build` inside `ui/` before compiling with `custom-protocol`.",
            dist_index.display()
        );
    }

    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
