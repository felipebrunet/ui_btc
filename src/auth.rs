//! Session cookie auth (LAN / Tailscale). Passwords stored as Argon2id hashes.

use std::collections::HashMap;
use std::sync::Arc;

use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;
use password_hash::rand_core::OsRng;
use rand::RngCore;
use tokio::sync::RwLock;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const SESSION_COOKIE: &str = "ui_btc_session";
const SESSION_TTL_SECS: i64 = 60 * 60 * 24 * 7; // 7 days

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub username: String,
    pub expires_unix: i64,
}

#[derive(Default)]
pub struct SessionStore {
    inner: RwLock<HashMap<String, SessionRecord>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn create(&self, username: &str) -> String {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        let token = hex::encode(bytes);
        let expires = chrono::Utc::now().timestamp() + SESSION_TTL_SECS;
        self.inner.write().await.insert(
            token.clone(),
            SessionRecord {
                username: username.to_string(),
                expires_unix: expires,
            },
        );
        token
    }

    pub async fn get(&self, token: &str) -> Option<SessionRecord> {
        let mut guard = self.inner.write().await;
        let now = chrono::Utc::now().timestamp();
        guard.retain(|_, s| s.expires_unix > now);
        guard.get(token).cloned()
    }

    pub async fn revoke(&self, token: &str) {
        self.inner.write().await.remove(token);
    }
}

pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("argon2 hash failed: {e}"))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Extractor: requires a valid session cookie.
pub struct AuthUser {
    pub username: String,
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_request_parts(parts, &())
            .await
            .map_err(|_| AppError::Unauthorized)?;
        let token = jar
            .get(SESSION_COOKIE)
            .map(|c| c.value().to_string())
            .ok_or(AppError::Unauthorized)?;
        let session = state
            .sessions
            .get(&token)
            .await
            .ok_or(AppError::Unauthorized)?;
        Ok(AuthUser {
            username: session.username,
        })
    }
}
