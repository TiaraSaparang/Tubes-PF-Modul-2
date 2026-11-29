// ============================================================================
// PANDUAN PETA KODINGAN MODUL 2 — SMART SOIL IOT (PBL PEMROGRAMAN FUNGSIONAL)
// ARSITEKTUR: PURE CORE, IMPERATIVE SHELL (http://localhost:3000)
// ============================================================================
//
// PEMETAAN 6 TUGAS RESMI MODUL 2 KE FILE KODINGAN `.rs`:
//
// 1. KONEKTIVITAS MQTT/HTTP & MEKANISME RETRY:
//    - src/retry.rs     -> `should_retry`, `hitung_backoff_ms` (rekursi murni 500->1000->2000ms),
//                          `rencanakan_jadwal_retry`, `parse_mqtt_topic`, `send_with_retry`
//    - src/main.rs      -> `POST /api/sensor/data` (HTTP) & `POST /api/mqtt/publish` (MQTT)
//
// 2. OFFLINE BUFFERING & UPLOAD-ON-RECONNECT OTOMATIS:
//    - src/retry.rs     -> `enqueue_after_retry_exhausted`, `take_reconnect_batch` (immutable)
//    - src/pipeline.rs  -> `flush_offline_buffer_pure` (Higher-Order Function `.fold()`)
//
// 3. PROVISIONING, KONFIGURASI AWAL, & IDENTIFIKASI PERANGKAT:
//    - src/device/model.rs      -> `Device::provision`, `buat_token_perangkat_murni`, `verifikasi_token`
//    - src/device/registrasi.rs -> `Registry::registrasi_murni`, `ubah_interval_murni`, `hapus_murni`
//
// 4. PEMETAAN PERANGKAT <-> PENGGUNA & ISOLASI HAK AKSES:
//    - src/user/model.rs    -> `Kepemilikan::tetapkan_lengkap_murni`, `ubah_pemilik_murni`, `hapus_pemetaan_murni`
//    - src/rbac/validasi.rs -> `otorisasi_aksi_perangkat`, `boleh_lihat_perangkat`, `boleh_lihat_reading`
//
// 5. AUTENTIKASI BACKEND & PENGELOLAAN PERAN PENGGUNA (RBAC):
//    - src/user/model.rs    -> `verifikasi_login`, `tambah_user_murni`, `ubah_role_murni`, `hapus_user_murni`
//    - src/rbac/role.rs     -> `Role::Admin`, `Role::Operator` (Petani), `Role::Viewer` (Read-Only)
//    - src/rbac/validasi.rs -> `validasi_akses`, `parse_basic_auth`, `parse_bearer_token`
//
// 6. KONTROL INTERVAL SAMPLING & DETEKSI ANOMALI EDGE (4 SENSOR GAMBUT + BUZZER 5V):
//    - src/anomaly.rs   -> `check_interval`, `evaluate_with_rules` (HOF), `rule_moisture`,
//                          `rule_temperature`, `rule_ph`, `rule_ec`, `determine_quality`,
//                          `should_trigger_buzzer`, `validate_and_transform`
//    - src/contracts.rs -> `RawReading`, `SoilReading`, `PlotMeta`, `QualityFlag`, `ReadingSink`
// ============================================================================

pub mod anomaly;
pub mod contracts;
pub mod device;
pub mod pipeline;
pub mod rbac;
pub mod retry;
pub mod server;
pub mod ui;
pub mod user;
