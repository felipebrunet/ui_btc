use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde_json::json;

use crate::auth::AuthUser;
use crate::services::lightning::{LightningBalances, LightningStatus};
use crate::state::AppState;

pub async fn status(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<LightningStatus> {
    Json(state.lightning.status().await)
}

pub async fn balances(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<LightningBalances> {
    Json(state.lightning.balances().await)
}

/// Soft-fail: if LND is down, return 200 + error field (same style as status/balances).
pub async fn channels(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.list_channels().await {
        Ok(v) => Json(v),
        Err(e) => Json(json!({
            "connected": false,
            "channels": [],
            "error": e,
        })),
    }
}

pub async fn new_address(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.new_address().await {
        Ok(address) => Json(json!({
            "ok": true,
            "address": address,
            "note": "LND operational on-chain address (hot). Not a vault address."
        })),
        Err(e) => Json(json!({
            "ok": false,
            "address": null,
            "error": e,
        })),
    }
}
