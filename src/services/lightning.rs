//! LND REST client (domestic Lightning — operational wallet, separate from vaults).
//!
//! LND seed format is aezeed (not BIP39). This service never imports vault seeds.
//!
//! Wallet lifecycle (no macaroon required for unlocker):
//! - `GET  /v1/state`        → NON_EXISTING | LOCKED | UNLOCKED | RPC_ACTIVE | SERVER_ACTIVE
//! - `GET  /v1/genseed`      → 24-word aezeed
//! - `POST /v1/initwallet`   → create + unlock (writes admin.macaroon)
//! - `POST /v1/unlockwallet` → unlock after daemon restart

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use base64::Engine;
use serde::Serialize;
use serde_json::{json, Value};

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
    /// LND WalletState string when known (from `/v1/state`).
    pub wallet_state: Option<String>,
    pub needs_init: bool,
    pub needs_unlock: bool,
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

#[derive(Debug, Serialize)]
pub struct WalletStateResponse {
    pub state: String,
    pub needs_init: bool,
    pub needs_unlock: bool,
    pub macaroon_present: bool,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InitWalletResponse {
    pub ok: bool,
    pub state: Option<String>,
    /// Present only when this call generated a new seed (not recovery). Show once.
    pub mnemonic: Option<Vec<String>>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UnlockWalletResponse {
    pub ok: bool,
    pub state: Option<String>,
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

    fn apply_tls(&self, cmd: &mut Command) {
        if self.insecure_tls {
            cmd.arg("-k");
        } else if self.tls_cert_path.exists() {
            cmd.arg("--cacert").arg(&self.tls_cert_path);
        } else {
            // Local self-signed cert may be missing from system trust store.
            cmd.arg("-k");
        }
    }

    /// REST call. Unlocker endpoints work without macaroon; Lightning RPCs need it.
    fn rest_request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        with_macaroon: bool,
    ) -> Result<Value, String> {
        let url = format!(
            "{}/{}",
            self.rest_host.trim_end_matches('/'),
            path.trim_start_matches('/')
        );
        let mut cmd = Command::new("curl");
        cmd.arg("-sS")
            .arg("--max-time")
            .arg("30")
            .arg("-X")
            .arg(method)
            .arg("-H")
            .arg("Content-Type: application/json");
        if with_macaroon {
            let mac = self.macaroon_hex()?;
            cmd.arg("-H").arg(format!("Grpc-Metadata-macaroon: {mac}"));
        }
        if let Some(b) = body {
            cmd.arg("-d").arg(b.to_string());
        }
        self.apply_tls(&mut cmd);
        cmd.arg(&url);

        let output = cmd
            .output()
            .map_err(|e| format!("failed to run curl (is it installed?): {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("lnd REST error: {err}"));
        }
        let raw = String::from_utf8_lossy(&output.stdout);
        if raw.trim().is_empty() {
            return Ok(json!({}));
        }
        let v: Value = serde_json::from_str(&raw)
            .map_err(|e| format!("lnd JSON parse: {e}; body={raw}"))?;
        if let Some(msg) = lnd_error_message(&v) {
            return Err(msg);
        }
        Ok(v)
    }

    fn rest_get(&self, path: &str) -> Result<Value, String> {
        self.rest_request("GET", path, None, true)
    }

    fn rest_get_no_mac(&self, path: &str) -> Result<Value, String> {
        self.rest_request("GET", path, None, false)
    }

    fn rest_post_no_mac(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.rest_request("POST", path, Some(body), false)
    }

    /// Query LND wallet state (no macaroon).
    pub fn wallet_state_sync(&self) -> Result<String, String> {
        let v = self.rest_get_no_mac("v1/state")?;
        v.get("state")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| format!("lnd /v1/state missing state field: {v}"))
    }

    pub async fn wallet_state(&self) -> WalletStateResponse {
        let svc = self.clone();
        let mac_present = self.macaroon_path.exists();
        match tokio::task::spawn_blocking(move || svc.wallet_state_sync()).await {
            Ok(Ok(state)) => {
                let needs_init = state == "NON_EXISTING";
                let needs_unlock = state == "LOCKED";
                WalletStateResponse {
                    state,
                    needs_init,
                    needs_unlock,
                    macaroon_present: mac_present,
                    error: None,
                }
            }
            Ok(Err(e)) => WalletStateResponse {
                state: "UNKNOWN".into(),
                needs_init: false,
                needs_unlock: false,
                macaroon_present: mac_present,
                error: Some(e),
            },
            Err(e) => WalletStateResponse {
                state: "UNKNOWN".into(),
                needs_init: false,
                needs_unlock: false,
                macaroon_present: mac_present,
                error: Some(e.to_string()),
            },
        }
    }

    fn genseed_sync(&self) -> Result<Vec<String>, String> {
        let v = self.rest_get_no_mac("v1/genseed")?;
        let arr = v
            .get("cipher_seed_mnemonic")
            .and_then(|a| a.as_array())
            .ok_or_else(|| format!("genseed: missing cipher_seed_mnemonic: {v}"))?;
        let words: Vec<String> = arr
            .iter()
            .filter_map(|w| w.as_str().map(str::to_string))
            .collect();
        if words.len() != 24 {
            return Err(format!(
                "genseed: expected 24 words, got {} ({words:?})",
                words.len()
            ));
        }
        Ok(words)
    }

    /// Create LND wallet. If `mnemonic` is None, generates a new aezeed and returns it once.
    pub async fn init_wallet(
        &self,
        password: String,
        mnemonic: Option<Vec<String>>,
        aezeed_passphrase: Option<String>,
    ) -> InitWalletResponse {
        let svc = self.clone();
        let mac_path = self.macaroon_path.clone();
        match tokio::task::spawn_blocking(move || {
            if password.len() < 8 {
                return Err("wallet password must be at least 8 characters".into());
            }
            let generated = mnemonic.is_none();
            let words = match mnemonic {
                Some(m) => {
                    if m.len() != 24 {
                        return Err(format!(
                            "recovery mnemonic must be 24 words, got {}",
                            m.len()
                        ));
                    }
                    m
                }
                None => svc.genseed_sync()?,
            };

            let pw_b64 = base64::engine::general_purpose::STANDARD.encode(password.as_bytes());
            let mut body = json!({
                "wallet_password": pw_b64,
                "cipher_seed_mnemonic": words,
            });
            if let Some(pp) = aezeed_passphrase {
                if !pp.is_empty() {
                    body["aezeed_passphrase"] =
                        json!(base64::engine::general_purpose::STANDARD.encode(pp.as_bytes()));
                }
            }

            svc.rest_post_no_mac("v1/initwallet", &body)?;

            // Wait for macaroon / active state (InitWallet is async on LND side).
            let state = wait_until_ready(&svc, &mac_path, 40)?;

            Ok::<_, String>((state, if generated { Some(words) } else { None }))
        })
        .await
        {
            Ok(Ok((state, mnemonic))) => InitWalletResponse {
                ok: true,
                state: Some(state),
                mnemonic,
                error: None,
            },
            Ok(Err(e)) => InitWalletResponse {
                ok: false,
                state: None,
                mnemonic: None,
                error: Some(e),
            },
            Err(e) => InitWalletResponse {
                ok: false,
                state: None,
                mnemonic: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn unlock_wallet(&self, password: String) -> UnlockWalletResponse {
        let svc = self.clone();
        let mac_path = self.macaroon_path.clone();
        match tokio::task::spawn_blocking(move || {
            if password.len() < 8 {
                return Err("wallet password must be at least 8 characters".into());
            }
            let pw_b64 = base64::engine::general_purpose::STANDARD.encode(password.as_bytes());
            let body = json!({ "wallet_password": pw_b64 });
            svc.rest_post_no_mac("v1/unlockwallet", &body)?;
            let state = wait_until_ready(&svc, &mac_path, 40)?;
            Ok::<_, String>(state)
        })
        .await
        {
            Ok(Ok(state)) => UnlockWalletResponse {
                ok: true,
                state: Some(state),
                error: None,
            },
            Ok(Err(e)) => UnlockWalletResponse {
                ok: false,
                state: None,
                error: Some(e),
            },
            Err(e) => UnlockWalletResponse {
                ok: false,
                state: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub async fn status(&self) -> LightningStatus {
        let svc = self.clone();
        // Prefer wallet state when macaroon missing or getinfo fails.
        let state_probe = {
            let s = self.clone();
            tokio::task::spawn_blocking(move || s.wallet_state_sync()).await
        };
        let wallet_state = match &state_probe {
            Ok(Ok(s)) => Some(s.clone()),
            _ => None,
        };
        let needs_init = wallet_state.as_deref() == Some("NON_EXISTING");
        let needs_unlock = wallet_state.as_deref() == Some("LOCKED");

        if needs_init || needs_unlock {
            return LightningStatus {
                connected: false,
                alias: None,
                pubkey: None,
                version: None,
                synced_to_chain: None,
                synced_to_graph: None,
                num_active_channels: None,
                num_peers: None,
                block_height: None,
                wallet_state,
                needs_init,
                needs_unlock,
                error: Some(if needs_init {
                    "LND wallet not created yet. Use Initialize LND wallet.".into()
                } else {
                    "LND wallet is locked. Unlock it to continue.".into()
                }),
            };
        }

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
                wallet_state,
                needs_init: false,
                needs_unlock: false,
                error: None,
            },
            Ok(Err(e)) => empty_status(e, wallet_state),
            Err(e) => empty_status(e.to_string(), wallet_state),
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

fn wait_until_ready(
    svc: &LightningService,
    mac_path: &std::path::Path,
    attempts: u32,
) -> Result<String, String> {
    let mut last_state = String::from("UNKNOWN");
    let mut last_err: Option<String> = None;
    for i in 0..attempts {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        match svc.wallet_state_sync() {
            Ok(s) => {
                last_state = s.clone();
                let ready = matches!(
                    s.as_str(),
                    "SERVER_ACTIVE" | "RPC_ACTIVE" | "UNLOCKED" | "WAITING_TO_START"
                ) || (mac_path.exists() && s != "LOCKED" && s != "NON_EXISTING");
                // Prefer fully active.
                if s == "SERVER_ACTIVE" || s == "RPC_ACTIVE" {
                    return Ok(s);
                }
                if ready && i >= 4 && mac_path.exists() {
                    return Ok(s);
                }
            }
            Err(e) => last_err = Some(e),
        }
    }
    if mac_path.exists() && last_state != "LOCKED" && last_state != "NON_EXISTING" {
        return Ok(last_state);
    }
    Err(format!(
        "wallet init/unlock timed out (state={last_state}, err={:?}, macaroon={})",
        last_err,
        mac_path.exists()
    ))
}

fn lnd_error_message(v: &Value) -> Option<String> {
    if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
        if !m.is_empty() && v.get("code").is_some() {
            return Some(m.to_string());
        }
    }
    if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
        if !m.is_empty() {
            return Some(m.to_string());
        }
    }
    None
}

fn empty_status(e: String, wallet_state: Option<String>) -> LightningStatus {
    let needs_init = wallet_state.as_deref() == Some("NON_EXISTING");
    let needs_unlock = wallet_state.as_deref() == Some("LOCKED");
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
        wallet_state,
        needs_init,
        needs_unlock,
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
