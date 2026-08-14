//! Watch-only vaults via BDK (descriptors + PSBT). Private keys never enter this process.

use std::path::PathBuf;

use chrono::Utc;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::models::{
    AddressResponse, CreateFromXpubRequest, CreatePsbtRequest, CreateWalletRequest,
    FinalizePsbtRequest, FinalizePsbtResponse, PsbtResponse, TxInfo, UpdateWalletRequest,
    UtxoInfo, VaultDetail, VaultExport, VaultExportBody, WalletKind, WalletRecord, WalletSummary,
};
use crate::network::ChainNetwork;
use crate::services::bdk_vault::{self, VaultSnapshot};
use crate::services::chain::ChainService;
use crate::services::descriptors::{
    build_singlesig_descriptors, canonicalize_descriptor, derive_change_descriptor,
    expand_multipath_descriptor, is_multipath_descriptor, SingleSigScript,
};
use crate::services::netcheck::{
    check_descriptor_key_family, check_xpub_matches_chain, ensure_vault_network,
    require_address_for_network,
};
use crate::services::store::Store;

#[derive(Clone)]
pub struct WalletService {
    store: Store,
    chain_svc: ChainService,
    data_dir: PathBuf,
}

impl WalletService {
    pub fn new(store: Store, chain_svc: ChainService, data_dir: PathBuf) -> Self {
        Self {
            store,
            chain_svc,
            data_dir,
        }
    }

    fn network(&self) -> bdk_wallet::bitcoin::Network {
        self.chain_svc.bdk_network()
    }

    fn chain(&self) -> ChainNetwork {
        self.chain_svc.chain()
    }

    fn id_str(id: Uuid) -> String {
        id.to_string()
    }

    fn summary_from(&self, w: &WalletRecord, snap: Option<VaultSnapshot>) -> WalletSummary {
        let network_match =
            w.network == "unknown" || w.network == self.chain().as_str();
        WalletSummary {
            id: w.id,
            name: w.name.clone(),
            kind: w.kind,
            last_sync_height: snap
                .as_ref()
                .map(|s| s.tip_height as u64)
                .or(w.last_sync_height),
            balance_sats: if network_match {
                snap.as_ref().map(|s| s.balance_sats)
            } else {
                None
            },
            confirmed_sats: if network_match {
                snap.as_ref().map(|s| s.confirmed_sats)
            } else {
                None
            },
            utxo_count: if network_match {
                snap.as_ref().map(|s| s.utxo_count)
            } else {
                None
            },
            notes: w.notes.clone(),
            network: w.network.clone(),
            network_match,
            archived: w.archived,
        }
    }

    fn try_snapshot(&self, w: &WalletRecord) -> Option<VaultSnapshot> {
        if w.network != "unknown" && w.network != self.chain().as_str() {
            return None;
        }
        bdk_vault::snapshot(
            &self.data_dir,
            &Self::id_str(w.id),
            &w.descriptor,
            w.change_descriptor.as_deref(),
            self.network(),
        )
        .ok()
    }

    fn require_vault_net(&self, w: &WalletRecord) -> AppResult<()> {
        ensure_vault_network(&w.network, self.chain())
    }

    pub fn list(&self, include_archived: bool) -> AppResult<Vec<WalletSummary>> {
        let rows = self
            .store
            .list_wallets(include_archived)
            .map_err(|e| AppError::Internal(e))?;
        Ok(rows
            .into_iter()
            .map(|w| {
                let snap = self.try_snapshot(&w);
                self.summary_from(&w, snap)
            })
            .collect())
    }

    pub fn get(&self, id: Uuid) -> AppResult<WalletRecord> {
        self.store
            .get_wallet(id)
            .map_err(|e| AppError::Internal(e))?
            .ok_or_else(|| AppError::NotFound(format!("wallet {id}")))
    }

    pub fn get_summary(&self, id: Uuid) -> AppResult<WalletSummary> {
        let w = self.get(id)?;
        let snap = self.try_snapshot(&w);
        Ok(self.summary_from(&w, snap))
    }

