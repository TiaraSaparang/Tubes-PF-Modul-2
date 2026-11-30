// ============================================================================
// FILE: src/main.rs
// STATUS: IMPERATIVE / SIDE-EFFECT SHELL (Axum HTTP Server, Session Auth, Mutex State)
// ARSITEKTUR: "Pure Core, Imperative Shell" (Pemrograman Fungsional Rust)
// ============================================================================
//
// PEMBAGIAN TUGAS FILE INI:
// - PURE CORE (Modul lain): Seluruh logika bisnis â€” autentikasi `verifikasi_login`,
//   parser `Basic`/`Bearer`, matriks RBAC & isolasi data pemilik, provisioning alat,
//   kontrol interval, aturan anomali 4 sensor gambut, rekursi backoff retry, hingga
//   upload-on-reconnect `.fold()` â€” 100% murni tanpa efek samping.
// - SIDE-EFFECT SHELL (`main.rs` ini): Menyajikan satu Web UI terpadu (UI Modul 3 Lisa
//   + Login & kontrol RBAC Modul 2), memverifikasi sesi/kredensial di backend,
//   memfilter data `/api/v1/overview` & `/api/state` per peran, serta menangani
//   telemetri HTTP/MQTT dan `Mutex<GatewaySnapshot>`.
// ============================================================================

