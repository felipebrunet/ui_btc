//! Load and validate runtime configuration (file + CLI network presets).

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::network::ChainNetwork;

/// Where vaults sync and broadcast on-chain data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainSource {
    Bitcoind,
    Electrum,
}

impl ChainSource {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "bitcoind" | "rpc" | "core" => Ok(Self::Bitcoind),
            "electrum" | "esplora" => Ok(Self::Electrum),
            other => bail!("unknown chain source '{other}' (use bitcoind|electrum)"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bitcoind => "bitcoind",
            Self::Electrum => "electrum",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub auth: AuthConfig,
    pub bitcoind: BitcoindConfig,
    pub lnd: LndConfig,
    /// Effective chain (from CLI flag or config).
    pub chain: ChainNetwork,
    /// Vault chain backend (bitcoind RPC or Electrum).
    pub chain_source: ChainSource,
    /// Resolved Electrum URL (`ssl://host:port`) when `chain_source` is Electrum.
    pub electrum_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
}

fn default_bind() -> String {
    "0.0.0.0".into()
}
fn default_port() -> u16 {
    38443
}
fn default_data_dir() -> PathBuf {
    PathBuf::from("./data")
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthConfig {
    pub username: String,
    pub password_hash: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BitcoindConfig {
    #[serde(default)]
    pub cookie_path: Option<PathBuf>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    /// Legacy field in toml: main|test|testnet3|testnet4|signet|regtest|mainnet
    #[serde(default)]
    pub network: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LndConfig {
    #[serde(default)]
    pub rest_host: Option<String>,
    #[serde(default)]
    pub macaroon_path: Option<PathBuf>,
    #[serde(default)]
    pub tls_cert_path: Option<PathBuf>,
    #[serde(default)]
    pub insecure_tls: bool,
    /// Optional domestic cap per LND on-chain send (sats).
    #[serde(default)]
    pub max_send_sats: Option<u64>,
    /// Optional domestic cap for LND on-chain sends per UTC day (sats).
    #[serde(default)]
    pub max_daily_sats: Option<u64>,
    /// Informational only — LND reads `bitcoin.node` from its own lnd.conf.
    /// Values: neutrino | bitcoind | btcd. Shown on the dashboard.
    #[serde(default)]
    pub bitcoin_backend: Option<String>,
}

/// Optional overrides from CLI (ports/paths). Empty = use network defaults.
#[derive(Debug, Clone, Default)]
pub struct CliOverrides {
    pub network: Option<ChainNetwork>,
    pub config_path: Option<PathBuf>,
    pub auth_user: Option<String>,
    pub auth_password: Option<String>,
    pub auth_password_hash: Option<String>,
    pub bind: Option<String>,
    pub port: Option<u16>,
    pub data_dir: Option<PathBuf>,
    pub bitcoind_rpc_url: Option<String>,
    pub bitcoind_rpc_port: Option<u16>,
    pub bitcoind_cookie: Option<PathBuf>,
    pub bitcoind_user: Option<String>,
    pub bitcoind_password: Option<String>,
    pub lnd_rest_host: Option<String>,
    pub lnd_rest_port: Option<u16>,
    pub lnd_macaroon: Option<PathBuf>,
    pub lnd_tls_cert: Option<PathBuf>,
    pub lnd_insecure_tls: Option<bool>,
    /// Informational: LND's own bitcoin backend (neutrino | bitcoind | btcd).
    pub lnd_bitcoin_backend: Option<String>,
    pub chain_source: Option<ChainSource>,
    pub electrum_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FileConfig {
    #[serde(default)]
    server: Option<ServerConfig>,
    auth: Option<AuthConfig>,
    #[serde(default)]
    bitcoind: Option<BitcoindConfig>,
    #[serde(default)]
    lnd: Option<LndConfig>,
    #[serde(default)]
    chain: Option<ChainFileConfig>,
}

#[derive(Debug, Clone, Deserialize)]
struct ChainFileConfig {
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    electrum_url: Option<String>,
    /// Accepted as an alias for electrum_url (older light configs).
    #[serde(default)]
    esplora_url: Option<String>,
    /// Same labels as bitcoind.network (mainnet, regtest, …). Used when [bitcoind] is omitted.
    #[serde(default)]
    network: Option<String>,
}

impl Config {
    /// Build config from optional file + CLI overrides. Network flag applies localhost defaults.
    pub fn resolve(cli: &CliOverrides) -> Result<Self> {
        let path = cli
            .config_path
            .clone()
            .or_else(|| std::env::var_os("UI_BTC_CONFIG").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("config.toml"));

        let file = if path.exists() {
            Some(load_file(&path)?)
        } else {
            None
        };

        let chain = if let Some(n) = cli.network {
            n
        } else if let Some(ref f) = file {
            let label = f
                .bitcoind
                .as_ref()
                .and_then(|b| b.network.as_deref())
                .or_else(|| f.chain.as_ref().and_then(|c| c.network.as_deref()))
                .unwrap_or("regtest");
            ChainNetwork::parse(label)?
        } else {
            bail!(
                "no network selected and no config.toml. Use e.g. --regtest (or --mainnet, --testnet3, --testnet4, --signet)"
            );
        };

        let mut server = file
            .as_ref()
            .and_then(|f| f.server.clone())
            .unwrap_or(ServerConfig {
                bind: default_bind(),
                port: default_port(),
                data_dir: default_data_dir(),
            });
        if let Some(b) = &cli.bind {
            server.bind = b.clone();
        }
        if let Some(p) = cli.port {
            server.port = p;
        }
        if let Some(d) = &cli.data_dir {
            server.data_dir = d.clone();
        }

        // Auth: CLI password > CLI hash > file
        let (username, password_hash) = resolve_auth(cli, file.as_ref())?;

        let file_btc = file.as_ref().and_then(|f| f.bitcoind.clone());
        let file_lnd = file.as_ref().and_then(|f| f.lnd.clone());

        let bitcoind_url = cli
            .bitcoind_rpc_url
            .clone()
            .or_else(|| {
                cli.bitcoind_rpc_port
                    .map(|p| format!("http://127.0.0.1:{p}"))
            })
            .or_else(|| file_btc.as_ref().and_then(|b| b.url.clone()))
            .unwrap_or_else(|| chain.default_bitcoind_rpc_url());

        let cookie_path = cli
            .bitcoind_cookie
            .clone()
            .or_else(|| file_btc.as_ref().and_then(|b| b.cookie_path.clone()))
            .or_else(|| Some(chain.default_cookie_path()));

        let bitcoind = BitcoindConfig {
            cookie_path,
            url: Some(bitcoind_url),
            user: cli
                .bitcoind_user
                .clone()
                .or_else(|| file_btc.as_ref().and_then(|b| b.user.clone())),
            password: cli
                .bitcoind_password
                .clone()
                .or_else(|| file_btc.as_ref().and_then(|b| b.password.clone())),
            network: Some(chain.as_str().into()),
        };

        let lnd_rest = cli
            .lnd_rest_host
            .clone()
            .or_else(|| {
                cli.lnd_rest_port
                    .map(|p| format!("https://127.0.0.1:{p}"))
            })
            .or_else(|| file_lnd.as_ref().and_then(|l| l.rest_host.clone()))
            .unwrap_or_else(|| chain.default_lnd_rest_host());

        let lnd = LndConfig {
            rest_host: Some(lnd_rest),
            macaroon_path: Some(
                cli.lnd_macaroon
                    .clone()
                    .or_else(|| file_lnd.as_ref().and_then(|l| l.macaroon_path.clone()))
                    .unwrap_or_else(|| chain.default_lnd_macaroon_path()),
            ),
            tls_cert_path: Some(
                cli.lnd_tls_cert
                    .clone()
                    .or_else(|| file_lnd.as_ref().and_then(|l| l.tls_cert_path.clone()))
                    .unwrap_or_else(|| chain.default_lnd_tls_cert_path()),
            ),
            insecure_tls: cli
                .lnd_insecure_tls
                .unwrap_or_else(|| file_lnd.as_ref().map(|l| l.insecure_tls).unwrap_or(false)),
            max_send_sats: file_lnd.as_ref().and_then(|l| l.max_send_sats),
            max_daily_sats: file_lnd.as_ref().and_then(|l| l.max_daily_sats),
            bitcoin_backend: cli.lnd_bitcoin_backend.clone().or_else(|| {
                file_lnd
                    .as_ref()
                    .and_then(|l| l.bitcoin_backend.clone())
            }),
        };

        let file_chain = file.as_ref().and_then(|f| f.chain.clone());
        let chain_source = if let Some(s) = cli.chain_source {
            s
        } else if let Some(ref label) = file_chain.as_ref().and_then(|c| c.source.clone()) {
            ChainSource::parse(label)?
        } else {
            ChainSource::Bitcoind
        };

        let electrum_url = cli
            .electrum_url
            .clone()
            .or_else(|| {
                file_chain.as_ref().and_then(|c| {
                    c.electrum_url
                        .clone()
                        .or_else(|| c.esplora_url.clone())
                })
            })
            .or_else(|| chain.default_electrum_url().map(str::to_string));

        let cfg = Config {
            server,
            auth: AuthConfig {
                username,
                password_hash,
            },
            bitcoind,
            lnd,
            chain,
            chain_source,
            electrum_url,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        if self.auth.username.is_empty() {
            bail!("auth.username must not be empty");
        }
        if self.auth.password_hash == "REPLACE_WITH_ARGON2_HASH"
            || self.auth.password_hash.is_empty()
        {
            bail!(
                "auth not set. Use --password 'secret' or config.toml auth.password_hash \
                 (ui_btc hash-password 'secret')"
            );
        }
        match self.chain_source {
            ChainSource::Bitcoind => {
                let has_cookie = self
                    .bitcoind
                    .cookie_path
                    .as_ref()
                    .is_some_and(|p| !p.as_os_str().is_empty());
                let has_userpass = self.bitcoind.user.is_some() && self.bitcoind.password.is_some();
                if !has_cookie && !has_userpass {
                    bail!("bitcoind: need cookie_path or user+password");
                }
            }
            ChainSource::Electrum => {
                let url = self.electrum_url.as_deref().unwrap_or("").trim();
                if url.is_empty() {
                    bail!(
                        "electrum: set [chain] electrum_url or --electrum-url \
                         (no public Electrum default on {})",
                        self.chain.as_str()
                    );
                }
            }
        }
        if let Some(ref backend) = self.lnd.bitcoin_backend {
            match backend.trim().to_lowercase().as_str() {
                "neutrino" | "bitcoind" | "btcd" => {}
                other => bail!(
                    "lnd.bitcoin_backend '{other}' (use neutrino|bitcoind|btcd)"
                ),
            }
        }
        Ok(())
    }

    pub fn listen_addr(&self) -> String {
        format!("{}:{}", self.server.bind, self.server.port)
    }

    pub fn db_path(&self) -> PathBuf {
        self.server.data_dir.join("ui_btc.sqlite3")
    }

    pub fn bitcoind_rpc_url(&self) -> String {
        self.bitcoind
            .url
            .clone()
            .unwrap_or_else(|| self.chain.default_bitcoind_rpc_url())
    }

    pub fn lnd_rest_host(&self) -> String {
        self.lnd
            .rest_host
            .clone()
            .unwrap_or_else(|| self.chain.default_lnd_rest_host())
    }

    pub fn lnd_macaroon_path(&self) -> PathBuf {
        self.lnd
            .macaroon_path
            .clone()
            .unwrap_or_else(|| self.chain.default_lnd_macaroon_path())
    }

    pub fn lnd_tls_cert_path(&self) -> PathBuf {
        self.lnd
            .tls_cert_path
            .clone()
            .unwrap_or_else(|| self.chain.default_lnd_tls_cert_path())
    }

    /// Endpoint the vault actually uses (bitcoind RPC or Electrum URL).
    pub fn chain_endpoint(&self) -> String {
        match self.chain_source {
            ChainSource::Bitcoind => self.bitcoind_rpc_url(),
            ChainSource::Electrum => self.electrum_url.clone().unwrap_or_default(),
        }
    }

    pub fn lnd_bitcoin_backend(&self) -> Option<&str> {
        self.lnd.bitcoin_backend.as_deref()
    }
}

fn load_file(path: &Path) -> Result<FileConfig> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("reading config {}", path.display()))?;
    toml::from_str(&raw).context("parsing config.toml")
}

fn resolve_auth(cli: &CliOverrides, file: Option<&FileConfig>) -> Result<(String, String)> {
    let username = cli
        .auth_user
        .clone()
        .or_else(|| file.and_then(|f| f.auth.as_ref().map(|a| a.username.clone())))
        .unwrap_or_else(|| "admin".into());

    if let Some(hash) = &cli.auth_password_hash {
        return Ok((username, hash.clone()));
    }
    if let Some(pw) = &cli.auth_password {
        let hash = crate::auth::hash_password(pw)?;
        return Ok((username, hash));
    }
    if let Some(a) = file.and_then(|f| f.auth.as_ref()) {
        return Ok((a.username.clone(), a.password_hash.clone()));
    }
    bail!(
        "auth required: pass --password '…' or set auth in config.toml"
    );
}