    pub async fn get_detail(&self, id: Uuid) -> AppResult<VaultDetail> {
        let w = self.get(id)?;
        let snap = self.try_snapshot(&w);
        let summary = self.summary_from(&w, snap);

        let mut tip_height = summary.last_sync_height.map(|h| h as u32);
        let mut utxos = Vec::new();
        let mut transactions = Vec::new();

        if summary.network_match {
            match bdk_vault::list_utxos(
                &self.data_dir,
                &Self::id_str(id),
                &w.descriptor,
                w.change_descriptor.as_deref(),
                self.network(),
            ) {
                Ok((tip, rows)) => {
                    tip_height = Some(tip);
                    utxos = rows
                        .into_iter()
                        .map(|r| UtxoInfo {
                            txid: r.txid,
                            vout: r.vout,
                            amount_sats: r.amount_sats,
                            confirmation_height: r.confirmation_height,
                            confirmations: r.confirmations,
                            keychain: r.keychain,
                            derivation_index: r.derivation_index,
                            is_change: r.is_change,
                        })
                        .collect();
                }
                Err(e) => {
                    tracing::warn!(error = %e, wallet_id = %id, "list_utxos failed");
                }
            }

            match bdk_vault::list_transactions(
                &self.data_dir,
                &Self::id_str(id),
                &w.descriptor,
                w.change_descriptor.as_deref(),
                self.network(),
                200,
            ) {
                Ok((tip, rows)) => {
                    tip_height = Some(tip);
                    transactions = rows
                        .into_iter()
                        .map(|r| TxInfo {
                            txid: r.txid,
                            received_sats: r.received_sats,
                            sent_sats: r.sent_sats,
                            net_sats: r.net_sats,
                            fee_sats: r.fee_sats,
                            confirmation_height: r.confirmation_height,
                            confirmations: r.confirmations,
                            confirmed: r.confirmed,
                        })
                        .collect();
                }
                Err(e) => {
                    tracing::warn!(error = %e, wallet_id = %id, "list_transactions failed");
                }
            }
        }

        let chain_tip_height = match self.chain_svc.status().await {
            s if s.connected => s.blocks,
            _ => None,
        };

        Ok(VaultDetail {
            summary,
            tip_height,
            chain_tip_height,
            utxos,
            transactions,
        })
    }

    fn insert_validated(
        &self,
        name: String,
        kind: WalletKind,
        descriptor: String,
        change_descriptor: Option<String>,
        notes: Option<String>,
    ) -> AppResult<WalletRecord> {
        check_descriptor_key_family(&descriptor, self.chain())?;

        // Sparrow exports BIP389 `/<0;1>/*`. BDK wants two single-path descriptors.
        if is_multipath_descriptor(&descriptor) {
            if change_descriptor
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty())
            {
                return Err(AppError::bad_request(
                    "This descriptor already includes receive and change (/<0;1>/*). Leave the change field empty.",
                ));
            }
            let (ext, int) = expand_multipath_descriptor(&descriptor)
                .map_err(|e| AppError::bad_request(format!("multipath descriptor: {e}")))?;
            check_descriptor_key_family(&ext, self.chain())?;
            check_descriptor_key_family(&int, self.chain())?;
            return self.persist_new_vault(name, kind, ext, Some(int), notes);
        }

        let descriptor = canonicalize_descriptor(&descriptor)
            .map_err(|e| AppError::bad_request(e.to_string()))?;
        let change_descriptor = match change_descriptor {
            Some(c) if !c.trim().is_empty() => {
                check_descriptor_key_family(c.trim(), self.chain())?;
                Some(
                    canonicalize_descriptor(c.trim())
                        .map_err(|e| AppError::bad_request(format!("change descriptor: {e}")))?,
                )
            }
            _ => {
                if let Some(raw) = derive_change_descriptor(&descriptor) {
                    match canonicalize_descriptor(&raw) {
                        Ok(c) => Some(c),
                        Err(e) => {
                            tracing::warn!(error = %e, "could not auto-derive change descriptor");
                            None
                        }
                    }
                } else {
                    None
                }
            }
        };

