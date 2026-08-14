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
    /// Vault chain backend: `bitcoind` or `electrum`.
    pub chain_source: String,
    /// Endpoint the vault uses (RPC URL or Electrum `ssl://host:port`).
    pub chain_endpoint: String,
    pub bitcoind_rpc: String,
    pub lnd_rest: String,
    /// LND's own bitcoin backend as configured in ui_btc (`neutrino` / `bitcoind` / `btcd`).
    pub lnd_bitcoin_backend: Option<String>,
    /// Where this ui_btc process is listening (bind:port).
    pub listen: String,
    pub bitcoin: BitcoinStatus,
    pub lightning: LightningStatus,
}

pub async fn status(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<NodeStatusResponse> {
    let (bitcoin, lightning) = tokio::join!(state.chain.status(), state.lightning.status());
    Json(NodeStatusResponse {
        configured_network: state.config.chain.as_str().into(),
        configured_network_name: state.config.chain.display_name().into(),
        chain_source: state.config.chain_source.as_str().into(),
        chain_endpoint: state.config.chain_endpoint(),
        bitcoind_rpc: match state.config.chain_source {
            crate::config::ChainSource::Bitcoind => state.config.bitcoind_rpc_url(),
            crate::config::ChainSource::Electrum => state.config.chain_endpoint(),
        },
        lnd_rest: state.config.lnd_rest_host(),
        lnd_bitcoin_backend: state
            .config
            .lnd_bitcoin_backend()
            .map(str::to_string),
        listen: state.config.listen_addr(),
        bitcoin,
        lightning,
    })
}
