use crate::models::{EqBand, EqMode, EqProfile, FilterSlope, FilterType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeadphoneEntry {
    pub id: String,
    pub brand: String,
    pub model: String,
    pub category: String,
    pub target: String,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
}

impl HeadphoneEntry {
    pub fn to_eq_profile(&self) -> EqProfile {
        EqProfile {
            name: format!("AutoEQ: {} {}", self.brand, self.model),
            mode: EqMode::Parametric,
            bypassed: false,
            preamp_db: self.preamp_db,
            auto_gain: false,
            limiter_enabled: true,
            limiter_ceiling_db: -0.1,
            solo_band_id: None,
            bands: self.bands.clone(),
            ..EqProfile::default()
        }
    }
}

fn shelf_low(id: u32, freq: f32, gain: f32, q: f32) -> EqBand {
    EqBand {
        id,
        enabled: true,
        filter_type: FilterType::LowShelf,
        freq_hz: freq,
        gain_db: gain,
        q,
        slope: FilterSlope::Db12,
    }
}

fn shelf_high(id: u32, freq: f32, gain: f32, q: f32) -> EqBand {
    EqBand {
        id,
        enabled: true,
        filter_type: FilterType::HighShelf,
        freq_hz: freq,
        gain_db: gain,
        q,
        slope: FilterSlope::Db12,
    }
}

fn pk(id: u32, freq: f32, gain: f32, q: f32) -> EqBand {
    EqBand::peaking(id, freq, gain, q)
}

/// Curated built-in AutoEQ Headphone / IEM / Gaming Headset Harman Target Catalog (26 popular models).
pub fn headphone_catalog() -> Vec<HeadphoneEntry> {
    vec![
        HeadphoneEntry {
            id: "sennheiser_hd600".into(),
            brand: "Sennheiser".into(),
            model: "HD 600".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -6.2,
            bands: vec![
                shelf_low(1, 105.0, 5.5, 0.71),
                pk(2, 185.0, -1.5, 0.9),
                pk(3, 1450.0, -1.2, 1.8),
                pk(4, 3400.0, -1.8, 2.2),
                shelf_high(5, 10000.0, 2.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "sennheiser_hd650".into(),
            brand: "Sennheiser".into(),
            model: "HD 650 / HD 6XX".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -6.5,
            bands: vec![
                shelf_low(1, 105.0, 5.5, 0.71),
                pk(2, 195.0, -2.3, 0.95),
                pk(3, 1300.0, -1.0, 1.6),
                pk(4, 4800.0, 1.8, 2.0),
                shelf_high(5, 10000.0, 2.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "sennheiser_hd560s".into(),
            brand: "Sennheiser".into(),
            model: "HD 560S".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -5.4,
            bands: vec![
                shelf_low(1, 105.0, 5.0, 0.71),
                pk(2, 1400.0, -1.2, 1.8),
                pk(3, 4500.0, -2.6, 2.5),
                pk(4, 5900.0, -1.8, 3.0),
                shelf_high(5, 10000.0, 1.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "sennheiser_hd800s".into(),
            brand: "Sennheiser".into(),
            model: "HD 800 S".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -6.8,
            bands: vec![
                shelf_low(1, 105.0, 6.2, 0.71),
                pk(2, 2000.0, 2.2, 1.6),
                pk(3, 5950.0, -4.5, 3.2),
                pk(4, 8500.0, -2.0, 2.5),
                shelf_high(5, 11000.0, -1.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "sony_wh1000xm5".into(),
            brand: "Sony".into(),
            model: "WH-1000XM5".into(),
            category: "Wireless ANC".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.2,
            bands: vec![
                shelf_low(1, 105.0, -2.0, 0.71),
                pk(2, 190.0, -4.8, 0.85),
                pk(3, 1200.0, 1.4, 1.4),
                pk(4, 3200.0, 3.8, 1.6),
                pk(5, 6800.0, -2.2, 2.4),
                shelf_high(6, 10500.0, 2.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "sony_wh1000xm4".into(),
            brand: "Sony".into(),
            model: "WH-1000XM4".into(),
            category: "Wireless ANC".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.6,
            bands: vec![
                shelf_low(1, 95.0, -3.5, 0.71),
                pk(2, 210.0, -5.2, 0.9),
                pk(3, 1800.0, 2.2, 1.3),
                pk(4, 4200.0, 4.0, 1.8),
                shelf_high(5, 10000.0, 2.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "apple_airpods_max".into(),
            brand: "Apple".into(),
            model: "AirPods Max".into(),
            category: "Wireless ANC".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.8,
            bands: vec![
                shelf_low(1, 105.0, 1.2, 0.71),
                pk(2, 220.0, -1.8, 1.1),
                pk(3, 3500.0, 4.2, 1.8),
                pk(4, 6200.0, 2.5, 2.2),
                shelf_high(5, 11000.0, 2.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "apple_airpods_pro_2".into(),
            brand: "Apple".into(),
            model: "AirPods Pro 2".into(),
            category: "TWS IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -3.0,
            bands: vec![
                shelf_low(1, 100.0, 1.8, 0.71),
                pk(2, 240.0, -1.5, 1.1),
                pk(3, 2800.0, 2.0, 1.6),
                pk(4, 6800.0, 2.2, 2.0),
                shelf_high(5, 11500.0, 1.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "beyerdynamic_dt770_pro".into(),
            brand: "Beyerdynamic".into(),
            model: "DT 770 Pro (80/250 Ohm)".into(),
            category: "Over-Ear Studio".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.5,
            bands: vec![
                shelf_low(1, 95.0, 2.0, 0.71),
                pk(2, 210.0, 3.4, 1.8),
                pk(3, 3800.0, 3.0, 2.0),
                pk(4, 6200.0, -4.5, 3.2),
                pk(5, 8600.0, -5.8, 3.5),
            ],
        },
        HeadphoneEntry {
            id: "beyerdynamic_dt990_pro".into(),
            brand: "Beyerdynamic".into(),
            model: "DT 990 Pro".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -5.5,
            bands: vec![
                shelf_low(1, 105.0, 4.8, 0.71),
                pk(2, 160.0, -3.5, 1.0),
                pk(3, 2500.0, 2.2, 1.4),
                pk(4, 6000.0, -4.8, 3.0),
                pk(5, 8400.0, -6.5, 3.4),
            ],
        },
        HeadphoneEntry {
            id: "beyerdynamic_dt1990_pro".into(),
            brand: "Beyerdynamic".into(),
            model: "DT 1990 Pro".into(),
            category: "Over-Ear Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.5,
            bands: vec![
                shelf_low(1, 105.0, 4.0, 0.71),
                pk(2, 200.0, -2.2, 1.1),
                pk(3, 4100.0, 2.5, 2.0),
                pk(4, 8200.0, -6.8, 3.8),
                shelf_high(5, 11000.0, -2.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "ath_m50x".into(),
            brand: "Audio-Technica".into(),
            model: "ATH-M50x".into(),
            category: "Over-Ear Studio".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.2,
            bands: vec![
                shelf_low(1, 90.0, -1.5, 0.71),
                pk(2, 160.0, -3.8, 1.0),
                pk(3, 350.0, 2.4, 1.5),
                pk(4, 4200.0, -3.2, 2.2),
                pk(5, 5800.0, 3.2, 2.5),
                pk(6, 9500.0, -3.5, 3.0),
            ],
        },
        HeadphoneEntry {
            id: "hifiman_sundara".into(),
            brand: "HiFiMAN".into(),
            model: "Sundara (2020)".into(),
            category: "Planar Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -6.0,
            bands: vec![
                shelf_low(1, 105.0, 5.5, 0.71),
                pk(2, 2000.0, 2.4, 1.7),
                pk(3, 5800.0, -2.0, 2.8),
                pk(4, 8400.0, -2.8, 3.2),
            ],
        },
        HeadphoneEntry {
            id: "hifiman_edition_xs".into(),
            brand: "HiFiMAN".into(),
            model: "Edition XS".into(),
            category: "Planar Open".into(),
            target: "Harman 2018".into(),
            preamp_db: -5.8,
            bands: vec![
                shelf_low(1, 105.0, 5.2, 0.71),
                pk(2, 1850.0, 3.4, 1.9),
                pk(3, 4600.0, -1.5, 2.5),
                pk(4, 8200.0, -3.0, 3.2),
            ],
        },
        HeadphoneEntry {
            id: "fiio_ft1".into(),
            brand: "FiiO".into(),
            model: "FT1".into(),
            category: "Over-Ear Closed".into(),
            target: "Harman 2018".into(),
            preamp_db: -2.8,
            bands: vec![
                shelf_low(1, 100.0, -1.5, 0.71),
                pk(2, 165.0, -2.4, 1.2),
                pk(3, 2400.0, 2.2, 1.5),
                pk(4, 6200.0, -2.5, 2.8),
            ],
        },
        HeadphoneEntry {
            id: "hyperx_cloud_2".into(),
            brand: "HyperX".into(),
            model: "Cloud II / Cloud Alpha".into(),
            category: "Gaming Headset".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.0,
            bands: vec![
                shelf_low(1, 95.0, -1.8, 0.71),
                pk(2, 180.0, -3.2, 1.1),
                pk(3, 3900.0, 3.5, 1.8),
                pk(4, 7800.0, -3.8, 3.0),
                shelf_high(5, 11000.0, 1.8, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "steelseries_arctis_nova_pro".into(),
            brand: "SteelSeries".into(),
            model: "Arctis Nova Pro Wireless".into(),
            category: "Gaming Headset".into(),
            target: "Harman 2018".into(),
            preamp_db: -3.8,
            bands: vec![
                shelf_low(1, 105.0, 2.0, 0.71),
                pk(2, 220.0, -2.0, 1.2),
                pk(3, 2900.0, 2.8, 1.6),
                pk(4, 4800.0, -3.0, 2.8),
                shelf_high(5, 10500.0, 1.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "logitech_g_pro_x2".into(),
            brand: "Logitech".into(),
            model: "G PRO X 2 Lightspeed".into(),
            category: "Gaming Headset".into(),
            target: "Harman 2018".into(),
            preamp_db: -4.2,
            bands: vec![
                shelf_low(1, 100.0, -2.0, 0.71),
                pk(2, 210.0, -3.5, 1.0),
                pk(3, 3400.0, 3.8, 1.7),
                pk(4, 6500.0, 2.2, 2.2),
                shelf_high(5, 11000.0, 1.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "razer_blackshark_v2_pro".into(),
            brand: "Razer".into(),
            model: "BlackShark V2 Pro (2023)".into(),
            category: "Gaming Headset".into(),
            target: "Harman 2018".into(),
            preamp_db: -3.5,
            bands: vec![
                shelf_low(1, 105.0, -1.5, 0.71),
                pk(2, 180.0, -3.0, 1.0),
                pk(3, 2600.0, 2.6, 1.5),
                pk(4, 5400.0, -2.5, 2.5),
                shelf_high(5, 10000.0, 2.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "moondrop_blessing_3".into(),
            brand: "Moondrop".into(),
            model: "Blessing 3".into(),
            category: "IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -3.5,
            bands: vec![
                shelf_low(1, 105.0, 3.2, 0.71),
                pk(2, 250.0, 1.0, 1.2),
                pk(3, 3200.0, -1.2, 2.0),
                pk(4, 8200.0, -2.2, 3.0),
            ],
        },
        HeadphoneEntry {
            id: "moondrop_chu_2".into(),
            brand: "Moondrop".into(),
            model: "Chu II".into(),
            category: "IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -2.2,
            bands: vec![
                shelf_low(1, 95.0, 1.0, 0.71),
                pk(2, 220.0, -1.4, 1.3),
                pk(3, 3000.0, 1.5, 1.8),
                pk(4, 8500.0, -2.4, 3.2),
            ],
        },
        HeadphoneEntry {
            id: "truthear_zero_red".into(),
            brand: "Truthear".into(),
            model: "x Crinacle ZERO:RED".into(),
            category: "IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -2.5,
            bands: vec![
                shelf_low(1, 90.0, 2.2, 0.71),
                pk(2, 200.0, -0.8, 1.2),
                pk(3, 3100.0, 1.2, 1.8),
                shelf_high(4, 10500.0, 1.2, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "truthear_hexa".into(),
            brand: "Truthear".into(),
            model: "HEXA".into(),
            category: "IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -3.2,
            bands: vec![
                shelf_low(1, 105.0, 2.8, 0.71),
                pk(2, 220.0, -0.6, 1.1),
                pk(3, 3200.0, 1.0, 1.7),
                pk(4, 9200.0, -1.8, 3.0),
            ],
        },
        HeadphoneEntry {
            id: "simgot_em6l".into(),
            brand: "SIMGOT".into(),
            model: "EM6L".into(),
            category: "IEM".into(),
            target: "Harman IE 2019".into(),
            preamp_db: -2.0,
            bands: vec![
                shelf_low(1, 100.0, 1.2, 0.71),
                pk(2, 230.0, -1.5, 1.2),
                pk(3, 5500.0, -1.8, 2.5),
                shelf_high(4, 11000.0, 1.0, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "koss_ksc75".into(),
            brand: "Koss".into(),
            model: "KSC75 / Porta Pro".into(),
            category: "On-Ear".into(),
            target: "Harman 2018".into(),
            preamp_db: -6.5,
            bands: vec![
                shelf_low(1, 105.0, 6.0, 0.71),
                pk(2, 240.0, -2.5, 1.0),
                pk(3, 4500.0, -2.4, 2.2),
                shelf_high(4, 10000.0, 1.5, 0.71),
            ],
        },
        HeadphoneEntry {
            id: "tronsmart_t6_mini".into(),
            brand: "Tronsmart".into(),
            model: "Element T6 Mini (Portable Speaker)".into(),
            category: "Bluetooth Speaker".into(),
            target: "Balanced Room".into(),
            preamp_db: -3.0,
            bands: vec![
                EqBand {
                    id: 1,
                    enabled: true,
                    filter_type: FilterType::HighPass,
                    freq_hz: 58.0,
                    gain_db: 0.0,
                    q: 0.707,
                    slope: FilterSlope::Db24,
                },
                pk(2, 95.0, 2.5, 1.4),
                pk(3, 320.0, -2.8, 1.2),
                pk(4, 2800.0, 2.2, 1.3),
                shelf_high(5, 9000.0, 2.5, 0.71),
            ],
        },
    ]
}

pub fn search_headphones(query: &str) -> Vec<HeadphoneEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return headphone_catalog();
    }
    headphone_catalog()
        .into_iter()
        .filter(|h| {
            h.brand.to_ascii_lowercase().contains(&q)
                || h.model.to_ascii_lowercase().contains(&q)
                || h.category.to_ascii_lowercase().contains(&q)
        })
        .collect()
}
