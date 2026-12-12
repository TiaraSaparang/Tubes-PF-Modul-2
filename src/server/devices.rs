// ============================================================================
// Device::provision & buat_token_perangkat_murni (mencetak "KTP" unik devtok-... untuk tiap alat), plus verifikasi_token untuk ngecek keaslian alat.
// STATUS: HANDLER KONTROL INTERVAL, PROVISIONING, PEMILIK, & HAPUS PERANGKAT
// ============================================================================

use super::auth::authenticate_user_headers;
use super::{
    ApiResponse, AppState, DeleteDevicePayload, RegisterDevicePayload, UpdateIntervalPayload,
    UpdateOwnerPayload,
};
use crate::device::Device;
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{Aksi, otorisasi_aksi_perangkat, validasi_akses};
use crate::user::sinkron_perangkat_user_murni;
use axum::{
    extract::{Json, State},
    http::{StatusCode, header::HeaderMap},
    response::{IntoResponse, Response},
};

pub(super) async fn update_interval_handler(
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

pub(super) async fn register_device_handler(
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

pub(super) async fn update_device_owner_handler(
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

pub(super) async fn delete_device_handler(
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
