use crate::models::{EqBand, EqMode, EqProfile, FilterSlope, FilterType, GlobalConfig};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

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

pub fn load_config_from(path: &Path) -> Result<GlobalConfig, StoreError> {
    if !path.exists() {
        return Ok(GlobalConfig::default());
    }
    let raw = fs::read_to_string(path)?;
    let cfg: GlobalConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    Ok(cfg)
}

pub fn save_config_atomic(path: &Path, config: &GlobalConfig) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(config)?;
    fs::write(&tmp_path, serialized)?;
    // On Windows, fs::rename fails if target exists in some older environments; remove or replace safely
    if path.exists() {
        let backup = path.with_extension("json.bak");
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(path, &backup);
        if let Err(e) = fs::rename(&tmp_path, path) {
            let _ = fs::rename(&backup, path);
            return Err(StoreError::Io(e));
        }
        let _ = fs::remove_file(&backup);
    } else {
        fs::rename(&tmp_path, path)?;
    }
    Ok(())
}

pub fn load_default_config() -> GlobalConfig {
    load_config_from(&config_file_path()).unwrap_or_default()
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
        let dir = std::env::temp_dir().join(format!("nadaeq_test_{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);

        let mut cfg = GlobalConfig::default();
        cfg.device_priority = vec!["dev_dac".into(), "dev_bt".into(), "dev_spk".into()];
        let mut rule = AppRule::new("Spotify.exe", "Spotify");
        rule.output_target = OutputTarget::Pinned("dev_dac".into());
        rule.unmask_receive = true;
        cfg.app_rules.insert("spotify.exe".into(), rule);

        save_config_atomic(&path, &cfg).expect("save atomic");
        // Second save verifies replacement branch
        cfg.global_bypass = true;
        save_config_atomic(&path, &cfg).expect("overwrite atomic");

        let loaded = load_config_from(&path).expect("load back");
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(&dir);
    }
}
