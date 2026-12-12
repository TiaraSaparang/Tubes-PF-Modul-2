// ============================================================================
// FILE: src/server/dto.rs
// STATUS: REQUEST / RESPONSE DTOs UNTUK ENDPOINT AXUM
// ============================================================================

use crate::contracts::{
    M1Snapshot, M3IngestEnvelope, Parameter, PlotMeta, RawReading, SoilReading,
};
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

#[derive(Deserialize)]
pub struct RegisterUserPayload {
    pub username: String,
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Deserialize)]
pub struct ForgotPasswordPayload {
    pub username: String,
    pub email: String,
    pub new_password: String,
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
    pub npk: Vec<Option<f32>>,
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
    pub inputs: Vec<String>,
    pub generated_at: String,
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

#[derive(Serialize, Deserialize, Debug)]
pub struct DeviceMetaView {
    pub device_id: String,
    pub external_id: Option<String>,
    pub name: String,
    pub region: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub plot_id: Option<String>,
    pub plant: Option<String>,
    pub sampling_interval_sec: u64,
    pub owner: Option<String>,
    pub device_token: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct DeviceHealthView {
    pub device_id: String,
    pub plot_id: Option<String>,
    pub status: String,
    pub last_seen: Option<String>,
    pub sample_count: usize,
    pub unusable_ratio: f32,
    pub suspect_ratio: f32,
    pub gap_count: usize,
    pub score: f32,
}

#[derive(Deserialize)]
pub struct SeriesQuery {
    pub param: Parameter,
    pub from: Option<String>,
    pub to: Option<String>,
    pub interval_secs: Option<i64>,
}

#[derive(Deserialize)]
pub struct AlertsQuery {
    pub from: Option<String>,
    pub dedupe_secs: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct BucketView {
    pub start: String,
    pub count: usize,
    pub min: f32,
    pub max: f32,
    pub mean: f32,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ChangeView {
    pub first: f32,
    pub last: f32,
    pub delta: f32,
    pub percent: Option<f32>,
    pub direction: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct DeviceSeriesView {
    pub device_id: String,
    pub plot_id: Option<String>,
    pub parameter: Parameter,
    pub from: String,
    pub to: String,
    pub interval_secs: i64,
    pub buckets: Vec<BucketView>,
    pub change: Option<ChangeView>,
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
    #[serde(default)]
    pub email: Option<String>,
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