use axum::{
    extract::{Json, Query, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    contracts::{M3IngestEnvelope, PlotMeta, QualityFlag, RawReading, SoilReading},
    device::Device,
    pipeline::{
        flush_offline_buffer_pure, process_sensor_event_with_protocol_pure, GatewaySnapshot,
        PipelineOutcome,
    },
    rbac::{
        boleh_lihat_perangkat, boleh_lihat_reading, otorisasi_aksi_perangkat, parse_basic_auth,
        parse_bearer_token, validasi_akses, verify_api_key, Aksi, Role,
    },
    retry::{parse_mqtt_topic, BufferedItem},
    ui::{DASHBOARD_CSS, DASHBOARD_HTML, DASHBOARD_JS},
    user::{
        hapus_user_murni, sinkron_perangkat_user_murni, tambah_user_murni, ubah_role_murni,
        verifikasi_login, User,
    },
};

#[derive(Clone)]
pub struct AppState {
    pub api_key: String,
    pub snapshot: Arc<Mutex<GatewaySnapshot>>,
    pub sessions: Arc<Mutex<HashMap<String, String>>>,
    pub session_counter: Arc<Mutex<u64>>,
}

impl AppState {
    pub fn new_default() -> Self {
        Self {
            api_key: "TubesPF-demo-key".to_string(),
            snapshot: Arc::new(Mutex::new(GatewaySnapshot::initial_seed_with_readings())),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            session_counter: Arc::new(Mutex::new(1)),
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ApiResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct LoginResponse {
    pub success: bool,
    pub message: String,
    pub token: Option<String>,
    pub user: Option<User>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct DeviceView {
    pub id: String,
    pub nama: String,
    pub tipe: String,
    pub sampling_interval_sec: u64,
    pub owner: Option<String>,
    pub plot: Option<PlotMeta>,
    pub device_token: Option<String>,
    pub last_timestamp_sec: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct StateView {
    pub current_user: User,
    pub network_online: bool,
    pub devices: Vec<DeviceView>,
    pub offline_buffer: Vec<BufferedItem>,
    pub m3_sink_records: Vec<M3IngestEnvelope>,
    pub users: Vec<User>,
}

#[derive(Deserialize)]
pub struct OverviewQuery {
    pub hours: Option<i64>,
    pub slots: Option<usize>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ParamSeriesView {
    pub moisture: Vec<Option<f32>>,
    pub temperature: Vec<Option<f32>>,
    pub ph: Vec<Option<f32>>,
    pub ec: Vec<Option<f32>>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct HealthView {
    pub status: String,
    pub last_seen: Option<String>,
    pub sample_count: usize,
    pub unusable_ratio: f32,
    pub suspect_ratio: f32,
    pub gap_count: usize,
    pub score: f32,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PlotOverviewView {
    pub plot: PlotMeta,
    pub latest: Option<SoilReading>,
    pub series: ParamSeriesView,
    pub health: HealthView,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ProvenanceView {
    pub source: String,
    pub version: String,
    pub method: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AlertView {
    pub plot_id: String,
    pub ts: String,
    pub level: String,
    pub message: String,
    pub provenance: ProvenanceView,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct OverviewResponse {
    pub hours: i64,
    pub slots: usize,
    pub generated_at: String,
    pub plots: Vec<PlotOverviewView>,
    pub alerts: Vec<AlertView>,
}

#[derive(Deserialize)]
pub struct NetworkModePayload {
    pub online: bool,
}

#[derive(Deserialize)]
pub struct MqttPublishPayload {
    pub topic: String,
    pub payload: RawReading,
}

#[derive(Deserialize)]
pub struct UpdateIntervalPayload {
    pub device_id: String,
    pub interval_sec: u64,
}

#[derive(Deserialize)]
pub struct RegisterDevicePayload {
    pub device_id: String,
    pub nama: String,
    pub tipe: String,
    pub initial_interval_sec: Option<u64>,
    pub owner_username: String,
    pub plot_meta: PlotMeta,
}

#[derive(Deserialize)]
pub struct UpdateOwnerPayload {
    pub device_id: String,
    pub new_owner_username: String,
}

#[derive(Deserialize)]
pub struct DeleteDevicePayload {
    pub device_id: String,
}

#[derive(Deserialize)]
pub struct AddUserPayload {
    pub username: String,
    pub password: String,
    pub role: String,
}

#[derive(Deserialize)]
pub struct UpdateUserRolePayload {
    pub username: String,
    pub new_role: String,
}

#[derive(Deserialize)]
pub struct DeleteUserPayload {
    pub username: String,
}

// ============================================================================
// HELPER WAKTU ISO-8601 RINGAN (TANPA DEPENDENSI EKSTERNAL TAMBAHAN)
// ============================================================================
fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    unix_secs_to_iso8601(secs)
}

fn unix_secs_to_iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Algoritma sipil Howard Hinnant untuk konversi hari sejak 1970-01-01 ke (Y, M, D)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

// ============================================================================
// FUNGSI MURNI PENYUSUN DATA OVERVIEW DASHBOARD (KOMPATIBEL 100% DENGAN UI LISA)
// Sekaligus menerapkan isolasi data RBAC (`boleh_lihat_perangkat` & `boleh_lihat_reading`).
// ============================================================================
fn build_series_slots(values: &[f32], slots: usize) -> Vec<Option<f32>> {
    let n = slots.max(2);
    if values.is_empty() {
        return vec![None; n];
    }
    let slice = if values.len() > n {
        &values[values.len() - n..]
    } else {
        values
    };
    let start_idx = n - slice.len();
    (0..n)
        .map(|i| {
            if i >= start_idx {
                Some(slice[i - start_idx])
            } else {
                None
            }
        })
        .collect()
}

fn build_overview_pure(
    snap: &GatewaySnapshot,
    user: &User,
    hours: i64,
    slots: usize,
    generated_at: String,
) -> OverviewResponse {
    let visible_devices: Vec<Device> = snap
        .registry
        .daftar_semua()
        .into_iter()
        .filter(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .collect();

    let visible_records: Vec<&M3IngestEnvelope> = snap
        .m3_sink_records
        .iter()
        .filter(|env| boleh_lihat_reading(&user.role, &user.username, &env.owner_username))
        .collect();

    let plots: Vec<PlotOverviewView> = visible_devices
        .iter()
        .filter_map(|dev| {
            let meta = snap.kepemilikan.plot_of(&dev.id)?.clone();
            let plot_records: Vec<&M3IngestEnvelope> = visible_records
                .iter()
                .copied()
                .filter(|env| env.plot_meta.plot_id == meta.plot_id)
                .collect();

            let usable: Vec<&SoilReading> = plot_records
                .iter()
                .map(|env| &env.reading)
                .filter(|r| r.is_usable())
                .collect();

            let moist_vals: Vec<f32> = usable.iter().map(|r| r.moisture_pct).collect();
            let temp_vals: Vec<f32> = usable.iter().map(|r| r.temperature_c).collect();
            let ph_vals: Vec<f32> = usable.iter().map(|r| r.ph).collect();
            let ec_vals: Vec<f32> = usable.iter().map(|r| r.ec_ms_cm).collect();

            let sample_count = plot_records.len();
            let unusable_count = plot_records
                .iter()
                .filter(|env| !env.reading.is_usable())
                .count();
            let suspect_count = plot_records
                .iter()
                .filter(|env| env.reading.quality == QualityFlag::Suspect)
                .count();

            let (status, availability) = if sample_count == 0 {
                ("no_data".to_string(), 0.0_f32)
            } else if !snap.network_online {
                ("offline".to_string(), 0.25_f32)
            } else {
                ("online".to_string(), 1.0_f32)
            };

            let unusable_ratio = if sample_count > 0 {
                unusable_count as f32 / sample_count as f32
            } else {
                0.0
            };
            let suspect_ratio = if sample_count > 0 {
                suspect_count as f32 / sample_count as f32
            } else {
                0.0
            };
            let quality_score = (1.0 - unusable_ratio - 0.5 * suspect_ratio).clamp(0.0, 1.0);
            let last_seen = plot_records.last().map(|env| env.reading.ts.clone());
            let latest = usable.last().map(|r| (*r).clone());

            Some(PlotOverviewView {
                plot: meta,
                latest,
                series: ParamSeriesView {
                    moisture: build_series_slots(&moist_vals, slots),
                    temperature: build_series_slots(&temp_vals, slots),
                    ph: build_series_slots(&ph_vals, slots),
                    ec: build_series_slots(&ec_vals, slots),
                },
                health: HealthView {
                    status,
                    last_seen,
                    sample_count,
                    unusable_ratio,
                    suspect_ratio,
                    gap_count: 0,
                    score: if sample_count == 0 {
                        0.0
                    } else {
                        quality_score * availability
                    },
                },
            })
        })
        .collect();

    let mut alerts: Vec<AlertView> = visible_records
        .iter()
        .rev()
        .filter_map(|env| {
            if env.buzzer_alarm_active || env.reading.quality == QualityFlag::Bad {
                let detail = if env.anomalies.is_empty() {
                    "Sensor di luar batas fisik (indikasi kabel putus)".to_string()
                } else {
                    env.anomalies.join("; ")
                };
                Some(AlertView {
                    plot_id: env.plot_meta.plot_id.clone(),
                    ts: env.reading.ts.clone(),
                    level: "critical".to_string(),
                    message: format!("Alarm Buzzer 5V Aktif ({}): {}", env.reading.device_id, detail),
                    provenance: ProvenanceView {
                        source: "m2.edge_gateway".to_string(),
                        version: "0.2.0".to_string(),
                        method: "pure_edge_anomaly_rules".to_string(),
                    },
                })
            } else if env.reading.quality == QualityFlag::Suspect || !env.anomalies.is_empty() {
                let detail = if env.anomalies.is_empty() {
                    "Kondisi tanah gambut mendekati batas ekstrem".to_string()
                } else {
                    env.anomalies.join("; ")
                };
                Some(AlertView {
                    plot_id: env.plot_meta.plot_id.clone(),
                    ts: env.reading.ts.clone(),
                    level: "warning".to_string(),
                    message: format!("Deteksi Anomali Edge ({}): {}", env.reading.device_id, detail),
                    provenance: ProvenanceView {
                        source: "m2.edge_gateway".to_string(),
                        version: "0.2.0".to_string(),
                        method: "pure_edge_anomaly_rules".to_string(),
                    },
                })
            } else {
                None
            }
        })
        .collect();

    // Tambahkan satu catatan info sinkronisasi awal per petak agar tabel riwayat informatif
    for p in &plots {
        if let Some(last) = &p.latest {
            alerts.push(AlertView {
                plot_id: p.plot.plot_id.clone(),
                ts: last.ts.clone(),
                level: "info".to_string(),
                message: format!(
                    "Sinkronisasi gateway aktif untuk {} (kualitas: {:?})",
                    last.device_id, last.quality
                ),
                provenance: ProvenanceView {
                    source: "m2.gateway".to_string(),
                    version: "0.2.0".to_string(),
                    method: "device_identification".to_string(),
                },
            });
        }
    }

    OverviewResponse {
        hours,
        slots,
        generated_at,
        plots,
        alerts,
    }
}

// ============================================================================
// HELPER AUTENTIKASI PENGGUNA DI BACKEND (SESSION BEARER & HTTP BASIC AUTH)
// Tidak pernah mempercayai `username` atau `role` dari body JSON klien!
// ============================================================================
fn authenticate_user_headers(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<User, (StatusCode, Json<ApiResponse>)> {
    let auth_str = headers
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: "Autentikasi diperlukan: silakan login terlebih dahulu".to_string(),
                }),
            )
        })?;

    if let Some(token) = parse_bearer_token(auth_str) {
        let maybe_username = state
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(token).cloned());

        if let Some(username) = maybe_username {
            let guard = state.snapshot.lock().unwrap();
            if let Some(user) = guard.users.iter().find(|u| u.username == username) {
                return Ok(user.clone());
            }
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: "Sesi login tidak valid atau telah berakhir".to_string(),
            }),
        ));
    }

    if let Some((username, password)) = parse_basic_auth(auth_str) {
        let guard = state.snapshot.lock().unwrap();
        return match verifikasi_login(&guard.users, &username, &password) {
            Ok(user) => Ok(user.clone()),
            Err(msg) => Err((
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: msg,
                }),
            )),
        };
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(ApiResponse {
            success: false,
            message: "Format header Authorization tidak dikenali (gunakan Bearer atau Basic)"
                .to_string(),
        }),
    ))
}

// ============================================================================
// MIDDLEWARE KEAMANAN PERANGKAT / EDGE GATEWAY (`X-API-Key`)
// ============================================================================
async fn authenticate_gateway_key(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let provided_key = request
        .headers()
        .get("X-API-Key")
        .and_then(|value| value.to_str().ok());

    match verify_api_key(provided_key, &state.api_key) {
        Ok(()) => next.run(request).await,
        Err(msg) => (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: msg,
            }),
        )
            .into_response(),
    }
}

