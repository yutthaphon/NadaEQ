use crate::models::{
    CURRENT_SCHEMA_VERSION, EqBand, EqMode, EqProfile, FilterSlope, FilterType, GlobalConfig,
};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct ConfigLoadOutcome {
    pub config: GlobalConfig,
    pub warning: Option<String>,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("NadaEQ")
    } else {
        PathBuf::from(".nadaeq")
    }
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn watchdog_state_path() -> PathBuf {
    config_dir().join("watchdog_state.json")
}

/// Atomically write `bytes` to `path` using a unique sibling temp file, `sync_all()`,
/// and Windows `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` so
/// `path` never disappears or gets left half-written on crash / power loss.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!("{file_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);

    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    if let Err(e) = replace_file_atomic(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

#[cfg(windows)]
fn replace_file_atomic(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|e| io::Error::other(format!("MoveFileExW failed: {e}")))
    }
}

#[cfg(not(windows))]
fn replace_file_atomic(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}

fn backup_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

pub fn load_config_from(path: &Path) -> Result<GlobalConfig, StoreError> {
    if !path.exists() {
        return Ok(GlobalConfig::default());
    }
    let raw = fs::read_to_string(path)?;
    let mut cfg: GlobalConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    cfg.sanitize();
    cfg.schema_version = CURRENT_SCHEMA_VERSION;
    Ok(cfg)
}

/// Load configuration with automatic `.bak` recovery and corrupt-file preservation.
pub fn load_config_with_recovery(path: &Path) -> ConfigLoadOutcome {
    let bak = backup_path_for(path);
    match fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str::<GlobalConfig>(raw.trim_start_matches('\u{feff}')) {
            Ok(mut cfg) => {
                cfg.sanitize();
                cfg.schema_version = CURRENT_SCHEMA_VERSION;
                ConfigLoadOutcome {
                    config: cfg,
                    warning: None,
                }
            }
            Err(parse_err) => {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let corrupt_name = format!(
                    "{}.corrupt-{ts}.json",
                    path.file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "config".to_string())
                );
                let corrupt_path = path.with_file_name(corrupt_name);
                let _ = fs::copy(path, &corrupt_path);

                if bak.exists()
                    && let Ok(bak_raw) = fs::read_to_string(&bak)
                    && let Ok(mut bak_cfg) =
                        serde_json::from_str::<GlobalConfig>(bak_raw.trim_start_matches('\u{feff}'))
                {
                    bak_cfg.sanitize();
                    bak_cfg.schema_version = CURRENT_SCHEMA_VERSION;
                    let _ = save_config_atomic(path, &bak_cfg);
                    return ConfigLoadOutcome {
                        config: bak_cfg,
                        warning: Some(format!(
                            "Recovered settings from backup after corrupted config.json ({parse_err})"
                        )),
                    };
                }

                ConfigLoadOutcome {
                    config: GlobalConfig::default(),
                    warning: Some(format!(
                        "config.json could not be parsed ({parse_err}); backed up corrupt file and loaded safe defaults"
                    )),
                }
            }
        },
        Err(io_err) if io_err.kind() == io::ErrorKind::NotFound => {
            if bak.exists()
                && let Ok(bak_raw) = fs::read_to_string(&bak)
                && let Ok(mut bak_cfg) =
                    serde_json::from_str::<GlobalConfig>(bak_raw.trim_start_matches('\u{feff}'))
            {
                bak_cfg.sanitize();
                bak_cfg.schema_version = CURRENT_SCHEMA_VERSION;
                let _ = save_config_atomic(path, &bak_cfg);
                return ConfigLoadOutcome {
                    config: bak_cfg,
                    warning: Some(
                        "Restored missing config.json from automatic backup".to_string(),
                    ),
                };
            }
            ConfigLoadOutcome {
                config: GlobalConfig::default(),
                warning: None,
            }
        }
        Err(io_err) => {
            if bak.exists()
                && let Ok(bak_raw) = fs::read_to_string(&bak)
                && let Ok(mut bak_cfg) =
                    serde_json::from_str::<GlobalConfig>(bak_raw.trim_start_matches('\u{feff}'))
            {
                bak_cfg.sanitize();
                bak_cfg.schema_version = CURRENT_SCHEMA_VERSION;
                return ConfigLoadOutcome {
                    config: bak_cfg,
                    warning: Some(format!(
                        "Could not read config.json ({io_err}); loaded backup copy"
                    )),
                };
            }
            ConfigLoadOutcome {
                config: GlobalConfig::default(),
                warning: Some(format!(
                    "Could not read config.json ({io_err}); using safe defaults"
                )),
            }
        }
    }
}

pub fn save_config_atomic(path: &Path, config: &GlobalConfig) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut clean = config.clone();
    clean.sanitize();
    let serialized = serde_json::to_string_pretty(&clean)?;

    // Preserve the last known-good config into `.bak` atomically BEFORE replacing `path`.
    // Never remove `path` first and keep `.bak` permanently for crash/corruption recovery.
    if let Ok(existing_raw) = fs::read(path)
        && serde_json::from_slice::<GlobalConfig>(&existing_raw).is_ok()
    {
        let bak = backup_path_for(path);
        let _ = atomic_write_bytes(&bak, &existing_raw);
    }

    atomic_write_bytes(path, serialized.as_bytes())?;
    Ok(())
}

pub fn load_default_config() -> GlobalConfig {
    load_default_config_with_recovery().config
}

pub fn load_default_config_with_recovery() -> ConfigLoadOutcome {
    load_config_with_recovery(&config_file_path())
}

