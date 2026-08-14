//! Simple QR SVG for receive addresses (auth required).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use qrcode::render::svg;
use qrcode::QrCode;
use serde::Deserialize;

use crate::auth::AuthUser;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct QrQuery {
    /// Text or address to encode (max 512 chars).
    pub text: String,
}

pub async fn svg(
    _user: AuthUser,
    State(_state): State<Arc<AppState>>,
    Query(q): Query<QrQuery>,
) -> Response {
    let text = q.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "text is required" })),
        )
            .into_response();
    }
    if text.len() > 512 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "text too long (max 512)" })),
        )
            .into_response();
    }

    match QrCode::new(text.as_bytes()) {
        Ok(code) => {
            let svg = code
                .render::<svg::Color>()
                .min_dimensions(180, 180)
                .dark_color(svg::Color("#0f1218"))
                .light_color(svg::Color("#e8ecf4"))
                .build();
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
                svg,
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": format!("qr encode: {e}") })),
        )
            .into_response(),
    }
}
