# ui_btc

Local **Voyager-style** UI: on-chain **watch-only** vaults (PSBT / Ledger) plus **LND** (hot Lightning working capital). One Rust binary serves the API and the frontend.

Two ways to run it. Vault keys **never** enter the server.

| Profile | Vault | LND | Disk / RAM (measured) | Use when |
|---------|--------|-----|----------------------|----------|
| **Light** | Electrum | Neutrino | ~300 MB / ~410 MB | mainnet on a PC or Pi 4 **2 GB+** (not a Pi Zero) |
| **Core** | bitcoind RPC | bitcoind | whatever your node needs | regtest, or mainnet if you already run Core |

## What it is / is not

| Yes | No |
|-----|-----|
| Watch-only vaults by **descriptor** (single-sig, 2-of-2, 2-of-3) | Vault private keys on the server |
| **PSBT** flow (Sparrow / Ledger → broadcast) | Local Electrs |
| Lightning via **LND** (**separate** wallet, aezeed) | Mixing vault funds with LND |
| LAN + **Tailscale** | Exposing the port to the public internet |
| Light: no multi-week IBD | Full-node validation like Umbrel+Core |
| Sparrow `/<0;1>/*` is split automatically | Kyoto / compact filters on the vault (V2) |

Light Electrum **sees vault scripts**. Neutrino is not a full node. Self-custody yes; chain validation no.

## Architecture

```
[Browser on LAN/Tailscale]
        │
        ▼
[ ui_btc  (Axum + static UI) ]
   ├── Auth (cookie + Argon2)
   ├── Vaults (SQLite + BDK)  →  bitcoind  or  Electrum
   ├── PSBT + broadcast       →  same backend
   └── Lightning              →  LND REST
                                    │
                    bitcoind   or   Neutrino (lnd.conf)
```

## Requirements

- Rust 1.85+ (for `cargo run` / build)
- `curl` (LND REST client)
- **Light:** LND only (Neutrino) + public Electrum. No bitcoind.
- **Core:** bitcoind + LND on the same network (`btc_clients` regtest, or your Core)
- Modern browser
- Light hardware: a PC or **Raspberry Pi 4/5 with ≥ 2 GB**. A Zero (512 MB) will not fit.

---

## Light profile — mainnet without a full node