fn verify_device_token_header(
    headers: &HeaderMap,
    snap: &GatewaySnapshot,
    device_id: &str,
) -> Result<(), (StatusCode, Json<ApiResponse>)> {
    if let Some(provided_token) = headers
        .get("X-Device-Token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        && let Some(device) = snap.registry.cari(device_id)
        && !device.verifikasi_token(provided_token)
    {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Token identifikasi perangkat '{}' tidak valid (Device Identification ditolak)",
                    device_id
                ),
            }),
        ));
    }
    Ok(())
}

// ============================================================================
// HANDLER ASET WEB UI TERPADU (`GET /`, `/style.css`, `/script.js`)
// ============================================================================
async fn dashboard_handler() -> Html<&'static str> {
    Html(DASHBOARD_HTML)
}

async fn style_css_handler() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        DASHBOARD_CSS,
    )
}

async fn script_js_handler() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        DASHBOARD_JS,
    )
}

// ============================================================================
// HANDLER AUTENTIKASI LOGIN & LOGOUT BACKEND (`POST /api/auth/login`, `/logout`)
// ============================================================================
async fn login_handler(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> impl IntoResponse {
    let verified_user = {
        let guard = state.snapshot.lock().unwrap();
        verifikasi_login(&guard.users, &payload.username, &payload.password).cloned()
    };

    match verified_user {
        Ok(user) => {
            let mut counter = state.session_counter.lock().unwrap();
            let token = format!("sess-{}-{}", *counter, user.username);
            *counter += 1;

            state
                .sessions
                .lock()
                .unwrap()
                .insert(token.clone(), user.username.clone());

            (
                StatusCode::OK,
                Json(LoginResponse {
                    success: true,
                    message: format!(
                        "Autentikasi berhasil sebagai '{}' ({:?})",
                        user.username, user.role
                    ),
                    token: Some(token),
                    user: Some(user),
                }),
            )
        }
        Err(err_msg) => (
            StatusCode::UNAUTHORIZED,
            Json(LoginResponse {
                success: false,
                message: err_msg,
                token: None,
                user: None,
            }),
        ),
    }
}

async fn logout_handler(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(auth_str) = headers.get("Authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = parse_bearer_token(auth_str)
    {
        state.sessions.lock().unwrap().remove(token);
    }
    Json(ApiResponse {
        success: true,
        message: "Sesi berhasil diakhiri dari server".to_string(),
    })
}

// ============================================================================
// HANDLER OVERVIEW DASHBOARD TERISOLASI PER ROLE (`GET /api/v1/overview`)
// Memasok data untuk UI Dashboard Lisa sekaligus menerapkan isolasi RBAC Modul 2.
// ============================================================================
async fn get_overview_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OverviewQuery>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let hours = q.hours.unwrap_or(24).clamp(1, 24 * 90);
    let slots = q.slots.unwrap_or(24).clamp(2, 240);
    let snap = state.snapshot.lock().unwrap().clone();
    let overview = build_overview_pure(&snap, &user, hours, slots, utc_now_iso8601());
    Json(overview).into_response()
}

// ============================================================================
// HANDLER STATE MODUL 2 TERISOLASI PER ROLE & PEMILIK (`GET /api/state`)
// ============================================================================
async fn get_state_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();

    let devices: Vec<DeviceView> = snap
        .registry
        .daftar_semua()
        .into_iter()
        .filter(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .map(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).cloned();
            let plot = snap.kepemilikan.plot_of(&d.id).cloned();
            let last_timestamp_sec = snap.last_sampling_time.get(&d.id).copied();
            let device_token = match user.role {
                Role::Admin | Role::Operator => Some(d.device_token),
                Role::Viewer => None,
            };
            DeviceView {
                id: d.id,
                nama: d.nama,
                tipe: d.tipe,
                sampling_interval_sec: d.sampling_interval_sec,
                owner,
                plot,
                device_token,
                last_timestamp_sec,
            }
        })
        .collect();

    let m3_sink_records: Vec<M3IngestEnvelope> = snap
        .m3_sink_records
        .into_iter()
        .filter(|env| boleh_lihat_reading(&user.role, &user.username, &env.owner_username))
        .collect();

    let offline_buffer: Vec<BufferedItem> = match user.role {
        Role::Admin => snap.offline_buffer,
        Role::Operator => snap
            .offline_buffer
            .into_iter()
            .filter(|item| {
                snap.kepemilikan
                    .pemilik(&item.raw.device_id)
                    .map(String::as_str)
                    == Some(user.username.as_str())
            })
            .collect(),
        Role::Viewer => Vec::new(),
    };

    let users: Vec<User> = if user.role == Role::Admin {
        snap.users
    } else {
        Vec::new()
    };

    Json(StateView {
        current_user: user,
        network_online: snap.network_online,
        devices,
        offline_buffer,
        m3_sink_records,
        users,
    })
    .into_response()
}

