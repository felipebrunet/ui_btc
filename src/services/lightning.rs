//! LND REST client (domestic Lightning — operational wallet, separate from vaults).
//!
//! LND seed format is aezeed (not BIP39). This service never imports vault seeds.

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;
use serde_json::Value;

use crate::config::Config;

#[derive(Clone)]
pub struct LightningService {
    rest_host: String,
    macaroon_path: PathBuf,
    tls_cert_path: PathBuf,
    insecure_tls: bool,
}

#[derive(Debug, Serialize)]
pub struct LightningStatus {
    pub connected: bool,
    pub alias: Option<String>,
    pub pubkey: Option<String>,
    pub version: Option<String>,
    pub synced_to_chain: Option<bool>,
    pub synced_to_graph: Option<bool>,
    pub num_active_channels: Option<u64>,
    pub num_peers: Option<u64>,
    pub block_height: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LightningBalances {
    pub connected: bool,
    pub onchain_confirmed_sats: Option<u64>,
    pub onchain_unconfirmed_sats: Option<u64>,
    pub channel_local_sats: Option<u64>,
    pub channel_remote_sats: Option<u64>,
    pub pending_open_sats: Option<u64>,
    pub error: Option<String>,
}

impl LightningService {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            rest_host: cfg.lnd_rest_host(),
            macaroon_path: cfg.lnd_macaroon_path(),
            tls_cert_path: cfg.lnd_tls_cert_path(),
            insecure_tls: cfg.lnd.insecure_tls,
        }
    }

    fn macaroon_hex(&self) -> Result<String, String> {
        let bytes = std::fs::read(&self.macaroon_path)
            .map_err(|e| format!("read macaroon {}: {e}", self.macaroon_path.display()))?;
        Ok(hex::encode(bytes))
    }

    fn rest_get(&self, path: &str) -> Result<Value, String> {
        let mac = self.macaroon_hex()?;
        let url = format!(
            "{}/{}",
            self.rest_host.trim_end_matches('/'),
            path.trim_start_matches('/')
        );
        let mut cmd = Command::new("curl");
        cmd.arg("-sS")
            .arg("--max-time")
            .arg("10")
            .arg("-H")
            .arg(format!("Grpc-Metadata-macaroon: {mac}"))
            .arg(&url);
        if self.insecure_tls {
            cmd.arg("-k");
        } else if self.tls_cert_path.exists() {
            cmd.arg("--cacert").arg(&self.tls_cert_path);
        }
        let output = cmd
            .output()
            .map_err(|e| format!("failed to run curl (is it installed?): {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("lnd REST error: {err}"));
        }
        let body = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(&body).map_err(|e| format!("lnd JSON parse: {e}; body={body}"))
    }

    pub async fn status(&self) -> LightningStatus {
        let svc = self.clone();
        let result = tokio::task::spawn_blocking(move || svc.rest_get("v1/getinfo")).await;

        match result {
            Ok(Ok(v)) => LightningStatus {
                connected: true,
                alias: v.get("alias").and_then(|x| x.as_str()).map(str::to_string),
                pubkey: v
                    .get("identity_pubkey")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                version: v
                    .get("version")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                synced_to_chain: v.get("synced_to_chain").and_then(|x| x.as_bool()),
                synced_to_graph: v.get("synced_to_graph").and_then(|x| x.as_bool()),
                num_active_channels: json_u64(&v, "num_active_channels"),
                num_peers: json_u64(&v, "num_peers"),
                block_height: json_u64(&v, "block_height"),
                error: None,
            },
            Ok(Err(e)) => empty_status(e),
            Err(e) => empty_status(e.to_string()),
        }
    }

    pub async fn balances(&self) -> LightningBalances {
        let svc = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let chain = svc.rest_get("v1/balance/blockchain")?;
            let ch = svc.rest_get("v1/balance/channels")?;
            Ok::<_, String>((chain, ch))
        })
        .await;

        match result {
            Ok(Ok((chain, ch))) => LightningBalances {
                connected: true,
                onchain_confirmed_sats: json_u64(&chain, "confirmed_balance"),
                onchain_unconfirmed_sats: json_u64(&chain, "unconfirmed_balance"),
                channel_local_sats: json_u64(&ch, "local_balance"),
                channel_remote_sats: json_u64(&ch, "remote_balance"),
                pending_open_sats: json_u64(&ch, "pending_open_local_balance"),
                error: None,
            },
            Ok(Err(e)) => empty_balances(e),
            Err(e) => empty_balances(e.to_string()),
        }
    }

    pub async fn list_channels(&self) -> Result<Value, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || svc.rest_get("v1/channels"))
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn new_address(&self) -> Result<String, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/newaddress?type=WITNESS_PUBKEY_HASH")?;
            v.get("address")
                .and_then(|a| a.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| "lnd newaddress: missing address field".into())
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

fn empty_status(e: String) -> LightningStatus {
    LightningStatus {
        connected: false,
        alias: None,
        pubkey: None,
        version: None,
        synced_to_chain: None,
        synced_to_graph: None,
        num_active_channels: None,
        num_peers: None,
        block_height: None,
        error: Some(e),
    }
}

fn empty_balances(e: String) -> LightningBalances {
    LightningBalances {
        connected: false,
        onchain_confirmed_sats: None,
        onchain_unconfirmed_sats: None,
        channel_local_sats: None,
        channel_remote_sats: None,
        pending_open_sats: None,
        error: Some(e),
    }
}

fn json_u64(v: &Value, key: &str) -> Option<u64> {
    let field = v.get(key)?;
    if let Some(n) = field.as_u64() {
        return Some(n);
    }
    if let Some(s) = field.as_str() {
        return s.parse().ok();
    }
    if let Some(sat) = field.get("sat") {
        if let Some(n) = sat.as_u64() {
            return Some(n);
        }
        if let Some(s) = sat.as_str() {
            return s.parse().ok();
        }
    }
    None
}
