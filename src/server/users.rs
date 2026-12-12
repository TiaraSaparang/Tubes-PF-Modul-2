// ============================================================================
// FILE: src/server/users.rs
// STATUS: HANDLER PENGELOLAAN PENGGUNA & PERAN / ROLE MANAGEMENT (KHUSUS ADMIN)
// ============================================================================

use super::auth::authenticate_user_headers;
use super::{AddUserPayload, ApiResponse, AppState, DeleteUserPayload, UpdateUserRolePayload};
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{Aksi, Role, validasi_akses};
use crate::user::{
    hapus_user_murni, sinkron_perangkat_user_murni, tambah_user_dengan_email_murni, ubah_role_murni,
};
use axum::{
    extract::{Json, State},
    http::{StatusCode, header::HeaderMap},
    response::{IntoResponse, Response},
};

pub(super) async fn add_user_handler(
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
    match tambah_user_dengan_email_murni(
        &guard.users,
        &payload.username,
        payload.email.as_deref(),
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

pub(super) async fn update_user_role_handler(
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

pub(super) async fn delete_user_handler(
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
