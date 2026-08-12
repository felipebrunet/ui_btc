//! Network compatibility checks (vault / xpub / address vs ui_btc chain).

use std::str::FromStr;

use bitcoin::address::NetworkUnchecked;
use bitcoin::{Address, Network};

use crate::error::{AppError, AppResult};
use crate::network::ChainNetwork;

/// Human-readable expected address family for errors.
pub fn address_network_hint(chain: ChainNetwork) -> &'static str {
    match chain {
        ChainNetwork::Mainnet => "mainnet (bc1… / 1… / 3…)",
        ChainNetwork::Testnet3 | ChainNetwork::Testnet4 | ChainNetwork::Signet => {
            "test network (tb1… / m… / n… / 2…)"
        }
        ChainNetwork::Regtest => {
            "regtest (bcrt1… preferred; some tools emit testnet-style addresses)"
        }
    }
}

/// Validate destination address against this ui_btc network.
pub fn require_address_for_network(
    addr: &str,
    network: Network,
    chain: ChainNetwork,
) -> AppResult<Address> {
    let unchecked: Address<NetworkUnchecked> = Address::from_str(addr.trim())
        .map_err(|e| AppError::bad_request(format!("invalid address: {e}")))?;

    match unchecked.require_network(network) {
        Ok(a) => Ok(a),
        Err(e) => {
            // Regtest: allow testnet-encoded addresses (common wallet quirk).
            if network == Network::Regtest {
                if let Ok(u) = Address::from_str(addr.trim()) {
                    if let Ok(a) = u.require_network(Network::Testnet) {
                        return Ok(a);
                    }
                }
            }
            Err(AppError::bad_request(format!(
                "address network mismatch for {}: {e}. Expected {}",
                chain.as_str(),
                address_network_hint(chain)
            )))
        }
    }
}

/// Extended-key version family: mainnet (x/y/zpub) vs test (t/u/vpub).
fn key_version_family(s: &str) -> Option<&'static str> {
    let head = s.trim().get(..4)?.to_ascii_lowercase();
    match head.as_str() {
        "xpub" | "ypub" | "zpub" => Some("main"),
        "tpub" | "upub" | "vpub" => Some("test"),
        _ => None,
    }
}

/// xpub/tpub (and SLIP-132 cousins) must match mainnet vs test networks.
pub fn check_xpub_matches_chain(xpub: &str, chain: ChainNetwork) -> AppResult<()> {
    let Some(family) = key_version_family(xpub) else {
        return Ok(()); // let BDK/descriptor parse fail later if garbage
    };
    let mainnet = matches!(chain, ChainNetwork::Mainnet);
    if mainnet && family == "test" {
        return Err(AppError::bad_request(format!(
            "key looks like test-network (tpub/vpub/…) but ui_btc is on {}. Use a mainnet xpub/zpub.",
            chain.as_str()
        )));
    }
    if !mainnet && family == "main" {
        return Err(AppError::bad_request(format!(
            "key looks like mainnet (xpub/zpub/…) but ui_btc is on {}. Use tpub/vpub for this network.",
            chain.as_str()
        )));
    }
    Ok(())
}

/// Heuristic on descriptor text for wrong key family (BDK is the hard gate afterward).
pub fn check_descriptor_key_family(descriptor: &str, chain: ChainNetwork) -> AppResult<()> {
    let d = descriptor.to_ascii_lowercase();
    let has_test = d.contains("tpub") || d.contains("upub") || d.contains("vpub");
    let has_main = d.contains("xpub") || d.contains("ypub") || d.contains("zpub");
    let mainnet = matches!(chain, ChainNetwork::Mainnet);

    if mainnet && has_test && !has_main {
        return Err(AppError::bad_request(format!(
            "descriptor uses test-network keys (tpub…) but ui_btc is on {}",
            chain.as_str()
        )));
    }
    if !mainnet && has_main && !has_test {
        return Err(AppError::bad_request(format!(
            "descriptor uses mainnet keys (xpub…) but ui_btc is on {}. Use keys/descriptors for this network.",
            chain.as_str()
        )));
    }
    Ok(())
}

/// Vault was created under another ui_btc network flag.
pub fn ensure_vault_network(vault_network: &str, current: ChainNetwork) -> AppResult<()> {
    let v = vault_network.trim();
    if v.is_empty() || v == "unknown" {
        return Ok(());
    }
    if v != current.as_str() {
        return Err(AppError::bad_request(format!(
            "vault belongs to network '{v}' but this ui_btc is '{}'. \
             Run with --{v} or create a new vault on the current network.",
            current.as_str()
        )));
    }
    Ok(())
}
