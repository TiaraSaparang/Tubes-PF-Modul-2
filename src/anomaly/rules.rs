// ============================================================================
// FILE: src/anomaly/rules.rs
// STATUS: PURE HIGHER-ORDER FUNCTIONS — Aturan Deteksi Anomali 5 Sensor Gambut
// ============================================================================

use super::SensorStatus;
use super::classifiers::{
    classify_ec, classify_moisture, classify_npk, classify_ph, classify_temperature,
};
use crate::contracts::RawReading;

/// Tipe penunjuk fungsi aturan anomali (Higher-Order Function Callback)
pub type RuleFn = fn(&RawReading) -> Option<String>;

/// Higher-Order Function: Mengevaluasi daftar fungsi aturan memakai `.iter().filter_map(...)`.
pub fn evaluate_with_rules(raw: &RawReading, rules: &[RuleFn]) -> Vec<String> {
    rules.iter().filter_map(|rule_fn| rule_fn(raw)).collect()
}

pub fn rule_moisture(raw: &RawReading) -> Option<String> {
    match classify_moisture(raw.moisture_raw) {
        SensorStatus::Normal => None,
        SensorStatus::Warning => Some(format!(
            "Anomali Kelembapan Gambut: {:.1}% di luar rentang ideal (30-90%)",
            raw.moisture_raw
        )),
        SensorStatus::CriticalAnomaly => Some(format!(
            "KRITIS Sensor Moisture (DFRobot/ADS1115): nilai {:.1}% tidak valid / indikasi kabel putus!",
            raw.moisture_raw
        )),
    }
}

pub fn rule_temperature(raw: &RawReading) -> Option<String> {
    match classify_temperature(raw.temperature_raw) {
        SensorStatus::Normal => None,
        SensorStatus::Warning => Some(format!(
            "Anomali Suhu Tanah: {:.1}°C di luar rentang normal gambut (18-40°C)",
            raw.temperature_raw
        )),
        SensorStatus::CriticalAnomaly => Some(format!(
            "KRITIS Sensor Suhu (DS18B20): nilai {:.1}°C di luar batas fisik (-10..80°C)!",
            raw.temperature_raw
        )),
    }
}

pub fn rule_ph(raw: &RawReading) -> Option<String> {
    match classify_ph(raw.ph_raw) {
        SensorStatus::Normal => None,
        SensorStatus::Warning => Some(format!(
            "Anomali pH Gambut: {:.2} di luar rentang wajar (3.0-7.0)",
            raw.ph_raw
        )),
        SensorStatus::CriticalAnomaly => Some(format!(
            "KRITIS Sensor pH (+DMS): nilai {:.2} di luar skala pH (0-14)!",
            raw.ph_raw
        )),
    }
}

pub fn rule_ec(raw: &RawReading) -> Option<String> {
    match classify_ec(raw.ec_raw) {
        SensorStatus::Normal => None,
        SensorStatus::Warning => Some(format!(
            "Anomali EC Tanah: {:.2} mS/cm di luar rentang wajar gambut (0.05-4.0 mS/cm)",
            raw.ec_raw
        )),
        SensorStatus::CriticalAnomaly => Some(format!(
            "KRITIS Sensor EC (DFRobot): nilai {:.2} mS/cm di luar batas fisik (0-20 mS/cm)!",
            raw.ec_raw
        )),
    }
}

pub fn rule_npk(raw: &RawReading) -> Option<String> {
    let (category, status) = classify_npk(raw.npk_raw);
    match status {
        SensorStatus::Normal => None,
        SensorStatus::Warning => Some(format!(
            "Peringatan NPK Tanah: {:.1}% ({:?}) di luar ambang ideal Modul 1 (33.3-66.6%)",
            raw.npk_raw, category
        )),
        SensorStatus::CriticalAnomaly => Some(format!(
            "KRITIS Sensor NPK: nilai {:.1}% tidak valid / di luar rentang (0-100%)!",
            raw.npk_raw
        )),
    }
}

pub const STANDARD_PEATLAND_RULES: [RuleFn; 5] =
    [rule_moisture, rule_temperature, rule_ph, rule_ec, rule_npk];

/// Menjalankan evaluasi seluruh aturan anomali 5 sensor secara deklaratif.
pub fn check_anomaly(raw: &RawReading) -> Vec<String> {
    evaluate_with_rules(raw, &STANDARD_PEATLAND_RULES)
}
