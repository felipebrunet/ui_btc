//! Chain network presets: default localhost ports and paths for bitcoind + LND.

use std::path::PathBuf;

use anyhow::{bail, Result};
use bitcoin::Network as BdkNetwork;

/// Supported chain targets for a personal single-machine setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainNetwork {
    Mainnet,
    Testnet3,
    Testnet4,
    Signet,
    Regtest,
}

impl ChainNetwork {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "main" | "mainnet" => Ok(Self::Mainnet),
            "test" | "testnet" | "testnet3" => Ok(Self::Testnet3),
            "testnet4" => Ok(Self::Testnet4),
            "signet" => Ok(Self::Signet),
            "regtest" => Ok(Self::Regtest),
            other => bail!(
                "unknown network '{other}' (use mainnet|testnet3|testnet4|signet|regtest)"
            ),
        }
    }

    /// Stable id stored in config / API (and used by BDK path helpers).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet3 => "testnet3",
            Self::Testnet4 => "testnet4",
            Self::Signet => "signet",
            Self::Regtest => "regtest",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mainnet => "Bitcoin mainnet",
            Self::Testnet3 => "Bitcoin testnet3",
            Self::Testnet4 => "Bitcoin testnet4",
            Self::Signet => "Bitcoin signet",
            Self::Regtest => "Bitcoin regtest",
        }
    }

    /// BIP44 coin_type: 0 mainnet, 1 for all test networks.
    #[allow(dead_code)]
    pub fn bip_coin_type(self) -> u32 {
        match self {
            Self::Mainnet => 0,
            _ => 1,
        }
    }

    pub fn bdk_network(self) -> BdkNetwork {
        match self {
            Self::Mainnet => BdkNetwork::Bitcoin,
            Self::Testnet3 => BdkNetwork::Testnet,
            Self::Testnet4 => BdkNetwork::Testnet4,
            Self::Signet => BdkNetwork::Signet,
            Self::Regtest => BdkNetwork::Regtest,
        }
    }

    /// Default bitcoind JSON-RPC port (Core).
    pub fn bitcoind_rpc_port(self) -> u16 {
        match self {
            Self::Mainnet => 8332,
            Self::Testnet3 => 18332,
            Self::Testnet4 => 48332,
            Self::Signet => 38332,
            Self::Regtest => 18443,
        }
    }

    /// Default LND REST port (stock lnd.conf).
    pub fn lnd_rest_port(self) -> u16 {
        let _ = self;
        8080
    }

    /// Subdir under `~/.bitcoin/` for the cookie file.
    pub fn bitcoin_datadir_subdir(self) -> Option<&'static str> {
        match self {
            Self::Mainnet => None, // cookie at ~/.bitcoin/.cookie
            Self::Testnet3 => Some("testnet3"),
            Self::Testnet4 => Some("testnet4"),
            Self::Signet => Some("signet"),
            Self::Regtest => Some("regtest"),
        }
    }

    /// LND chain folder name under `~/.lnd/data/chain/bitcoin/`.
    pub fn lnd_chain_dir(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet3 => "testnet",
            Self::Testnet4 => "testnet4",
            Self::Signet => "signet",
            Self::Regtest => "regtest",
        }
    }

    pub fn default_bitcoind_rpc_url(self) -> String {
        format!("http://127.0.0.1:{}", self.bitcoind_rpc_port())
    }

    pub fn default_lnd_rest_host(self) -> String {
        format!("https://127.0.0.1:{}", self.lnd_rest_port())
    }

    pub fn default_cookie_path(self) -> PathBuf {
        let home = home_dir();
        match self.bitcoin_datadir_subdir() {
            None => home.join(".bitcoin").join(".cookie"),
            Some(sub) => home.join(".bitcoin").join(sub).join(".cookie"),
        }
    }

    pub fn default_lnd_macaroon_path(self) -> PathBuf {
        home_dir()
            .join(".lnd")
            .join("data")
            .join("chain")
            .join("bitcoin")
            .join(self.lnd_chain_dir())
            .join("admin.macaroon")
    }

    pub fn default_lnd_tls_cert_path(self) -> PathBuf {
        home_dir().join(".lnd").join("tls.cert")
    }

    /// Public Electrum SSL URL. None on regtest.
    pub fn default_electrum_url(self) -> Option<&'static str> {
        match self {
            Self::Mainnet => Some("ssl://mempool.space:50002"),
            Self::Testnet3 => Some("ssl://mempool.space:60002"),
            Self::Testnet4 => Some("ssl://mempool.space:40002"),
            Self::Signet => Some("ssl://mempool.space:60602"),
            Self::Regtest => None,
        }
    }

    /// Extra Electrum servers to try after the primary fails.
    pub fn electrum_fallbacks(self) -> &'static [&'static str] {
        match self {
            Self::Mainnet => &[
                "ssl://electrum.blockstream.info:50002",
                "ssl://fulcrum.sethforprivacy.com:50002",
                "ssl://electrum.emzy.de:50002",
                "ssl://fortress.qtornado.com:443",
            ],
            Self::Testnet3 => &["ssl://electrum.blockstream.info:60002"],
            Self::Testnet4 => &[],
            Self::Signet => &[],
            Self::Regtest => &[],
        }
    }
}

fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("HOME") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    if let Ok(h) = std::env::var("USERPROFILE") {
        if !h.is_empty() {
            return PathBuf::from(h);
        }
    }
    PathBuf::from(".")
}
