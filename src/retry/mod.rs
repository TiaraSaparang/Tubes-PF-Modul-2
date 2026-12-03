// ============================================================================
// FILE: src/retry/mod.rs
// STATUS: PURE FUNCTIONS (Retry Policy, Backoff Rekursif Murni & Parser MQTT)
//         + SIDE-EFFECT FUNCTION (`send_with_retry`)
// ============================================================================

pub mod buffer;

pub use buffer::*;

use crate::contracts::RawReading;
use std::time::Duration;

/// Mengecek apakah kode HTTP perlu dicoba ulang:
/// status >= 500 atau timeout (`None`) di-retry; 200/400/401/403/409 tidak di-retry.
pub fn should_retry(status_code: Option<u16>) -> bool {
    match status_code {
        Some(200) | Some(400) | Some(401) | Some(403) | Some(409) => false,
        Some(status) if status >= 500 => true,
        None => true,
        _ => false,
    }
}

/// Pure Recursion: Menghitung jeda waktu tunggu *exponential backoff* (`500ms -> 1000ms -> 2000ms`)
/// dengan memanggil dirinya sendiri tanpa loop mutabel.
pub fn hitung_backoff_ms(attempt: u32, base_ms: u64) -> u64 {
    if attempt <= 1 {
        base_ms
    } else {
        2 * hitung_backoff_ms(attempt - 1, base_ms)
    }
}

/// Fungsi murni (HOF + Rekursi): Menyusun daftar jadwal tunggu retry secara deklaratif.
pub fn rencanakan_jadwal_retry(max_attempts: u32, base_ms: u64) -> Vec<u64> {
    (1..=max_attempts)
        .map(|attempt| hitung_backoff_ms(attempt, base_ms))
        .collect()
}

/// Fungsi murni: Memvalidasi dan mengekstrak `device_id` dari topik MQTT
/// berformat `smart-soil/v1/{device_id}/telemetry`.
pub fn parse_mqtt_topic(topic: &str) -> Result<String, String> {
    let parts: Vec<&str> = topic.trim().split('/').collect();
    match parts.as_slice() {
        ["smart-soil", "v1", device_id, "telemetry"] if !device_id.trim().is_empty() => {
            Ok((*device_id).to_string())
        }
        _ => Err(format!(
            "Format topik MQTT '{}' tidak valid (gunakan: smart-soil/v1/<device_id>/telemetry)",
            topic
        )),
    }
}

/// Side-effect function: Mengirimkan data melalui HTTP POST secara asinkron dengan retry backoff.
pub async fn send_with_retry(
    url: &str,
    api_key: &str,
    data: &RawReading,
    max_attempts: u32,
) -> Result<(), String> {
    let client = reqwest::Client::new();

    for attempt in 1..=max_attempts {
        let result = client
            .post(url)
            .header("X-API-Key", api_key)
            .json(data)
            .send()
            .await;

        match result {
            Ok(response) => {
                let status = response.status().as_u16();
                if !should_retry(Some(status)) {
                    if response.status().is_success() {
                        return Ok(());
                    }
                    return Err(format!("Pengiriman ditolak dengan status HTTP {}", status));
                }
            }
            Err(error) => {
                if attempt == max_attempts {
                    return Err(format!(
                        "Koneksi SIM7000E gagal setelah {} percobaan ({}) -> dialihkan ke Offline Buffer",
                        max_attempts, error
                    ));
                }
            }
        }

        if attempt < max_attempts {
            let wait_ms = hitung_backoff_ms(attempt, 500);
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
    }

    Err("Pengiriman gagal, disimpan ke Offline Buffer".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_retry_policy() {
        assert!(!should_retry(Some(200)));
        assert!(!should_retry(Some(400)));
        assert!(!should_retry(Some(401)));
        assert!(!should_retry(Some(409)));
        assert!(should_retry(Some(500)));
        assert!(should_retry(Some(503)));
        assert!(should_retry(None));
    }

    #[test]
    fn test_recursive_backoff_and_mqtt_topic() {
        assert_eq!(hitung_backoff_ms(1, 500), 500);
        assert_eq!(hitung_backoff_ms(2, 500), 1000);
        assert_eq!(hitung_backoff_ms(3, 500), 2000);
        assert_eq!(hitung_backoff_ms(4, 500), 4000);
        assert_eq!(rencanakan_jadwal_retry(3, 500), vec![500, 1000, 2000]);

        assert_eq!(
            parse_mqtt_topic("smart-soil/v1/ESP32-GAMBUT-01/telemetry").unwrap(),
            "ESP32-GAMBUT-01"
        );
        assert!(parse_mqtt_topic("topik/salah").is_err());
    }
}
