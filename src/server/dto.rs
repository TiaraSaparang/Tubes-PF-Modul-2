// ============================================================================
// FILE: src/server/dto.rs
// STATUS: REQUEST / RESPONSE DTOs UNTUK ENDPOINT AXUM
// ============================================================================

use crate::contracts::{M1Snapshot, M3IngestEnvelope, PlotMeta, RawReading, SoilReading};
use crate::retry::BufferedItem;
use crate::user::User;
use serde::{Deserialize, Serialize};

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
pub struct M1SnapshotIngestPayload {
    pub event_id: String,
    pub device_id: String,
    pub ts: Option<String>,
    pub timestamp_sec: u64,
    pub snapshot: M1Snapshot,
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
