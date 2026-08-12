//! Watch-only vaults via BDK (descriptors + PSBT). Private keys never enter this process.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::models::{
    AddressResponse, CreateFromXpubRequest, CreatePsbtRequest, CreateWalletRequest,
    FinalizePsbtRequest, FinalizePsbtResponse, PsbtResponse, WalletKind, WalletRecord,
    WalletSummary,
};
use crate::network::ChainNetwork;
use crate::services::bdk_vault::{self, VaultSnapshot};
use crate::services::bitcoin::BitcoinService;
use crate::services::descriptors::{
    build_singlesig_descriptors, canonicalize_descriptor, derive_change_descriptor, SingleSigScript,
};
use crate::services::netcheck::{
    check_descriptor_key_family, check_xpub_matches_chain, ensure_vault_network,
    require_address_for_network,
};
use crate::services::store::Store;

#[derive(Clone)]
pub struct WalletService {
    store: Store,
    bitcoin: BitcoinService,
    data_dir: PathBuf,
}

impl WalletService {
    pub fn new(store: Store, bitcoin: BitcoinService, data_dir: PathBuf) -> Self {
        Self {
            store,
            bitcoin,
            data_dir,
        }
    }

    fn network(&self) -> bdk_wallet::bitcoin::Network {
        self.bitcoin.bdk_network()
    }

    fn chain(&self) -> ChainNetwork {
        self.bitcoin.chain()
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

    pub fn list(&self) -> AppResult<Vec<WalletSummary>> {
        let rows = self
            .store
            .list_wallets()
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

    fn insert_validated(
        &self,
        name: String,
        kind: WalletKind,
        descriptor: String,
        change_descriptor: Option<String>,
        notes: Option<String>,
    ) -> AppResult<WalletRecord> {
        check_descriptor_key_family(&descriptor, self.chain())?;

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
        let data_dir = self.data_dir.clone();
        let wid = Self::id_str(id);
        let desc = w.descriptor.clone();
        let change = w.change_descriptor.clone();
        let network = self.network();
        let client = Arc::new(
            self.bitcoin
                .build_client()
                .map_err(|e| AppError::Upstream(format!("bitcoind: {e}")))?,
        );

        let snap = tokio::task::spawn_blocking(move || {
            bdk_vault::sync_wallet(
                &data_dir,
                &wid,
                &desc,
                change.as_deref(),
                network,
                client,
                0,
            )
        })
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("sync join: {e}")))?
        .map_err(|e| AppError::Upstream(format!("sync failed: {e}")))?;

        self.store
            .set_last_sync_height(id, snap.tip_height as u64)
            .map_err(|e| AppError::Internal(e))?;

        let w = self.get(id)?;
        Ok(self.summary_from(&w, Some(snap)))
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

        let (psbt_base64, summary) = bdk_vault::create_psbt(
            &self.data_dir,
            &Self::id_str(id),
            &w.descriptor,
            w.change_descriptor.as_deref(),
            self.network(),
            req.address.trim(),
            req.amount_sats,
            req.fee_rate_sat_vb,
        )
        .map_err(|e| AppError::bad_request(format!("create PSBT: {e}")))?;

        Ok(PsbtResponse {
            wallet_id: id,
            psbt_base64,
            summary: format!("{} · network={}", summary, self.chain().as_str()),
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
        let bitcoin = self.bitcoin.clone();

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
        .map_err(|e| AppError::bad_request(format!("finalize PSBT: {e}")))?;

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
            match bitcoin.broadcast_raw_tx(hex).await {
                Ok(tid) => {
                    broadcasted = true;
                    out_txid = Some(tid.clone());
                    message = format!("Broadcast OK on {chain_label}: {tid}");
                }
                Err(e) => {
                    message = format!(
                        "Finalized on {chain_label} but broadcast failed (is bitcoind on that network?): {e}"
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
