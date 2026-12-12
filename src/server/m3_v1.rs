// ============================================================================
// FILE: src/server/m3_v1.rs
// STATUS: ENDPOINT REST API DEVICE-CENTRIC MODUL 3 (`/api/v1/devices/*`, `/alerts`)
//         TERINTEGRASI PENUH DENGAN AUTENTIKASI & ISOLASI RBAC MODUL 2
// ============================================================================

use super::auth::{authenticate_user_headers, iso8601_to_unix_secs, unix_secs_to_iso8601};
use super::overview::build_alerts_for_user_pure;
use super::{
    AlertsQuery, ApiResponse, AppState, BucketView, ChangeView, DeviceHealthView, DeviceMetaView,
    DeviceSeriesView, SeriesQuery,
};
use crate::contracts::{M3IngestEnvelope, QualityFlag};
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{Role, boleh_lihat_perangkat};
use crate::user::User;
use axum::{
    extract::{Json, Path, Query, State},
    http::{StatusCode, header::HeaderMap},
    response::{IntoResponse, Response},
};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[allow(clippy::result_large_err)]
fn authorize_device_read(
    snap: &GatewaySnapshot,
    user: &User,
    device_id: &str,
) -> Result<(Option<String>, Option<crate::contracts::PlotMeta>), Response> {
    if snap.registry.cari(device_id).is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiResponse {
                success: false,
                message: format!("Perangkat '{}' tidak ditemukan", device_id),
            }),
        )
            .into_response());
    }

    let owner = snap.kepemilikan.pemilik(device_id).cloned();
    if !boleh_lihat_perangkat(&user.role, &user.username, owner.as_deref()) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Akses ditolak: Anda tidak berhak melihat perangkat '{}'",
                    device_id
                ),
            }),
        )
            .into_response());
    }

    Ok((owner, snap.kepemilikan.plot_of(device_id).cloned()))
}

pub(super) async fn list_devices_v1_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();
    let devices: Vec<DeviceMetaView> = snap
        .registry
        .daftar_semua()
        .into_iter()
        .filter(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).map(String::as_str);
            boleh_lihat_perangkat(&user.role, &user.username, owner)
        })
        .map(|d| {
            let owner = snap.kepemilikan.pemilik(&d.id).cloned();
            let plot = snap.kepemilikan.plot_of(&d.id);
            let device_token = match user.role {
                Role::Admin | Role::Operator => Some(d.device_token),
                Role::Viewer => None,
            };
            DeviceMetaView {
                device_id: d.id.clone(),
                external_id: Some(d.id),
                name: d.nama,
                region: Some("Kalimantan".to_string()),
                latitude: plot.map(|p| p.latitude),
                longitude: plot.map(|p| p.longitude),
                plot_id: plot.map(|p| p.plot_id.clone()),
                plant: plot.map(|p| p.plant.clone()),
                sampling_interval_sec: d.sampling_interval_sec,
                owner,
                device_token,
            }
        })
        .collect();

    Json(devices).into_response()
}

pub(super) async fn device_latest_v1_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();
    if let Err(err_resp) = authorize_device_read(&snap, &user, &id) {
        return err_resp;
    }

    let latest = snap
        .m3_sink_records
        .iter()
        .rev()
        .map(|env| &env.reading)
        .find(|r| r.device_id == id && r.is_usable())
        .cloned();

    match latest {
        Some(reading) => Json(reading).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse {
                success: false,
                message: format!("Belum ada data layak pakai untuk perangkat '{}'", id),
            }),
        )
            .into_response(),
    }
}

pub(super) async fn device_health_v1_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();
    let (_, plot) = match authorize_device_read(&snap, &user, &id) {
        Ok(meta) => meta,
        Err(err_resp) => return err_resp,
    };

    let records: Vec<&M3IngestEnvelope> = snap
        .m3_sink_records
        .iter()
        .filter(|env| env.reading.device_id == id)
        .collect();

    let sample_count = records.len();
    let unusable_count = records
        .iter()
        .filter(|env| !env.reading.is_usable())
        .count();
    let suspect_count = records
        .iter()
        .filter(|env| env.reading.quality == QualityFlag::Suspect)
        .count();

    let last_seen = records.last().map(|env| env.reading.ts.clone());
    let status = if sample_count == 0 {
        "no_data".to_string()
    } else if !snap.network_online {
        "offline".to_string()
    } else {
        "online".to_string()
    };

    let availability = match status.as_str() {
        "no_data" => 0.0_f32,
        "offline" => 0.25_f32,
        _ => 1.0_f32,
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

    Json(DeviceHealthView {
        device_id: id,
        plot_id: plot.map(|p| p.plot_id),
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
    })
    .into_response()
}

