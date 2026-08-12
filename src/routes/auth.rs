use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use axum_extra::extract::CookieJar;
use cookie::{Cookie, SameSite};
use serde::Deserialize;
use serde_json::{json, Value};
use time::Duration;

use crate::auth::{verify_password, AuthUser, SESSION_COOKIE};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

pub async fn login(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Json(body): Json<LoginRequest>,
) -> AppResult<(StatusCode, CookieJar, Json<Value>)> {
    let expected_user = &state.config.auth.username;
    let expected_hash = &state.config.auth.password_hash;

    if body.username != *expected_user || !verify_password(&body.password, expected_hash) {
        // Constant-ish delay would be nicer; keep simple for Voyager.
        return Err(AppError::Unauthorized);
    }

    let token = state.sessions.create(&body.username).await;
    let cookie = Cookie::build((SESSION_COOKIE, token))
        .http_only(true)
        .same_site(SameSite::Strict)
        .path("/")
        .max_age(Duration::days(7))
        // Secure flag off: LAN/Tailscale often HTTP. Enable when TLS is added.
        .build();

    Ok((
        StatusCode::OK,
        jar.add(cookie),
        Json(json!({
            "ok": true,
            "username": body.username,
        })),
    ))
}

pub async fn logout(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
) -> (CookieJar, Json<Value>) {
    if let Some(c) = jar.get(SESSION_COOKIE) {
        state.sessions.revoke(c.value()).await;
    }
    let jar = jar.remove(Cookie::from(SESSION_COOKIE));
    (jar, Json(json!({ "ok": true })))
}

pub async fn me(user: AuthUser) -> Json<Value> {
    Json(json!({
        "username": user.username,
    }))
}

/// Helper for setting cookies in tests / future TLS.
#[allow(dead_code)]
pub fn apply_session_headers(headers: &mut HeaderMap, cookie: &Cookie<'_>) {
    if let Ok(val) = cookie.to_string().parse() {
        headers.insert(header::SET_COOKIE, val);
    }
}
