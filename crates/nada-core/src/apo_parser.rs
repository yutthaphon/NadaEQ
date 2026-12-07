use crate::models::{
    EqBand, EqMode, EqProfile, FilterSlope, FilterType, GRAPHIC_10_FREQS, GRAPHIC_31_FREQS,
    MAX_PARAMETRIC_BANDS,
};
use thiserror::Error;

pub const MAX_IMPORT_BYTES: usize = 512 * 1024;
const MAX_FR_POINTS: usize = 4096;

#[derive(Debug, Error)]
pub enum ApoParseError {
    #[error("No valid Equalizer APO filter entries found")]
    NoFiltersFound,
    #[error("Invalid frequency response CSV/TXT data (need at least 5 frequency points)")]
    InvalidFrequencyResponse,
    #[error("Input text exceeds maximum supported size (512 KiB)")]
    InputTooLarge,
}

/// Parse an Equalizer APO / AutoEQ / Squig.link Parametric EQ `.txt` file into an `EqProfile`.
///
/// Supports lines such as:
/// `Preamp: -6.2 dB`
/// `Filter 1: ON PK Fc 105 Hz Gain 4.5 dB Q 0.71`
/// `Filter 2: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70`
/// `Filter 3: OFF HSC Fc 10000 Hz Gain -2.0 dB Q 0.71`
pub fn parse_apo_txt(name: impl Into<String>, text: &str) -> Result<EqProfile, ApoParseError> {
    if text.len() > MAX_IMPORT_BYTES {
        return Err(ApoParseError::InputTooLarge);
    }
    let mut preamp_db = 0.0f32;
    let mut bands = Vec::new();
    let mut next_id = 1u32;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }

        let lower = line.to_ascii_lowercase();
        if lower.starts_with("preamp:") {
            if let Some(val) = extract_first_f32(&line["preamp:".len()..]) {
                preamp_db = val.clamp(-24.0, 24.0);
            }
            continue;
        }

        if lower.starts_with("filter")
            && let Some(colon_idx) = line.find(':')
        {
            let body = line[colon_idx + 1..].trim();
            let tokens: Vec<&str> = body.split_whitespace().collect();
            if tokens.len() < 4 {
                continue;
            }

            let mut idx = 0;
            let enabled = match tokens[idx].to_ascii_uppercase().as_str() {
                "ON" => {
                    idx += 1;
                    true
                }
                "OFF" => {
                    idx += 1;
                    false
                }
                _ => true,
            };

            if idx >= tokens.len() {
                continue;
            }

            let filter_type = match tokens[idx].to_ascii_uppercase().as_str() {
                "PK" | "PEQ" | "PEAKING" => FilterType::Peaking,
                "LSC" | "LS" | "LOWSHELF" => FilterType::LowShelf,
                "HSC" | "HS" | "HIGHSHELF" => FilterType::HighShelf,
                "LP" | "LPQ" | "LOWPASS" => FilterType::LowPass,
                "HP" | "HPQ" | "HIGHPASS" => FilterType::HighPass,
                "NO" | "NOTCH" => FilterType::Notch,
                "BP" | "BANDPASS" => FilterType::BandPass,
                "TILT" => FilterType::Tilt,
                "AP" | "ALLPASS" => FilterType::AllPass,
                _ => continue,
            };
            idx += 1;

            let mut freq_hz: Option<f32> = None;
            let mut gain_db = 0.0f32;
            let mut q = 0.707f32;

            while idx < tokens.len() {
                match tokens[idx].to_ascii_uppercase().as_str() {
                    "FC" => {
                        if let Some(v) = tokens
                            .get(idx + 1)
                            .and_then(|s| parse_number(s))
                            .filter(|v| v.is_finite() && *v > 0.0)
                        {
                            freq_hz = Some(v.clamp(20.0, 20_000.0));
                        }
                        idx += 2;
                    }
                    "GAIN" => {
                        if let Some(v) = tokens
                            .get(idx + 1)
                            .and_then(|s| parse_number(s))
                            .filter(|v| v.is_finite())
                        {
                            gain_db = v.clamp(-24.0, 24.0);
                        }
                        idx += 2;
                    }
                    "Q" => {
                        if let Some(v) = tokens
                            .get(idx + 1)
                            .and_then(|s| parse_number(s))
                            .filter(|v| v.is_finite() && *v > 0.0)
                        {
                            q = v.clamp(0.1, 24.0);
                        }
                        idx += 2;
                    }
                    _ => idx += 1,
                }
            }

            let Some(fc) = freq_hz else {
                continue;
            };

            if bands.len() < MAX_PARAMETRIC_BANDS {
                bands.push(EqBand {
                    id: next_id,
                    enabled,
                    filter_type,
                    freq_hz: fc,
                    gain_db,
                    q,
                    slope: FilterSlope::Db12,
                });
                next_id += 1;
            }
        }
    }

    if bands.is_empty() {
        return Err(ApoParseError::NoFiltersFound);
    }

    Ok(EqProfile {
        name: name.into(),
        mode: EqMode::Parametric,
        bypassed: false,
        preamp_db,
        auto_gain: false,
        limiter_enabled: true,
        limiter_ceiling_db: -0.1,
        solo_band_id: None,
        bands,
        ..EqProfile::default()
    })
}

