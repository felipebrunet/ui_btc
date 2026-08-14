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

/// Unspent outputs for the vault detail UI.
#[derive(Debug, Clone)]
pub struct UtxoRow {
    pub txid: String,
    pub vout: u32,
    pub amount_sats: u64,
    pub confirmation_height: Option<u32>,
    pub confirmations: u32,
    pub keychain: String,
    pub derivation_index: u32,
    pub is_change: bool,
}

/// Relevant on-chain txs for the vault detail UI.
#[derive(Debug, Clone)]
pub struct TxRow {
    pub txid: String,
    pub received_sats: u64,
    pub sent_sats: u64,
    pub net_sats: i64,
    pub fee_sats: Option<u64>,
    pub confirmation_height: Option<u32>,
    pub confirmations: u32,
    pub confirmed: bool,
}

fn confs(tip: u32, height: Option<u32>) -> u32 {
    match height {
        Some(h) if tip >= h => tip.saturating_sub(h).saturating_add(1),
        _ => 0,
    }
}

fn chain_height(pos: &bdk_wallet::chain::ChainPosition<bdk_wallet::chain::ConfirmationBlockTime>) -> Option<u32> {
    pos.confirmation_height_upper_bound()
}

pub fn list_utxos(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
) -> Result<(u32, Vec<UtxoRow>)> {
    let (wallet, _conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;
    let tip = wallet.latest_checkpoint().height();
    let mut rows: Vec<UtxoRow> = wallet
        .list_unspent()
        .map(|u| {
            let height = chain_height(&u.chain_position);
            let is_change = matches!(u.keychain, KeychainKind::Internal);
            UtxoRow {
                txid: u.outpoint.txid.to_string(),
                vout: u.outpoint.vout,
                amount_sats: u.txout.value.to_sat(),
                confirmation_height: height,
                confirmations: confs(tip, height),
                keychain: if is_change {
                    "internal".into()
                } else {
                    "external".into()
                },
                derivation_index: u.derivation_index,
                is_change,
            }
        })
        .collect();
    // Newest first: unconfirmed, then highest block, then amount.
    rows.sort_by(|a, b| match (a.confirmation_height, b.confirmation_height) {
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(ha), Some(hb)) => hb.cmp(&ha).then_with(|| b.amount_sats.cmp(&a.amount_sats)),
        (None, None) => b.amount_sats.cmp(&a.amount_sats),
    });
    Ok((tip, rows))
}

