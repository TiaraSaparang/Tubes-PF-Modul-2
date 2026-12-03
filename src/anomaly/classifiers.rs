// ============================================================================
// FILE: src/anomaly/classifiers.rs
// STATUS: PURE FUNCTIONS — Klasifikasi 5 Sensor Tanah Gambut (Selaras Modul 1)
// ============================================================================

use super::SensorStatus;
use crate::contracts::NutrientCategory;

// SENSOR 1: KELEMBAPAN TANAH (DFRobot Capacitive Soil Moisture Sensor)
// - Batas Fisik Alat     : 0.0% ..= 100.0%
// - Rentang Ideal Gambut : 30.0% ..= 90.0%
pub fn check_moisture(moisture_pct: f32) -> &'static str {
    match classify_moisture(moisture_pct) {
        SensorStatus::Normal => "NORMAL",
        SensorStatus::Warning | SensorStatus::CriticalAnomaly => "ANOMALY",
    }
}

pub fn classify_moisture(moisture_pct: f32) -> SensorStatus {
    if !moisture_pct.is_finite() || !(0.0..=100.0).contains(&moisture_pct) {
        SensorStatus::CriticalAnomaly
    } else if !(30.0..=90.0).contains(&moisture_pct) {
        SensorStatus::Warning
    } else {
        SensorStatus::Normal
    }
}

// SENSOR 2: SUHU TANAH (DS18B20 Waterproof Probe)
// - Batas Fisik Alat     : -10.0°C ..= 80.0°C
// - Rentang Ideal Gambut : 18.0°C ..= 40.0°C
pub fn check_temperature(temperature_c: f32) -> &'static str {
    match classify_temperature(temperature_c) {
        SensorStatus::Normal => "NORMAL",
        SensorStatus::Warning | SensorStatus::CriticalAnomaly => "ANOMALY",
    }
}

pub fn classify_temperature(temperature_c: f32) -> SensorStatus {
    if !temperature_c.is_finite() || !(-10.0..=80.0).contains(&temperature_c) {
        SensorStatus::CriticalAnomaly
    } else if !(18.0..=40.0).contains(&temperature_c) {
        SensorStatus::Warning
    } else {
        SensorStatus::Normal
    }
}

// SENSOR 3: pH TANAH GAMBUT (Sensor pH Analog + DMS)
// - Batas Fisik Alat     : 0.0 ..= 14.0
// - Rentang Wajar Gambut : 3.0 ..= 7.0
pub fn check_ph(ph: f32) -> &'static str {
    match classify_ph(ph) {
        SensorStatus::Normal => "NORMAL",
        SensorStatus::Warning | SensorStatus::CriticalAnomaly => "ANOMALY",
    }
}

pub fn classify_ph(ph: f32) -> SensorStatus {
    if !ph.is_finite() || !(0.0..=14.0).contains(&ph) {
        SensorStatus::CriticalAnomaly
    } else if !(3.0..=7.0).contains(&ph) {
        SensorStatus::Warning
    } else {
        SensorStatus::Normal
    }
}

// SENSOR 4: DAYA HANTAR LISTRIK / EC (DFRobot Gravity Analog TDS/EC Sensor)
// - Batas Fisik Alat     : 0.0 ..= 20.0 mS/cm
// - Rentang Wajar Gambut : 0.05 ..= 4.0 mS/cm
pub fn check_ec(ec_ms_cm: f32) -> &'static str {
    match classify_ec(ec_ms_cm) {
        SensorStatus::Normal => "NORMAL",
        SensorStatus::Warning | SensorStatus::CriticalAnomaly => "ANOMALY",
    }
}

pub fn classify_ec(ec_ms_cm: f32) -> SensorStatus {
    if !ec_ms_cm.is_finite() || !(0.0..=20.0).contains(&ec_ms_cm) {
        SensorStatus::CriticalAnomaly
    } else if !(0.05..=4.0).contains(&ec_ms_cm) {
        SensorStatus::Warning
    } else {
        SensorStatus::Normal
    }
}

// SENSOR 5: KADAR HARA NPK (Selaras Modul 1 `crates/m1_sensing`: TooLittle, Ideal, TooMuch)
// - Rentang Ideal Gambut : 33.3% ..= 66.6%
// - Di bawah 33.3%      : TooLittle (Defisiensi unsur hara)
// - Di atas 66.6%       : TooMuch (Over-fertilization / salinitas berlebih)
pub fn classify_npk(npk_pct: f32) -> (NutrientCategory, SensorStatus) {
    if !npk_pct.is_finite() || !(0.0..=100.0).contains(&npk_pct) {
        (NutrientCategory::TooLittle, SensorStatus::CriticalAnomaly)
    } else if npk_pct < 33.3 {
        (NutrientCategory::TooLittle, SensorStatus::Warning)
    } else if npk_pct > 66.6 {
        (NutrientCategory::TooMuch, SensorStatus::Warning)
    } else {
        (NutrientCategory::Ideal, SensorStatus::Normal)
    }
}
