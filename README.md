# Smart Soil IoT — Modul 2: IoT Communication, Edge Processing, and User Management

Proyek **Pemrograman Fungsional (Rust + Axum)** untuk sistem pemantauan tanah pertanian lahan gambut (*Peatland Agriculture*) yang menghubungkan **Firmware ESP32 / Akuisisi Modul 1 (`M1`)**, **Gateway, Validasi Edge, & RBAC Modul 2 (`M2`)**, dan **Platform & Dashboard UI Modul 3 (`M3`)**.

---

## 1. Struktur Folder Modular (`src/` & `web/`)

Setiap tanggung jawab dipisah ke submodul kecil agar mudah dibaca, dicari, dan diuji:

```text
src/
├── lib.rs                      # Peta modul & arsitektur Pure Core, Imperative Shell
├── main.rs                     # Entry point biner server (memanggil server::run)
├── ui.rs                       # Pemuat aset statis Web UI (web/)
├── contracts/
│   ├── mod.rs                  # Kontrak bersama: RawReading, SoilReading, PlotMeta, NutrientCategory, QualityFlag
│   └── m1_adapter.rs           # Parser JSON snapshot ESP32 M1, konversi EC µS/cm -> mS/cm, & indeks NPK
├── anomaly/
│   ├── mod.rs                  # check_interval (429), determine_quality, should_trigger_buzzer (5V), validate_and_transform
│   ├── classifiers.rs          # Klasifikasi 5 sensor (Moisture, Temp, pH, EC, NPK 33.3%/66.6% selaras M1)
│   ├── rules.rs                # Higher-Order Function evaluate_with_rules & aturan tanah gambut
│   └── tests.rs                # Unit test edge processing & snapshot M1
├── retry/
│   ├── mod.rs                  # Policy retry HTTP/MQTT, rekursi murni hitung_backoff_ms, & parser topik MQTT
│   └── buffer.rs               # Antrean Offline Buffer imutabel & batching reconnect
├── device/
│   ├── mod.rs                  # Re-export modul device
│   ├── model.rs                # Provisioning Device, token devtok-*, & verifikasi_token
│   └── registrasi.rs           # Operasi Registry imutabel (registrasi, ubah interval, hapus)
├── user/
│   ├── mod.rs                  # Re-export modul user & kepemilikan
│   ├── model.rs                # Autentikasi (verifikasi_login) & manajemen user/role imutabel
│   └── kepemilikan.rs          # Pemetaan device_id -> username pemilik & PlotMeta
├── rbac/
│   ├── mod.rs                  # Re-export modul RBAC
│   ├── role.rs                 # Definisi Role (Admin, Operator, Viewer) & Aksi
│   └── validasi.rs             # Matriks RBAC, isolasi data per pemilik, & parser Basic/Bearer Auth
├── pipeline/
│   ├── mod.rs                  # Jantung pemrosesan murni HTTP/MQTT/M1 & flush_offline_buffer_pure (.fold)
│   ├── seed.rs                 # Data seed awal (akun demo, perangkat, & pembacaan awal)
│   └── tests.rs                # Pengujian alur end-to-end Pure Core
└── server/
    ├── mod.rs                  # Router Axum, AppState, & run()
    ├── dto.rs                  # Struct payload request & response JSON
    ├── auth.rs                 # Middleware X-API-Key, verifikasi X-Device-Token, login/logout
    ├── overview.rs             # GET /, /api/v1/overview, & /api/state (terisolasi per role)
    ├── devices.rs              # Endpoint register, interval, pindah pemilik, & hapus perangkat
    ├── users.rs                # Endpoint tambah, ubah role, & hapus pengguna (khusus Admin)
    ├── ingest.rs               # POST /api/sensor/data, /api/sensor/m1-snapshot, /api/mqtt/publish, /api/network/mode
    └── tests.rs                # Integration test handler Axum (RBAC, MQTT, & M1 snapshot)
```

---

## 2. Akun Demo & Hak Akses Berbasis Peran (RBAC)

| Username | Password | Role | Hak Akses di Backend & Web UI |
|---|---|---|---|
| `admin_utama` | `admin123` | **Admin** | Akses penuh: lihat seluruh petak & data, kelola pengguna/peran, *provision* alat & token, ubah pemilik, kontrol jaringan. |
| `petani_budi` | `budi123` | **Operator** | Terisolasi: **hanya** melihat Petak Nanas & perangkat miliknya (`ESP32-GAMBUT-01`), serta **hanya** mengubah interval alatnya sendiri. |
| `petani_siti` | `siti123` | **Operator** | Terisolasi: **hanya** melihat Petak Padi Gambut & perangkat miliknya (`ESP32-GAMBUT-02`), serta **hanya** mengubah interval alatnya sendiri. |
| `peneliti_rina` | `rina123` | **Viewer** | **100% Read-Only**: hanya membaca dashboard, grafik tren, peta status, & peringatan tanpa aksi ubah/hapus apa pun. |

---

## 3. Cara Menjalankan Pengujian & Server

```bash
# 1. Jalankan seluruh Unit & Integration Test + Clippy
cargo test
cargo clippy --all-targets -- -D warnings

# 2. Jalankan Server Axum & buka Web Dashboard di http://localhost:3000
cargo run
```