// ============================================================================
// HANDLER KONTROL INTERVAL, PROVISIONING, PEMILIK & HAPUS PERANGKAT
// ============================================================================
async fn update_interval_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateIntervalPayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let mut guard = state.snapshot.lock().unwrap();

    if let Err(err_msg) = otorisasi_aksi_perangkat(
        &user.username,
        &user.role,
        &Aksi::Kontrol,
        &payload.device_id,
        &guard.kepemilikan,
    ) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: err_msg,
            }),
        )
            .into_response();
    }

    match guard
        .registry
        .ubah_interval_murni(&payload.device_id, payload.interval_sec)
    {
        Ok(next_reg) => {
            *guard = GatewaySnapshot {
                registry: next_reg,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Interval sampling '{}' berhasil diubah menjadi {} detik oleh '{}'",
                        payload.device_id, payload.interval_sec, user.username
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

async fn register_device_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RegisterDevicePayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Registrasi) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat mendaftarkan perangkat baru"
                    .to_string(),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    let owner_clean = payload.owner_username.trim();
    if !guard.users.iter().any(|u| u.username == owner_clean) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Pengguna pemilik '{}' belum terdaftar di sistem",
                    owner_clean
                ),
            }),
        )
            .into_response();
    }

    let init_interval = payload.initial_interval_sec.unwrap_or(60);
    let provisioned = match Device::provision(
        &payload.device_id,
        &payload.nama,
        &payload.tipe,
        init_interval,
    ) {
        Ok(d) => d,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: e,
                }),
            )
                .into_response();
        }
    };

    let dev_token = provisioned.device_token.clone();
    match guard.registry.registrasi_murni(provisioned) {
        Ok(next_reg) => {
            let next_kep = guard.kepemilikan.tetapkan_lengkap_murni(
                payload.device_id.trim(),
                owner_clean,
                payload.plot_meta.clone(),
            );
            let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
            *guard = GatewaySnapshot {
                registry: next_reg,
                kepemilikan: next_kep,
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::CREATED,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Perangkat '{}' berhasil di-provision (Token: {}, Interval: {}s) untuk pemilik '{}'",
                        payload.device_id.trim(),
                        dev_token,
                        init_interval,
                        owner_clean
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

async fn update_device_owner_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateOwnerPayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Registrasi) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang berhak mengubah kepemilikan perangkat"
                    .to_string(),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    let new_owner = payload.new_owner_username.trim();
    if !guard.users.iter().any(|u| u.username == new_owner) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!("Pengguna '{}' tidak ditemukan", new_owner),
            }),
        )
            .into_response();
    }

    match guard
        .kepemilikan
        .ubah_pemilik_murni(&payload.device_id, new_owner)
    {
        Ok(next_kep) => {
            let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
            *guard = GatewaySnapshot {
                kepemilikan: next_kep,
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Kepemilikan perangkat '{}' berhasil dipindahkan ke '{}'",
                        payload.device_id, new_owner
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

async fn delete_device_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<DeleteDevicePayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::Hapus) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang berhak menghapus perangkat".to_string(),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    match guard.registry.hapus_murni(&payload.device_id) {
        Ok(next_reg) => {
            let next_kep = guard.kepemilikan.hapus_pemetaan_murni(&payload.device_id);
            let next_users = sinkron_perangkat_user_murni(&guard.users, &next_kep);
            *guard = GatewaySnapshot {
                registry: next_reg,
                kepemilikan: next_kep,
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Perangkat '{}' berhasil dihapus dari sistem",
                        payload.device_id
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

// ============================================================================
// HANDLER PENGELOLAAN PENGGUNA & PERAN / ROLE MANAGEMENT (KHUSUS ADMIN)
// ============================================================================
async fn add_user_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<AddUserPayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat mengelola pengguna".to_string(),
            }),
        )
            .into_response();
    }

    let role = match Role::from_str_role(&payload.role) {
        Some(r) => r,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: "Peran tidak valid (pilih Admin, Operator, atau Viewer)".to_string(),
                }),
            )
                .into_response();
        }
    };

    let mut guard = state.snapshot.lock().unwrap();
    match tambah_user_murni(
        &guard.users,
        &payload.username,
        &payload.password,
        role.clone(),
    ) {
        Ok(added_users) => {
            let synced_users = sinkron_perangkat_user_murni(&added_users, &guard.kepemilikan);
            *guard = GatewaySnapshot {
                users: synced_users,
                ..guard.clone()
            };
            (
                StatusCode::CREATED,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Pengguna '{}' berhasil ditambahkan dengan peran {:?}",
                        payload.username.trim(),
                        role
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

async fn update_user_role_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateUserRolePayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat mengubah peran pengguna"
                    .to_string(),
            }),
        )
            .into_response();
    }

    let new_role = match Role::from_str_role(&payload.new_role) {
        Some(r) => r,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: "Peran baru tidak valid (pilih Admin, Operator, atau Viewer)"
                        .to_string(),
                }),
            )
                .into_response();
        }
    };

    let mut guard = state.snapshot.lock().unwrap();
    match ubah_role_murni(&guard.users, payload.username.trim(), new_role.clone()) {
        Ok(next_users) => {
            *guard = GatewaySnapshot {
                users: next_users,
                ..guard.clone()
            };
            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!(
                        "Peran pengguna '{}' berhasil diubah menjadi {:?}",
                        payload.username.trim(),
                        new_role
                    ),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

async fn delete_user_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<DeleteUserPayload>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    if !validasi_akses(&user.role, &Aksi::KelolaUser) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: "Akses ditolak: Hanya Admin yang dapat menghapus pengguna".to_string(),
            }),
        )
            .into_response();
    }

    let target = payload.username.trim();
    let mut guard = state.snapshot.lock().unwrap();

    let owned_devices = guard.kepemilikan.perangkat_milik(target);
    if !owned_devices.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Pengguna '{}' masih memiliki perangkat aktif ({}). Pindahkan pemilik atau hapus perangkat terlebih dahulu.",
                    target,
                    owned_devices.join(", ")
                ),
            }),
        )
            .into_response();
    }

    match hapus_user_murni(&guard.users, target) {
        Ok(next_users) => {
            *guard = GatewaySnapshot {
                users: next_users,
                ..guard.clone()
            };
            drop(guard);

            state
                .sessions
                .lock()
                .unwrap()
                .retain(|_, u_name| u_name != target);

            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    message: format!("Pengguna '{}' berhasil dihapus", target),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: e,
            }),
        )
            .into_response(),
    }
}

