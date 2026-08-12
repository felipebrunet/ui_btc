use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppResult;
use crate::models::{
    AddressResponse, CreateFromXpubRequest, CreateWalletRequest, WalletRecord, WalletSummary,
};
use crate::state::AppState;

pub async fn list(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> AppResult<Json<Vec<WalletSummary>>> {
    Ok(Json(state.wallets.list()?))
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
