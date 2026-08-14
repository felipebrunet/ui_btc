//! ui_btc — local Voyager UI for bitcoind + LND.
//!
//! - Watch-only vaults (descriptors / PSBT; sign with Ledger offline)
//! - Domestic Lightning via LND (separate hot wallet, aezeed)
//! - Vaults sync via bitcoind RPC or Electrum. No private keys on the node.

mod auth;
mod cli;
mod config;
mod error;
mod models;
mod network;
mod routes;
mod services;
mod state;

use std::net::SocketAddr;
use std::path::PathBuf;

use axum::http::StatusCode;
use axum::Router;
use tower_http::classify::ServerErrorsFailureClass;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::Level;
use tracing_subscriber::EnvFilter;

use crate::auth::hash_password;
use crate::cli::{parse_args, print_help, Command};
use crate::config::Config;
use crate::services::store::Store;
use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,ui_btc=debug")),
        )
        .init();

    let cmd = parse_args(std::env::args().skip(1))?;
    match cmd {
        Command::Help => {
            print_help();
            return Ok(());
        }
        Command::HashPassword(password) => {
            println!("{}", hash_password(&password)?);
            return Ok(());
        }
        Command::Serve(cli) => run_server(cli).await,
    }
}

async fn run_server(cli: crate::config::CliOverrides) -> anyhow::Result<()> {
    let config = Config::resolve(&cli)?;
    std::fs::create_dir_all(&config.server.data_dir)?;

    tracing::info!(
        network = config.chain.as_str(),
        network_name = config.chain.display_name(),
        chain_source = config.chain_source.as_str(),
        chain_endpoint = %config.chain_endpoint(),
        lnd = %config.lnd_rest_host(),
        lnd_bitcoin_backend = ?config.lnd_bitcoin_backend(),
        cookie = ?config.bitcoind.cookie_path,
        macaroon = %config.lnd_macaroon_path().display(),
        "effective endpoints (localhost defaults unless overridden)"
    );

    let store = Store::open(config.db_path())?;
    let state = AppState::new(config.clone(), store);
    {
        let warmup = state.clone();
        tokio::spawn(async move {
            let _ = warmup.chain.status().await;
        });
    }

    let frontend_dir = frontend_dir();
    tracing::info!(path = %frontend_dir.display(), "serving frontend");

    let app = Router::new()
        .nest("/api", routes::api_router())
        .fallback_service(
            ServeDir::new(&frontend_dir)
                .append_index_html_on_directories(true)
                .not_found_service(ServeFile::new(frontend_dir.join("index.html"))),
        )
        .layer(
            TraceLayer::new_for_http().on_failure(
                |error: ServerErrorsFailureClass, latency: std::time::Duration, _: &_| {
                    match error {
                        ServerErrorsFailureClass::StatusCode(StatusCode::BAD_GATEWAY)
                        | ServerErrorsFailureClass::StatusCode(StatusCode::SERVICE_UNAVAILABLE) => {
                            tracing::warn!(%error, ?latency, "upstream unavailable");
                        }
                        other => {
                            tracing::event!(Level::ERROR, %other, ?latency, "response failed");
                        }
                    }
                },
            ),
        )
        .with_state(state);

    let addr: SocketAddr = config
        .listen_addr()
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid bind address: {e}"))?;

    tracing::info!(%addr, "ui_btc listening (LAN / Tailscale only by design)");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn frontend_dir() -> PathBuf {
    if let Ok(p) = std::env::var("UI_BTC_FRONTEND") {
        return PathBuf::from(p);
    }
    let cwd = PathBuf::from("frontend");
    if cwd.exists() {
        return cwd;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("frontend");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("frontend")
}