// ============================================================================
// HANDLER TELEMETRI EDGE HTTP & MQTT + MODE JARINGAN OFFLINE/ONLINE
// ============================================================================
fn map_pipeline_outcome_response(outcome: PipelineOutcome) -> Response {
    match outcome {
        PipelineOutcome::ForwardedToM3 { message, .. } => (
            StatusCode::OK,
            Json(ApiResponse {
                success: true,
                message,
            }),
        )
            .into_response(),
        PipelineOutcome::BufferedOffline { message, .. } => (
            StatusCode::ACCEPTED,
            Json(ApiResponse {
                success: true,
                message,
            }),
        )
            .into_response(),
        PipelineOutcome::Rejected { code, reason } => {
            let status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST);
            (
                status,
                Json(ApiResponse {
                    success: false,
                    message: reason,
                }),
            )
                .into_response()
        }
    }
}

async fn sensor_http_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RawReading>,
) -> Response {
    let mut guard = state.snapshot.lock().unwrap();
    if let Err(err_resp) = verify_device_token_header(&headers, &guard, &payload.device_id) {
        return err_resp.into_response();
    }

    let (next_snapshot, outcome) =
        process_sensor_event_with_protocol_pure(&guard, payload, "HTTP");
    *guard = next_snapshot;
    map_pipeline_outcome_response(outcome)
}

