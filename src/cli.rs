//! Minimal CLI for personal use: network flags + optional path/port overrides.

use std::path::PathBuf;

use anyhow::{bail, Result};

use crate::config::CliOverrides;
use crate::network::ChainNetwork;

pub enum Command {
    Help,
    HashPassword(String),
    Serve(CliOverrides),
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command> {
    let mut args = args.into_iter().peekable();
    // skip argv0 if present — caller usually passes skip(1)
    let mut cli = CliOverrides::default();
    let mut network_set = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "help" | "-h" | "--help" => return Ok(Command::Help),
            "hash-password" => {
                let pw = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("usage: ui_btc hash-password <password>"))?;
                return Ok(Command::HashPassword(pw));
            }
            "serve" => continue,

            "--mainnet" | "--main" => {
                set_net(&mut cli, &mut network_set, ChainNetwork::Mainnet)?;
            }
            "--testnet3" | "--testnet" | "--test" => {
                set_net(&mut cli, &mut network_set, ChainNetwork::Testnet3)?;
            }
            "--testnet4" => {
                set_net(&mut cli, &mut network_set, ChainNetwork::Testnet4)?;
            }
            "--signet" => {
                set_net(&mut cli, &mut network_set, ChainNetwork::Signet)?;
            }
            "--regtest" => {
                set_net(&mut cli, &mut network_set, ChainNetwork::Regtest)?;
            }
            "--network" => {
                let v = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--network needs a value"))?;
                set_net(&mut cli, &mut network_set, ChainNetwork::parse(&v)?)?;
            }

            "--config" | "-c" => {
                cli.config_path = Some(PathBuf::from(expect_val(&mut args, "--config")?));
            }
            "--user" => {
                cli.auth_user = Some(expect_val(&mut args, "--user")?);
            }
            "--password" => {
                cli.auth_password = Some(expect_val(&mut args, "--password")?);
            }
            "--password-hash" => {
                cli.auth_password_hash = Some(expect_val(&mut args, "--password-hash")?);
            }
            "--bind" => {
                cli.bind = Some(expect_val(&mut args, "--bind")?);
            }
            "--port" => {
                cli.port = Some(expect_val(&mut args, "--port")?.parse()?);
            }
            "--data-dir" => {
                cli.data_dir = Some(PathBuf::from(expect_val(&mut args, "--data-dir")?));
            }

            "--bitcoind-rpc-url" => {
                cli.bitcoind_rpc_url = Some(expect_val(&mut args, "--bitcoind-rpc-url")?);
            }
            "--bitcoind-rpc-port" => {
                cli.bitcoind_rpc_port = Some(expect_val(&mut args, "--bitcoind-rpc-port")?.parse()?);
            }
            "--bitcoind-cookie" => {
                cli.bitcoind_cookie =
                    Some(PathBuf::from(expect_val(&mut args, "--bitcoind-cookie")?));
            }
            "--bitcoind-user" => {
                cli.bitcoind_user = Some(expect_val(&mut args, "--bitcoind-user")?);
            }
            "--bitcoind-password" => {
                cli.bitcoind_password = Some(expect_val(&mut args, "--bitcoind-password")?);
            }

            "--lnd-rest-host" => {
                cli.lnd_rest_host = Some(expect_val(&mut args, "--lnd-rest-host")?);
            }
            "--lnd-rest-port" => {
                cli.lnd_rest_port = Some(expect_val(&mut args, "--lnd-rest-port")?.parse()?);
            }
            "--lnd-macaroon" => {
                cli.lnd_macaroon = Some(PathBuf::from(expect_val(&mut args, "--lnd-macaroon")?));
            }
            "--lnd-tls-cert" => {
                cli.lnd_tls_cert = Some(PathBuf::from(expect_val(&mut args, "--lnd-tls-cert")?));
            }
            "--lnd-insecure-tls" => {
                cli.lnd_insecure_tls = Some(true);
            }
            "--lnd-neutrino" => {
                cli.lnd_bitcoin_backend = Some("neutrino".into());
            }
            "--electrum" | "--esplora" => {
                cli.chain_source = Some(crate::config::ChainSource::Electrum);
            }
            "--chain-source" => {
                let v = expect_val(&mut args, "--chain-source")?;
                cli.chain_source = Some(crate::config::ChainSource::parse(&v)?);
            }
            "--electrum-url" | "--esplora-url" => {
                cli.electrum_url = Some(expect_val(&mut args, "--electrum-url")?);
            }

            other if other.starts_with('-') => {
                bail!("unknown flag '{other}'. Try: ui_btc --help");
            }
            other => bail!("unknown argument '{other}'. Try: ui_btc --help"),
        }
    }

    Ok(Command::Serve(cli))
}

fn set_net(cli: &mut CliOverrides, set: &mut bool, n: ChainNetwork) -> Result<()> {
    if *set && cli.network != Some(n) {
        bail!("only one network flag allowed (--mainnet, --testnet3, --testnet4, --signet, --regtest)");
    }
    cli.network = Some(n);
    *set = true;
    Ok(())
}

fn expect_val(
    args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    flag: &str,
) -> Result<String> {
    args.next()
        .ok_or_else(|| anyhow::anyhow!("{flag} needs a value"))
}

pub fn print_help() {
    eprintln!(
        "\
ui_btc — Voyager UI: watch-only vaults + LND

USAGE:
  ui_btc --mainnet --electrum --lnd-neutrino --password 'secret'  # Light (no bitcoind)
  ui_btc --regtest --password 'secret'                            # Core / regtest
  ui_btc --testnet4 --password 'secret'
  ui_btc hash-password 'secret'
  ui_btc --help
  scripts/run-mainnet-light.sh 'secret'
  scripts/run-regtest.sh 'secret'

NETWORK (pick one):
  --mainnet              Light: add --electrum. Core: bitcoind :8332  ~/.bitcoin/.cookie
  --testnet3 | --testnet bitcoind :18332  ~/.bitcoin/testnet3/.cookie
  --testnet4             bitcoind :48332  ~/.bitcoin/testnet4/.cookie
  --signet               bitcoind :38332  ~/.bitcoin/signet/.cookie
  --regtest              bitcoind :18443  ~/.bitcoin/regtest/.cookie
  LND REST default       https://127.0.0.1:8080
  LND macaroon           ~/.lnd/data/chain/bitcoin/<net>/admin.macaroon

AUTH:
  --user NAME            default: admin (or config.toml)
  --password SECRET      hashed at startup (convenient for personal use)
  --password-hash HASH   Argon2id from: ui_btc hash-password '…'

OPTIONAL OVERRIDES:
  --config PATH          default: ./config.toml if present
  --bind ADDR            default: 0.0.0.0
  --port N               default: 38443
  --data-dir PATH        default: ./data
  --bitcoind-rpc-port N  --bitcoind-rpc-url URL  --bitcoind-cookie PATH
  --bitcoind-user U      --bitcoind-password P
  --electrum             Light vault: Electrum (no bitcoind). Tries several public servers
  --electrum-url URL     override (default: ssl://mempool.space:50002 on mainnet)
  --esplora              alias for --electrum
  --chain-source NAME    bitcoind | electrum
  --lnd-rest-port N      --lnd-rest-host URL
  --lnd-macaroon PATH    --lnd-tls-cert PATH  --lnd-insecure-tls
  --lnd-neutrino         label LND backend as neutrino (does not start LND)

ENV:
  UI_BTC_CONFIG   UI_BTC_FRONTEND   RUST_LOG
"
    );
}
