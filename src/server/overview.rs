// ============================================================================
// FILE: src/server/overview.rs
// STATUS: HANDLER ASET WEB UI & OVERVIEW/STATE TERISOLASI PER ROLE
// ============================================================================

use super::auth::{authenticate_user_headers, utc_now_iso8601};
use super::{
    AlertView, AppState, DeviceView, HealthView, OverviewQuery, OverviewResponse, ParamSeriesView,
    PlotOverviewView, ProvenanceView, StateView,
};
use crate::contracts::{M3IngestEnvelope, QualityFlag, SoilReading};
use crate::device::Device;
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{Role, boleh_lihat_perangkat, boleh_lihat_reading};
use crate::retry::BufferedItem;
use crate::ui::{DASHBOARD_CSS, DASHBOARD_HTML, DASHBOARD_JS};
use crate::user::User;
use axum::{
    extract::{Json, Query, State},
    http::{header, header::HeaderMap},
    response::{Html, IntoResponse, Response},
};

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
            let npk_vals: Vec<f32> = usable.iter().map(|r| r.npk_pct).collect();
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
                    npk: build_series_slots(&npk_vals, slots),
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

    let alerts = build_alerts_from_records(&visible_records, &plots);

    OverviewResponse {
        hours,
        slots,
        generated_at,
        plots,
        alerts,
    }
}

/// Fungsi murni: Membangun daftar peringatan RBAC-terisolasi beserta metadata provenance
/// agar sesuai dengan kontrak UI Modul 3 (`a.provenance.inputs`, `generated_at`).
pub(super) fn build_alerts_for_user_pure(snap: &GatewaySnapshot, user: &User) -> Vec<AlertView> {
    let ov = build_overview_pure(snap, user, 24, 24, utc_now_iso8601());
    ov.alerts
}

fn build_alerts_from_records(
    visible_records: &[&M3IngestEnvelope],
    plots: &[PlotOverviewView],
) -> Vec<AlertView> {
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
                    message: format!(
                        "Alarm Buzzer 5V Aktif ({}): {}",
                        env.reading.device_id, detail
                    ),
                    provenance: ProvenanceView {
                        source: "m2.edge_gateway".to_string(),
                        version: "0.2.0".to_string(),
                        method: "pure_edge_anomaly_rules".to_string(),
                        inputs: vec![env.reading.device_id.clone(), env.plot_meta.plot_id.clone()],
                        generated_at: env.reading.ts.clone(),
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
                    message: format!(
                        "Deteksi Anomali Edge ({}): {}",
                        env.reading.device_id, detail
                    ),
                    provenance: ProvenanceView {
                        source: "m2.edge_gateway".to_string(),
                        version: "0.2.0".to_string(),
                        method: "pure_edge_anomaly_rules".to_string(),
                        inputs: vec![env.reading.device_id.clone(), env.plot_meta.plot_id.clone()],
                        generated_at: env.reading.ts.clone(),
                    },
                })
            } else {
                None
            }
        })
        .collect();

    for p in plots {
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
                    inputs: vec![last.device_id.clone(), p.plot.plot_id.clone()],
                    generated_at: last.ts.clone(),
                },
            });
        }
    }

    alerts
}

pub(super) async fn dashboard_handler() -> Html<&'static str> {
    Html(DASHBOARD_HTML)
}

pub(super) async fn style_css_handler() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        DASHBOARD_CSS,
    )
}

pub(super) async fn script_js_handler() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        DASHBOARD_JS,
    )
}

pub(super) async fn get_overview_handler(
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

pub(super) async fn get_state_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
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