async fn sensor_mqtt_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(msg): Json<MqttPublishPayload>,
) -> Response {
    let topic_dev_id = match parse_mqtt_topic(&msg.topic) {
        Ok(id) => id,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: e,
                }),
            )
                .into_response();
        }
    };

    if topic_dev_id != msg.payload.device_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Identitas perangkat pada topik MQTT ('{}') tidak cocok dengan payload ('{}')",
                    topic_dev_id, msg.payload.device_id
                ),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    if let Err(err_resp) = verify_device_token_header(&headers, &guard, &msg.payload.device_id) {
        return err_resp.into_response();
    }

    let (next_snapshot, outcome) =
        process_sensor_event_with_protocol_pure(&guard, msg.payload, "MQTT");
    *guard = next_snapshot;
    map_pipeline_outcome_response(outcome)
}

async fn network_mode_handler(
    State(state): State<AppState>,
    Json(payload): Json<NetworkModePayload>,
) -> impl IntoResponse {
    let mut guard = state.snapshot.lock().unwrap();

    if payload.online {
        let buffered_len = guard.offline_buffer.len();
        let (next_snap, outcomes) = flush_offline_buffer_pure(&guard);
        *guard = next_snap;
        let success_count = outcomes
            .iter()
            .filter(|o| matches!(o, PipelineOutcome::ForwardedToM3 { .. }))
            .count();

        (
            StatusCode::OK,
            Json(ApiResponse {
                success: true,
                message: format!(
                    "Koneksi kembali ONLINE: {} dari {} antrean Offline Buffer otomatis di-upload ke Modul 3",
                    success_count, buffered_len
                ),
            }),
        )
    } else {
        *guard = GatewaySnapshot {
            network_online: false,
            ..guard.clone()
        };
        (
            StatusCode::OK,
            Json(ApiResponse {
                success: true,
                message: "Jaringan disetel ke OFFLINE: pengiriman berikutnya akan melalui retry backoff lalu disimpan ke Offline Buffer".to_string(),
            }),
        )
    }
}

async fn get_m3_readings_handler(State(state): State<AppState>) -> impl IntoResponse {
    let snap = state.snapshot.lock().unwrap().clone();
    Json(snap.m3_sink_records)
}

