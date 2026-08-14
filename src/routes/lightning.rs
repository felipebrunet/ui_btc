use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use chrono::{Datelike, TimeZone, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::services::lightning::{
    CloseChannelResult, DecodedPayReq, InitWalletResponse, LightningBalances, LightningStatus,
    LnInvoice, LnLimits, OpenChannelResult, PayResult,
    UnlockWalletResponse, WalletStateResponse,
};
use crate::state::AppState;

pub async fn status(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<LightningStatus> {
    Json(state.lightning.status().await)
}

pub async fn balances(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<LightningBalances> {
    Json(state.lightning.balances().await)
}

/// Soft-fail: if LND is down, return 200 + error field (same style as status/balances).
pub async fn channels(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.list_channels().await {
        Ok(channels) => Json(json!({ "connected": true, "channels": channels })),
        Err(e) => Json(json!({
            "connected": false,
            "channels": [],
            "error": e,
        })),
    }
}

pub async fn pending_channels(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.pending_channels().await {
        Ok(p) => Json(json!({ "connected": true, "pending": p })),
        Err(e) => Json(json!({
            "connected": false,
            "pending": {
                "pending_open": [],
                "pending_close": [],
                "pending_force_close": [],
                "waiting_close": [],
                "limbo_sats": 0,
            },
            "error": e,
        })),
    }
}

pub async fn peers(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.list_peers().await {
        Ok(peers) => Json(json!({ "connected": true, "peers": peers })),
        Err(e) => Json(json!({
            "connected": false,
            "peers": [],
            "error": e,
        })),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConnectPeerBody {
    /// `pubkey@host` or just pubkey (then `host` is required).
    pub peer: String,
    #[serde(default)]
    pub host: Option<String>,
}

pub async fn connect_peer(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<ConnectPeerBody>,
) -> AppResult<Json<serde_json::Value>> {
    let (pk, host) = split_peer(&body.peer, body.host.as_deref())
        .map_err(AppError::bad_request)?;
    state
        .lightning
        .connect_peer(pk, host)
        .await
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))?;
    Ok(Json(json!({ "ok": true, "note": "Connected to peer (hot LND)." })))
}

#[derive(Debug, Deserialize)]
pub struct OpenChannelBody {
    /// `pubkey@host` or pubkey of an already-connected peer.
    pub peer: String,
    pub local_sats: u64,
    #[serde(default)]
    pub push_sats: u64,
    #[serde(default)]
    pub sat_per_vbyte: Option<u64>,
    #[serde(default)]
    pub private: bool,
}

pub async fn open_channel(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<OpenChannelBody>,
) -> AppResult<Json<OpenChannelResult>> {
    let (pk, host) = match split_peer(&body.peer, None) {
        Ok(v) => v,
        Err(_) => (body.peer.trim().to_string(), String::new()),
    };
    if pk.is_empty() {
        return Err(AppError::bad_request(
            "Peer is required (pubkey or pubkey@host).",
        ));
    }
    if !host.is_empty() {
        state
            .lightning
            .connect_peer(pk.clone(), host)
            .await
            .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))?;
    }
    state
        .lightning
        .open_channel(
            pk,
            body.local_sats,
            body.push_sats,
            body.sat_per_vbyte,
            body.private,
        )
        .await
        .map(Json)
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))
}

#[derive(Debug, Deserialize)]
pub struct CloseChannelBody {
    pub channel_point: String,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub sat_per_vbyte: Option<u64>,
}

pub async fn close_channel(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<CloseChannelBody>,
) -> AppResult<Json<CloseChannelResult>> {
    state
        .lightning
        .close_channel(body.channel_point, body.force, body.sat_per_vbyte)
        .await
        .map(Json)
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))
}

