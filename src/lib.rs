// ============================================================================
// PANDUAN PETA KODINGAN MODUL 2 — SMART SOIL IOT (PBL PEMROGRAMAN FUNGSIONAL)
// ARSITEKTUR: PURE CORE, IMPERATIVE SHELL (http://localhost:3000)
// ============================================================================
//
// PEMETAAN TUGAS MODUL 2 KE STRUKTUR FOLDER MODULAR `.rs`:
//
// 1. KONEKTIVITAS MQTT/HTTP & MEKANISME RETRY (`src/retry/`):
//    - `src/retry/mod.rs`    -> `should_retry`, `hitung_backoff_ms` (rekursi murni 500->1000->2000ms),
//                               `rencanakan_jadwal_retry`, `parse_mqtt_topic`, `send_with_retry`
//    - `src/server/ingest.rs`-> `POST /api/sensor/data`, `POST /api/sensor/m1-snapshot`, `POST /api/mqtt/publish`
//
// 2. OFFLINE BUFFERING & UPLOAD-ON-RECONNECT OTOMATIS (`src/retry/buffer.rs`, `src/pipeline/`):
//    - `src/retry/buffer.rs` -> `BufferedItem`, `enqueue_after_retry_exhausted`, `take_reconnect_batch` (immutable)
//    - `src/pipeline/mod.rs` -> `flush_offline_buffer_pure` (Higher-Order Function `.fold()`)
//
// 3. PROVISIONING, KONFIGURASI AWAL, & IDENTIFIKASI PERANGKAT (`src/device/`):
//    - `src/device/model.rs`      -> `Device::provision`, `buat_token_perangkat_murni`, `verifikasi_token`
//    - `src/device/registrasi.rs` -> `Registry::registrasi_murni`, `ubah_interval_murni`, `hapus_murni`
//
// 4. PEMETAAN PERANGKAT <-> PENGGUNA & ISOLASI HAK AKSES (`src/user/`, `src/rbac/`):
//    - `src/user/kepemilikan.rs` -> `Kepemilikan::tetapkan_lengkap_murni`, `ubah_pemilik_murni`, `hapus_pemetaan_murni`
//    - `src/rbac/validasi.rs`    -> `otorisasi_aksi_perangkat`, `boleh_lihat_perangkat`, `boleh_lihat_reading`
//
// 5. AUTENTIKASI BACKEND & PENGELOLAAN PERAN PENGGUNA / RBAC (`src/user/`, `src/rbac/`, `src/server/`):
//    - `src/user/model.rs`    -> `verifikasi_login`, `tambah_user_murni`, `ubah_role_murni`, `hapus_user_murni`
//    - `src/rbac/role.rs`     -> `Role::Admin`, `Role::Operator` (Petani), `Role::Viewer` (Read-Only)
//    - `src/rbac/validasi.rs` -> `validasi_akses`, `parse_basic_auth`, `parse_bearer_token`
//    - `src/server/`          -> Modular Axum shell (`auth.rs`, `overview.rs`, `devices.rs`, `users.rs`, `ingest.rs`, `dto.rs`)
//
// 6. KONTROL INTERVAL SAMPLING, ANOMALI EDGE 5 SENSOR, & ADAPTER M1 (`src/anomaly/`, `src/contracts/`):
//    - `src/contracts/mod.rs`        -> `RawReading`, `SoilReading`, `PlotMeta`, `NutrientCategory`, `QualityFlag`, `ReadingSink`
//    - `src/contracts/m1_adapter.rs` -> `M1Snapshot`, `parse_m1_snapshot_json`, `ec_us_cm_to_ms_cm` (µS/cm -> mS/cm), `npk_index_to_pct`
//    - `src/anomaly/classifiers.rs`  -> Klasifikasi 5 sensor gambut (`moisture`, `temperature`, `ph`, `ec`, `npk` 33.3% / 66.6% selaras M1)
//    - `src/anomaly/rules.rs`        -> `evaluate_with_rules` (HOF) & 5 aturan gambut (`STANDARD_PEATLAND_RULES`)
//    - `src/anomaly/mod.rs`          -> `check_interval` (429), `determine_quality`, `should_trigger_buzzer`, `validate_and_transform`
// ============================================================================

pub mod anomaly;
pub mod contracts;
pub mod device;
pub mod m3_forwarder;
pub mod pipeline;
pub mod rbac;
pub mod retry;
pub mod server;
pub mod ui;
pub mod user;
