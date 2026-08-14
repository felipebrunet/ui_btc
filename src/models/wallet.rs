//! Wallet metadata stored by ui_btc (watch-only vaults).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Kind of vault (constraints are Voyager-scoped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletKind {
    /// Single-sig (prefer Taproot descriptors).
    SingleSig,
    /// 2-of-2 multisig.
    Multi22,
    /// 2-of-3 multisig.
    Multi23,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletRecord {
    pub id: Uuid,
    pub name: String,
    pub kind: WalletKind,
    /// Full output descriptor (external / receive). Prefer including checksum.
    pub descriptor: String,
    /// Change descriptor when separate (optional if multipath descriptor used).
    #[serde(default)]
    pub change_descriptor: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Last successful sync height, if any.
    #[serde(default)]
    pub last_sync_height: Option<u64>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Chain this vault was created under (`mainnet`, `regtest`, …).
    #[serde(default = "unknown_network")]
    pub network: String,
    /// Hidden from default lists; metadata + descriptor stay on disk.
    #[serde(default)]
    pub archived: bool,
}

fn unknown_network() -> String {
    "unknown".into()
}

#[derive(Debug, Deserialize)]
pub struct CreateWalletRequest {
    pub name: String,
    pub kind: WalletKind,
    pub descriptor: String,
    #[serde(default)]
    pub change_descriptor: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// Single-sig assistant: build descriptors from xpub + fingerprint.
#[derive(Debug, Deserialize)]
pub struct CreateFromXpubRequest {
    pub name: String,
    /// `tr` (BIP86, default) or `wpkh` (BIP84).
    #[serde(default = "default_script_tr")]
    pub script_type: String,
    /// Master fingerprint, 8 hex chars (e.g. from Ledger/HWI getxpub).
    pub fingerprint: String,
    /// Account path, e.g. `m/86'/1'/0'` or `86h/1h/0h`. Empty = default for network+script.
    #[serde(default)]
    pub account_path: Option<String>,
    /// Account xpub (xpub/tpub preferred; zpub/vpub accepted and converted).
    pub xpub: String,
    #[serde(default)]
    pub notes: Option<String>,
}

fn default_script_tr() -> String {
    "tr".into()
}

#[derive(Debug, Serialize)]
pub struct WalletSummary {
    pub id: Uuid,
    pub name: String,
    pub kind: WalletKind,
    pub last_sync_height: Option<u64>,
    pub balance_sats: Option<u64>,
    pub confirmed_sats: Option<u64>,
    pub utxo_count: Option<usize>,
    pub notes: Option<String>,
    /// Network stamped at vault creation.
    pub network: String,
    /// False if vault network ≠ current ui_btc network.
    pub network_match: bool,
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Serialize)]
pub struct AddressResponse {
    pub wallet_id: Uuid,
    pub address: String,
}

/// One unspent output in a vault (watch-only).
#[derive(Debug, Clone, Serialize)]
pub struct UtxoInfo {
    pub txid: String,
    pub vout: u32,
    pub amount_sats: u64,
    /// Confirmation height when confirmed; `None` if unconfirmed.
    pub confirmation_height: Option<u32>,
    /// Confirmations relative to the vault tip (`0` = unconfirmed).
    pub confirmations: u32,
    pub keychain: String,
    pub derivation_index: u32,
    pub is_change: bool,
}

/// One on-chain transaction relevant to the vault.
#[derive(Debug, Clone, Serialize)]
pub struct TxInfo {
    pub txid: String,
    pub received_sats: u64,
    pub sent_sats: u64,
    /// Net effect on vault balance (received − sent), can be negative.
    pub net_sats: i64,
    pub fee_sats: Option<u64>,
    pub confirmation_height: Option<u32>,
    pub confirmations: u32,
    pub confirmed: bool,
}

/// Full detail payload for the vault detail view.
#[derive(Debug, Serialize)]
pub struct VaultDetail {
    pub summary: WalletSummary,
    pub tip_height: Option<u32>,
    /// Chain tip when the backend is reachable (for in-sync messaging).
    pub chain_tip_height: Option<u64>,
    pub utxos: Vec<UtxoInfo>,
    pub transactions: Vec<TxInfo>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWalletRequest {
    #[serde(default)]
    pub name: Option<String>,
    /// `Some("")` clears notes.
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
}

/// Watch-only export (descriptor + labels; never a seed).
#[derive(Debug, Serialize)]
pub struct VaultExport {
    pub exported_at: DateTime<Utc>,
    pub warning: String,
    pub vault: VaultExportBody,
}

#[derive(Debug, Serialize)]
pub struct VaultExportBody {
    pub id: Uuid,
    pub name: String,
    pub kind: WalletKind,
    pub network: String,
    pub descriptor: String,
    pub change_descriptor: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub archived: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreatePsbtRequest {
    /// Destination address.
    pub address: String,
    /// Amount in satoshis (not BTC).
    pub amount_sats: u64,
    /// Fee rate in sat/vB. Optional — BDK default if omitted.
    #[serde(default)]
    pub fee_rate_sat_vb: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct PsbtResponse {
    pub wallet_id: Uuid,
    /// Base64 PSBT (BIP174), ready for Ledger/Sparrow/etc.
    pub psbt_base64: String,
    pub summary: String,
    pub dest_address: String,
    pub amount_sats: u64,
    pub fee_sats: Option<u64>,
    pub change_sats: Option<u64>,
    pub input_sats: Option<u64>,
    pub input_count: usize,
    pub output_count: usize,
    pub fee_rate_sat_vb: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct FinalizePsbtRequest {
    /// Fully (or sufficiently) signed PSBT, base64.
    pub psbt_base64: String,
    /// If true, broadcast via bitcoind after finalize.
    #[serde(default = "default_true")]
    pub broadcast: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
pub struct FinalizePsbtResponse {
    pub txid: Option<String>,
    pub finalized: bool,
    pub raw_tx_hex: Option<String>,
    pub broadcasted: bool,
    pub message: String,
}