fn split_peer(peer: &str, host: Option<&str>) -> Result<(String, String), String> {
    let p = peer.trim();
    if let Some((pk, h)) = p.split_once('@') {
        if pk.is_empty() || h.is_empty() {
            return Err("Use pubkey@host (e.g. 02ab…@127.0.0.1:9735).".into());
        }
        return Ok((pk.to_string(), h.to_string()));
    }
    let h = host.unwrap_or("").trim();
    if p.is_empty() || h.is_empty() {
        return Err("Need pubkey@host, or pubkey plus host.".into());
    }
    Ok((p.to_string(), h.to_string()))
}

pub async fn new_address(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.new_address().await {
        Ok(address) => Json(json!({
            "ok": true,
            "address": address,
            "note": "LND operational on-chain address (hot). Not a vault address."
        })),
        Err(e) => Json(json!({
            "ok": false,
            "address": null,
            "error": e,
        })),
    }
}

pub async fn wallet_state(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<WalletStateResponse> {
    Json(state.lightning.wallet_state().await)
}

#[derive(Debug, Deserialize)]
pub struct InitWalletBody {
    pub password: String,
    /// Optional 24-word aezeed for recovery. Omit to generate a new seed.
    pub mnemonic: Option<Vec<String>>,
    pub aezeed_passphrase: Option<String>,
}

pub async fn init_wallet(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<InitWalletBody>,
) -> Json<InitWalletResponse> {
    Json(
        state
            .lightning
            .init_wallet(body.password, body.mnemonic, body.aezeed_passphrase)
            .await,
    )
}

#[derive(Debug, Deserialize)]
pub struct UnlockWalletBody {
    pub password: String,
}

pub async fn unlock_wallet(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<UnlockWalletBody>,
) -> Json<UnlockWalletResponse> {
    Json(state.lightning.unlock_wallet(body.password).await)
}

#[derive(Debug, Deserialize)]
pub struct SendCoinsBody {
    pub address: String,
    pub amount_sats: u64,
    #[serde(default)]
    pub sat_per_vbyte: Option<u64>,
}

pub async fn send_coins(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SendCoinsBody>,
) -> AppResult<Json<serde_json::Value>> {
    if let Some(max) = state.config.lnd.max_send_sats {
        if body.amount_sats > max {
            return Err(AppError::bad_request(format!(
                "Amount {0} sats exceeds the per-tx LND limit ({max} sats).",
                body.amount_sats
            )));
        }
    }
    if let Some(daily) = state.config.lnd.max_daily_sats {
        let spent = state
            .store
            .lnd_spent_since(start_of_utc_day())
            .map_err(|e| AppError::Internal(e))?;
        if spent.saturating_add(body.amount_sats) > daily {
            return Err(AppError::bad_request(format!(
                "This send would exceed today's LND on-chain limit ({daily} sats; already sent {spent})."
            )));
        }
    }

    match state
        .lightning
        .send_coins(body.address, body.amount_sats, body.sat_per_vbyte)
        .await
    {
        Ok(txid) => {
            let _ = state.store.record_lnd_send(body.amount_sats);
            Ok(Json(json!({
                "ok": true,
                "txid": txid,
                "note": "Sent from LND hot wallet (not a vault)."
            })))
        }
        Err(e) => Err(AppError::bad_request(friendly_lnd_err(&e))),
    }
}

pub async fn transactions(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.list_onchain_txs().await {
        Ok(txs) => Json(json!({ "connected": true, "transactions": txs })),
        Err(e) => Json(json!({
            "connected": false,
            "transactions": [],
            "error": e,
        })),
    }
}

pub async fn limits(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<LnLimits>> {
    let spent_today_sats = state
        .store
        .lnd_spent_since(start_of_utc_day())
        .map_err(|e| AppError::Internal(e))?;
    let max_daily = state.config.lnd.max_daily_sats;
    Ok(Json(LnLimits {
        max_send_sats: state.config.lnd.max_send_sats,
        max_daily_sats: max_daily,
        spent_today_sats,
        remaining_today_sats: max_daily.map(|d| d.saturating_sub(spent_today_sats)),
    }))
}

#[derive(Debug, Deserialize)]
pub struct AddInvoiceBody {
    pub amount_sats: u64,
    #[serde(default)]
    pub memo: Option<String>,
    #[serde(default)]
    pub expiry_secs: Option<u64>,
}

pub async fn add_invoice(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<AddInvoiceBody>,
) -> AppResult<Json<LnInvoice>> {
    state
        .lightning
        .add_invoice(body.amount_sats, body.memo, body.expiry_secs)
        .await
        .map(Json)
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))
}

