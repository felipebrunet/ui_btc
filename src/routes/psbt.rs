use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppResult;
use crate::models::{CreatePsbtRequest, FinalizePsbtRequest, FinalizePsbtResponse, PsbtResponse};
use crate::state::AppState;

pub async fn create(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<CreatePsbtRequest>,
) -> AppResult<Json<PsbtResponse>> {
    Ok(Json(state.wallets.create_psbt(id, body)?))
}

pub async fn finalize(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(body): Json<FinalizePsbtRequest>,
) -> AppResult<Json<FinalizePsbtResponse>> {
    Ok(Json(state.wallets.finalize_psbt(id, body).await?))
}
