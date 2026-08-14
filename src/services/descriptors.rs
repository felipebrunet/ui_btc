//! Build output descriptors from xpub + fingerprint (single-sig assistant).

use anyhow::{anyhow, bail, Context, Result};
use bitcoin::base58;
use bitcoin::Network;
use miniscript::descriptor::{Descriptor, DescriptorPublicKey};

use crate::error::{AppError, AppResult};

/// Address / script style for single-sig vaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleSigScript {
    /// BIP86 Taproot — default Voyager.
    Tr,
    /// BIP84 native SegWit v0.
    Wpkh,
}

impl SingleSigScript {
    pub fn parse(s: &str) -> AppResult<Self> {
        match s.trim().to_lowercase().as_str() {
            "tr" | "taproot" | "bip86" | "p2tr" => Ok(Self::Tr),
            "wpkh" | "segwit" | "bip84" | "p2wpkh" => Ok(Self::Wpkh),
            other => Err(AppError::bad_request(format!(
                "unknown script_type '{other}' (use tr or wpkh)"
            ))),
        }
    }

    pub fn default_account_path(self, network: Network) -> String {
        // coin_type 0 = mainnet; 1 = testnet3/4, signet, regtest
        let coin = match network {
            Network::Bitcoin => 0,
            _ => 1,
        };
        match self {
            Self::Tr => format!("86h/{coin}h/0h"),
            Self::Wpkh => format!("84h/{coin}h/0h"),
        }
    }

    fn wrap(self, inner: &str) -> String {
        match self {
            Self::Tr => format!("tr({inner})"),
            Self::Wpkh => format!("wpkh({inner})"),
        }
    }
}

/// Normalize SLIP-132 (zpub/vpub/…) to standard xpub/tpub for descriptors.
pub fn normalize_extended_pubkey(input: &str) -> Result<String> {
    let s = input.trim();
    if s.is_empty() {
        bail!("xpub is empty");
    }
    let lower = s.to_lowercase();
    if lower.starts_with("xpub") || lower.starts_with("tpub") {
        return Ok(s.to_string());
    }

    // Map SLIP-132 version → BIP32 standard version (main / test).
    let target: [u8; 4] = if lower.starts_with('z')
        || lower.starts_with('y')
        || lower.starts_with('x')
    {
        // mainnet family → xpub
        [0x04, 0x88, 0xB2, 0x1E]
    } else if lower.starts_with('v')
        || lower.starts_with('u')
        || lower.starts_with('t')
    {
        // testnet family → tpub
        [0x04, 0x35, 0x87, 0xCF]
    } else if lower.starts_with("Zpub") || lower.starts_with("Vpub") {
        // rare uppercase multipath forms — treat Z as main, V as test
        if s.starts_with('Z') {
            [0x04, 0x88, 0xB2, 0x1E]
        } else {
            [0x04, 0x35, 0x87, 0xCF]
        }
    } else {
        // try as-is after all
        return Ok(s.to_string());
    };

    let mut data = base58::decode_check(s).context("decode extended pubkey (base58check)")?;
    if data.len() < 4 {
        bail!("extended pubkey payload too short");
    }
    data[0..4].copy_from_slice(&target);
    Ok(base58::encode_check(&data))
}

/// Normalize key-origin path to `86h/0h/0h` (no `m/` prefix).
pub fn normalize_origin_path(path: &str) -> Result<String> {
    let mut p = path.trim().to_string();
    if p.is_empty() {
        bail!("account path is empty");
    }
    if let Some(rest) = p.strip_prefix("m/").or_else(|| p.strip_prefix("M/")) {
        p = rest.to_string();
    }
    // Convert 86' → 86h
    p = p.replace('\'', "h");
    // Drop trailing / if any
    while p.ends_with('/') {
        p.pop();
    }
    if p.is_empty() {
        bail!("invalid account path");
    }
    Ok(p)
}

/// Validate 8-hex fingerprint (master key fingerprint).
pub fn normalize_fingerprint(fp: &str) -> Result<String> {
    let fp = fp.trim().to_lowercase().replace(' ', "");
    if fp.len() != 8 || !fp.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("fingerprint must be 8 hex characters (e.g. a1b2c3d4)");
    }
    Ok(fp)
}

/// Ensure descriptor parses; return canonical form with checksum when possible.
pub fn canonicalize_descriptor(desc: &str) -> Result<String> {
    let parsed: Descriptor<DescriptorPublicKey> = desc
        .parse()
        .map_err(|e| anyhow!("invalid descriptor: {e}"))?;
    Ok(parsed.to_string())
}

/// Sparrow / BIP389: one line with `/<0;1>/*` means receive + change together.
pub fn is_multipath_descriptor(desc: &str) -> bool {
    split_multipath_body(desc.trim().split('#').next().unwrap_or(desc)).is_some()
}

