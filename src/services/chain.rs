//! Vault chain backend: local bitcoind RPC or public Electrum.

use std::sync::Arc;

use anyhow::{anyhow, Result};
use bitcoin::Network;

use crate::config::{ChainSource, Config};
use crate::network::ChainNetwork;
use crate::services::bdk_vault::VaultSnapshot;
use crate::services::bitcoin::{BitcoinService, BitcoinStatus};
use crate::services::electrum::ElectrumService;

#[derive(Clone)]
pub struct ChainService {
    kind: ChainSource,
    chain: ChainNetwork,
    bitcoin: Option<BitcoinService>,
    electrum: Option<ElectrumService>,
}

impl ChainService {
    pub fn from_config(cfg: &Config) -> Self {
        match cfg.chain_source {
            ChainSource::Bitcoind => Self {
                kind: ChainSource::Bitcoind,
                chain: cfg.chain,
                bitcoin: Some(BitcoinService::new(cfg.bitcoind.clone(), cfg.chain)),
                electrum: None,
            },
            ChainSource::Electrum => {
                let url = cfg
                    .electrum_url
                    .clone()
                    .expect("electrum_url validated at config load");
                Self {
                    kind: ChainSource::Electrum,
                    chain: cfg.chain,
                    bitcoin: None,
                    electrum: Some(ElectrumService::new(url, cfg.chain)),
                }
            }
        }
    }

    pub fn kind(&self) -> ChainSource {
        self.kind
    }

    pub fn chain(&self) -> ChainNetwork {
        self.chain
    }

    pub fn bdk_network(&self) -> Network {
        self.chain.bdk_network()
    }

    pub async fn status(&self) -> BitcoinStatus {
        match self.kind {
            ChainSource::Bitcoind => match &self.bitcoin {
                Some(b) => b.status().await,
                None => unreachable_status(self.chain, "bitcoind backend missing"),
            },
            ChainSource::Electrum => match &self.electrum {
                Some(e) => e.status().await,
                None => unreachable_status(self.chain, "electrum backend missing"),
            },
        }
    }

    pub async fn broadcast_raw_tx(&self, raw_hex: String) -> Result<String> {
        match self.kind {
            ChainSource::Bitcoind => {
                let b = self
                    .bitcoin
                    .as_ref()
                    .ok_or_else(|| anyhow!("bitcoind backend missing"))?;
                b.broadcast_raw_tx(raw_hex).await
            }
            ChainSource::Electrum => {
                let e = self
                    .electrum
                    .as_ref()
                    .ok_or_else(|| anyhow!("electrum backend missing"))?;
                e.broadcast_raw_tx(raw_hex).await
            }
        }
    }

    pub async fn sync_vault(
        &self,
        data_dir: std::path::PathBuf,
        wallet_id: String,
        descriptor: String,
        change_descriptor: Option<String>,
        network: Network,
    ) -> Result<VaultSnapshot> {
        match self.kind {
            ChainSource::Bitcoind => {
                let client = Arc::new(
                    self.bitcoin
                        .as_ref()
                        .ok_or_else(|| anyhow!("bitcoind backend missing"))?
                        .build_client()?,
                );
                tokio::task::spawn_blocking(move || {
                    crate::services::bdk_vault::sync_wallet(
                        &data_dir,
                        &wallet_id,
                        &descriptor,
                        change_descriptor.as_deref(),
                        network,
                        client,
                        0,
                    )
                })
                .await
                .map_err(|e| anyhow!("sync join: {e}"))?
            }
            ChainSource::Electrum => {
                let electrum = self
                    .electrum
                    .as_ref()
                    .ok_or_else(|| anyhow!("electrum backend missing"))?;
                let url = electrum.url().to_string();
                let net = electrum.chain();
                tokio::task::spawn_blocking(move || {
                    crate::services::bdk_vault::sync_wallet_electrum(
                        &data_dir,
                        &wallet_id,
                        &descriptor,
                        change_descriptor.as_deref(),
                        network,
                        &url,
                        net,
                    )
                })
                .await
                .map_err(|e| anyhow!("sync join: {e}"))?
            }
        }
    }
}

fn unreachable_status(chain: ChainNetwork, error: &str) -> BitcoinStatus {
    BitcoinStatus {
        connected: false,
        network: chain.as_str().into(),
        chain: None,
        blocks: None,
        headers: None,
        verification_progress: None,
        initial_block_download: None,
        peers: None,
        version: None,
        error: Some(error.into()),
    }
}
