// ============================================================================
// FILE: src/server/ingest.rs
// STATUS: HANDLER TELEMETRI HTTP, MQTT, SNAPSHOT M1, & MODE JARINGAN OFFLINE
// ============================================================================

use super::auth::{utc_now_iso8601, verify_device_token_header};
use super::{
    ApiResponse, AppState, M1SnapshotIngestPayload, MqttPublishPayload, NetworkModePayload,
};
use crate::contracts::{M1Snapshot, M3IngestEnvelope, RawReading};
use crate::device::Registry;
use crate::pipeline::{
    GatewaySnapshot, PipelineOutcome, flush_offline_buffer_pure,
    process_sensor_event_with_protocol_pure,
};
use crate::retry::{enqueue_after_retry_exhausted, parse_mqtt_topic};
use axum::{
    extract::{Json, State},
    http::{StatusCode, header::HeaderMap},
    response::{IntoResponse, Response},
};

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

pub(super) async fn sensor_http_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RawReading>,
) -> Response {
    let mut guard = state.snapshot.lock().unwrap();
    if let Err(err_resp) = verify_device_token_header(&headers, &guard, &payload.device_id) {
        return err_resp.into_response();
    }

    let (next_snapshot, outcome) = process_sensor_event_with_protocol_pure(&guard, payload, "HTTP");
    *guard = next_snapshot;
    map_pipeline_outcome_response(outcome)
}

/// Menerima JSON `"type": "snapshot"` langsung dari firmware ESP32 Modul 1,
/// mengonversi EC (`µS/cm -> mS/cm`) dan indeks NPK (`0..300 -> 0..100%`),
/// lalu meneruskannya ke pipa Modul 2.
pub(super) async fn sensor_m1_snapshot_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(msg): Json<M1SnapshotIngestPayload>,
) -> Response {
    if msg.snapshot.msg_type != "snapshot" {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!("Tipe pesan M1 '{}' bukan 'snapshot'", msg.snapshot.msg_type),
            }),
        )
            .into_response();
    }

    let mut guard = state.snapshot.lock().unwrap();
    if let Err(err_resp) = verify_device_token_header(&headers, &guard, &msg.device_id) {
        return err_resp.into_response();
    }

    let ts = msg.ts.unwrap_or_else(utc_now_iso8601);
    let raw = msg
        .snapshot
        .into_raw_reading(&msg.event_id, &msg.device_id, &ts, msg.timestamp_sec);

    let (next_snapshot, outcome) = process_sensor_event_with_protocol_pure(&guard, raw, "M1-ESP32");
    *guard = next_snapshot;
    map_pipeline_outcome_response(outcome)
}

pub(super) async fn sensor_mqtt_handler(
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

pub(super) async fn network_mode_handler(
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

use std::time::{SystemTime, UNIX_EPOCH};

fn resolve_registered_device_id(registry: &Registry, requested: &str) -> String {
    let trimmed = requested.trim();
    if registry.cari(trimmed).is_some() {
        return trimmed.to_string();
    }
    registry
        .daftar_semua()
        .into_iter()
        .find(|d| d.id.eq_ignore_ascii_case(trimmed))
        .map(|d| d.id)
        .unwrap_or_else(|| trimmed.to_string())
}

/// Endpoint khusus ESP32 Firmware Modul 1 (`POST /api/v1/m2/snapshot`).
/// Header: `X-Device-Id: esp32-gambut-01` (tanpa RTC: `event_id` dan `ts` dibuat oleh server).
pub(super) async fn esp32_m1_snapshot_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(snapshot): Json<M1Snapshot>,
) -> Response {
    if snapshot.msg_type != "snapshot" {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: format!("Tipe pesan M1 '{}' bukan 'snapshot'", snapshot.msg_type),
            }),
        )
            .into_response();
    }

    let raw_device_id = match headers
        .get("x-device-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => id.to_string(),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse {
                    success: false,
                    message: "Header X-Device-Id wajib diisi".to_string(),
                }),
            )
                .into_response();
        }
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ts = utc_now_iso8601();

    let seq = {
        let mut c = state.session_counter.lock().unwrap();
        let current = *c;
        *c += 1;
        current
    };

    let (raw_for_buffer, outcome) = {
        let mut guard = state.snapshot.lock().unwrap();
        let device_id = resolve_registered_device_id(&guard.registry, &raw_device_id);
        let event_id = format!("esp32-{device_id}-c{}-{now_secs}-{seq}", snapshot.cycle);
        let raw = snapshot.into_raw_reading(&event_id, &device_id, &ts, now_secs);

        let (next_snapshot, outcome) =
            process_sensor_event_with_protocol_pure(&guard, raw.clone(), "M1-HTTP");
        *guard = next_snapshot;
        (raw, outcome)
    };

    if let Some(forwarder) = &state.m3_forwarder
        && let PipelineOutcome::ForwardedToM3 { envelope, message } = &outcome
    {
        return match forwarder.forward_envelope_with_retry(envelope).await {
            Ok(_) => {
                let pending = drain_offline_buffer_for_m3(&state);
                if !pending.is_empty() {
                    let _ = forwarder.forward_batch(&pending).await;
                }
                (
                    StatusCode::OK,
                    Json(ApiResponse {
                        success: true,
                        message: format!(
                            "{message} -> Tersimpan ke Modul 3 ({})",
                            forwarder.base_url_string()
                        ),
                    }),
                )
                    .into_response()
            }
            Err(m3_err) => {
                let buf_len = {
                    let mut guard = state.snapshot.lock().unwrap();
                    let next_buf = enqueue_after_retry_exhausted(
                        &guard.offline_buffer,
                        raw_for_buffer,
                        "M2->M3-HTTP",
                        forwarder.max_attempts,
                        forwarder.base_backoff_ms,
                    );
                    let count = next_buf.len();
                    guard.offline_buffer = next_buf;
                    count
                };
                (
                    StatusCode::ACCEPTED,
                    Json(ApiResponse {
                        success: true,
                        message: format!(
                            "{m3_err} -> Data diamankan di Offline Buffer M2 (antrean: {buf_len})"
                        ),
                    }),
                )
                    .into_response()
            }
        };
    }

    map_pipeline_outcome_response(outcome)
}

fn drain_offline_buffer_for_m3(state: &AppState) -> Vec<M3IngestEnvelope> {
    let mut guard = state.snapshot.lock().unwrap();
    if guard.offline_buffer.is_empty() {
        return Vec::new();
    }
    let buffered_items = guard.offline_buffer.clone();
    let (flushed_snap, outcomes) = flush_offline_buffer_pure(&guard);
    *guard = flushed_snap;

    let from_outcomes: Vec<M3IngestEnvelope> = outcomes
        .into_iter()
        .filter_map(|o| match o {
            PipelineOutcome::ForwardedToM3 { envelope, .. } => Some(envelope),
            _ => None,
        })
        .collect();

    if !from_outcomes.is_empty() {
        return from_outcomes;
    }

    buffered_items
        .into_iter()
        .filter_map(|item| {
            guard
                .m3_sink_records
                .iter()
                .find(|env| {
                    env.reading.device_id == item.raw.device_id && env.reading.ts == item.raw.ts
                })
                .cloned()
        })
        .collect()
}

pub(super) async fn get_m3_readings_handler(State(state): State<AppState>) -> impl IntoResponse {
    let snap = state.snapshot.lock().unwrap().clone();
    Json(snap.m3_sink_records)
}