pub async fn list_invoices(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.list_invoices().await {
        Ok(invoices) => Json(json!({ "connected": true, "invoices": invoices })),
        Err(e) => Json(json!({
            "connected": false,
            "invoices": [],
            "error": e,
        })),
    }
}

pub async fn payment_history(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    match state.lightning.payment_history().await {
        Ok(payments) => Json(json!({ "connected": true, "payments": payments })),
        Err(e) => Json(json!({
            "connected": false,
            "payments": [],
            "error": e,
        })),
    }
}

pub async fn lookup_invoice(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(r_hash): Path<String>,
) -> AppResult<Json<LnInvoice>> {
    state
        .lightning
        .lookup_invoice(r_hash)
        .await
        .map(Json)
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))
}

#[derive(Debug, Deserialize)]
pub struct DecodePayReqBody {
    pub pay_req: String,
}

pub async fn decode_payreq(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<DecodePayReqBody>,
) -> AppResult<Json<DecodedPayReq>> {
    state
        .lightning
        .decode_payreq(body.pay_req)
        .await
        .map(Json)
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))
}

#[derive(Debug, Deserialize)]
pub struct PayInvoiceBody {
    pub pay_req: String,
    #[serde(default)]
    pub fee_limit_sats: Option<u64>,
}

pub async fn pay_invoice(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<PayInvoiceBody>,
) -> AppResult<Json<PayResult>> {
    let res = state
        .lightning
        .pay_invoice(body.pay_req, body.fee_limit_sats)
        .await
        .map_err(|e| AppError::bad_request(friendly_lnd_err(&e)))?;
    if !res.ok {
        return Err(AppError::bad_request(
            res.payment_error
                .clone()
                .unwrap_or_else(|| "payment failed".into()),
        ));
    }
    Ok(Json(res))
}

fn start_of_utc_day() -> i64 {
    let now = Utc::now();
    Utc.with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .single()
        .unwrap_or(now)
        .timestamp()
}

fn friendly_lnd_err(raw: &str) -> String {
    let l = raw.to_lowercase();
    if l.contains("insufficient") || l.contains("not enough") {
        return "LND does not have enough on-chain or channel balance for that.".into();
    }
    if l.contains("invoice expired") || l.contains("expired") && l.contains("invoice") {
        return "That invoice has expired.".into();
    }
    if l.contains("already paid")
        || l.contains("invoice is already")
        || l.contains("invoice already")
    {
        return "That invoice was already paid.".into();
    }
    if l.contains("no_route")
        || l.contains("unable to find a path")
        || l.contains("no path")
        || l.contains("failure_reason_no_route")
    {
        return "No Lightning route to the destination (need channels / liquidity).".into();
    }
    if l.contains("not enough witness outputs")
        || l.contains("insufficient") && l.contains("wallet")
    {
        return "LND on-chain balance is too low to open that channel.".into();
    }
    if l.contains("not connected") || l.contains("offline") && l.contains("peer") {
        return "Not connected to that peer. Connect first (pubkey@host) or include the host.".into();
    }
    if l.contains("chan size") || l.contains("channel is too small") || l.contains("below the min")
    {
        return "Channel capacity is below LND's minimum (often 20 000 sats).".into();
    }
    if l.contains("pending channels exceed") {
        return "That peer already has a pending channel. Wait for it to confirm before opening another.".into();
    }
    if l.contains("checksum") || l.contains("bech32") || l.contains("invalid") && l.contains("pay")
    {
        return "Invalid Lightning invoice.".into();
    }
    raw.to_string()
}