// ============================================================================
// ROUTER SETUP
// ============================================================================
pub fn build_app(state: AppState) -> Router {
    let edge_gateway_routes = Router::new()
        .route("/api/sensor/data", post(sensor_http_handler))
        .route("/api/mqtt/publish", post(sensor_mqtt_handler))
        .route("/api/network/mode", post(network_mode_handler))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            authenticate_gateway_key,
        ));

    let user_rbac_routes = Router::new()
        .route("/api/v1/overview", get(get_overview_handler))
        .route("/api/state", get(get_state_handler))
        .route("/api/devices/interval", post(update_interval_handler))
        .route("/api/devices/register", post(register_device_handler))
        .route("/api/devices/owner", post(update_device_owner_handler))
        .route("/api/devices/delete", post(delete_device_handler))
        .route("/api/users/add", post(add_user_handler))
        .route("/api/users/role", post(update_user_role_handler))
        .route("/api/users/delete", post(delete_user_handler));

    Router::new()
        .route("/", get(dashboard_handler))
        .route("/style.css", get(style_css_handler))
        .route("/script.js", get(script_js_handler))
        .route("/api/auth/login", post(login_handler))
        .route("/api/auth/logout", post(logout_handler))
        .route("/api/m3/readings", get(get_m3_readings_handler))
        .merge(user_rbac_routes)
        .merge(edge_gateway_routes)
        .with_state(state)
}

