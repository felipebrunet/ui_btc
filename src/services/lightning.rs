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

#[derive(Debug, Clone, Serialize)]
pub struct OnchainTx {
    pub txid: String,
    pub amount_sats: i64,
    pub fee_sats: Option<u64>,
    pub confirmations: u32,
    pub time_stamp: u64,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LnInvoice {
    pub payment_request: String,
    pub r_hash_hex: String,
    pub value_sats: Option<u64>,
    pub memo: Option<String>,
    pub state: String,
    pub settled: bool,
    pub creation_date: Option<u64>,
    pub expiry: Option<u64>,
    pub settle_date: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecodedPayReq {
    pub destination: Option<String>,
    pub payment_hash: Option<String>,
    pub num_satoshis: Option<u64>,
    pub description: Option<String>,
    pub timestamp: Option<u64>,
    pub expiry: Option<u64>,
    pub cltv_expiry: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PayResult {
    pub ok: bool,
    pub payment_error: Option<String>,
    pub payment_preimage: Option<String>,
    pub payment_hash: Option<String>,
    pub fee_sats: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct LnLimits {
    pub max_send_sats: Option<u64>,
    pub max_daily_sats: Option<u64>,
    pub spent_today_sats: u64,
    pub remaining_today_sats: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LnChannel {
    pub channel_point: String,
    pub remote_pubkey: String,
    pub capacity_sats: u64,
    pub local_sats: u64,
    pub remote_sats: u64,
    pub commit_fee_sats: Option<u64>,
    pub active: bool,
    pub private: bool,
    pub initiator: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingChan {
    pub channel_point: String,
    pub remote_pubkey: String,
    pub capacity_sats: u64,
    pub local_sats: Option<u64>,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingChannels {
    pub pending_open: Vec<PendingChan>,
    pub pending_close: Vec<PendingChan>,
    pub pending_force_close: Vec<PendingChan>,
    pub waiting_close: Vec<PendingChan>,
    pub limbo_sats: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LnPeer {
    pub pubkey: String,
    pub address: String,
    pub inbound: bool,
    pub sat_sent: u64,
    pub sat_recv: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenChannelResult {
    pub channel_point: String,
    pub funding_txid: String,
    pub output_index: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct LnHistoryRow {
    pub direction: String,
    pub amount_sats: i64,
    pub fee_sats: Option<u64>,
    pub status: String,
    pub memo: Option<String>,
    pub payment_hash: String,
    pub time: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CloseChannelResult {
    pub ok: bool,
    pub closing_txid: Option<String>,
    pub message: String,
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
        self.rest_request_timeout(method, path, body, with_macaroon, 30)
    }

    fn rest_get(&self, path: &str) -> Result<Value, String> {
        self.rest_request("GET", path, None, true)
    }

    fn rest_get_no_mac(&self, path: &str) -> Result<Value, String> {
        self.rest_request("GET", path, None, false)
    }

    fn rest_post(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.rest_request("POST", path, Some(body), true)
    }

    fn rest_post_timeout(&self, path: &str, body: &Value, timeout_secs: u64) -> Result<Value, String> {
        self.rest_request_timeout("POST", path, Some(body), true, timeout_secs)
    }

    fn rest_post_no_mac(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.rest_request("POST", path, Some(body), false)
    }

    fn rest_delete_timeout(&self, path: &str, timeout_secs: u64) -> Result<Value, String> {
        self.rest_request_timeout("DELETE", path, None, true, timeout_secs)
    }

    fn rest_request_timeout(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        with_macaroon: bool,
        timeout_secs: u64,
    ) -> Result<Value, String> {
        let url = format!(
            "{}/{}",
            self.rest_host.trim_end_matches('/'),
            path.trim_start_matches('/')
        );
        let mut cmd = Command::new("curl");
        cmd.arg("-sS")
            .arg("--max-time")
            .arg(timeout_secs.to_string())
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
        let v = parse_json_last(&raw)?;
        if let Some(msg) = lnd_error_message(&v) {
            return Err(msg);
        }
        Ok(v)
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

    pub async fn list_channels(&self) -> Result<Vec<LnChannel>, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/channels")?;
            let arr = v
                .get("channels")
                .and_then(|a| a.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(arr.iter().map(parse_channel).collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn pending_channels(&self) -> Result<PendingChannels, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/channels/pending")?;
            Ok(parse_pending(&v))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn list_peers(&self) -> Result<Vec<LnPeer>, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/peers")?;
            let arr = v
                .get("peers")
                .and_then(|a| a.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(arr.iter().map(parse_peer_obj).collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn connect_peer(&self, pubkey: String, host: String) -> Result<(), String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let pk = pubkey.trim();
            let host = host.trim();
            if pk.is_empty() || host.is_empty() {
                return Err("peer pubkey and host are required (pubkey@host)".into());
            }
            let body = json!({
                "addr": { "pubkey": pk, "host": host },
                "perm": true,
                "timeout": "30",
            });
            match svc.rest_post("v1/peers", &body) {
                Ok(_) => Ok(()),
                Err(e) if e.to_lowercase().contains("already connected") => Ok(()),
                Err(e) => Err(e),
            }
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn open_channel(
        &self,
        node_pubkey: String,
        local_sats: u64,
        push_sats: u64,
        sat_per_vbyte: Option<u64>,
        private: bool,
    ) -> Result<OpenChannelResult, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let pk = node_pubkey.trim();
            if pk.is_empty() {
                return Err("peer pubkey is required".into());
            }
            if local_sats == 0 {
                return Err("channel capacity must be greater than 0".into());
            }
            let pk_b64 = hex_to_b64(pk).ok_or_else(|| "invalid peer pubkey (need 66 hex chars)".to_string())?;
            let mut body = json!({
                "node_pubkey": pk_b64,
                "node_pubkey_string": pk,
                "local_funding_amount": local_sats.to_string(),
                "push_sat": push_sats.to_string(),
                "private": private,
            });
            if let Some(rate) = sat_per_vbyte {
                if rate > 0 {
                    body["sat_per_vbyte"] = json!(rate.to_string());
                }
            }
            let v = svc.rest_post_timeout("v1/channels", &body, 90)?;
            let funding = funding_txid_from_lnd(&v).ok_or_else(|| {
                format!("open channel: missing funding txid: {v}")
            })?;
            let idx = json_u64(&v, "output_index").unwrap_or(0) as u32;
            Ok(OpenChannelResult {
                channel_point: format!("{funding}:{idx}"),
                funding_txid: funding,
                output_index: idx,
            })
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn close_channel(
        &self,
        channel_point: String,
        force: bool,
        sat_per_vbyte: Option<u64>,
    ) -> Result<CloseChannelResult, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let (txid, idx) = split_chan_point(&channel_point)
                .ok_or_else(|| "channel_point must be txid:index".to_string())?;
            let mut path = format!(
                "v1/channels/{}/{}?no_wait=true",
                url_encode(&txid),
                idx
            );
            if force {
                path.push_str("&force=true");
            }
            if let Some(rate) = sat_per_vbyte {
                if rate > 0 {
                    path.push_str(&format!("&sat_per_vbyte={rate}"));
                }
            }
            let v = svc.rest_delete_timeout(&path, 60)?;
            let closing = v
                .get("close_pending")
                .and_then(|p| bytes_field_hex(p, "txid"))
                .or_else(|| {
                    v.get("chan_close")
                        .and_then(|c| bytes_field_hex(c, "closing_txid"))
                });
            Ok(CloseChannelResult {
                ok: true,
                closing_txid: closing.clone(),
                message: if force {
                    "Force-close broadcast. Funds are time-locked before they can be spent.".into()
                } else if let Some(tx) = closing {
                    format!("Cooperative close pending: {tx}")
                } else {
                    "Close initiated. Watch pending channels for the closing tx.".into()
                },
            })
        })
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

    /// On-chain send from the hot LND wallet (`SendCoins`).
    pub async fn send_coins(
        &self,
        addr: String,
        amount_sats: u64,
        sat_per_vbyte: Option<u64>,
    ) -> Result<String, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            if addr.trim().is_empty() {
                return Err("destination address is required".into());
            }
            if amount_sats == 0 {
                return Err("amount_sats must be greater than 0".into());
            }
            let mut body = json!({
                "addr": addr.trim(),
                "amount": amount_sats.to_string(),
            });
            if let Some(rate) = sat_per_vbyte {
                if rate > 0 {
                    body["sat_per_vbyte"] = json!(rate.to_string());
                }
            }
            let v = svc.rest_post("v1/transactions", &body)?;
            v.get("txid")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| format!("lnd sendcoins: missing txid: {v}"))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn list_onchain_txs(&self) -> Result<Vec<OnchainTx>, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/transactions")?;
            let arr = v
                .get("transactions")
                .and_then(|a| a.as_array())
                .cloned()
                .unwrap_or_default();
            let mut rows: Vec<OnchainTx> = arr.iter().map(parse_onchain_tx).collect();
            rows.sort_by(|a, b| b.time_stamp.cmp(&a.time_stamp));
            if rows.len() > 40 {
                rows.truncate(40);
            }
            Ok(rows)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn add_invoice(
        &self,
        value_sats: u64,
        memo: Option<String>,
        expiry_secs: Option<u64>,
    ) -> Result<LnInvoice, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            if value_sats == 0 {
                return Err("invoice amount must be greater than 0".into());
            }
            let mut body = json!({
                "value": value_sats.to_string(),
                "expiry": expiry_secs.unwrap_or(3600).to_string(),
            });
            if let Some(m) = memo {
                if !m.trim().is_empty() {
                    body["memo"] = json!(m.trim());
                }
            }
            let v = svc.rest_post("v1/invoices", &body)?;
            Ok(parse_invoice(&v))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn lookup_invoice(&self, r_hash: String) -> Result<LnInvoice, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let key = normalize_r_hash(&r_hash)
                .ok_or_else(|| "invalid invoice hash (need hex or base64)".to_string())?;
            let v = svc.rest_get(&format!("v1/invoice/{key}"))?;
            Ok(parse_invoice(&v))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn list_invoices(&self) -> Result<Vec<LnInvoice>, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let v = svc.rest_get("v1/invoices?reversed=true&num_max_invoices=50")?;
            let arr = v
                .get("invoices")
                .and_then(|a| a.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(arr.iter().map(parse_invoice).collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn payment_history(&self) -> Result<Vec<LnHistoryRow>, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let inv = svc.rest_get("v1/invoices?reversed=true&num_max_invoices=50")?;
            let pays = svc.rest_get("v1/payments?reversed=true&max_payments=50")?;
            let mut rows: Vec<LnHistoryRow> = Vec::new();
            if let Some(arr) = inv.get("invoices").and_then(|a| a.as_array()) {
                for v in arr {
                    let inv = parse_invoice(v);
                    let status = if inv.settled {
                        "SETTLED".into()
                    } else {
                        inv.state.clone()
                    };
                    rows.push(LnHistoryRow {
                        direction: "in".into(),
                        amount_sats: inv.value_sats.unwrap_or(0) as i64,
                        fee_sats: None,
                        status,
                        memo: inv.memo,
                        payment_hash: inv.r_hash_hex,
                        time: inv.settle_date.filter(|t| *t > 0).or(inv.creation_date).unwrap_or(0),
                    });
                }
            }
            if let Some(arr) = pays.get("payments").and_then(|a| a.as_array()) {
                for v in arr {
                    let amt = json_u64(v, "value_sat")
                        .or_else(|| json_u64(v, "value"))
                        .unwrap_or(0);
                    rows.push(LnHistoryRow {
                        direction: "out".into(),
                        amount_sats: amt as i64,
                        fee_sats: json_u64(v, "fee_sat").or_else(|| json_u64(v, "fee")),
                        status: v
                            .get("status")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        memo: None,
                        payment_hash: v
                            .get("payment_hash")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        time: json_u64(v, "creation_date").unwrap_or(0),
                    });
                }
            }
            rows.sort_by(|a, b| b.time.cmp(&a.time));
            if rows.len() > 80 {
                rows.truncate(80);
            }
            Ok(rows)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn decode_payreq(&self, pay_req: String) -> Result<DecodedPayReq, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let raw = pay_req.trim();
            if raw.is_empty() {
                return Err("payment request is empty".into());
            }
            let path = format!("v1/payreq/{}", url_encode(raw));
            let v = svc.rest_get(&path)?;
            Ok(DecodedPayReq {
                destination: v
                    .get("destination")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                payment_hash: v
                    .get("payment_hash")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                num_satoshis: json_u64(&v, "num_satoshis"),
                description: v
                    .get("description")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                timestamp: json_u64(&v, "timestamp"),
                expiry: json_u64(&v, "expiry"),
                cltv_expiry: json_u64(&v, "cltv_expiry"),
            })
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn pay_invoice(
        &self,
        pay_req: String,
        fee_limit_sats: Option<u64>,
    ) -> Result<PayResult, String> {
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            let raw = pay_req.trim();
            if raw.is_empty() {
                return Err("payment request is empty".into());
            }
            // LND 0.21+: SendPaymentSync REST (`/v1/channels/transactions`) returns
            // gRPC Not Found. Use Router SendPaymentV2 instead.
            let mut body = json!({
                "payment_request": raw,
                "timeout_seconds": 60,
                "no_inflight_updates": true,
            });
            if let Some(fee) = fee_limit_sats {
                body["fee_limit_sat"] = json!(fee.to_string());
            }
            let raw_json = svc.rest_post_timeout("v2/router/send", &body, 90)?;
            let v = raw_json.get("result").cloned().unwrap_or(raw_json);
            let status = v
                .get("status")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let fail = v
                .get("failure_reason")
                .and_then(|x| x.as_str())
                .filter(|s| *s != "FAILURE_REASON_NONE" && !s.is_empty())
                .map(str::to_string);
            if status == "FAILED" || fail.is_some() {
                return Ok(PayResult {
                    ok: false,
                    payment_error: Some(fail.unwrap_or_else(|| status)),
                    payment_preimage: None,
                    payment_hash: bytes_field_hex(&v, "payment_hash"),
                    fee_sats: None,
                });
            }
            if status == "IN_FLIGHT" {
                return Ok(PayResult {
                    ok: false,
                    payment_error: Some("payment still in flight".into()),
                    payment_preimage: None,
                    payment_hash: bytes_field_hex(&v, "payment_hash"),
                    fee_sats: None,
                });
            }
            Ok(PayResult {
                ok: true,
                payment_error: None,
                payment_preimage: bytes_field_hex(&v, "payment_preimage"),
                payment_hash: bytes_field_hex(&v, "payment_hash"),
                fee_sats: json_u64(&v, "fee_sat"),
            })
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

fn parse_json_last(raw: &str) -> Result<Value, String> {
    parse_json_objects(raw)
        .into_iter()
        .next_back()
        .ok_or_else(|| format!("lnd JSON parse; body={raw}"))
}

fn parse_json_objects(raw: &str) -> Vec<Value> {
    let raw = raw.trim();
    if raw.is_empty() {
        return vec![json!({})];
    }
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        return vec![v];
    }
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let start = i;
        let mut depth = 0i32;
        while i < bytes.len() {
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(v) = serde_json::from_str::<Value>(&raw[start..=i]) {
                            out.push(v);
                        }
                        i += 1;
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    out
}

fn parse_channel(v: &Value) -> LnChannel {
    LnChannel {
        channel_point: v
            .get("channel_point")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        remote_pubkey: v
            .get("remote_pubkey")
            .or_else(|| v.get("remote_node_pub"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        capacity_sats: json_u64(v, "capacity").unwrap_or(0),
        local_sats: json_u64(v, "local_balance").unwrap_or(0),
        remote_sats: json_u64(v, "remote_balance").unwrap_or(0),
        commit_fee_sats: json_u64(v, "commit_fee"),
        active: v.get("active").and_then(|x| x.as_bool()).unwrap_or(false),
        private: v.get("private").and_then(|x| x.as_bool()).unwrap_or(false),
        initiator: v.get("initiator").and_then(|x| x.as_bool()).unwrap_or(false),
    }
}

fn pending_from_wrapper(item: &Value, kind: &str) -> PendingChan {
    let ch = item.get("channel").unwrap_or(item);
    PendingChan {
        channel_point: ch
            .get("channel_point")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        remote_pubkey: ch
            .get("remote_node_pub")
            .or_else(|| ch.get("remote_pubkey"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        capacity_sats: json_u64(ch, "capacity").unwrap_or(0),
        local_sats: json_u64(ch, "local_balance").or_else(|| json_u64(item, "commit_size")),
        kind: kind.into(),
    }
}

fn parse_pending(v: &Value) -> PendingChannels {
    let take = |key: &str, kind: &str| -> Vec<PendingChan> {
        v.get(key)
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().map(|i| pending_from_wrapper(i, kind)).collect())
            .unwrap_or_default()
    };
    PendingChannels {
        pending_open: take("pending_open_channels", "pending_open"),
        pending_close: take("pending_closing_channels", "pending_close"),
        pending_force_close: take("pending_force_closing_channels", "force_close"),
        waiting_close: take("waiting_close_channels", "waiting_close"),
        limbo_sats: json_u64(v, "total_limbo_balance").unwrap_or(0),
    }
}

fn parse_peer_obj(v: &Value) -> LnPeer {
    LnPeer {
        pubkey: v
            .get("pub_key")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        address: v
            .get("address")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        inbound: v.get("inbound").and_then(|x| x.as_bool()).unwrap_or(false),
        sat_sent: json_u64(v, "sat_sent").unwrap_or(0),
        sat_recv: json_u64(v, "sat_recv").unwrap_or(0),
    }
}

/// LND REST often returns only `funding_txid_bytes` (base64 of the internal
/// hash). Display txid is that 32-byte hash reversed, hex-encoded — same as
/// `funding_txid_str` when present.
fn funding_txid_from_lnd(v: &Value) -> Option<String> {
    if let Some(s) = v.get("funding_txid_str").and_then(|x| x.as_str()) {
        if !s.is_empty() {
            return Some(s.to_string());
        }
    }
    let raw = v.get("funding_txid_bytes")?.as_str()?;
    if raw.is_empty() {
        return None;
    }
    if is_hex(raw) && raw.len() == 64 {
        return Some(raw.to_lowercase());
    }
    let mut bytes = decode_b64_bytes(raw)?;
    if bytes.len() != 32 {
        return None;
    }
    bytes.reverse();
    Some(hex::encode(bytes))
}

fn decode_b64_bytes(s: &str) -> Option<Vec<u8>> {
    let engine = base64::engine::general_purpose::STANDARD;
    let url = base64::engine::general_purpose::URL_SAFE;
    let url_np = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let std_np = base64::engine::general_purpose::STANDARD_NO_PAD;
    engine
        .decode(s)
        .or_else(|_| url.decode(s))
        .or_else(|_| url_np.decode(s))
        .or_else(|_| std_np.decode(s))
        .ok()
}

fn hex_to_b64(hex_str: &str) -> Option<String> {
    let s = hex_str.trim();
    if !is_hex(s) {
        return None;
    }
    let bytes = hex::decode(s).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn split_chan_point(cp: &str) -> Option<(String, u32)> {
    let (txid, idx) = cp.trim().split_once(':')?;
    if txid.is_empty() {
        return None;
    }
    Some((txid.to_string(), idx.parse().ok()?))
}

fn parse_onchain_tx(v: &Value) -> OnchainTx {
    let amount = json_i64(v, "amount").unwrap_or(0);
    OnchainTx {
        txid: v
            .get("tx_hash")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        amount_sats: amount,
        fee_sats: json_u64(v, "total_fees"),
        confirmations: json_u64(v, "num_confirmations").unwrap_or(0) as u32,
        time_stamp: json_u64(v, "time_stamp").unwrap_or(0),
        label: v
            .get("label")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

fn parse_invoice(v: &Value) -> LnInvoice {
    let r_hash_hex = bytes_field_hex(v, "r_hash").unwrap_or_default();
    let settled = v.get("settled").and_then(|x| x.as_bool()).unwrap_or(false);
    let state = v
        .get("state")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if settled {
                "SETTLED".into()
            } else {
                "OPEN".into()
            }
        });
    LnInvoice {
        payment_request: v
            .get("payment_request")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        r_hash_hex,
        value_sats: json_u64(v, "value").or_else(|| {
            json_u64(v, "value_msat").map(|msat| msat / 1000)
        }),
        memo: v
            .get("memo")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        state,
        settled,
        creation_date: json_u64(v, "creation_date"),
        expiry: json_u64(v, "expiry"),
        settle_date: json_u64(v, "settle_date"),
    }
}

fn bytes_field_hex(v: &Value, key: &str) -> Option<String> {
    let field = v.get(key)?;
    if let Some(s) = field.as_str() {
        if s.is_empty() {
            return None;
        }
        if is_hex(s) {
            return Some(s.to_lowercase());
        }
        return decode_b64_hex(s);
    }
    None
}

fn decode_b64_hex(s: &str) -> Option<String> {
    let engine = base64::engine::general_purpose::STANDARD;
    let url = base64::engine::general_purpose::URL_SAFE;
    let url_np = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let std_np = base64::engine::general_purpose::STANDARD_NO_PAD;
    let bytes = engine
        .decode(s)
        .or_else(|_| url.decode(s))
        .or_else(|_| url_np.decode(s))
        .or_else(|_| std_np.decode(s))
        .ok()?;
    Some(hex::encode(bytes))
}

fn normalize_r_hash(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if is_hex(s) {
        return Some(s.to_lowercase());
    }
    decode_b64_hex(s)
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.len() % 2 == 0 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn json_i64(v: &Value, key: &str) -> Option<i64> {
    let field = v.get(key)?;
    if let Some(n) = field.as_i64() {
        return Some(n);
    }
    if let Some(n) = field.as_u64() {
        return Some(n as i64);
    }
    if let Some(s) = field.as_str() {
        return s.parse().ok();
    }
    None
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