/// Expand `/<0;1>/*` (or `<0;1;…>`) into receive (`/0/*`) + change (`/1/*`).
/// Checksums are recomputed; the original `#…` is ignored.
pub fn expand_multipath_descriptor(desc: &str) -> Result<(String, String)> {
    let body = desc.trim().split('#').next().unwrap_or("").trim();
    let (ext, int) = split_multipath_body(body)
        .ok_or_else(|| anyhow!("not a multipath descriptor (expected /<0;1>/*)"))?;
    Ok((
        canonicalize_descriptor(&ext)?,
        canonicalize_descriptor(&int)?,
    ))
}

fn split_multipath_body(body: &str) -> Option<(String, String)> {
    let start = body.find('<')?;
    let end = body[start..].find('>')? + start;
    let inner = &body[start + 1..end];
    if !inner.contains(';') {
        return None;
    }
    let mut parts = inner.split(';').map(str::trim);
    let a = parts.next().filter(|s| !s.is_empty())?;
    let b = parts.next().filter(|s| !s.is_empty())?;
    let ext = format!("{}{}{}", &body[..start], a, &body[end + 1..]);
    let int = format!("{}{}{}", &body[..start], b, &body[end + 1..]);
    Some((ext, int))
}

/// Derive a change descriptor from a receive descriptor when possible.
///
/// - Multipath (`/<0;1>/*`) → split to `/1/*` (caller must also rewrite receive).
/// - Receive path ending in `/0/*` → same with `/1/*`.
/// - Otherwise → None (caller may use single-descriptor wallet).
pub fn derive_change_descriptor(receive: &str) -> Option<String> {
    let s = receive.trim();
    if let Some((_, change)) = split_multipath_body(s.split('#').next().unwrap_or(s)) {
        return Some(change);
    }
    // Strip checksum for rewrite, then caller should canonicalize.
    let body = s.split('#').next().unwrap_or(s);
    if !body.contains("/0/*") {
        return None;
    }
    // Replace only the last receive branch marker.
    let rev = body.chars().rev().collect::<String>();
    let needle: String = "/0/*".chars().rev().collect();
    let repl: String = "/1/*".chars().rev().collect();
    let Some(pos) = rev.find(&needle) else {
        return None;
    };
    let mut out_rev = rev;
    out_rev.replace_range(pos..pos + needle.len(), &repl);
    let out: String = out_rev.chars().rev().collect();
    Some(out)
}

/// Build receive + change descriptors for single-sig watch-only.
pub fn build_singlesig_descriptors(
    script: SingleSigScript,
    fingerprint: &str,
    account_path: &str,
    xpub: &str,
) -> Result<(String, String)> {
    let fp = normalize_fingerprint(fingerprint)?;
    let path = normalize_origin_path(account_path)?;
    let xpub = normalize_extended_pubkey(xpub)?;

    let external_inner = format!("[{fp}/{path}]{xpub}/0/*");
    let internal_inner = format!("[{fp}/{path}]{xpub}/1/*");
    let external = script.wrap(&external_inner);
    let internal = script.wrap(&internal_inner);

    let external = canonicalize_descriptor(&external)?;
    let internal = canonicalize_descriptor(&internal)?;
    Ok((external, internal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_normalize() {
        assert_eq!(
            normalize_origin_path("m/86'/0'/0'").unwrap(),
            "86h/0h/0h"
        );
        assert_eq!(normalize_origin_path("84h/1h/0h").unwrap(), "84h/1h/0h");
    }

    #[test]
    fn change_from_receive() {
        let r = "wpkh([aabbccdd/84h/1h/0h]xpubABC/0/*)";
        assert_eq!(
            derive_change_descriptor(r).as_deref(),
            Some("wpkh([aabbccdd/84h/1h/0h]xpubABC/1/*)")
        );
        let multi = derive_change_descriptor("wpkh([aa/84h/0h/0h]xpubABC/<0;1>/*)");
        assert_eq!(
            multi.as_deref(),
            Some("wpkh([aa/84h/0h/0h]xpubABC/1/*)")
        );
    }

    #[test]
    fn sparrow_taproot_multipath() {
        let raw = "tr([9cee1f87/86h/0h/0h]xpub6ChW4b9vaZmGrKp8ViVJf3fsocHs4XScrr1167dR1RrkXgwfWCQ3mXbBe8NPcip77iTSbyGgC4dpEvvaCRLwcNyz9atcCnVhEdDzvxDdhms/<0;1>/*)#5fz3ayfv";
        assert!(is_multipath_descriptor(raw));
        let (ext, int) = expand_multipath_descriptor(raw).expect("expand");
        assert!(ext.contains("/0/*"), "{ext}");
        assert!(int.contains("/1/*"), "{int}");
        assert!(!ext.contains('<') && !int.contains('<'));
        assert!(ext.contains('#') && int.contains('#'));
    }
}
