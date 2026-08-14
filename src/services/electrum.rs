//! Electrum client (vault sync + broadcast + tip height).

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use bdk_electrum::electrum_client::raw_client::{
    ElectrumSslStream, RawClient, ToSocketAddrsDomain,
};
use bdk_electrum::electrum_client::ElectrumApi;
use bdk_electrum::BdkElectrumClient;
use bitcoin::consensus::encode::deserialize;
use bitcoin::Transaction;

use crate::network::ChainNetwork;
use crate::services::bitcoin::BitcoinStatus;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const STATUS_BUDGET: Duration = Duration::from_secs(12);
/// Serve last Electrum tip without redialing (blocks are ~10 min).
const STATUS_TTL: Duration = Duration::from_secs(60);

/// Hostname kept for TLS SNI; only IPv4 addresses are dialed (avoids IPv6 blackholes).
#[derive(Clone)]
struct V4Target {
    host: String,
    addrs: Vec<SocketAddr>,
}

impl ToSocketAddrs for V4Target {
    type Iter = std::vec::IntoIter<SocketAddr>;
    fn to_socket_addrs(&self) -> std::io::Result<Self::Iter> {
        Ok(self.addrs.clone().into_iter())
    }
}

impl ToSocketAddrsDomain for V4Target {
    fn domain(&self) -> Option<&str> {
        Some(self.host.as_str())
    }
}

pub type ElectrumHandle = BdkElectrumClient<RawClient<ElectrumSslStream>>;

#[derive(Clone)]
pub struct ElectrumService {
    url: String,
    chain: ChainNetwork,
    cache: Arc<tokio::sync::Mutex<Option<(Instant, BitcoinStatus)>>>,
}

fn parse_ssl_host_port(url: &str) -> Result<(String, u16)> {
    let rest = url
        .trim()
        .strip_prefix("ssl://")
        .or_else(|| url.trim().strip_prefix("tcp://"))
        .unwrap_or(url.trim());
    let (host, port) = rest
        .rsplit_once(':')
        .ok_or_else(|| anyhow!("electrum url must be ssl://host:port (got {url})"))?;
    let host = host.trim_matches(|c| c == '[' || c == ']');
    if host.is_empty() {
        bail!("empty electrum host in {url}");
    }
    Ok((host.to_string(), port.parse().context("electrum port")?))
}

pub fn connect(url: &str) -> Result<ElectrumHandle> {
    let (host, port) = parse_ssl_host_port(url)?;
    let addrs: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .with_context(|| format!("resolve {host}"))?
        .filter(|a| a.is_ipv4())
        .collect();
    if addrs.is_empty() {
        bail!("no IPv4 address for {host} (IPv6-only is skipped)");
    }
    let target = V4Target { host, addrs };
    let raw = RawClient::new_ssl(target, true, Some(CONNECT_TIMEOUT), None)
        .with_context(|| format!("electrum connect {url}"))?;
    Ok(BdkElectrumClient::new(raw))
}

/// Primary URL first, then network fallbacks (skipping duplicates).
pub fn electrum_url_candidates(primary: &str, chain: ChainNetwork) -> Vec<String> {
    let primary = primary.trim().to_string();
    let mut out = Vec::new();
    if !primary.is_empty() {
        out.push(primary.clone());
    }
    if let Some(def) = chain.default_electrum_url() {
        if !out.iter().any(|u| u == def) {
            out.push(def.to_string());
        }
    }
    for fb in chain.electrum_fallbacks() {
        if !out.iter().any(|u| u == fb) {
            out.push((*fb).to_string());
        }
    }
    out
}

