// ============================================================================
// FILE: src/server/mod.rs
// STATUS: IMPERATIVE / SIDE-EFFECT SHELL — Router, AppState, & Server Startup
// ARSITEKTUR: "Pure Core, Imperative Shell" (Pemrograman Fungsional Rust)
// ============================================================================

pub mod auth;
pub mod devices;
pub mod dto;
pub mod ingest;
pub mod m3_v1;
pub mod overview;
#[cfg(test)]
mod tests;
pub mod users;

pub use dto::*;

use axum::{
    Router, middleware,
    routing::{get, post},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::pipeline::GatewaySnapshot;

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
            snapshot: Arc::new(Mutex::new(GatewaySnapshot::initial_seed())),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            session_counter: Arc::new(Mutex::new(1)),
        }
    }
}

pub fn build_app(state: AppState) -> Router {
    let edge_gateway_routes = Router::new()
        .route("/api/sensor/data", post(ingest::sensor_http_handler))
        .route(
            "/api/sensor/m1-snapshot",
            post(ingest::sensor_m1_snapshot_handler),
        )
        .route("/api/mqtt/publish", post(ingest::sensor_mqtt_handler))
        .route("/api/network/mode", post(ingest::network_mode_handler))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authenticate_gateway_key,
        ));

    let user_rbac_routes = Router::new()
        .route("/api/v1/overview", get(overview::get_overview_handler))
        .route("/api/v1/devices", get(m3_v1::list_devices_v1_handler))
        .route(
            "/api/v1/devices/{id}/latest",
            get(m3_v1::device_latest_v1_handler),
        )
        .route(
            "/api/v1/devices/{id}/health",
            get(m3_v1::device_health_v1_handler),
        )
        .route(
            "/api/v1/devices/{id}/series",
            get(m3_v1::device_series_v1_handler),
        )
        .route("/api/v1/alerts", get(m3_v1::alerts_v1_handler))
        .route("/api/state", get(overview::get_state_handler))
        .route(
            "/api/devices/interval",
            post(devices::update_interval_handler),
        )
        .route(
            "/api/devices/register",
            post(devices::register_device_handler),
        )
        .route(
            "/api/devices/owner",
            post(devices::update_device_owner_handler),
        )
        .route("/api/devices/delete", post(devices::delete_device_handler))
        .route("/api/users/add", post(users::add_user_handler))
        .route("/api/users/role", post(users::update_user_role_handler))
        .route("/api/users/delete", post(users::delete_user_handler));

    Router::new()
        .route("/", get(overview::dashboard_handler))
        .route("/style.css", get(overview::style_css_handler))
        .route("/script.js", get(overview::script_js_handler))
        .route("/api/auth/login", post(auth::login_handler))
        .route("/api/auth/register", post(auth::register_handler))
        .route("/api/auth/logout", post(auth::logout_handler))
        .route(
            "/api/v1/m2/snapshot",
            post(ingest::esp32_m1_snapshot_handler),
        )
        .route("/api/m3/readings", get(ingest::get_m3_readings_handler))
        .merge(user_rbac_routes)
        .merge(edge_gateway_routes)
        .with_state(state)
}

pub async fn run() {
    let state = AppState::new_default();
    let app_3000 = build_app(state.clone());
    let app_8080 = build_app(state);

    let listener_3000 = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    let listener_8080 = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();

    println!("==========================================================");
    println!("Smart Soil IoT - Modul 2 (Selaras M1 + M3)");
    println!("Web Dashboard     : http://localhost:3000");
    println!("ESP32 M1 Endpoint : POST http://0.0.0.0:8080/api/v1/m2/snapshot");
    println!("Login Auth API    : POST http://localhost:3000/api/auth/login");
    println!("Overview RBAC API : GET  http://localhost:3000/api/v1/overview");
    println!("HTTP Telemetry    : POST http://localhost:3000/api/sensor/data");
    println!("M1 Snapshot API   : POST http://localhost:3000/api/sensor/m1-snapshot");
    println!("MQTT Telemetry    : POST http://localhost:3000/api/mqtt/publish");
    println!("Module 3 Sink API : GET  http://localhost:3000/api/m3/readings");
    println!("==========================================================");

    let srv_3000 = axum::serve(listener_3000, app_3000);
    let srv_8080 = axum::serve(listener_8080, app_8080);
    let _ = tokio::join!(srv_3000, srv_8080);
}
