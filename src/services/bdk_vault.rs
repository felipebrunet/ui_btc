//! BDK-backed watch-only vault operations (sync via bitcoind RPC, addresses, PSBT).

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use bdk_bitcoind_rpc::bitcoincore_rpc::Client;
use bdk_bitcoind_rpc::Emitter;
use bdk_wallet::bitcoin::consensus::{deserialize as consensus_deserialize, encode};
use bdk_wallet::bitcoin::psbt::Psbt;
use bdk_wallet::bitcoin::{Address, Amount, FeeRate, Network, Transaction};
use bdk_wallet::psbt::PsbtUtils;
use bdk_wallet::rusqlite::Connection as BdkConnection;
use bdk_wallet::signer::SignOptions;
use bdk_wallet::{KeychainKind, PersistedWallet, Wallet};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use tracing::{info, warn};

type VaultWallet = PersistedWallet<BdkConnection>;

/// One SQLite file per vault under `data_dir/bdk/{id}.sqlite`.
pub fn vault_db_path(data_dir: &Path, wallet_id: &str) -> PathBuf {
    data_dir.join("bdk").join(format!("{wallet_id}.sqlite"))
}

pub fn remove_vault_db(data_dir: &Path, wallet_id: &str) -> Result<()> {
    let path = vault_db_path(data_dir, wallet_id);
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("remove BDK db {}", path.display()))?;
    }
    Ok(())
}