pub(super) async fn device_series_v1_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<SeriesQuery>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let snap = state.snapshot.lock().unwrap().clone();
    let (_, plot) = match authorize_device_read(&snap, &user, &id) {
        Ok(meta) => meta,
        Err(err_resp) => return err_resp,
    };

    let now_secs = current_epoch_secs();
    let to_secs =
        q.to.as_deref()
            .and_then(iso8601_to_unix_secs)
            .unwrap_or(now_secs);
    let from_secs = q
        .from
        .as_deref()
        .and_then(iso8601_to_unix_secs)
        .unwrap_or_else(|| to_secs.saturating_sub(24 * 3_600));

    if from_secs >= to_secs {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: "'from' harus lebih awal dari 'to'".to_string(),
            }),
        )
            .into_response();
    }

    let span = (to_secs - from_secs) as i64;
    let interval_secs = q
        .interval_secs
        .unwrap_or_else(|| (span / 120).max(60))
        .max(1);
    let step = interval_secs as u64;

    let mut groups: BTreeMap<u64, Vec<f32>> = BTreeMap::new();
    for env in &snap.m3_sink_records {
        let r = &env.reading;
        if r.device_id != id || !r.is_usable() {
            continue;
        }
        let val = r.value(q.param);
        if !val.is_finite() {
            continue;
        }
        let ts_secs = iso8601_to_unix_secs(&r.ts).unwrap_or(now_secs);
        if ts_secs < from_secs || ts_secs > to_secs {
            continue;
        }
        let slot = ts_secs / step;
        groups.entry(slot).or_default().push(val);
    }

    let buckets: Vec<BucketView> = groups
        .into_iter()
        .map(|(slot, vals)| {
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            let mut sum = 0.0_f32;
            for &v in &vals {
                min = min.min(v);
                max = max.max(v);
                sum += v;
            }
            BucketView {
                start: unix_secs_to_iso8601(slot * step),
                count: vals.len(),
                min,
                max,
                mean: sum / vals.len() as f32,
            }
        })
        .collect();

    let change = match (buckets.first(), buckets.last()) {
        (Some(first_b), Some(last_b)) if buckets.len() >= 2 => {
            let first = first_b.mean;
            let last = last_b.mean;
            let delta = last - first;
            let tolerance = first.abs().max(1e-3) * 0.02;
            let direction = if delta.abs() <= tolerance {
                "stable"
            } else if delta > 0.0 {
                "rising"
            } else {
                "falling"
            };
            let percent = if first.abs() > 1e-6 {
                Some((delta / first.abs()) * 100.0)
            } else {
                None
            };
            Some(ChangeView {
                first,
                last,
                delta,
                percent,
                direction: direction.to_string(),
            })
        }
        _ => None,
    };

    Json(DeviceSeriesView {
        device_id: id,
        plot_id: plot.map(|p| p.plot_id),
        parameter: q.param,
        from: unix_secs_to_iso8601(from_secs),
        to: unix_secs_to_iso8601(to_secs),
        interval_secs,
        buckets,
        change,
    })
    .into_response()
}

pub(super) async fn alerts_v1_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<AlertsQuery>,
) -> Response {
    let user = match authenticate_user_headers(&headers, &state) {
        Ok(u) => u,
        Err(err_resp) => return err_resp.into_response(),
    };

    let from_secs = q.from.as_deref().and_then(iso8601_to_unix_secs);
    let _ = q.dedupe_secs;
    let snap = state.snapshot.lock().unwrap().clone();
    let alerts: Vec<_> = build_alerts_for_user_pure(&snap, &user)
        .into_iter()
        .filter(|a| match from_secs {
            Some(min_s) => iso8601_to_unix_secs(&a.ts).is_none_or(|t| t >= min_s),
            None => true,
        })
        .collect();

    Json(alerts).into_response()
}