/// Export an `EqProfile` to standard Equalizer APO `.txt` format (supporting Parametric,
/// Graphic10, and Graphic31 modes while stripping control newlines from profile names).
pub fn export_apo_txt(profile: &EqProfile) -> String {
    let safe_name = profile
        .name
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string();
    let mut out = String::new();
    out.push_str(&format!("# Exported from NadaEQ — {safe_name}\n"));
    let preamp = if profile.preamp_db.is_finite() {
        profile.preamp_db.clamp(-24.0, 24.0)
    } else {
        0.0
    };
    out.push_str(&format!("Preamp: {:.2} dB\n", preamp));

    match profile.mode {
        EqMode::Parametric => {
            for (i, band) in profile.bands.iter().take(MAX_PARAMETRIC_BANDS).enumerate() {
                let state = if band.enabled { "ON" } else { "OFF" };
                let ftype = match band.filter_type {
                    FilterType::Peaking => "PK",
                    FilterType::LowShelf => "LSC",
                    FilterType::HighShelf => "HSC",
                    FilterType::LowPass => "LPQ",
                    FilterType::HighPass => "HPQ",
                    FilterType::Notch => "NO",
                    FilterType::BandPass => "BP",
                    FilterType::Tilt => "TILT",
                    FilterType::AllPass => "AP",
                };
                out.push_str(&format!(
                    "Filter {}: {} {} Fc {:.1} Hz Gain {:.2} dB Q {:.3}\n",
                    i + 1,
                    state,
                    ftype,
                    band.freq_hz,
                    band.gain_db,
                    band.q
                ));
            }
        }
        EqMode::Graphic10 => {
            for (i, (&fc, &g)) in GRAPHIC_10_FREQS
                .iter()
                .zip(profile.graphic10_gains.iter())
                .enumerate()
            {
                let state = if g.abs() > 0.01 { "ON" } else { "OFF" };
                out.push_str(&format!(
                    "Filter {}: {} PK Fc {:.2} Hz Gain {:.2} dB Q 1.410\n",
                    i + 1,
                    state,
                    fc,
                    g
                ));
            }
        }
        EqMode::Graphic31 => {
            for (i, (&fc, &g)) in GRAPHIC_31_FREQS
                .iter()
                .zip(profile.graphic31_gains.iter())
                .enumerate()
            {
                let state = if g.abs() > 0.01 { "ON" } else { "OFF" };
                out.push_str(&format!(
                    "Filter {}: {} PK Fc {:.1} Hz Gain {:.2} dB Q 4.310\n",
                    i + 1,
                    state,
                    fc,
                    g
                ));
            }
        }
    }
    out
}

