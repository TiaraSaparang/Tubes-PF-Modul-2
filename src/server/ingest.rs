// ============================================================================
// FILE: src/server/ingest.rs
// STATUS: HANDLER TELEMETRI HTTP, MQTT, SNAPSHOT M1, & MODE JARINGAN OFFLINE
// ============================================================================

use super::auth::{utc_now_iso8601, verify_device_token_header};
use super::{
    ApiResponse, AppState, M1SnapshotIngestPayload, MqttPublishPayload, NetworkModePayload,
};
use crate::contracts::RawReading;
use crate::pipeline::{
    GatewaySnapshot, PipelineOutcome, flush_offline_buffer_pure,
    process_sensor_event_with_protocol_pure,
};
use crate::retry::parse_mqtt_topic;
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

pub(super) async fn get_m3_readings_handler(State(state): State<AppState>) -> impl IntoResponse {
    let snap = state.snapshot.lock().unwrap().clone();
    Json(snap.m3_sink_records)
}