fn open_conn(data_dir: &Path, wallet_id: &str) -> Result<BdkConnection> {
    let path = vault_db_path(data_dir, wallet_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    BdkConnection::open(&path).with_context(|| format!("open BDK db {}", path.display()))
}

/// Create or open a BDK wallet for the given descriptors (watch-only).
pub fn load_or_create_wallet(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
) -> Result<(VaultWallet, BdkConnection)> {
    let mut conn = open_conn(data_dir, wallet_id)?;
    let load = Wallet::load()
        .descriptor(KeychainKind::External, Some(descriptor.to_string()))
        .descriptor(
            KeychainKind::Internal,
            change_descriptor.map(|s| s.to_string()),
        )
        .check_network(network);

    if let Some(wallet) = load.load_wallet(&mut conn)? {
        return Ok((wallet, conn));
    }

    let wallet = match change_descriptor {
        Some(change) => Wallet::create(descriptor.to_string(), change.to_string())
            .network(network)
            .create_wallet(&mut conn)?,
        None => Wallet::create_single(descriptor.to_string())
            .network(network)
            .create_wallet(&mut conn)?,
    };
    Ok((wallet, conn))
}

#[derive(Debug, Clone)]
pub struct VaultSnapshot {
    pub balance_sats: u64,
    #[allow(dead_code)]
    pub trusted_pending_sats: u64,
    #[allow(dead_code)]
    pub untrusted_pending_sats: u64,
    pub confirmed_sats: u64,
    pub tip_height: u32,
    pub utxo_count: usize,
}

fn snapshot_from_wallet(wallet: &VaultWallet) -> VaultSnapshot {
    let bal = wallet.balance();
    VaultSnapshot {
        balance_sats: bal.total().to_sat(),
        trusted_pending_sats: bal.trusted_pending.to_sat(),
        untrusted_pending_sats: bal.untrusted_pending.to_sat(),
        confirmed_sats: bal.confirmed.to_sat(),
        tip_height: wallet.latest_checkpoint().height(),
        utxo_count: wallet.list_unspent().count(),
    }
}

pub fn snapshot(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
) -> Result<VaultSnapshot> {
    let (wallet, _conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;
    Ok(snapshot_from_wallet(&wallet))
}

pub fn reveal_address(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
) -> Result<String> {
    let (mut wallet, mut conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;
    let info = wallet.reveal_next_address(KeychainKind::External);
    wallet.persist(&mut conn)?;
    Ok(info.address.to_string())
}

/// Full chain sync via bitcoind RPC emitter (block-by-block). Fine for regtest;
/// on mainnet can take a long time — call from a blocking thread.
pub fn sync_wallet(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
    rpc: Arc<Client>,
    start_height: u32,
) -> Result<VaultSnapshot> {
    let (mut wallet, mut conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;

    let tip = wallet.latest_checkpoint();
    info!(
        wallet_id,
        tip_height = tip.height(),
        start_height,
        "starting BDK bitcoind sync"
    );

    let mut emitter = Emitter::new(
        rpc,
        tip,
        start_height,
        wallet
            .transactions()
            .filter(|tx| tx.chain_position.is_unconfirmed()),
    );

    let mut blocks = 0u64;
    while let Some(block_ev) = emitter.next_block().context("emitter next_block")? {
        let height = block_ev.block_height();
        let connected_to = block_ev.connected_to();
        wallet
            .apply_block_connected_to(&block_ev.block, height, connected_to)
            .context("apply_block_connected_to")?;
        blocks += 1;
        if blocks % 500 == 0 {
            wallet.persist(&mut conn)?;
            info!(wallet_id, height, blocks, "sync progress");
        }
    }

    match emitter.mempool() {
        Ok(event) => {
            wallet.apply_evicted_txs(event.evicted);
            wallet.apply_unconfirmed_txs(event.update);
        }
        Err(e) => {
            warn!(error = %e, "mempool sync failed (continuing with blocks only)");
        }
    }

    wallet.persist(&mut conn)?;
    let snap = snapshot_from_wallet(&wallet);
    info!(
        wallet_id,
        tip_height = snap.tip_height,
        blocks,
        balance = snap.balance_sats,
        "BDK sync done"
    );
    Ok(snap)
}

pub fn create_psbt(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
    dest_address: &str,
    amount_sats: u64,
    fee_rate_sat_vb: Option<f64>,
) -> Result<(String, String)> {
    let (mut wallet, mut conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;

    // Caller (WalletService) already validated network; re-check for safety.
    let unchecked = Address::from_str(dest_address).map_err(|e| anyhow!("invalid address: {e}"))?;
    let addr = match unchecked.require_network(network) {
        Ok(a) => a,
        Err(e) if network == Network::Regtest => Address::from_str(dest_address)
            .map_err(|e2| anyhow!("{e2}"))?
            .require_network(Network::Testnet)
            .map_err(|_| anyhow!("address network mismatch: {e}"))?,
        Err(e) => return Err(anyhow!("address network mismatch: {e}")),
    };

    let mut builder = wallet.build_tx();
    builder.add_recipient(addr.script_pubkey(), Amount::from_sat(amount_sats));

    if let Some(rate) = fee_rate_sat_vb {
        if rate > 0.0 {
            let sat_vb = rate.ceil() as u32;
            builder.fee_rate(FeeRate::from_sat_per_vb_u32(sat_vb.max(1)));
        }
    }

    let psbt = builder.finish().context("build PSBT")?;
    wallet.persist(&mut conn)?;

    let fee = PsbtUtils::fee_amount(&psbt);
    let summary = format!(
        "amount={} sats, fee={}, tip_height={}, utxos={}",
        amount_sats,
        fee.map(|a| format!("{} sats", a.to_sat()))
            .unwrap_or_else(|| "?".into()),
        wallet.latest_checkpoint().height(),
        wallet.list_unspent().count()
    );

    let b64 = B64.encode(psbt.serialize());
    Ok((b64, summary))
}

/// Returns (finalized, txid, raw_tx_hex).
///
/// Accepts several common export formats from Electrum / Sparrow / hardware tools:
/// - PSBT as base64 (starts with `cHNidP…`)
/// - PSBT as hex (`70736274ff…`)
/// - Fully signed raw transaction hex (Electrum often returns this after sign)
pub fn finalize_psbt(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
    psbt_or_tx: &str,
) -> Result<(bool, Option<String>, Option<String>)> {
    let input = psbt_or_tx.trim();
    if input.is_empty() {
        return Err(anyhow!("empty signed payload"));
    }

    // Path A: already-final raw tx hex (what Electrum often exports after signing).
    if let Some(tx) = try_parse_raw_tx(input) {
        let txid = tx.compute_txid().to_string();
        let raw_hex = encode::serialize_hex(&tx);
        return Ok((true, Some(txid), Some(raw_hex)));
    }

    // Path B: PSBT (base64 or hex) → finalize with BDK (watch-only).
    let (wallet, _conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;

    let mut psbt = parse_psbt(input).with_context(|| {
        "could not parse as PSBT (base64/hex) or raw tx hex. \
         From Electrum: paste the signed transaction hex, or export PSBT as base64 \
         (unsigned PSBT from ui_btc starts with cHNidP…)"
    })?;

    // Watch-only: no local keys. Finalizes if the PSBT already has enough signatures.
    let _ = wallet.sign(&mut psbt, SignOptions::default());
    let finalized = wallet
        .finalize_psbt(&mut psbt, SignOptions::default())
        .context("finalize_psbt")?;

    if !finalized {
        return Ok((false, None, None));
    }

    let tx = psbt
        .extract_tx()
        .map_err(|e| anyhow!("extract tx after finalize: {e:?}"))?;
    let txid = tx.compute_txid().to_string();
    let raw_hex = encode::serialize_hex(&tx);
    Ok((true, Some(txid), Some(raw_hex)))
}

fn is_hex_string(s: &str) -> bool {
    let s = s.strip_prefix("0x").unwrap_or(s);
    !s.is_empty() && s.len() % 2 == 0 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn decode_hex(s: &str) -> Result<Vec<u8>> {
    let s = s.strip_prefix("0x").unwrap_or(s);
    hex::decode(s).context("hex decode")
}

fn try_parse_raw_tx(input: &str) -> Option<Transaction> {
    if !is_hex_string(input) {
        return None;
    }
    let bytes = decode_hex(input).ok()?;
    // PSBT magic "psbt\xff" — do not treat as raw tx.
    if bytes.starts_with(b"psbt\xff") {
        return None;
    }
    consensus_deserialize::<Transaction>(&bytes).ok()
}

fn parse_psbt(input: &str) -> Result<Psbt> {
    // Hex PSBT (or mislabeled payload).
    if is_hex_string(input) {
        let bytes = decode_hex(input)?;
        if let Ok(psbt) = Psbt::deserialize(&bytes) {
            return Ok(psbt);
        }
    }
    // Standard base64 PSBT.
    let raw = B64
        .decode(input)
        .context("base64 decode (expected PSBT base64 or raw tx hex)")?;
    Psbt::deserialize(&raw).context("psbt deserialize")
}