/// Parse a raw Squig.link / REW frequency response measurement CSV/TXT (`freq, spl_db`)
/// and fit a 10-band Parametric EQ profile toward the Harman-like target curve using
/// damped coordinate least-squares optimization.
pub fn fit_fr_measurement_to_harman(
    name: impl Into<String>,
    raw_csv: &str,
    bass_shelf_offset_db: f32,
    treble_shelf_offset_db: f32,
) -> Result<EqProfile, ApoParseError> {
    if raw_csv.len() > MAX_IMPORT_BYTES {
        return Err(ApoParseError::InputTooLarge);
    }
    let mut points: Vec<(f32, f32)> = Vec::new();
    for line in raw_csv.lines() {
        if points.len() >= MAX_FR_POINTS {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('*') {
            continue;
        }
        let cleaned = trimmed.replace([',', '\t'], " ");
        let mut nums = cleaned.split_whitespace().filter_map(parse_number);
        if let (Some(f), Some(db)) = (nums.next(), nums.next())
            && (20.0..=20_000.0).contains(&f)
            && db.is_finite()
        {
            points.push((f, db));
        }
    }

    if points.len() < 5 {
        return Err(ApoParseError::InvalidFrequencyResponse);
    }

    // Align measured curve to 0 dB around 1000 Hz reference
    let ref_db = points
        .iter()
        .min_by(|a, b| (a.0 - 1000.0).abs().total_cmp(&(b.0 - 1000.0).abs()))
        .map(|p| p.1)
        .unwrap_or(0.0);

    let normalized: Vec<(f32, f32)> = points
        .iter()
        .map(|&(f, db)| {
            let target = harman_target_db(f)
                + if f < 140.0 { bass_shelf_offset_db } else { 0.0 }
                + if f > 6000.0 { treble_shelf_offset_db } else { 0.0 };
            let error_db = (target - (db - ref_db)).clamp(-12.0, 12.0);
            (f, error_db)
        })
        .collect();

    // 10 ISO log-spaced anchor frequencies for fast least-squares parametric fitting
    const ANCHORS: [f32; 10] = [
        35.0, 75.0, 150.0, 320.0, 680.0, 1400.0, 2800.0, 5200.0, 8800.0, 14000.0,
    ];
    let mut gains = [0.0f32; 10];
    let qs = [0.71, 1.0, 1.1, 1.2, 1.3, 1.4, 1.6, 1.8, 2.0, 0.9];

    // 25 iterations of damped coordinate descent over Gaussian-log-Bell approximations
    for _ in 0..25 {
        for b in 0..10 {
            let mut num = 0.0f32;
            let mut den = 0.0f32;
            let fc = ANCHORS[b];
            let q = qs[b];
            for &(f, target_err) in &normalized {
                let mut current = 0.0f32;
                for k in 0..10 {
                    current += gains[k] * bell_shape(f, ANCHORS[k], qs[k]);
                }
                let residual = target_err - current;
                let w = bell_shape(f, fc, q);
                num += residual * w;
                den += w * w;
            }
            if den > 1e-5 {
                gains[b] = (gains[b] + 0.65 * (num / den)).clamp(-12.0, 12.0);
            }
        }
    }

    let mut max_boost = 0.0f32;
    let mut bands = Vec::with_capacity(10);
    for i in 0..10 {
        let g = (gains[i] * 100.0).round() / 100.0;
        if g > max_boost {
            max_boost = g;
        }
        let filter_type = if i == 0 {
            FilterType::LowShelf
        } else if i == 9 {
            FilterType::HighShelf
        } else {
            FilterType::Peaking
        };
        bands.push(EqBand {
            id: (i + 1) as u32,
            enabled: g.abs() >= 0.15,
            filter_type,
            freq_hz: ANCHORS[i],
            gain_db: g,
            q: qs[i],
            slope: FilterSlope::Db12,
        });
    }

    Ok(EqProfile {
        name: name.into(),
        mode: EqMode::Parametric,
        bypassed: false,
        preamp_db: (-max_boost - 0.5).min(0.0),
        auto_gain: false,
        limiter_enabled: true,
        limiter_ceiling_db: -0.1,
        solo_band_id: None,
        bands,
        ..EqProfile::default()
    })
}

fn bell_shape(freq: f32, center: f32, q: f32) -> f32 {
    let oct = (freq / center).log2();
    let bw = 1.0 / q.max(0.25);
    (-0.5 * (oct / (bw * 0.65)).powi(2)).exp()
}

fn harman_target_db(freq: f32) -> f32 {
    // Smooth approximation of Harman Over-Ear 2018 target relative to 1 kHz (0 dB)
    if freq < 120.0 {
        let t = ((120.0 - freq) / 100.0).clamp(0.0, 1.0);
        4.5 * t
    } else if freq < 1000.0 {
        0.0
    } else if freq < 3200.0 {
        let t = ((freq - 1000.0) / 2200.0).clamp(0.0, 1.0);
        3.5 * (t * std::f32::consts::FRAC_PI_2).sin()
    } else if freq < 8000.0 {
        let t = ((freq - 3200.0) / 4800.0).clamp(0.0, 1.0);
        3.5 * (1.0 - 0.65 * t)
    } else {
        let t = ((freq - 8000.0) / 12000.0).clamp(0.0, 1.0);
        1.2 - 3.5 * t
    }
}

fn extract_first_f32(s: &str) -> Option<f32> {
    s.split_whitespace().find_map(parse_number)
}

fn parse_number(token: &str) -> Option<f32> {
    let cleaned = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+');
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apo_parse_and_export_roundtrip() {
        let sample = "\
Preamp: -6.4 dB
Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.71
Filter 2: ON PK Fc 240 Hz Gain -2.3 dB Q 1.45
Filter 3: OFF HSC Fc 10000 Hz Gain -1.8 dB Q 0.70
Filter 4: ON HPQ Fc 30 Hz Gain 0.0 dB Q 0.707
";
        let profile = parse_apo_txt("Sennheiser HD600 Harman", sample).expect("parse ok");
        assert!((profile.preamp_db - (-6.4)).abs() < 0.01);
        assert_eq!(profile.bands.len(), 4);
        assert_eq!(profile.bands[0].filter_type, FilterType::LowShelf);
        assert!(profile.bands[0].enabled);
        assert!(!profile.bands[2].enabled);
        assert_eq!(profile.bands[3].filter_type, FilterType::HighPass);

        let exported = export_apo_txt(&profile);
        let reparsed = parse_apo_txt("Reparsed", &exported).expect("reparse ok");
        assert!((reparsed.preamp_db - profile.preamp_db).abs() < 0.02);
        assert_eq!(reparsed.bands.len(), profile.bands.len());
        for (a, b) in profile.bands.iter().zip(reparsed.bands.iter()) {
            assert_eq!(a.enabled, b.enabled);
            assert_eq!(a.filter_type, b.filter_type);
            assert!((a.freq_hz - b.freq_hz).abs() < 0.2);
            assert!((a.gain_db - b.gain_db).abs() < 0.02);
            assert!((a.q - b.q).abs() < 0.01);
        }
    }

    #[test]
    fn fr_curve_fitter_produces_valid_profile() {
        // Synthetic dark bass-heavy headphone measurement
        let mut csv = String::from("frequency,raw\n");
        for i in 0..40 {
            let f = 20.0 * (1000.0f32).powf(i as f32 / 39.0);
            let spl = if f < 150.0 { 88.0 } else if f > 5000.0 { 74.0 } else { 80.0 };
            csv.push_str(&format!("{:.1},{:.2}\n", f, spl));
        }
        let fitted = fit_fr_measurement_to_harman("Custom IEM", &csv, 0.0, 0.0).expect("fit ok");
        assert_eq!(fitted.bands.len(), 10);
        assert!(fitted.preamp_db <= 0.0);
    }

    #[test]
    fn apo_rejects_malformed_fc_sanitizes_newlines_and_exports_graphic_mode() {
        // Missing/invalid Fc must be rejected instead of defaulting to 1000 Hz
        let malformed = "Filter 1: ON PK Fc bad_num Hz Gain 4.0 dB Q 1.0\n";
        assert!(matches!(
            parse_apo_txt("Bad", malformed),
            Err(ApoParseError::NoFiltersFound)
        ));

        // Oversized input rejected
        let huge = "a".repeat(MAX_IMPORT_BYTES + 16);
        assert!(matches!(
            parse_apo_txt("Huge", &huge),
            Err(ApoParseError::InputTooLarge)
        ));

        // Newline injection stripped and Graphic10 exported properly
        let mut prof = EqProfile {
            name: "MyPreset\nFilter 99: ON PK Fc 500 Hz Gain 20 dB Q 1.0".into(),
            mode: EqMode::Graphic10,
            ..EqProfile::default()
        };
        prof.graphic10_gains[0] = 4.5;
        let exported = export_apo_txt(&prof);
        let first_line = exported.lines().next().unwrap();
        assert!(first_line.starts_with("# Exported from NadaEQ"));
        assert!(!exported.contains("\nFilter 99:"));
        assert!(exported.contains("Filter 1: ON PK Fc 31.25 Hz Gain 4.50 dB Q 1.410"));
    }
}