pub fn save_default_config(config: &GlobalConfig) -> Result<(), StoreError> {
    save_config_atomic(&config_file_path(), config)
}

pub fn factory_presets() -> Vec<EqProfile> {
    vec![
        EqProfile::default(),
        EqProfile {
            name: "Music Harman".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -3.5,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 95.0,
                    gain_db: 3.5,
                    q: 0.71,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(2, 220.0, -1.2, 1.1),
                EqBand::peaking(3, 1800.0, 1.5, 1.3),
                EqBand::peaking(4, 5800.0, -1.0, 2.2),
                EqBand {
                    id: 5,
                    enabled: true,
                    filter_type: FilterType::HighShelf,
                    freq_hz: 11000.0,
                    gain_db: 2.0,
                    q: 0.71,
                    slope: FilterSlope::Db12,
                },
            ],
            ..EqProfile::default()
        },
        EqProfile {
            name: "Bass Punch".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -5.5,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::HighPass,
                    freq_hz: 26.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db24,
                },
                EqBand {
                    id: 2,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 90.0,
                    gain_db: 5.5,
                    q: 0.75,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(3, 60.0, 2.5, 1.6),
                EqBand::peaking(4, 280.0, -2.0, 1.2),
                EqBand {
                    id: 5,
                    enabled: true,
                    filter_type: FilterType::HighShelf,
                    freq_hz: 9500.0,
                    gain_db: 1.5,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
            ],
            ..EqProfile::default()
        },
        EqProfile {
            name: "FPS Footsteps".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -4.0,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 100.0,
                    gain_db: -4.5,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(2, 250.0, -2.5, 1.1),
                EqBand::peaking(3, 1800.0, 3.0, 1.2),
                EqBand::peaking(4, 3800.0, 4.5, 1.5),
                EqBand::peaking(5, 7200.0, 2.0, 1.8),
            ],
            ..EqProfile::default()
        },
        EqProfile {
            name: "Vocal Clarity".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -2.5,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::HighPass,
                    freq_hz: 70.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(2, 240.0, -2.5, 1.2),
                EqBand::peaking(3, 1400.0, 2.0, 1.1),
                EqBand::peaking(4, 3000.0, 3.0, 1.4),
                EqBand::peaking(5, 6500.0, -1.5, 2.5),
            ],
            ..EqProfile::default()
        },
        EqProfile {
            name: "Cinema Warm".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -3.5,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 85.0,
                    gain_db: 4.0,
                    q: 0.7,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(2, 1600.0, 1.5, 1.0),
                EqBand {
                    id: 3,
                    enabled: true,
                    filter_type: FilterType::Tilt,
                    freq_hz: 1000.0,
                    gain_db: -1.5,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
            ],
            ..EqProfile::default()
        },
        EqProfile {
            name: "Late Night".to_string(),
            mode: EqMode::Parametric,
            preamp_db: -2.0,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::HighPass,
                    freq_hz: 38.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db24,
                },
                EqBand {
                    id: 2,
                    enabled: true,
                    filter_type: FilterType::LowShelf,
                    freq_hz: 105.0,
                    gain_db: 2.0,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
                EqBand::peaking(3, 2200.0, 2.0, 1.2),
                EqBand {
                    id: 4,
                    enabled: true,
                    filter_type: FilterType::HighShelf,
                    freq_hz: 8000.0,
                    gain_db: -2.0,
                    q: 0.707,
                    slope: FilterSlope::Db12,
                },
            ],
            ..EqProfile::default()
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppRule, OutputTarget};

    #[test]
    fn atomic_config_roundtrip() {
        let dir = std::env::temp_dir().join(format!("nadaeq_test_rt_{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);

        let mut rule = AppRule::new("Spotify.exe", "Spotify");
        rule.output_target = OutputTarget::Pinned("dev_dac".into());
        rule.unmask_receive = true;
        let mut cfg = GlobalConfig {
            device_priority: vec!["dev_dac".into(), "dev_bt".into(), "dev_spk".into()],
            ..GlobalConfig::default()
        };
        cfg.app_rules.insert("spotify.exe".into(), rule);

        save_config_atomic(&path, &cfg).expect("save atomic");
        cfg.global_bypass = true;
        save_config_atomic(&path, &cfg).expect("overwrite atomic");

        assert!(backup_path_for(&path).exists(), ".bak should be preserved on disk");
        let loaded = load_config_from(&path).expect("load back");
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_config_recovers_from_backup_and_preserves_corrupt_copy() {
        let dir = std::env::temp_dir().join(format!("nadaeq_test_corrupt_{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);

        let cfg1 = GlobalConfig {
            device_priority: vec!["fiio_dac".into()],
            ..GlobalConfig::default()
        };
        save_config_atomic(&path, &cfg1).expect("initial save");
        let cfg2 = GlobalConfig {
            device_priority: vec!["fiio_dac".into(), "edifier_bt".into()],
            global_bypass: true,
            ..GlobalConfig::default()
        };
        save_config_atomic(&path, &cfg2).expect("second save creates .bak");

        // Corrupt the primary file
        fs::write(&path, "{ invalid json !!!").expect("write corrupt");

        let outcome = load_config_with_recovery(&path);
        assert!(outcome.warning.is_some(), "should report recovery warning");
        assert_eq!(outcome.config.device_priority, vec!["fiio_dac".to_string()]);
        let has_corrupt_backup = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
        assert!(has_corrupt_backup, "corrupt file should be preserved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_first_run_config_returns_clean_default_without_warning() {
        let dir = std::env::temp_dir().join(format!("nadaeq_test_empty_{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);

        let outcome = load_config_with_recovery(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.config, GlobalConfig::default());
    }
}