pub async fn run() {
    let state = AppState::new_default();
    let app = build_app(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();

    println!("==========================================================");
    println!("Smart Soil IoT - Modul 2 (Terpadu dengan Web UI Modul 3)");
    println!("Web Dashboard     : http://localhost:3000");
    println!("Login Auth API    : POST http://localhost:3000/api/auth/login");
    println!("Overview RBAC API : GET  http://localhost:3000/api/v1/overview");
    println!("HTTP Telemetry    : POST http://localhost:3000/api/sensor/data");
    println!("MQTT Telemetry    : POST http://localhost:3000/api/mqtt/publish");
    println!("Module 3 Sink API : GET  http://localhost:3000/api/m3/readings");
    println!("==========================================================");

    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::HeaderValue};

    async fn read_json<T: serde::de::DeserializeOwned>(resp: Response) -> (StatusCode, T) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let val = serde_json::from_slice(&bytes).unwrap();
        (status, val)
    }

    fn bearer_headers(token: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", token)).unwrap(),
        );
        h
    }

    fn basic_headers(encoded: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Basic {}", encoded)).unwrap(),
        );
        h
    }

    #[tokio::test]
    async fn test_backend_auth_overview_and_strict_role_isolation() {
        let state = AppState::new_default();

        // 1. Tanpa login -> GET /api/state dan /api/v1/overview wajib 401 Unauthorized
        let unauth_state = get_state_handler(State(state.clone()), HeaderMap::new()).await;
        assert_eq!(unauth_state.status(), StatusCode::UNAUTHORIZED);

        let unauth_ov = get_overview_handler(
            State(state.clone()),
            HeaderMap::new(),
            Query(OverviewQuery {
                hours: Some(24),
                slots: Some(24),
            }),
        )
        .await;
        assert_eq!(unauth_ov.status(), StatusCode::UNAUTHORIZED);

        // 2. Login sebagai Petani Budi (Operator)
        let login_resp = login_handler(
            State(state.clone()),
            Json(LoginPayload {
                username: "petani_budi".to_string(),
                password: "budi123".to_string(),
            }),
        )
        .await
        .into_response();
        let (st, budi_login): (StatusCode, LoginResponse) = read_json(login_resp).await;
        assert_eq!(st, StatusCode::OK);
        assert!(budi_login.success);
        let budi_hdr = bearer_headers(&budi_login.token.unwrap());

        // Overview & State untuk Budi HANYA berisi Petak Nanas milik Budi (PLOT-KALTENG-01)
        let ov_resp = get_overview_handler(
            State(state.clone()),
            budi_hdr.clone(),
            Query(OverviewQuery {
                hours: Some(24),
                slots: Some(24),
            }),
        )
        .await;
        let (st, budi_ov): (StatusCode, OverviewResponse) = read_json(ov_resp).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(budi_ov.plots.len(), 1);
        assert_eq!(budi_ov.plots[0].plot.plot_id, "PLOT-KALTENG-01");

        let st_resp = get_state_handler(State(state.clone()), budi_hdr.clone()).await;
        let (st, budi_state): (StatusCode, StateView) = read_json(st_resp).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(budi_state.devices.len(), 1);
        assert_eq!(budi_state.devices[0].id, "ESP32-GAMBUT-01");
        assert_eq!(budi_state.m3_sink_records.len(), 6);
        assert!(budi_state
            .m3_sink_records
            .iter()
            .all(|r| r.owner_username == "petani_budi"));
        assert!(budi_state.users.is_empty());

        // Budi BOLEH ubah interval alat sendiri, DITOLAK (403) untuk alat Siti & Hapus alat
        let budi_own = update_interval_handler(
            State(state.clone()),
            budi_hdr.clone(),
            Json(UpdateIntervalPayload {
                device_id: "ESP32-GAMBUT-01".to_string(),
                interval_sec: 25,
            }),
        )
        .await;
        assert_eq!(budi_own.status(), StatusCode::OK);

        let budi_other = update_interval_handler(
            State(state.clone()),
            budi_hdr.clone(),
            Json(UpdateIntervalPayload {
                device_id: "ESP32-GAMBUT-02".to_string(),
                interval_sec: 25,
            }),
        )
        .await;
        assert_eq!(budi_other.status(), StatusCode::FORBIDDEN);

        let budi_del = delete_device_handler(
            State(state.clone()),
            budi_hdr,
            Json(DeleteDevicePayload {
                device_id: "ESP32-GAMBUT-01".to_string(),
            }),
        )
        .await;
        assert_eq!(budi_del.status(), StatusCode::FORBIDDEN);

        // 3. Peneliti Rina (Viewer) via HTTP Basic Auth ("peneliti_rina:rina123" -> base64)
        let rina_hdr = basic_headers("cGVuZWxpdGlfcmluYTpyaW5hMTIz");
        let rina_ov_resp = get_overview_handler(
            State(state.clone()),
            rina_hdr.clone(),
            Query(OverviewQuery {
                hours: Some(24),
                slots: Some(24),
            }),
        )
        .await;
        let (st, rina_ov): (StatusCode, OverviewResponse) = read_json(rina_ov_resp).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(rina_ov.plots.len(), 2);

        let rina_st_resp = get_state_handler(State(state.clone()), rina_hdr.clone()).await;
        let (_, rina_state): (StatusCode, StateView) = read_json(rina_st_resp).await;
        assert_eq!(rina_state.m3_sink_records.len(), 12);
        assert!(rina_state.devices[0].device_token.is_none());

        let rina_ctrl = update_interval_handler(
            State(state.clone()),
            rina_hdr,
            Json(UpdateIntervalPayload {
                device_id: "ESP32-GAMBUT-01".to_string(),
                interval_sec: 30,
            }),
        )
        .await;
        assert_eq!(rina_ctrl.status(), StatusCode::FORBIDDEN);

        // 4. Admin via HTTP Basic Auth ("admin_utama:admin123" -> base64)
        let admin_hdr = basic_headers("YWRtaW5fdXRhbWE6YWRtaW4xMjM=");
        let add_u = add_user_handler(
            State(state.clone()),
            admin_hdr.clone(),
            Json(AddUserPayload {
                username: "petani_andi".to_string(),
                password: "andi123".to_string(),
                role: "Operator".to_string(),
            }),
        )
        .await;
        assert_eq!(add_u.status(), StatusCode::CREATED);

        let reg_dev = register_device_handler(
            State(state.clone()),
            admin_hdr,
            Json(RegisterDevicePayload {
                device_id: "ESP32-GAMBUT-03".to_string(),
                nama: "Node Blok C".to_string(),
                tipe: "ESP32 + SIM7000E".to_string(),
                initial_interval_sec: Some(20),
                owner_username: "petani_andi".to_string(),
                plot_meta: PlotMeta {
                    plot_id: "PLOT-KALTENG-03".to_string(),
                    name: "Petak Blok C".to_string(),
                    latitude: -2.22,
                    longitude: 113.93,
                    area_ha: 1.2,
                    plant: "cabai".to_string(),
                },
            }),
        )
        .await;
        assert_eq!(reg_dev.status(), StatusCode::CREATED);

        // 5. MQTT Telemetry + Offline Buffering + Upload-on-Reconnect
        let net_off = network_mode_handler(
            State(state.clone()),
            Json(NetworkModePayload { online: false }),
        )
        .await
        .into_response();
        assert_eq!(net_off.status(), StatusCode::OK);

        let mut dev_hdr = HeaderMap::new();
        dev_hdr.insert(
            "X-Device-Token",
            HeaderValue::from_static("devtok-esp32-gambut-03"),
        );
        let mqtt_pub = sensor_mqtt_handler(
            State(state.clone()),
            dev_hdr,
            Json(MqttPublishPayload {
                topic: "smart-soil/v1/ESP32-GAMBUT-03/telemetry".to_string(),
                payload: RawReading {
                    event_id: "evt-mqtt-301".to_string(),
                    device_id: "ESP32-GAMBUT-03".to_string(),
                    ts: "2026-11-30T07:00:00Z".to_string(),
                    timestamp_sec: 500,
                    moisture_raw: 64.0,
                    temperature_raw: 28.0,
                    npk_raw: 52.0,
                    ph_raw: 4.7,
                    ec_raw: 1.3,
                },
            }),
        )
        .await;
        assert_eq!(mqtt_pub.status(), StatusCode::ACCEPTED);

        let net_on = network_mode_handler(
            State(state.clone()),
            Json(NetworkModePayload { online: true }),
        )
        .await
        .into_response();
        assert_eq!(net_on.status(), StatusCode::OK);

        let m3_resp = get_m3_readings_handler(State(state)).await.into_response();
        let (_, m3_all): (StatusCode, Vec<M3IngestEnvelope>) = read_json(m3_resp).await;
        assert_eq!(m3_all.len(), 13);
    }
}