pub fn list_transactions(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
    limit: usize,
) -> Result<(u32, Vec<TxRow>)> {
    let (wallet, _conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;
    let tip = wallet.latest_checkpoint().height();

    let mut txs = wallet.transactions_sort_by(|a, b| b.chain_position.cmp(&a.chain_position));
    if txs.len() > limit {
        txs.truncate(limit);
    }

    let rows: Vec<TxRow> = txs
        .into_iter()
        .filter_map(|wtx| {
            let txid = wtx.tx_node.txid;
            let details = wallet.tx_details(txid)?;
            let height = chain_height(&details.chain_position);
            let received = details.received.to_sat();
            let sent = details.sent.to_sat();
            let net = details.balance_delta.to_sat();
            Some(TxRow {
                txid: txid.to_string(),
                received_sats: received,
                sent_sats: sent,
                net_sats: net,
                fee_sats: details.fee.map(|f| f.to_sat()),
                confirmation_height: height,
                confirmations: confs(tip, height),
                confirmed: details.chain_position.is_confirmed(),
            })
        })
        .collect();

    Ok((tip, rows))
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

const ELECTRUM_STOP_GAP: usize = 50;
const ELECTRUM_BATCH: usize = 20;

/// Script-based sync via Electrum (batched). The server sees vault scripts.
pub fn sync_wallet_electrum(
    data_dir: &Path,
    wallet_id: &str,
    descriptor: &str,
    change_descriptor: Option<&str>,
    network: Network,
    electrum_url: &str,
    chain: crate::network::ChainNetwork,
) -> Result<VaultSnapshot> {
    use crate::services::electrum::{connect, electrum_url_candidates};

    let (mut wallet, mut conn) =
        load_or_create_wallet(data_dir, wallet_id, descriptor, change_descriptor, network)?;

    let tip = wallet.latest_checkpoint();
    let urls = electrum_url_candidates(electrum_url, chain);
    info!(
        wallet_id,
        tip_height = tip.height(),
        electrum_url,
        mirrors = urls.len(),
        "starting BDK electrum sync"
    );

    // Reuse already-known txs so later servers/syncs do not refetch them.
    let known_txs: Vec<_> = wallet.tx_graph().full_txs().map(|tx| tx.tx).collect();

    let mut last_err: Option<anyhow::Error> = None;
    for url in &urls {
        let client = match connect(url) {
            Ok(c) => c,
            Err(e) => {
                warn!(wallet_id, electrum_url = %url, error = %e, "electrum connect failed");
                last_err = Some(e);
                continue;
            }
        };
        client.populate_tx_cache(known_txs.iter().cloned());

        let scan: Result<bdk_wallet::Update, _> = if tip.height() == 0 {
            let request = wallet.start_full_scan();
            client
                .full_scan(request, ELECTRUM_STOP_GAP, ELECTRUM_BATCH, true)
                .map(Into::into)
                .map_err(|e| anyhow::anyhow!("electrum full_scan at {url}: {e}"))
        } else {
            let request = wallet.start_sync_with_revealed_spks();
            client
                .sync(request, ELECTRUM_BATCH, true)
                .map(Into::into)
                .map_err(|e| anyhow::anyhow!("electrum sync at {url}: {e}"))
        };
        match scan {
            Ok(update) => {
                wallet.apply_update(update).context("apply electrum update")?;
                last_err = None;
                info!(wallet_id, electrum_url = %url, "electrum scan ok");
                break;
            }
            Err(e) => {
                warn!(wallet_id, electrum_url = %url, error = %e, "electrum scan failed, trying next");
                last_err = Some(e);
            }
        }
    }
    if let Some(e) = last_err {
        return Err(e).context("all Electrum servers failed");
    }

    wallet.persist(&mut conn)?;
    let snap = snapshot_from_wallet(&wallet);
    info!(
        wallet_id,
        tip_height = snap.tip_height,
        balance = snap.balance_sats,
        "BDK electrum sync done"
    );
    Ok(snap)
}

#[derive(Debug, Clone)]
pub struct BuiltPsbt {
    pub psbt_base64: String,
    pub dest_address: String,
    pub amount_sats: u64,
    pub fee_sats: Option<u64>,
    pub change_sats: Option<u64>,
    pub input_sats: Option<u64>,
    pub input_count: usize,
    pub output_count: usize,
    pub fee_rate_sat_vb: Option<f64>,
    pub summary: String,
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
) -> Result<BuiltPsbt> {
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

    let dest_spk = addr.script_pubkey();
    let mut builder = wallet.build_tx();
    builder.add_recipient(dest_spk.clone(), Amount::from_sat(amount_sats));

    if let Some(rate) = fee_rate_sat_vb {
        if rate > 0.0 {
            let sat_vb = rate.ceil() as u32;
            builder.fee_rate(FeeRate::from_sat_per_vb_u32(sat_vb.max(1)));
        }
    }

    let psbt = builder.finish().context("build PSBT")?;
    wallet.persist(&mut conn)?;

    let fee = PsbtUtils::fee_amount(&psbt).map(|a| a.to_sat());
    let unsigned = &psbt.unsigned_tx;
    let mut change_sats = 0u64;
    for o in &unsigned.output {
        if o.script_pubkey != dest_spk {
            change_sats = change_sats.saturating_add(o.value.to_sat());
        }
    }
    let mut input_sats = 0u64;
    let mut inputs_complete = true;
    for (i, inp) in psbt.inputs.iter().enumerate() {
        if let Some(utxo) = &inp.witness_utxo {
            input_sats = input_sats.saturating_add(utxo.value.to_sat());
        } else if let (Some(tx), Some(txin)) = (&inp.non_witness_utxo, unsigned.input.get(i)) {
            match tx.output.get(txin.previous_output.vout as usize) {
                Some(out) => input_sats = input_sats.saturating_add(out.value.to_sat()),
                None => inputs_complete = false,
            }
        } else {
            inputs_complete = false;
        }
    }
    let vsize = unsigned.vsize().max(1) as f64;
    let fee_rate = fee.map(|f| (f as f64) / vsize);

    let summary = format!(
        "amount={} sats · fee={} · change={} · inputs={}",
        amount_sats,
        fee.map(|s| format!("{s} sats")).unwrap_or_else(|| "?".into()),
        if change_sats > 0 {
            format!("{change_sats} sats")
        } else {
            "none".into()
        },
        unsigned.input.len(),
    );

    Ok(BuiltPsbt {
        psbt_base64: B64.encode(psbt.serialize()),
        dest_address: addr.to_string(),
        amount_sats,
        fee_sats: fee,
        change_sats: Some(change_sats),
        input_sats: if inputs_complete { Some(input_sats) } else { None },
        input_count: unsigned.input.len(),
        output_count: unsigned.output.len(),
        fee_rate_sat_vb: fee_rate,
        summary,
    })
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
        return Err(anyhow!(
            "empty signed payload — paste a signed PSBT (cHNidP…) or Electrum tx hex"
        ));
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
        "invalid format: expected PSBT base64 (starts with cHNidP), PSBT hex (70736274ff…), \
         or a fully signed raw transaction hex (Electrum export)"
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
