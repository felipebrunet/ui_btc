mod auth;
mod lightning;
mod node;
mod psbt;
mod wallet;

use std::sync::Arc;

use axum::routing::{get, post};
use axum::Router;

use crate::state::AppState;

pub fn api_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/health", get(health))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/node/status", get(node::status))
        .route("/wallets", get(wallet::list).post(wallet::create))
        .route("/wallets/from_xpub", post(wallet::create_from_xpub))
        .route("/wallets/{id}", get(wallet::get).delete(wallet::delete))
        .route("/wallets/{id}/sync", post(wallet::sync))
        .route("/wallets/{id}/address", post(wallet::new_address))
        .route("/wallets/{id}/summary", get(wallet::summary))
        .route("/wallets/{id}/psbt", post(psbt::create))
        .route("/wallets/{id}/psbt/finalize", post(psbt::finalize))
        .route("/lightning/status", get(lightning::status))
        .route("/lightning/balances", get(lightning::balances))
        .route("/lightning/channels", get(lightning::channels))
        .route("/lightning/address", post(lightning::new_address))
        .route("/lightning/wallet", get(lightning::wallet_state))
        .route("/lightning/wallet/init", post(lightning::init_wallet))
        .route("/lightning/wallet/unlock", post(lightning::unlock_wallet))
}

async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "ok": true,
        "service": "ui_btc",
        "philosophy": "voyager",
    }))
}
