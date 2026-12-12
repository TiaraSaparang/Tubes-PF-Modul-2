// ============================================================================
// FILE: src/server/auth.rs
// STATUS: AUTENTIKASI PENGGUNA (BEARER/BASIC), API KEY GATEWAY, & DEVICE TOKEN
// ============================================================================

use super::{
    ApiResponse, AppState, ForgotPasswordPayload, LoginPayload, LoginResponse, RegisterUserPayload,
};
use crate::pipeline::GatewaySnapshot;
use crate::rbac::{parse_basic_auth, parse_bearer_token, verify_api_key};
use crate::user::{
    User, register_mandiri_murni, reset_password_murni, sinkron_perangkat_user_murni,
    verifikasi_login,
};
use axum::{
    extract::{Json, Request, State},
    http::{StatusCode, header::HeaderMap},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    unix_secs_to_iso8601(secs)
}

pub(crate) fn unix_secs_to_iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Fungsi murni: Mengonversi string timestamp ISO-8601 UTC menjadi epoch detik.
pub(crate) fn iso8601_to_unix_secs(iso: &str) -> Option<u64> {
    let s = iso.trim();
    if s.len() < 19 || !s.is_ascii() {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u64 = s.get(11..13)?.parse().ok()?;
    let min: u64 = s.get(14..16)?.parse().ok()?;
    let sec: u64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour >= 24
        || min >= 60
        || sec >= 60
    {
        return None;
    }

    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// Autentikasi pengguna dari header `Authorization` (Bearer session atau Basic Auth).
pub(super) fn authenticate_user_headers(
    headers: &HeaderMap,
    state: &AppState,
) -> Result<User, (StatusCode, Json<ApiResponse>)> {
    let auth_str = headers
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: "Autentikasi diperlukan: silakan login terlebih dahulu".to_string(),
                }),
            )
        })?;

    if let Some(token) = parse_bearer_token(auth_str) {
        let maybe_username = state
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(token).cloned());

        if let Some(username) = maybe_username {
            let guard = state.snapshot.lock().unwrap();
            if let Some(user) = guard.users.iter().find(|u| u.username == username) {
                return Ok(user.clone());
            }
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: "Sesi login tidak valid atau telah berakhir".to_string(),
            }),
        ));
    }

    if let Some((username, password)) = parse_basic_auth(auth_str) {
        let guard = state.snapshot.lock().unwrap();
        return match verifikasi_login(&guard.users, &username, &password) {
            Ok(user) => Ok(user.clone()),
            Err(msg) => Err((
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse {
                    success: false,
                    message: msg,
                }),
            )),
        };
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(ApiResponse {
            success: false,
            message: "Format header Authorization tidak dikenali (gunakan Bearer atau Basic)"
                .to_string(),
        }),
    ))
}

/// Middleware autentikasi gateway (`X-API-Key`).
pub(super) async fn authenticate_gateway_key(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let provided_key = request
        .headers()
        .get("X-API-Key")
        .and_then(|value| value.to_str().ok());

    match verify_api_key(provided_key, &state.api_key) {
        Ok(()) => next.run(request).await,
        Err(msg) => (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: msg,
            }),
        )
            .into_response(),
    }
}

pub(super) fn verify_device_token_header(
    headers: &HeaderMap,
    snap: &GatewaySnapshot,
    device_id: &str,
) -> Result<(), (StatusCode, Json<ApiResponse>)> {
    if let Some(provided_token) = headers
        .get("X-Device-Token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        && let Some(device) = snap.registry.cari(device_id)
        && !device.verifikasi_token(provided_token)
    {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                success: false,
                message: format!(
                    "Token identifikasi perangkat '{}' tidak valid (Device Identification ditolak)",
                    device_id
                ),
            }),
        ));
    }
    Ok(())
}

pub(super) async fn login_handler(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> impl IntoResponse {
    let verified_user = {
        let guard = state.snapshot.lock().unwrap();
        verifikasi_login(&guard.users, &payload.username, &payload.password).cloned()
    };

    match verified_user {
        Ok(user) => {
            let mut counter = state.session_counter.lock().unwrap();
            let token = format!("sess-{}-{}", *counter, user.username);
            *counter += 1;

            state
                .sessions
                .lock()
                .unwrap()
                .insert(token.clone(), user.username.clone());

            (
                StatusCode::OK,
                Json(LoginResponse {
                    success: true,
                    message: format!(
                        "Autentikasi berhasil sebagai '{}' ({:?})",
                        user.username, user.role
                    ),
                    token: Some(token),
                    user: Some(user),
                }),
            )
        }
        Err(err_msg) => (
            StatusCode::UNAUTHORIZED,
            Json(LoginResponse {
                success: false,
                message: err_msg,
                token: None,
                user: None,
            }),
        ),
    }
}

pub(super) async fn register_handler(
    State(state): State<AppState>,
    Json(payload): Json<RegisterUserPayload>,
) -> impl IntoResponse {
    let hasil = {
        let mut guard = state.snapshot.lock().unwrap();
        register_mandiri_murni(
            &guard.users,
            &payload.username,
            &payload.email,
            &payload.password,
            payload.role.as_deref(),
        )
        .map(|added| {
            let synced = sinkron_perangkat_user_murni(&added, &guard.kepemilikan);
            let created = synced
                .iter()
                .find(|u| u.username.eq_ignore_ascii_case(payload.username.trim()))
                .cloned();
            *guard = GatewaySnapshot {
                users: synced,
                ..guard.clone()
            };
            created
        })
    };

    match hasil {
        Ok(Some(user)) => {
            let mut counter = state.session_counter.lock().unwrap();
            let token = format!("sess-{}-{}", *counter, user.username);
            *counter += 1;

            state
                .sessions
                .lock()
                .unwrap()
                .insert(token.clone(), user.username.clone());

            (
                StatusCode::CREATED,
                Json(LoginResponse {
                    success: true,
                    message: format!(
                        "Pendaftaran akun '{}' ({:?}) berhasil",
                        user.username, user.role
                    ),
                    token: Some(token),
                    user: Some(user),
                }),
            )
        }
        Ok(None) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(LoginResponse {
                success: false,
                message: "Gagal memuat akun yang baru didaftarkan".to_string(),
                token: None,
                user: None,
            }),
        ),
        Err(err_msg) => {
            let status = if err_msg.contains("Admin") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            (
                status,
                Json(LoginResponse {
                    success: false,
                    message: err_msg,
                    token: None,
                    user: None,
                }),
            )
        }
    }
}

pub(super) async fn forgot_password_handler(
    State(state): State<AppState>,
    Json(payload): Json<ForgotPasswordPayload>,
) -> impl IntoResponse {
    let hasil = {
        let mut guard = state.snapshot.lock().unwrap();
        reset_password_murni(
            &guard.users,
            &payload.username,
            &payload.email,
            &payload.new_password,
        )
        .map(|updated_users| {
            *guard = GatewaySnapshot {
                users: updated_users,
                ..guard.clone()
            };
        })
    };

    match hasil {
        Ok(()) => (
            StatusCode::OK,
            Json(ApiResponse {
                success: true,
                message: "Password berhasil diperbarui. Silakan masuk dengan password baru."
                    .to_string(),
            }),
        ),
        Err(err_msg) => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse {
                success: false,
                message: err_msg,
            }),
        ),
    }
}

pub(super) async fn logout_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Some(auth_str) = headers.get("Authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = parse_bearer_token(auth_str)
    {
        state.sessions.lock().unwrap().remove(token);
    }
    Json(ApiResponse {
        success: true,
        message: "Sesi berhasil diakhiri dari server".to_string(),
    })
}
