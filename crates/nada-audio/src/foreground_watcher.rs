use crate::session_manager::SessionScanner;
use nada_core::{
    AutoEqRealtimeConfig, AutoSwitchRule, BassMode, DeviceProfile, EqProfile, FxRackConfig,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Query the currently focused foreground window's root executable name (lowercase, e.g. `"valorant-win64-shipping.exe"`).
/// Returns `None` for desktop/shell/NadaEQ windows so focusing NadaEQ or taskbar never flickers an active game profile.
pub fn query_foreground_exe(scanner: &SessionScanner) -> Option<String> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let exe = scanner.resolve_process_exe(pid)?;
    let lower = exe.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "nada-eq.exe"
            | "explorer.exe"
            | "searchhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "lockapp.exe"
    ) {
        return None;
    }
    Some(lower)
}

/// Find the first enabled `AutoSwitchRule` matching `foreground_exe` (case-insensitive, with or without `.exe`).
pub fn match_autoswitch_rule<'a>(
    foreground_exe: &str,
    rules: &'a [AutoSwitchRule],
) -> Option<&'a AutoSwitchRule> {
    let fg = foreground_exe.trim().to_ascii_lowercase();
    let fg_stem = fg.strip_suffix(".exe").unwrap_or(&fg);
    rules.iter().find(|r| {
        if !r.enabled || r.exe_name.trim().is_empty() {
            return false;
        }
        let target = r.exe_name.trim().to_ascii_lowercase();
        let target_stem = target.strip_suffix(".exe").unwrap_or(&target);
        target == fg || target_stem == fg_stem
    })
}

/// Build a named built-in FX Rack preset recipe for Auto-Switch rules.
pub fn fx_preset_by_id(id: &str) -> Option<FxRackConfig> {
    match id {
        "flat" | "off" => Some(FxRackConfig::default()),
        "viper_audiophile" => Some(FxRackConfig {
            enabled: true,
            bass_enabled: true,
            bass_mode: BassMode::Natural,
            bass_freq_hz: 70.0,
            bass_boost: 0.42,
            clarity_enabled: true,
            clarity_amount: 0.36,
            ambience_amount: 0.22,
            surround_enabled: true,
            stereo_width: 1.18,
            haas_delay_ms: 1.5,
            tube_enabled: true,
            tube_drive: 0.24,
            analog_warmth: 0.38,
            dynamic_boost_enabled: true,
            dynamic_punch: 0.28,
            reverb_enabled: false,
            reverb_room_size: 0.38,
            reverb_mix: 0.12,
        }),
        "fxsound_clarity" => Some(FxRackConfig {
            enabled: true,
            bass_enabled: true,
            bass_mode: BassMode::PurePunch,
            bass_freq_hz: 80.0,
            bass_boost: 0.54,
            clarity_enabled: true,
            clarity_amount: 0.56,
            ambience_amount: 0.36,
            surround_enabled: true,
            stereo_width: 1.32,
            haas_delay_ms: 2.0,
            tube_enabled: false,
            tube_drive: 0.0,
            analog_warmth: 0.20,
            dynamic_boost_enabled: true,
            dynamic_punch: 0.46,
            reverb_enabled: false,
            reverb_room_size: 0.42,
            reverb_mix: 0.14,
        }),
        "cinema_3d" => Some(FxRackConfig {
            enabled: true,
            bass_enabled: true,
            bass_mode: BassMode::Subwoofer,
            bass_freq_hz: 62.0,
            bass_boost: 0.58,
            clarity_enabled: true,
            clarity_amount: 0.30,
            ambience_amount: 0.44,
            surround_enabled: true,
            stereo_width: 1.56,
            haas_delay_ms: 5.5,
            tube_enabled: false,
            tube_drive: 0.12,
            analog_warmth: 0.25,
            dynamic_boost_enabled: true,
            dynamic_punch: 0.35,
            reverb_enabled: true,
            reverb_room_size: 0.58,
            reverb_mix: 0.24,
        }),
        "warm_tube_6n1j" => Some(FxRackConfig {
            enabled: true,
            bass_enabled: true,
            bass_mode: BassMode::Natural,
            bass_freq_hz: 85.0,
            bass_boost: 0.28,
            clarity_enabled: true,
            clarity_amount: 0.14,
            ambience_amount: 0.20,
            surround_enabled: false,
            stereo_width: 1.08,
            haas_delay_ms: 0.0,
            tube_enabled: true,
            tube_drive: 0.52,
            analog_warmth: 0.68,
            dynamic_boost_enabled: false,
            dynamic_punch: 0.15,
            reverb_enabled: true,
            reverb_room_size: 0.36,
            reverb_mix: 0.14,
        }),
        _ => None,
    }
}

/// Apply an `AutoSwitchRule` as a pure non-destructive in-memory overlay on top of the user's
/// base `DeviceProfile` and `AutoEqRealtimeConfig` (never mutating saved disk configuration).
pub fn apply_autoswitch_overlay(
    base: &DeviceProfile,
    base_autoeq: &AutoEqRealtimeConfig,
    rule: &AutoSwitchRule,
    presets: &[EqProfile],
) -> (DeviceProfile, AutoEqRealtimeConfig) {
    let mut prof = base.clone();
    let mut autoeq = base_autoeq.clone();

    if let Some(ref eq_name) = rule.eq_preset_name
        && !eq_name.trim().is_empty()
        && let Some(found) = presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(eq_name.trim()))
    {
        *prof.active_eq_mut() = found.clone();
    }

    if let Some(ref fx_id) = rule.fx_preset_id
        && let Some(fx_cfg) = fx_preset_by_id(fx_id)
    {
        prof.fx_rack = fx_cfg;
    }

    if let Some(hrtf_prof) = rule.binaural_profile {
        prof.binaural.enabled = true;
        prof.binaural.profile = hrtf_prof;
    }

    if let Some(style) = rule.autoeq_style {
        autoeq.enabled = true;
        autoeq.target_style = style;
    }

    (prof, autoeq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nada_core::{HrtfProfile, TargetToneStyle, store};

    #[test]
    fn autoswitch_matches_case_insensitive_and_applies_non_destructive_overlay() {
        let rules = vec![AutoSwitchRule {
            exe_name: "VALORANT-Win64-Shipping.exe".into(),
            display_name: "VALORANT".into(),
            enabled: true,
            eq_preset_name: Some("FPS Footsteps".into()),
            fx_preset_id: Some("fxsound_clarity".into()),
            binaural_profile: Some(HrtfProfile::GamingFps71),
            autoeq_style: Some(TargetToneStyle::FpsTactical),
        }];

        let matched = match_autoswitch_rule("valorant-win64-shipping.exe", &rules)
            .expect("should match game exe");
        assert_eq!(matched.display_name, "VALORANT");

        let base_prof = DeviceProfile::new("dev1", "Headphones");
        let base_autoeq = AutoEqRealtimeConfig::default();
        let presets = store::factory_presets();

        let (overlaid, overlaid_aeq) =
            apply_autoswitch_overlay(&base_prof, &base_autoeq, matched, &presets);
        assert_eq!(overlaid.active_eq().name, "FPS Footsteps");
        assert!(overlaid.fx_rack.enabled);
        assert!(overlaid.binaural.enabled);
        assert_eq!(overlaid.binaural.profile, HrtfProfile::GamingFps71);
        assert!(overlaid_aeq.enabled);
        assert_eq!(overlaid_aeq.target_style, TargetToneStyle::FpsTactical);

        // Base profile remains untouched!
        assert_eq!(base_prof.active_eq().name, "Flat");
        assert!(!base_prof.binaural.enabled);
    }
}
