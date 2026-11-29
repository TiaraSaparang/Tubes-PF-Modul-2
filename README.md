# Smart Soil IoT — Modul 2: IoT Communication, Edge Processing, and User Management (Terpadu dengan Web UI Modul 3)

Proyek **Pemrograman Fungsional (Rust + Axum)** untuk sistem pemantauan tanah pertanian lahan gambut (*Peatland Agriculture*) yang memadukan **Web Dashboard Visualisasi Modul 3 (`web/`)** dengan **Backend Keamanan, Autentikasi/RBAC, Pemetaan Perangkat–Pengguna, Konektivitas MQTT/HTTP, Offline Buffering, & Edge Processing Modul 2**.

---

## 1. Pemenuhan 6 Tugas Utama Modul 2

1. **MQTT/HTTP Connectivity with Retry Logic (`src/retry.rs`, `src/server.rs`):**
   - Mendukung telemetri HTTP (`POST /api/sensor/data`) maupun MQTT (`POST /api/mqtt/publish` dengan topik `smart-soil/v1/{device_id}/telemetry`).
   - Kebijakan retry murni (`should_retry`) dan jeda *exponential backoff* **rekursif murni** (`hitung_backoff_ms`: `500ms -> 1000ms -> 2000ms`).
2. **Offline Buffering & Automatic Reconnection (`src/retry.rs`, `src/pipeline.rs`):**
   - Antrean imutabel `Vec<BufferedItem>` (`enqueue_after_retry_exhausted`, `take_reconnect_batch`) ketika jaringan terputus (*Offline*).
   - Pengiriman otomatis saat koneksi pulih (*upload-on-reconnect*) menggunakan *Higher-Order Function* `.fold()` (`flush_offline_buffer_pure`).
3. **Device Provisioning, Initial Configuration, & Identification (`src/device/`):**
   - Pendaftaran perangkat baru beserta interval awal dan token identifikasi unik `device_token` (`Device::provision`, `buat_token_perangkat_murni`, `Device::verifikasi_token`).
   - Manajemen siklus hidup perangkat imutabel (`registrasi_murni`, `ubah_interval_murni`, `hapus_murni`).
4. **Device–User Ownership Mapping & Access Controls (`src/user/`, `src/rbac/`):**
   - Pemetaan relasi perangkat ke pemilik & metadata petak `PlotMeta` (`tetapkan_lengkap_murni`, `ubah_pemilik_murni`, `hapus_pemetaan_murni`).
   - Isolasi visibilitas data & kontrol di sisi backend (`boleh_lihat_perangkat`, `boleh_lihat_reading`, `otorisasi_aksi_perangkat`) pada `GET /api/v1/overview` dan `GET /api/state`.
5. **Backend Authentication & Role Management (`src/user/model.rs`, `src/rbac/validasi.rs`, `src/server.rs`):**
   - Autentikasi sesi `Bearer` dan `HTTP Basic Authentication` (`verifikasi_login`, `parse_basic_auth`, `parse_bearer_token`).
   - Pengelolaan pengguna & peran oleh Admin (`tambah_user_murni`, `ubah_role_murni`, `hapus_user_murni`).
6. **Sampling Interval Control & Edge Anomaly Detection (`src/anomaly.rs`):**
   - Kontrol laju pengiriman data (`check_interval`, penolakan `HTTP 429` saat terlalu cepat).
   - Evaluasi deklaratif 4 sensor tanah gambut (`Moisture`, `Temperature`, `pH`, `EC`) memakai *Higher-Order Function* `evaluate_with_rules` + alarm fisik `Buzzer 5V` (`should_trigger_buzzer`).

---

## 2. Akun Demo & Hak Akses Berbasis Peran (Satu Web UI Terpadu)

| Username | Password | Role | Hak Akses di Backend & Tampilan Web UI |
|---|---|---|---|
| `admin_utama` | `admin123` | **Admin** | Melihat seluruh petak, grafik, & peringatan; mendaftarkan (*provision*) perangkat baru, mengubah interval, memindahkan pemilik perangkat, menghapus perangkat; mengelola pengguna & peran (`Pengguna & Peran`); serta mengontrol koneksi MQTT/HTTP & *Offline Buffer* (`Gateway IoT`). |
| `petani_budi` | `budi123` | **Operator** | **Hanya** melihat Petak Nanas & perangkat miliknya sendiri (`ESP32-GAMBUT-01`), **hanya** melihat grafik/data/peringatan dari lahannya sendiri, dan **hanya** bisa mengubah interval sampling perangkat miliknya sendiri. |
| `petani_siti` | `siti123` | **Operator** | **Hanya** melihat Petak Padi Gambut & perangkat miliknya sendiri (`ESP32-GAMBUT-02`), **hanya** melihat grafik/data/peringatan dari lahannya sendiri, dan **hanya** bisa mengubah interval sampling perangkat miliknya sendiri. |
| `peneliti_rina` | `rina123` | **Viewer** | **100% Read-Only**: Hanya melihat dashboard visualisasi, grafik tren, peta status, perbandingan, dan riwayat peringatan dari data sensor yang sudah masuk — tanpa tombol/form untuk menambah, mengubah, atau menghapus apa pun. |

---

## 3. Cara Menjalankan Server & Pengujian

```bash
# 1. Jalankan seluruh Unit Test & Pengujian Handler Backend
cargo test

# 2. Jalankan Server Axum & buka Web Dashboard di http://localhost:3000
cargo run
```