Vault → Electrum (ssl://mempool.space:50002, with other public servers as fallback).  
LND → Neutrino (its own `lnd.conf`; ui_btc does not start it).

### 1. LND Neutrino

With the sibling `btc_clients` repo (official binaries, its own datadir):

```bash
cd ~/projects/btc_clients
./stop-all.sh                          # if regtest was running
./start-lnd-mainnet-neutrino.sh        # data/lnd-mainnet  log: logs/lnd-mainnet.log
```

Or by hand, using `contrib/lnd-mainnet-neutrino.conf` (LND **0.21+**, `fee.url` not `neutrino.feeurl`):

```bash
lnd --lnddir=/var/lib/lnd-mainnet --configfile=/path/to/contrib/lnd-mainnet-neutrino.conf
```

Use a **different** datadir from regtest. First run: `NON_EXISTING` → create the wallet in the UI.

Status:

```bash
lncli --network=mainnet --lnddir=~/projects/btc_clients/data/lnd-mainnet state
# or: source ~/projects/btc_clients/env.sh && lnclim state
```

### 2. ui_btc

```bash
cd ~/projects/ui_btc
./scripts/run-mainnet-light.sh 'your-secret'
```

Equivalent to:

```bash
cargo run -- --mainnet --electrum --lnd-neutrino --password 'your-secret' \
  --lnd-macaroon ~/projects/btc_clients/data/lnd-mainnet/data/chain/bitcoin/mainnet/admin.macaroon \
  --lnd-tls-cert ~/projects/btc_clients/data/lnd-mainnet/tls.cert
```

`--electrum-url ssl://electrum.blockstream.info:50002` to pick a specific server.  
`--lnd-neutrino` only **labels** the dashboard; Neutrino is enabled in `lnd.conf`.

UI: `http://127.0.0.1:38443` (or the LAN IP if `bind = 0.0.0.0`).

The macaroon appears **after** the LND wallet is created. Until then the unlocker REST endpoint still works.

---

## Core profile — regtest (dev) or your bitcoind

### Regtest with `btc_clients`

```bash
cd ~/projects/btc_clients
./start-regtest.sh          # bitcoind + LND (bitcoin.node=bitcoind)
# source ./env.sh && lncli state

cd ~/projects/ui_btc
./scripts/run-regtest.sh 'your-secret'
# or: cargo run -- --regtest --password 'your-secret'
```

If `config.toml` has `btc_clients` cookie/macaroon paths, those are used. Otherwise defaults are `~/.bitcoin/regtest` and `~/.lnd`.

### Mainnet / testnet / signet with Core

```bash
cargo run -- --mainnet --password-hash '$argon2id$...'
cargo run -- --testnet4 --password '…'
cargo run -- --signet --password '…'
```

| Flag | bitcoind RPC | cookie |
|------|--------------|--------|
| `--mainnet` | `127.0.0.1:8332` | `~/.bitcoin/.cookie` |
| `--testnet3` / `--testnet` | `:18332` | `~/.bitcoin/testnet3/.cookie` |
| `--testnet4` | `:48332` | `~/.bitcoin/testnet4/.cookie` |
| `--signet` | `:38332` | `~/.bitcoin/signet/.cookie` |
| `--regtest` | `:18443` | `~/.bitcoin/regtest/.cookie` |

Default LND REST: `https://127.0.0.1:8080`, macaroon `~/.lnd/data/chain/bitcoin/<network>/admin.macaroon`.

Light on testnet/signet: `--testnet4 --electrum` (public Electrum exists). **Not on regtest** — there is no public server.

`ui_btc --help` lists overrides (`--bitcoind-cookie`, `--lnd-macaroon`, …).

---

## Configuration

```bash
cp config.example.toml config.toml
cargo run -- hash-password 'your-secret'
# paste into auth.password_hash
```

CLI network flags override the file default. Ready-made profiles:

- `contrib/config-mainnet-light.toml` — Electrum + Neutrino LND (`btc_clients`)
- `contrib/config-regtest.toml` — bitcoind + LND from `btc_clients`
- `contrib/lnd-mainnet-neutrino.conf` — start LND without Core

## systemd (optional)

```bash
./scripts/install-systemd.sh
```

Units are **not** started or enabled. Instances:

| Unit | Port | Profile |
|------|------|---------|
| `ui_btc@mainnet-light` | 38448 | Electrum + Neutrino LND |
| `ui_btc@mainnet` | 38443 | bitcoind + LND |
| `ui_btc@testnet3` | 38444 | bitcoind |
| `ui_btc@testnet4` | 38445 | bitcoind |
| `ui_btc@signet` | 38446 | bitcoind |
| `ui_btc@regtest` | 38447 | bitcoind |

```bash
sudo systemctl start ui_btc@mainnet-light   # Neutrino LND already up
sudo systemctl start ui_btc@regtest         # regtest bitcoind+LND already up
```

If LND lives under `btc_clients` instead of `~/.lnd`, edit `macaroon_path` / `tls_cert_path` in `/etc/ui_btc/mainnet-light.toml`.

Generated bind is `127.0.0.1`. Change to `0.0.0.0` or a Tailscale IP for LAN.

ui_btc **starts even if LND/bitcoind are down**. Reload the dashboard when they come up. `systemctl restart` only if the toml changed.

## Ledger / Sparrow

1. Create a vault: paste a Sparrow descriptor (Taproot `tr(…/<0;1>/*)` is split into receive `/0/*` + change `/1/*`).
2. Sync. Build a PSBT on the vault card.
3. Sign in Sparrow / Ledger. Paste or upload. Broadcast.

Sparrow **all** = account **0**. Account 1 is another xpub → another vault. SegWit `wpkh` (BIP84) is another vault; do not mix it with Taproot.

## Security

- Do not expose the port outside LAN/Tailscale
- Argon2id password
- Cookie `HttpOnly` + `SameSite=Strict`
- Vault ≠ LND

## License

MIT (personal / household use).
