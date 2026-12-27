use serde::Deserialize;
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../../ui/src/locales/en.json");
const TH_JSON: &str = include_str!("../../ui/src/locales/th.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocaleMetaInfo {
    pub code: String,
    pub name: String,
    pub native_name: String,
    pub short_label: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowMeta {
    pub window_title: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayStrings {
    pub tooltip: String,
    pub open_studio: String,
    pub toggle_bypass: String,
    pub cycle_device: String,
    pub preset_flat: String,
    pub preset_harman: String,
    pub preset_fps: String,
    pub preset_night: String,
    pub switch_language: String,
    pub check_updates: String,
    pub safe_quit: String,
}

#[derive(Debug, Deserialize)]
pub struct RustLocale {
    #[serde(rename = "_meta")]
    pub info: LocaleMetaInfo,
    pub meta: WindowMeta,
    pub tray: TrayStrings,
}

fn en_locale() -> &'static RustLocale {
    static EN: OnceLock<RustLocale> = OnceLock::new();
    EN.get_or_init(|| serde_json::from_str(EN_JSON).expect("valid en.json locale"))
}

fn th_locale() -> &'static RustLocale {
    static TH: OnceLock<RustLocale> = OnceLock::new();
    TH.get_or_init(|| serde_json::from_str(TH_JSON).expect("valid th.json locale"))
}

/// Detect the user's preferred Windows display locale from `HKCU\Control Panel\International\LocaleName`.
#[cfg(windows)]
pub fn detect_windows_ui_language() -> &'static str {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
        RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = r"Control Panel\International"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let value_name: Vec<u16> = "LocaleName".encode_utf16().chain(Some(0)).collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return "en";
        }

        let mut val_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        let query_sz = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        );
        let result = if query_sz == ERROR_SUCCESS && val_type == REG_SZ && byte_len >= 2 {
            let mut buf = vec![0u8; byte_len as usize];
            if RegQueryValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut byte_len),
            ) == ERROR_SUCCESS
            {
                let wide: Vec<u16> = buf
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|&u| u != 0)
                    .collect();
                let name = String::from_utf16_lossy(&wide).to_ascii_lowercase();
                if name.starts_with("th") { "th" } else { "en" }
            } else {
                "en"
            }
        } else {
            "en"
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

#[cfg(not(windows))]
pub fn detect_windows_ui_language() -> &'static str {
    "en"
}

pub fn resolve_language_code(pref: &str) -> &'static str {
    let norm = pref.trim().to_ascii_lowercase();
    if norm == "th" || norm.starts_with("th-") {
        "th"
    } else if norm == "en" || norm.starts_with("en-") {
        "en"
    } else {
        detect_windows_ui_language()
    }
}

pub fn for_preference(pref: &str) -> &'static RustLocale {
    match resolve_language_code(pref) {
        "th" => th_locale(),
        _ => en_locale(),
    }
}

pub fn next_language_code(current_pref: &str) -> &'static str {
    match resolve_language_code(current_pref) {
        "th" => "en",
        _ => "th",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn assert_schema_parity(path: &str, a: &Value, b: &Value) {
        match (a, b) {
            (Value::Object(map_a), Value::Object(map_b)) => {
                for key in map_a.keys() {
                    assert!(
                        map_b.contains_key(key),
                        "Missing key in th.json at {path}.{key}"
                    );
                }
                for key in map_b.keys() {
                    assert!(
                        map_a.contains_key(key),
                        "Extra key in th.json at {path}.{key}"
                    );
                }
                for (key, val_a) in map_a {
                    let val_b = &map_b[key];
                    let next_path = if path.is_empty() {
                        key.clone()
                    } else {
                        format!("{path}.{key}")
                    };
                    assert_schema_parity(&next_path, val_a, val_b);
                }
            }
            (Value::String(sa), Value::String(sb)) => {
                assert!(!sa.trim().is_empty(), "Empty string in en.json at {path}");
                assert!(!sb.trim().is_empty(), "Empty string in th.json at {path}");
            }
            _ => panic!("Type mismatch between en.json and th.json at {path}"),
        }
    }

    #[test]
    fn locales_deserialize_for_rust_shell() {
        assert_eq!(en_locale().info.code, "en");
        assert_eq!(th_locale().info.code, "th");
        assert!(!en_locale().meta.window_title.is_empty());
        assert!(!th_locale().meta.window_title.is_empty());
        assert!(!en_locale().tray.switch_language.is_empty());
        assert!(!th_locale().tray.switch_language.is_empty());
    }

    #[test]
    fn locale_files_have_identical_keys_and_non_empty_values() {
        let en_val: Value = serde_json::from_str(EN_JSON).expect("parse en.json");
        let th_val: Value = serde_json::from_str(TH_JSON).expect("parse th.json");
        assert_schema_parity("", &en_val, &th_val);
    }

    #[test]
    fn language_resolution_and_toggle() {
        assert_eq!(resolve_language_code("en"), "en");
        assert_eq!(resolve_language_code("en-US"), "en");
        assert_eq!(resolve_language_code("th"), "th");
        assert_eq!(resolve_language_code("TH-th"), "th");
        assert_eq!(next_language_code("th"), "en");
        assert_eq!(next_language_code("en"), "th");
    }
}
