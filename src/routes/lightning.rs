use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::auth::AuthUser;
use crate::services::lightning::{
    InitWalletResponse, LightningBalances, LightningStatus, UnlockWalletResponse,
    WalletStateResponse,
};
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

pub async fn wallet_state(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<WalletStateResponse> {
    Json(state.lightning.wallet_state().await)
}

#[derive(Debug, Deserialize)]
pub struct InitWalletBody {
    pub password: String,
    /// Optional 24-word aezeed for recovery. Omit to generate a new seed.
    pub mnemonic: Option<Vec<String>>,
    pub aezeed_passphrase: Option<String>,
}

pub async fn init_wallet(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<InitWalletBody>,
) -> Json<InitWalletResponse> {
    Json(
        state
            .lightning
            .init_wallet(body.password, body.mnemonic, body.aezeed_passphrase)
            .await,
    )
}

#[derive(Debug, Deserialize)]
pub struct UnlockWalletBody {
    pub password: String,
}

pub async fn unlock_wallet(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<UnlockWalletBody>,
) -> Json<UnlockWalletResponse> {
    Json(state.lightning.unlock_wallet(body.password).await)
}