impl ElectrumService {
    pub fn new(url: String, chain: ChainNetwork) -> Self {
        Self {
            url,
            chain,
            cache: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn chain(&self) -> ChainNetwork {
        self.chain
    }

    pub async fn status(&self) -> BitcoinStatus {
        {
            let guard = self.cache.lock().await;
            if let Some((at, st)) = guard.as_ref() {
                if at.elapsed() < STATUS_TTL {
                    return st.clone();
                }
                let stale = st.clone();
                drop(guard);
                let this = self.clone();
                tokio::spawn(async move {
                    let _ = this.refresh_status().await;
                });
                return stale;
            }
        }
        self.refresh_status().await
    }

    async fn refresh_status(&self) -> BitcoinStatus {
        let network = self.chain.as_str().to_string();
        let mut urls = electrum_url_candidates(&self.url, self.chain);
        urls.truncate(2);
        let probe = tokio::task::spawn_blocking(move || tip_from_any(&urls));
        let st = match tokio::time::timeout(STATUS_BUDGET, probe).await {
            Ok(Ok(Ok((url, height)))) => BitcoinStatus {
                connected: true,
                network,
                chain: Some(self.chain.as_str().into()),
                blocks: Some(height as u64),
                headers: Some(height as u64),
                verification_progress: Some(1.0),
                initial_block_download: Some(false),
                peers: None,
                version: Some(format!("electrum {url}")),
                error: None,
            },
            Ok(Ok(Err(e))) => electrum_down(network, e.to_string()),
            Ok(Err(e)) => electrum_down(network, e.to_string()),
            Err(_) => electrum_down(network, "electrum status timed out".into()),
        };
        if st.connected {
            *self.cache.lock().await = Some((Instant::now(), st.clone()));
        }
        st
    }

    pub async fn broadcast_raw_tx(&self, raw_hex: String) -> Result<String> {
        let urls = electrum_url_candidates(&self.url, self.chain);
        tokio::task::spawn_blocking(move || {
            let trimmed = raw_hex.trim();
            let hex_str = trimmed.strip_prefix("0x").unwrap_or(trimmed);
            let bytes = hex::decode(hex_str).context("raw tx hex")?;
            let tx: Transaction = deserialize(&bytes).context("decode raw tx")?;
            let mut last = anyhow::anyhow!("no Electrum servers configured");
            for url in &urls {
                match connect(url) {
                    Ok(client) => match client.transaction_broadcast(&tx) {
                        Ok(txid) => return Ok(txid.to_string()),
                        Err(e) => last = anyhow::anyhow!("electrum broadcast at {url}: {e}"),
                    },
                    Err(e) => last = e,
                }
            }
            Err(last)
        })
        .await
        .context("join electrum broadcast")?
    }
}

fn tip_from_any(urls: &[String]) -> Result<(String, u32)> {
    let mut last = anyhow::anyhow!("no Electrum servers configured");
    for url in urls {
        match connect(url) {
            Ok(client) => match client.inner.block_headers_subscribe() {
                Ok(h) => return Ok((url.clone(), h.height as u32)),
                Err(e) => last = anyhow::anyhow!("electrum tip at {url}: {e}"),
            },
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn electrum_down(network: String, error: String) -> BitcoinStatus {
    BitcoinStatus {
        connected: false,
        network,
        chain: None,
        blocks: None,
        headers: None,
        verification_progress: None,
        initial_block_download: None,
        peers: None,
        version: None,
        error: Some(error),
    }
}

#[cfg(test)]
mod tests {
    use super::electrum_url_candidates;
    use crate::network::ChainNetwork;

    #[test]
    fn mainnet_lists_fallbacks() {
        let urls = electrum_url_candidates("ssl://mempool.space:50002", ChainNetwork::Mainnet);
        assert!(urls[0].contains("mempool.space"));
        assert!(urls.iter().any(|u| u.contains("blockstream.info")));
        assert!(urls.iter().any(|u| u.contains("emzy")));
    }

    #[test]
    fn parse_ssl_url() {
        let (h, p) = super::parse_ssl_host_port("ssl://mempool.space:50002").unwrap();
        assert_eq!(h, "mempool.space");
        assert_eq!(p, 50002);
    }
}
