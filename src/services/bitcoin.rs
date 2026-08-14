//! bitcoind JSON-RPC client (node status + broadcast / BDK chain source).

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use bitcoincore_rpc::{Auth, Client, RpcApi};
use serde::Serialize;

use crate::config::BitcoindConfig;
use crate::network::ChainNetwork;

#[derive(Clone)]
pub struct BitcoinService {
    cfg: BitcoindConfig,
    chain: ChainNetwork,
    client: Arc<tokio::sync::Mutex<Option<Client>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BitcoinStatus {
    pub connected: bool,
    pub network: String,
    pub chain: Option<String>,
    pub blocks: Option<u64>,
    pub headers: Option<u64>,
    pub verification_progress: Option<f64>,
    pub initial_block_download: Option<bool>,
    pub peers: Option<u64>,
    pub version: Option<String>,
    pub error: Option<String>,
}

impl BitcoinService {
    pub fn new(cfg: BitcoindConfig, chain: ChainNetwork) -> Self {
        Self {
            cfg,
            chain,
            client: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    #[allow(dead_code)]
    pub fn chain(&self) -> ChainNetwork {
        self.chain
    }

    #[allow(dead_code)]
    pub fn network_label(&self) -> &'static str {
        self.chain.as_str()
    }

    pub fn rpc_url(&self) -> String {
        self.cfg
            .url
            .clone()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| self.chain.default_bitcoind_rpc_url())
    }

    pub fn auth(&self) -> Result<Auth> {
        if let Some(path) = &self.cfg.cookie_path {
            if !path.as_os_str().is_empty() {
                return Ok(Auth::CookieFile(PathBuf::from(path)));
            }
        }
        let user = self
            .cfg
            .user
            .clone()
            .ok_or_else(|| anyhow!("bitcoind user missing"))?;
        let pass = self
            .cfg
            .password
            .clone()
            .ok_or_else(|| anyhow!("bitcoind password missing"))?;
        Ok(Auth::UserPass(user, pass))
    }

    pub fn build_client(&self) -> Result<Client> {
        Client::new(&self.rpc_url(), self.auth()?).context("create bitcoind RPC client")
    }

    #[allow(dead_code)]
    pub fn bdk_network(&self) -> bitcoin::Network {
        self.chain.bdk_network()
    }

    async fn with_client<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Client) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let mut guard = self.client.lock().await;
        if guard.is_none() {
            let client = self.build_client()?;
            *guard = Some(client);
        }
        drop(guard);
        let url = self.rpc_url();
        let auth = self.auth()?;
        tokio::task::spawn_blocking(move || {
            let client = Client::new(&url, auth).context("bitcoind connect")?;
            f(&client)
        })
        .await
        .context("join blocking bitcoind call")?
    }

    pub async fn status(&self) -> BitcoinStatus {
        let network = self.chain.as_str().to_string();
        match self
            .with_client(|c| {
                let info = c.get_blockchain_info().context("getblockchaininfo")?;
                let net = c.get_network_info().context("getnetworkinfo")?;
                Ok((info, net))
            })
            .await
        {
            Ok((info, net)) => BitcoinStatus {
                connected: true,
                network,
                chain: Some(info.chain.to_string()),
                blocks: Some(info.blocks),
                headers: Some(info.headers),
                verification_progress: Some(info.verification_progress),
                initial_block_download: Some(info.initial_block_download),
                peers: Some(net.connections as u64),
                version: Some(format!("{} ({})", net.subversion, net.version)),
                error: None,
            },
            Err(e) => BitcoinStatus {
                connected: false,
                network,
                chain: None,
                blocks: None,
                headers: None,
                verification_progress: None,
                initial_block_download: None,
                peers: None,
                version: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn broadcast_raw_tx(&self, raw_hex: String) -> Result<String> {
        self.with_client(move |c| {
            let txid = c
                .send_raw_transaction(raw_hex.as_str())
                .context("sendrawtransaction")?;
            Ok(txid.to_string())
        })
        .await
    }
}
