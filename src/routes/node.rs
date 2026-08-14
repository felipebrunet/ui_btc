use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::auth::AuthUser;
use crate::services::bitcoin::BitcoinStatus;
use crate::services::lightning::LightningStatus;
use crate::state::AppState;

#[derive(Serialize)]
pub struct NodeStatusResponse {
    /// Configured / CLI network (ui_btc side), even if bitcoind is offline.
    pub configured_network: String,
    pub configured_network_name: String,
    pub bitcoind_rpc: String,
    pub lnd_rest: String,
    /// Where this ui_btc process is listening (bind:port).
    pub listen: String,
    pub bitcoin: BitcoinStatus,
    pub lightning: LightningStatus,
}

pub async fn status(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<NodeStatusResponse> {
    let (bitcoin, lightning) = tokio::join!(state.bitcoin.status(), state.lightning.status());
    Json(NodeStatusResponse {
        configured_network: state.config.chain.as_str().into(),
        configured_network_name: state.config.chain.display_name().into(),
        bitcoind_rpc: state.config.bitcoind_rpc_url(),
        lnd_rest: state.config.lnd_rest_host(),
        listen: state.config.listen_addr(),
        bitcoin,
        lightning,
    })
}
