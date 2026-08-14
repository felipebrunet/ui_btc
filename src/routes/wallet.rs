use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppResult;
use crate::models::{
    AddressResponse, CreateFromXpubRequest, CreateWalletRequest, UpdateWalletRequest, VaultDetail,
    VaultExport, WalletRecord, WalletSummary,
};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct ListWalletsQuery {
    #[serde(default)]
    pub include_archived: bool,
}

pub async fn list(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<ListWalletsQuery>,
) -> AppResult<Json<Vec<WalletSummary>>> {
    Ok(Json(state.wallets.list(q.include_archived)?))
}

pub async fn create(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateWalletRequest>,
) -> AppResult<Json<WalletRecord>> {
    Ok(Json(state.wallets.create(body)?))
}

pub async fn create_from_xpub(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateFromXpubRequest>,
) -> AppResult<Json<WalletRecord>> {
    Ok(Json(state.wallets.create_from_xpub(body)?))
}

pub async fn get(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<WalletRecord>> {
    Ok(Json(state.wallets.get(id)?))
}

pub async fn summary(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<WalletSummary>> {
    Ok(Json(state.wallets.get_summary(id)?))
}

pub async fn detail(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<VaultDetail>> {
    Ok(Json(state.wallets.get_detail(id).await?))
}

pub async fn update(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateWalletRequest>,
) -> AppResult<Json<WalletRecord>> {
    Ok(Json(state.wallets.update(id, body)?))
}

pub async fn export(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<VaultExport>> {
    Ok(Json(state.wallets.export(id)?))
}

pub async fn delete(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    state.wallets.delete(id)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn sync(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<WalletSummary>> {
    Ok(Json(state.wallets.sync(id).await?))
}

pub async fn new_address(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<AddressResponse>> {
    Ok(Json(state.wallets.new_address(id)?))
}
