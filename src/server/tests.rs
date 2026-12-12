use super::auth::login_handler;
use super::devices::{delete_device_handler, register_device_handler, update_interval_handler};
use super::ingest::{
    get_m3_readings_handler, network_mode_handler, sensor_m1_snapshot_handler, sensor_mqtt_handler,
};
use super::m3_v1::{
    alerts_v1_handler, device_health_v1_handler, device_latest_v1_handler,
    device_series_v1_handler, list_devices_v1_handler,
};
use super::overview::{get_overview_handler, get_state_handler};
use super::users::add_user_handler;
use super::{
    AddUserPayload, AlertView, AlertsQuery, AppState, DeleteDevicePayload, DeviceHealthView,
    DeviceMetaView, DeviceSeriesView, LoginPayload, LoginResponse, M1SnapshotIngestPayload,
    MqttPublishPayload, NetworkModePayload, OverviewQuery, OverviewResponse, RegisterDevicePayload,
    SeriesQuery, StateView, UpdateIntervalPayload,
};
use crate::contracts::{
    M1Moisture, M1Npk, M1Ph, M1Snapshot, M1TdsEc, M1Temperature, M3IngestEnvelope,
    NutrientCategory, Parameter, PlotMeta, QualityFlag, RawReading, SoilReading,
};
use axum::{
    body::to_bytes,
    extract::{Json, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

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
    assert_eq!(budi_state.devices[0].id, "esp32-gambut-01");
    // State awal bersih tanpa data sensor dummy (0 record)
    assert_eq!(budi_state.m3_sink_records.len(), 0);
    assert!(budi_state.users.is_empty());

    // Budi BOLEH ubah interval alat sendiri, sedangkan Siti DITOLAK (403) untuk alat Budi & Hapus alat
    let budi_own = update_interval_handler(
        State(state.clone()),
        budi_hdr.clone(),
        Json(UpdateIntervalPayload {
            device_id: "esp32-gambut-01".to_string(),
            interval_sec: 25,
        }),
    )
    .await;
    assert_eq!(budi_own.status(), StatusCode::OK);

    let siti_login_resp = login_handler(
        State(state.clone()),
        Json(LoginPayload {
            username: "petani_siti".to_string(),
            password: "siti123".to_string(),
        }),
    )
    .await
    .into_response();
    let (_, siti_login): (StatusCode, LoginResponse) = read_json(siti_login_resp).await;
    let siti_hdr = bearer_headers(&siti_login.token.unwrap());

    let siti_other = update_interval_handler(
        State(state.clone()),
        siti_hdr,
        Json(UpdateIntervalPayload {
            device_id: "esp32-gambut-01".to_string(),
            interval_sec: 25,
        }),
    )
    .await;
    assert_eq!(siti_other.status(), StatusCode::FORBIDDEN);

    let budi_del = delete_device_handler(
        State(state.clone()),
        budi_hdr,
        Json(DeleteDevicePayload {
            device_id: "esp32-gambut-01".to_string(),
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
    assert_eq!(rina_ov.plots.len(), 1);

    let rina_st_resp = get_state_handler(State(state.clone()), rina_hdr.clone()).await;
    let (_, rina_state): (StatusCode, StateView) = read_json(rina_st_resp).await;
    assert_eq!(rina_state.m3_sink_records.len(), 0);
    assert!(rina_state.devices[0].device_token.is_none());

    let rina_ctrl = update_interval_handler(
        State(state.clone()),
        rina_hdr,
        Json(UpdateIntervalPayload {
            device_id: "esp32-gambut-01".to_string(),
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
            email: Some("andi@desa.id".to_string()),
            password: "Andi1234".to_string(),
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
    assert_eq!(m3_all.len(), 1);
}

#[tokio::test]
async fn test_m1_snapshot_handler_with_token_and_fault_buzzer() {
    let state = AppState::new_default();
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_796_000_000);

    let mut bad_tok = HeaderMap::new();
    bad_tok.insert("X-Device-Token", HeaderValue::from_static("token-palsu"));
    let normal_snap = M1Snapshot {
        msg_type: "snapshot".to_string(),
        cycle: 1,
        soil_moisture: M1Moisture {
            status: "ok".to_string(),
            raw: 1200,
            pct: Some(65.0),
        },
        temperature: M1Temperature {
            status: "ok".to_string(),
            c: Some(27.5),
        },
        npk: M1Npk {
            status: "ok".to_string(),
            category_code: Some(2),
            category: Some("ideal".to_string()),
            npk_pct: Some(52.0),
            value: None,
            index: None,
        },
        ph: M1Ph {
            status: "ok".to_string(),
            raw_12bit: 2000,
            adc_10bit: 500,
            value: Some(4.4),
        },
        tds_ec: M1TdsEc {
            status: "ok".to_string(),
            raw_12bit: 800,
            voltage: Some(0.644),
            ec_ms_cm: None,
            ec_us_cm: Some(520.5),
            tds_ppm: Some(260.2),
            temp_compensated: true,
        },
    };

    // Token salah harus ditolak 401
    let denied = sensor_m1_snapshot_handler(
        State(state.clone()),
        bad_tok,
        Json(M1SnapshotIngestPayload {
            event_id: "evt-m1-h1".to_string(),
            device_id: "esp32-gambut-01".to_string(),
            ts: None,
            timestamp_sec: now_secs + 100,
            snapshot: normal_snap.clone(),
        }),
    )
    .await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    // Token benar -> EC dikonversi ke mS/cm dan NPK Ideal
    let mut ok_tok = HeaderMap::new();
    ok_tok.insert(
        "X-Device-Token",
        HeaderValue::from_static("devtok-esp32-gambut-01"),
    );
    let ok_resp = sensor_m1_snapshot_handler(
        State(state.clone()),
        ok_tok.clone(),
        Json(M1SnapshotIngestPayload {
            event_id: "evt-m1-h2".to_string(),
            device_id: "esp32-gambut-01".to_string(),
            ts: None,
            timestamp_sec: now_secs + 100,
            snapshot: normal_snap,
        }),
    )
    .await;
    assert_eq!(ok_resp.status(), StatusCode::OK);

    // Sensor timeout/null -> Bad + Buzzer aktif
    let fault_snap = M1Snapshot {
        msg_type: "snapshot".to_string(),
        cycle: 2,
        soil_moisture: M1Moisture {
            status: "ok".to_string(),
            raw: 1200,
            pct: Some(65.0),
        },
        temperature: M1Temperature {
            status: "error".to_string(),
            c: None,
        },
        npk: M1Npk {
            status: "timeout".to_string(),
            category_code: None,
            category: None,
            npk_pct: None,
            value: None,
            index: None,
        },
        ph: M1Ph {
            status: "ok".to_string(),
            raw_12bit: 2000,
            adc_10bit: 500,
            value: Some(4.4),
        },
        tds_ec: M1TdsEc {
            status: "error".to_string(),
            raw_12bit: 0,
            voltage: None,
            ec_ms_cm: None,
            ec_us_cm: None,
            tds_ppm: None,
            temp_compensated: false,
        },
    };
    let fault_resp = sensor_m1_snapshot_handler(
        State(state.clone()),
        ok_tok,
        Json(M1SnapshotIngestPayload {
            event_id: "evt-m1-h3".to_string(),
            device_id: "esp32-gambut-01".to_string(),
            ts: None,
            timestamp_sec: now_secs + 200,
            snapshot: fault_snap,
        }),
    )
    .await;
    assert_eq!(fault_resp.status(), StatusCode::OK);

    let m3_resp = get_m3_readings_handler(State(state)).await.into_response();
    let (_, m3_all): (StatusCode, Vec<M3IngestEnvelope>) = read_json(m3_resp).await;
    let last_ok = &m3_all[m3_all.len() - 2];
    assert_eq!(last_ok.reading.quality, QualityFlag::Good);
    assert_eq!(last_ok.reading.npk_category, NutrientCategory::Ideal);
    assert!((last_ok.reading.ec_ms_cm - 0.5205).abs() < 1e-5);
    assert!(!last_ok.buzzer_alarm_active);

    let last_fault = m3_all.last().unwrap();
    assert_eq!(last_fault.reading.quality, QualityFlag::Bad);
    assert!(last_fault.buzzer_alarm_active);
}

#[tokio::test]
async fn test_m3_v1_device_endpoints_and_rbac_isolation() {
    use super::ingest::esp32_m1_snapshot_handler;

    let state = AppState::new_default();

    // Tanpa login wajib 401
    let unauth = list_devices_v1_handler(State(state.clone()), HeaderMap::new()).await;
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // Kirim 1 snapshot M1 asli dengan anomali kelembapan rendah agar ada data & alert untuk diuji
    let mut esp_hdr = HeaderMap::new();
    esp_hdr.insert("x-device-id", "esp32-gambut-01".parse().unwrap());
    let snap_json = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":2500,"pct":20.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.00},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
    let snap: M1Snapshot = serde_json::from_str(snap_json).unwrap();
    let ingest_resp = esp32_m1_snapshot_handler(State(state.clone()), esp_hdr, Json(snap)).await;
    assert_eq!(ingest_resp.status(), StatusCode::OK);

    // Operator Budi melihat 1 perangkat miliknya (esp32-gambut-01), sedangkan Siti melihat 0 dan ditolak 403
    let budi_hdr = basic_headers("cGV0YW5pX2J1ZGk6YnVkaTEyMw==");
    let dev_resp = list_devices_v1_handler(State(state.clone()), budi_hdr.clone()).await;
    let (st, budi_devs): (StatusCode, Vec<DeviceMetaView>) = read_json(dev_resp).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(budi_devs.len(), 1);
    assert_eq!(budi_devs[0].device_id, "esp32-gambut-01");

    let siti_hdr = basic_headers("cGV0YW5pX3NpdGk6c2l0aTEyMw==");
    let denied_latest = device_latest_v1_handler(
        State(state.clone()),
        siti_hdr,
        Path("esp32-gambut-01".to_string()),
    )
    .await;
    assert_eq!(denied_latest.status(), StatusCode::FORBIDDEN);

    let ok_latest = device_latest_v1_handler(
        State(state.clone()),
        budi_hdr.clone(),
        Path("esp32-gambut-01".to_string()),
    )
    .await;
    let (st, latest_r): (StatusCode, SoilReading) = read_json(ok_latest).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(latest_r.device_id, "esp32-gambut-01");

    let health_resp = device_health_v1_handler(
        State(state.clone()),
        budi_hdr.clone(),
        Path("esp32-gambut-01".to_string()),
    )
    .await;
    let (st, health): (StatusCode, DeviceHealthView) = read_json(health_resp).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(health.sample_count, 1);

    let series_resp = device_series_v1_handler(
        State(state.clone()),
        budi_hdr,
        Path("esp32-gambut-01".to_string()),
        Query(SeriesQuery {
            param: Parameter::Npk,
            from: None,
            to: None,
            interval_secs: None,
        }),
    )
    .await;
    let (st, series): (StatusCode, DeviceSeriesView) = read_json(series_resp).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(series.parameter, Parameter::Npk);
    assert!(!series.buckets.is_empty());

    // Viewer Rina melihat 1 device terdaftar tapi device_token disembunyikan (None)
    let rina_hdr = basic_headers("cGVuZWxpdGlfcmluYTpyaW5hMTIz");
    let rina_devs_resp = list_devices_v1_handler(State(state.clone()), rina_hdr.clone()).await;
    let (_, rina_devs): (StatusCode, Vec<DeviceMetaView>) = read_json(rina_devs_resp).await;
    assert_eq!(rina_devs.len(), 1);
    assert!(rina_devs.iter().all(|d| d.device_token.is_none()));

    let alerts_resp = alerts_v1_handler(
        State(state),
        rina_hdr,
        Query(AlertsQuery {
            from: None,
            dedupe_secs: Some(1800),
        }),
    )
    .await;
    let (st, alerts): (StatusCode, Vec<AlertView>) = read_json(alerts_resp).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!alerts.is_empty());
}

#[tokio::test]
async fn test_esp32_v1_m2_snapshot_endpoint_and_timeout_null() {
    use super::ApiResponse;
    use super::ingest::esp32_m1_snapshot_handler;
    use crate::contracts::M1Snapshot;

    let state = AppState::new_default();

    {
        let mut g = state.snapshot.lock().unwrap();
        g.last_sampling_time.clear();
    }

    let mut headers = HeaderMap::new();
    headers.insert("x-device-id", "esp32-gambut-01".parse().unwrap());

    let normal_json = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":1410,"pct":65.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.00},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
    let snap1: M1Snapshot = serde_json::from_str(normal_json).unwrap();
    let resp1 = esp32_m1_snapshot_handler(State(state.clone()), headers.clone(), Json(snap1)).await;
    let (st1, ack1): (StatusCode, ApiResponse) = read_json(resp1).await;
    assert_eq!(st1, StatusCode::OK);
    assert!(ack1.success);

    {
        let mut g = state.snapshot.lock().unwrap();
        g.last_sampling_time.clear();
    }

    let timeout_json = r#"{"type":"snapshot","cycle":2,"soil_moisture":{"status":"ok","raw":2700,"pct":8.5},"temperature":{"status":"ok","c":28.10},"npk":{"status":"timeout","category_code":null,"category":null,"npk_pct":null},"ph":{"status":"ok","raw_12bit":1600,"adc_10bit":400,"value":3.4},"tds_ec":{"status":"ok","raw_12bit":1900,"voltage":1.630,"ec_ms_cm":2.450,"tds_ppm":1225.0,"temp_compensated":true}}"#;
    let snap2: M1Snapshot = serde_json::from_str(timeout_json).unwrap();
    let resp2 = esp32_m1_snapshot_handler(State(state.clone()), headers, Json(snap2)).await;
    let (st2, ack2): (StatusCode, ApiResponse) = read_json(resp2).await;
    assert_eq!(st2, StatusCode::OK);
    assert!(ack2.success);

    let g = state.snapshot.lock().unwrap();
    let latest = g.m3_sink_records.last().unwrap();
    assert_eq!(latest.reading.device_id, "esp32-gambut-01");
    assert_eq!(latest.reading.quality, QualityFlag::Bad);
    assert!(latest.buzzer_alarm_active);
}

#[tokio::test]
async fn test_self_register_handler_and_admin_role_rejection() {
    use super::auth::{forgot_password_handler, register_handler};
    use super::{ApiResponse, ForgotPasswordPayload, RegisterUserPayload};

    let state = AppState::new_default();

    // 1. Percobaan daftar mandiri sebagai Admin wajib ditolak 403 Forbidden
    let deny_admin = register_handler(
        State(state.clone()),
        Json(RegisterUserPayload {
            username: "penyusup_admin".to_string(),
            email: "penyusup@jahat.id".to_string(),
            password: "Hack1234".to_string(),
            role: Some("Admin".to_string()),
        }),
    )
    .await
    .into_response();
    let (st_deny, resp_deny): (StatusCode, LoginResponse) = read_json(deny_admin).await;
    assert_eq!(st_deny, StatusCode::FORBIDDEN);
    assert!(!resp_deny.success);

    // 1b. Password lemah (tanpa huruf besar / angka / kurang dari 8) ditolak 400 Bad Request
    let weak_pw = register_handler(
        State(state.clone()),
        Json(RegisterUserPayload {
            username: "Rahmat".to_string(),
            email: "rahmat@desa.id".to_string(),
            password: "lemah".to_string(),
            role: Some("Operator".to_string()),
        }),
    )
    .await
    .into_response();
    assert_eq!(weak_pw.status(), StatusCode::BAD_REQUEST);

    // 2. Daftar mandiri dengan username bebas (tanpa underscore) & password kuat berhasil 201 Created
    let ok_reg = register_handler(
        State(state.clone()),
        Json(RegisterUserPayload {
            username: "Rahmat Saputra".to_string(),
            email: "mandiri@desa.id".to_string(),
            password: "Aman1234".to_string(),
            role: Some("Operator".to_string()),
        }),
    )
    .await
    .into_response();
    let (st_ok, resp_ok): (StatusCode, LoginResponse) = read_json(ok_reg).await;
    assert_eq!(st_ok, StatusCode::CREATED);
    assert!(resp_ok.success);
    let user = resp_ok.user.unwrap();
    assert_eq!(user.id, "usr-rahmat-saputra");
    assert_eq!(user.email, "mandiri@desa.id");
    assert!(user.perangkat.is_empty());

    // 3. Petani baru melihat 0 perangkat dan ditolak (403) jika mencoba mengintip esp32-gambut-01 milik Budi
    let mandiri_hdr = bearer_headers(&resp_ok.token.unwrap());
    let devs_resp = list_devices_v1_handler(State(state.clone()), mandiri_hdr.clone()).await;
    let (st_devs, devs): (StatusCode, Vec<DeviceMetaView>) = read_json(devs_resp).await;
    assert_eq!(st_devs, StatusCode::OK);
    assert!(devs.is_empty());

    let peek_resp = device_latest_v1_handler(
        State(state.clone()),
        mandiri_hdr,
        Path("esp32-gambut-01".to_string()),
    )
    .await;
    assert_eq!(peek_resp.status(), StatusCode::FORBIDDEN);

    // 4. Lupa Password: email salah ditolak 400, email cocok berhasil 200 & bisa login password baru
    let bad_reset = forgot_password_handler(
        State(state.clone()),
        Json(ForgotPasswordPayload {
            username: "Rahmat Saputra".to_string(),
            email: "salah@desa.id".to_string(),
            new_password: "Baru1234".to_string(),
        }),
    )
    .await
    .into_response();
    assert_eq!(bad_reset.status(), StatusCode::BAD_REQUEST);

    let ok_reset = forgot_password_handler(
        State(state.clone()),
        Json(ForgotPasswordPayload {
            username: "Rahmat Saputra".to_string(),
            email: "mandiri@desa.id".to_string(),
            new_password: "Baru1234".to_string(),
        }),
    )
    .await
    .into_response();
    let (st_rst, ack_rst): (StatusCode, ApiResponse) = read_json(ok_reset).await;
    assert_eq!(st_rst, StatusCode::OK);
    assert!(ack_rst.success);

    let relogin = login_handler(
        State(state),
        Json(LoginPayload {
            username: "Rahmat Saputra".to_string(),
            password: "Baru1234".to_string(),
        }),
    )
    .await
    .into_response();
    assert_eq!(relogin.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_m1_to_m2_to_m3_external_forwarder_and_offline_flush() {
    use super::ApiResponse;
    use super::ingest::esp32_m1_snapshot_handler;
    use crate::m3_forwarder::{M3Forwarder, M3WireSoilReading};
    use axum::Router;
    use axum::routing::{get, post};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    let received_m3: Arc<Mutex<Vec<M3WireSoilReading>>> = Arc::new(Mutex::new(Vec::new()));
    let store_single = received_m3.clone();
    let store_batch = received_m3.clone();

    let dev_uuid = "11111111-1111-4111-8111-111111111111";
    let plot_uuid = "22222222-2222-4222-8222-222222222222";

    let mock_m3 = Router::new()
        .route(
            "/api/v1/devices",
            get(move || async move {
                Json(json!([{
                    "device_id": dev_uuid,
                    "external_id": "ESP32-GAMBUT-01",
                    "name": "Node Sensor Gambut Blok A",
                    "region": "Kalimantan",
                    "plot_id": plot_uuid,
                    "plant": "nanas"
                }]))
            }),
        )
        .route(
            "/api/v1/readings",
            post(move |Json(r): Json<M3WireSoilReading>| {
                let s = store_single.clone();
                async move {
                    s.lock().unwrap().push(r);
                    (StatusCode::ACCEPTED, Json(json!({ "inserted": true })))
                }
            }),
        )
        .route(
            "/api/v1/readings/batch",
            post(move |Json(rs): Json<Vec<M3WireSoilReading>>| {
                let s = store_batch.clone();
                async move {
                    let n = rs.len();
                    s.lock().unwrap().extend(rs);
                    (StatusCode::OK, Json(json!({ "inserted": n })))
                }
            }),
        );

    let m3_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let m3_addr = m3_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(m3_listener, mock_m3).await;
    });

    let mut offline_fwd = M3Forwarder::from_base_url("http://127.0.0.1:9", None).unwrap();
    offline_fwd.max_attempts = 1;
    offline_fwd.timeout_ms = 200;

    let mut state = AppState::new_default();
    state.m3_forwarder = Some(offline_fwd);

    let mut headers = HeaderMap::new();
    headers.insert("x-device-id", "esp32-gambut-01".parse().unwrap());
    let snap1_json = r#"{"type":"snapshot","cycle":1,"soil_moisture":{"status":"ok","raw":1410,"pct":65.0},"temperature":{"status":"ok","c":27.25},"npk":{"status":"ok","category_code":2,"category":"ideal","npk_pct":50.0},"ph":{"status":"ok","raw_12bit":1500,"adc_10bit":375,"value":4.0},"tds_ec":{"status":"ok","raw_12bit":900,"voltage":0.832,"ec_ms_cm":0.512,"tds_ppm":256.0,"temp_compensated":true}}"#;
    let resp_off = esp32_m1_snapshot_handler(
        State(state.clone()),
        headers.clone(),
        Json(serde_json::from_str(snap1_json).unwrap()),
    )
    .await;
    let (st_off, _): (StatusCode, ApiResponse) = read_json(resp_off).await;
    assert_eq!(st_off, StatusCode::ACCEPTED);
    assert_eq!(state.snapshot.lock().unwrap().offline_buffer.len(), 1);

    {
        let mut g = state.snapshot.lock().unwrap();
        g.last_sampling_time.clear();
    }
    state.m3_forwarder =
        Some(M3Forwarder::from_base_url(&format!("http://{m3_addr}"), None).unwrap());

    let snap2_json = r#"{"type":"snapshot","cycle":2,"soil_moisture":{"status":"ok","raw":2700,"pct":8.5},"temperature":{"status":"ok","c":28.10},"npk":{"status":"timeout","category_code":null,"category":null,"npk_pct":null},"ph":{"status":"ok","raw_12bit":1600,"adc_10bit":400,"value":3.4},"tds_ec":{"status":"ok","raw_12bit":1900,"voltage":1.630,"ec_ms_cm":2.450,"tds_ppm":1225.0,"temp_compensated":true}}"#;
    let resp_on = esp32_m1_snapshot_handler(
        State(state.clone()),
        headers,
        Json(serde_json::from_str(snap2_json).unwrap()),
    )
    .await;
    let (st_on, _): (StatusCode, ApiResponse) = read_json(resp_on).await;
    assert_eq!(st_on, StatusCode::OK);
    assert!(state.snapshot.lock().unwrap().offline_buffer.is_empty());

    let m3_records = received_m3.lock().unwrap();
    assert_eq!(m3_records.len(), 2);
    assert!(
        m3_records
            .iter()
            .all(|r| r.device_id == dev_uuid && r.plot_id == plot_uuid)
    );
}