        self.persist_new_vault(name, kind, descriptor, change_descriptor, notes)
    }

    fn persist_new_vault(
        &self,
        name: String,
        kind: WalletKind,
        descriptor: String,
        change_descriptor: Option<String>,
        notes: Option<String>,
    ) -> AppResult<WalletRecord> {
        let rec = WalletRecord {
            id: Uuid::new_v4(),
            name,
            kind,
            descriptor: descriptor.clone(),
            change_descriptor: change_descriptor.clone(),
            created_at: Utc::now(),
            last_sync_height: None,
            notes,
            network: self.chain().as_str().into(),
            archived: false,
        };

        // BDK: descriptors must be valid for this network.
        bdk_vault::load_or_create_wallet(
            &self.data_dir,
            &Self::id_str(rec.id),
            &descriptor,
            change_descriptor.as_deref(),
            self.network(),
        )
        .map_err(|e| {
            AppError::bad_request(format!(
                "BDK rejected wallet on {}: {e}",
                self.chain().as_str()
            ))
        })?;

        self.store
            .insert_wallet(&rec)
            .map_err(|e| AppError::Internal(e))?;
        Ok(rec)
    }

    pub fn create(&self, req: CreateWalletRequest) -> AppResult<WalletRecord> {
        if req.name.trim().is_empty() {
            return Err(AppError::bad_request("name is required"));
        }
        if req.descriptor.trim().is_empty() {
            return Err(AppError::bad_request("descriptor is required"));
        }
        validate_kind_vs_descriptor(req.kind, &req.descriptor)?;

        self.insert_validated(
            req.name.trim().to_string(),
            req.kind,
            req.descriptor.trim().to_string(),
            req.change_descriptor
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            req.notes,
        )
    }

    pub fn create_from_xpub(&self, req: CreateFromXpubRequest) -> AppResult<WalletRecord> {
        if req.name.trim().is_empty() {
            return Err(AppError::bad_request("name is required"));
        }
        check_xpub_matches_chain(&req.xpub, self.chain())?;

        let script = SingleSigScript::parse(&req.script_type)?;
        let network = self.network();
        let path = req
            .account_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| script.default_account_path(network));

        let (external, internal) =
            build_singlesig_descriptors(script, &req.fingerprint, &path, &req.xpub)
                .map_err(|e| AppError::bad_request(e.to_string()))?;

        self.insert_validated(
            req.name.trim().to_string(),
            WalletKind::SingleSig,
            external,
            Some(internal),
            req.notes,
        )
    }

    pub fn delete(&self, id: Uuid) -> AppResult<()> {
        let deleted = self
            .store
            .delete_wallet(id)
            .map_err(|e| AppError::Internal(e))?;
        if !deleted {
            return Err(AppError::NotFound(format!("wallet {id}")));
        }
        let _ = bdk_vault::remove_vault_db(&self.data_dir, &Self::id_str(id));
        Ok(())
    }

    pub fn new_address(&self, id: Uuid) -> AppResult<AddressResponse> {
        let w = self.get(id)?;
        self.require_vault_net(&w)?;
        let address = bdk_vault::reveal_address(
            &self.data_dir,
            &Self::id_str(id),
            &w.descriptor,
            w.change_descriptor.as_deref(),
            self.network(),
        )
        .map_err(|e| AppError::Internal(e))?;
        Ok(AddressResponse {
            wallet_id: id,
            address,
        })
    }

    pub async fn sync(&self, id: Uuid) -> AppResult<WalletSummary> {
        let w = self.get(id)?;
        self.require_vault_net(&w)?;
        let snap = self
            .chain_svc
            .sync_vault(
                self.data_dir.clone(),
                Self::id_str(id),
                w.descriptor.clone(),
                w.change_descriptor.clone(),
                self.network(),
            )
            .await
            .map_err(|e| AppError::Upstream(format!("sync failed: {e:#}")))?;

        self.store
            .set_last_sync_height(id, snap.tip_height as u64)
            .map_err(|e| AppError::Internal(e))?;

        let w = self.get(id)?;
        Ok(self.summary_from(&w, Some(snap)))
    }

    pub fn update(&self, id: Uuid, req: UpdateWalletRequest) -> AppResult<WalletRecord> {
        let _ = self.get(id)?;
        if let Some(ref name) = req.name {
            if name.trim().is_empty() {
                return Err(AppError::bad_request("name is required"));
            }
        }
        let notes = req.notes.as_ref().map(|n| {
            let t = n.trim();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        });
        let name = req.name.as_deref().map(str::trim);
        let updated = self
            .store
            .update_wallet(id, name, notes, req.archived)
            .map_err(|e| AppError::Internal(e))?;
        if !updated {
            return Err(AppError::NotFound(format!("wallet {id}")));
        }
        self.get(id)
    }

    pub fn export(&self, id: Uuid) -> AppResult<VaultExport> {
        let w = self.get(id)?;
        Ok(VaultExport {
            exported_at: Utc::now(),
            warning: "Watch-only metadata only. No seeds or private keys are stored or exported."
                .into(),
            vault: VaultExportBody {
                id: w.id,
                name: w.name,
                kind: w.kind,
                network: w.network,
                descriptor: w.descriptor,
                change_descriptor: w.change_descriptor,
                notes: w.notes,
                created_at: w.created_at,
                archived: w.archived,
            },
        })
    }

    pub fn create_psbt(&self, id: Uuid, req: CreatePsbtRequest) -> AppResult<PsbtResponse> {
        let w = self.get(id)?;
        self.require_vault_net(&w)?;
        if req.address.trim().is_empty() || req.amount_sats == 0 {
            return Err(AppError::bad_request("address and amount_sats are required"));
        }

        // Fail fast on wrong-network destination before coin selection.
        let _addr =
            require_address_for_network(req.address.trim(), self.network(), self.chain())?;

        let built = bdk_vault::create_psbt(
            &self.data_dir,
            &Self::id_str(id),
            &w.descriptor,
            w.change_descriptor.as_deref(),
            self.network(),
            req.address.trim(),
            req.amount_sats,
            req.fee_rate_sat_vb,
        )
        .map_err(|e| AppError::bad_request(friendly_psbt_error(&e.to_string())))?;

        Ok(PsbtResponse {
            wallet_id: id,
            psbt_base64: built.psbt_base64,
            summary: format!("{} · network={}", built.summary, self.chain().as_str()),
            dest_address: built.dest_address,
            amount_sats: built.amount_sats,
            fee_sats: built.fee_sats,
            change_sats: built.change_sats,
            input_sats: built.input_sats,
            input_count: built.input_count,
            output_count: built.output_count,
            fee_rate_sat_vb: built.fee_rate_sat_vb,
        })
    }

    pub async fn finalize_psbt(
        &self,
        id: Uuid,
        req: FinalizePsbtRequest,
    ) -> AppResult<FinalizePsbtResponse> {
        let w = self.get(id)?;
        self.require_vault_net(&w)?;
        let data_dir = self.data_dir.clone();
        let wid = Self::id_str(id);
        let desc = w.descriptor.clone();
        let change = w.change_descriptor.clone();
        let network = self.network();
        let chain_label = self.chain().as_str().to_string();
        let psbt_b64 = req.psbt_base64.clone();
        let broadcast = req.broadcast;
        let chain_svc = self.chain_svc.clone();
        let source_label = self.chain_svc.kind().as_str().to_string();

        let (finalized, txid, raw_hex) = tokio::task::spawn_blocking(move || {
            bdk_vault::finalize_psbt(
                &data_dir,
                &wid,
                &desc,
                change.as_deref(),
                network,
                &psbt_b64,
            )
        })
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("finalize join: {e}")))?
        .map_err(|e| AppError::bad_request(friendly_psbt_error(&e.to_string())))?;

        if !finalized {
            return Ok(FinalizePsbtResponse {
                txid: None,
                finalized: false,
                raw_tx_hex: None,
                broadcasted: false,
                message: "PSBT not fully signed yet — add signatures (e.g. Ledger) and retry"
                    .into(),
            });
        }

        let mut broadcasted = false;
        let mut message = format!("Finalized on {chain_label}");
        let mut out_txid = txid.clone();

        if broadcast {
            let hex = raw_hex
                .clone()
                .ok_or_else(|| AppError::Internal(anyhow::anyhow!("missing raw tx")))?;
            match chain_svc.broadcast_raw_tx(hex).await {
                Ok(tid) => {
                    broadcasted = true;
                    out_txid = Some(tid.clone());
                    message = format!("Broadcast OK on {chain_label} via {source_label}: {tid}");
                }
                Err(e) => {
                    message = format!(
                        "Finalized on {chain_label} but broadcast failed ({source_label}): {e}"
                    );
                }
            }
        }

        Ok(FinalizePsbtResponse {
            txid: out_txid,
            finalized: true,
            raw_tx_hex: raw_hex,
            broadcasted,
            message,
        })
    }
}

