// ============================================================================
// FILE: src/anomaly/mod.rs
// STATUS: 100% PURE FUNCTIONS (Fungsi Murni, Imutabel, Tanpa Efek Samping, Bebas I/O)
// ============================================================================

pub mod classifiers;
pub mod rules;
#[cfg(test)]
mod tests;

pub use classifiers::*;
pub use rules::*;

use crate::contracts::{PlotMeta, QualityFlag, RawReading, SoilReading};
use serde::{Deserialize, Serialize};

/// Kategori status hasil pemeriksaan satu parameter sensor di sisi Edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SensorStatus {
    Normal,
    Warning,
    CriticalAnomaly,
}

/// Fungsi murni: Mengecek apakah jeda waktu (current_time - last_time) sudah mencapai interval.
/// Jika belum tercapai, sistem menolak pengiriman dengan HTTP 429 demi hemat baterai & kuota.
pub fn check_interval(current_time: u64, last_time: u64, interval: u64) -> bool {
    current_time.saturating_sub(last_time) >= interval
}

/// Fungsi murni: Menentukan [`QualityFlag`] dari pembacaan 5 sensor tanah gambut.
pub fn determine_quality(raw: &RawReading) -> QualityFlag {
    let statuses = [
        classify_moisture(raw.moisture_raw),
        classify_temperature(raw.temperature_raw),
        classify_ph(raw.ph_raw),
        classify_ec(raw.ec_raw),
        classify_npk(raw.npk_raw).1,
    ];

    if statuses.contains(&SensorStatus::CriticalAnomaly) {
        QualityFlag::Bad
    } else if statuses.contains(&SensorStatus::Warning) {
        QualityFlag::Suspect
    } else {
        QualityFlag::Good
    }
}

/// Pure Predicate Function: Mengembalikan `true` jika `QualityFlag::Bad` (memicu Buzzer 5V).
pub fn should_trigger_buzzer(quality: QualityFlag) -> bool {
    matches!(quality, QualityFlag::Bad)
}

/// Validasi dasar 1: Memastikan identitas `event_id` dan `device_id` tidak kosong.
pub fn validate_identity_fields(raw: &RawReading) -> Result<&RawReading, String> {
    if raw.event_id.trim().is_empty() {
        Err("event_id tidak boleh kosong".to_string())
    } else if raw.device_id.trim().is_empty() {
        Err("device_id tidak boleh kosong".to_string())
    } else {
        Ok(raw)
    }
}

/// Validasi dasar 2: Memastikan seluruh nilai sensor bukan `NaN` atau `Infinity`.
pub fn validate_finite_numbers(raw: &RawReading) -> Result<&RawReading, String> {
    let values = [
        raw.moisture_raw,
        raw.temperature_raw,
        raw.npk_raw,
        raw.ph_raw,
        raw.ec_raw,
    ];
    if values.iter().all(|v| v.is_finite()) {
        Ok(raw)
    } else {
        Err("Nilai sensor mengandung NaN atau Infinity (kabel sensor terputus)".to_string())
    }
}

/// Function Composition (`.and_then` & `.map`):
/// Memvalidasi [`RawReading`] lalu mentransformasikannya menjadi [`SoilReading`] untuk Modul 3.
pub fn validate_and_transform(raw: &RawReading, plot: &PlotMeta) -> Result<SoilReading, String> {
    validate_identity_fields(raw)
        .and_then(validate_finite_numbers)
        .map(|valid_raw| SoilReading {
            device_id: valid_raw.device_id.clone(),
            plot_id: plot.plot_id.clone(),
            ts: valid_raw.ts.clone(),
            moisture_pct: valid_raw.moisture_raw,
            temperature_c: valid_raw.temperature_raw,
            npk_pct: valid_raw.npk_raw,
            npk_category: classify_npk(valid_raw.npk_raw).0,
            ph: valid_raw.ph_raw,
            ec_ms_cm: valid_raw.ec_raw,
            quality: determine_quality(valid_raw),
        })
}