fn friendly_psbt_error(raw: &str) -> String {
    let l = raw.to_lowercase();
    if l.contains("insufficient") || l.contains("not enough") {
        return "Insufficient funds for that amount + fee. Sync the vault or send less.".into();
    }
    if l.contains("address network mismatch") || l.contains("is not valid on") {
        return "That address is not valid on this Bitcoin network.".into();
    }
    if l.contains("invalid address") {
        return "Invalid Bitcoin address.".into();
    }
    if l.contains("invalid format") || l.contains("could not parse") || l.contains("psbt deserialize")
    {
        return "Invalid format. Paste a PSBT (base64 starting with cHNidP, or hex) or a signed raw tx hex from Electrum.".into();
    }
    if l.contains("empty signed") {
        return "Nothing to finalize — paste a signed PSBT or Electrum tx hex.".into();
    }
    if l.contains("spent") || l.contains("missing") && l.contains("utxo") {
        return "An input is already spent or unknown. Sync the vault and create a new PSBT.".into();
    }
    if l.contains("wrong network") || (l.contains("network") && l.contains("mismatch")) {
        return "This PSBT or destination belongs to a different Bitcoin network.".into();
    }
    raw.to_string()
}

fn validate_kind_vs_descriptor(kind: WalletKind, descriptor: &str) -> AppResult<()> {
    let d = descriptor.to_lowercase();
    match kind {
        WalletKind::SingleSig => {
            if d.contains("multi(") || d.contains("sortedmulti(") {
                return Err(AppError::bad_request(
                    "kind single_sig but descriptor looks multisig",
                ));
            }
        }
        WalletKind::Multi22 | WalletKind::Multi23 => {
            if !(d.contains("multi(") || d.contains("sortedmulti(") || d.contains("multi_a("))
                && !d.contains("tr(")
            {
                return Err(AppError::bad_request(
                    "multisig kind expects multi/sortedmulti (or tr) in descriptor",
                ));
            }
        }
    }
    Ok(())
}
