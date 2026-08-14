# ui_btc — product backlog

Household product roadmap (Voyager-style). Not a date contract: prioritize value and do not mix the **cold vault** with **hot LND**.

Last update: 2026-08-14 (light mainnet: Electrum + Neutrino; two-profile docs/scripts).

**Resume here:** Phase **1.5** / **5** (multisig assistant), LND auto-unlock, or Kyoto on the vault (privacy V2).

---

## Product principle (do not break)

| World | Role | Seed on the server |
|-------|------|--------------------|
| **Vaults** | Cold / family reserve (watch-only + external signing) | **No** — xpub / descriptor only |
| **LND** | Hot working capital (on-chain + Lightning) | **Yes** — aezeed inside LND |

The UI must keep this obvious: “this is the vault” vs “this is LND”.

**Do not do soon**

- Put the vault seed on the server
- One wallet that mixes vault and LND
- Mandatory Ledger WebUSB (Sparrow / Electrum already sign)
- Advanced LN (Loop, submarine swaps, fancy dual-funding) before simple invoice/pay

---

## Current status (done)

### Infra / app

- [x] Axum server + auth (cookie, Argon2)
- [x] UI: login, dashboard, vaults, Lightning (dark / light theme, ES/EN)
- [x] `config.toml` + network flags (`--regtest`, etc.)
- [x] bitcoind status + raw tx broadcast
- [x] Dashboard: network, IP/ports, health; “what to do now” (light)
- [x] `scripts/install-systemd.sh` (one unit per network; does not start them)
- [x] Two documented profiles: **Core/regtest** (bitcoind) and **Light** (Electrum + Neutrino)

### Vaults (BDK watch-only)

- [x] Create single-sig vault (fingerprint + xpub → `tr` / `wpkh`)
- [x] Create vault from a manual descriptor
- [x] Block-by-block sync via `bdk_bitcoind_rpc` (fine for regtest)
- [x] Sync / broadcast via **Electrum** (`--electrum` / `[chain] source = "electrum"`)
- [x] Balance / UTXOs (API summary) / tip height
- [x] New receive address
- [x] Create PSBT (base64) → sign off-node → finalize + broadcast
- [x] Finalize accepts **PSBT base64**, **PSBT hex**, and **signed tx hex** (Electrum)
- [x] Per-vault detail (UTXOs, history, human sync, receive QR)
  - API: `GET /wallets/{id}/detail`, `GET /qr?text=…`
  - UI: Open / click name → card with tables, readable sync, receive+QR
- [x] Send embedded in the card (fee/change/inputs preview, `.psbt`, copy base64, sign/broadcast states)
- [x] UTXOs / history: last 10 + “show next 10” + block column
- [x] Global “Send (PSBT)” tab removed — the flow lives on the vault card (vault→LND wizard stays under Lightning)
- [x] Finalize: upload `.psbt` / hex, friendly errors, copy txid
- [x] Light admin: rename, notes, archive, metadata export (no seeds)

### LND

- [x] REST: getinfo, balances, channels (read), newaddress
- [x] Init wallet (GenSeed + InitWallet) and unlock from the UI
- [x] Detect `NON_EXISTING` / `LOCKED` / active
- [x] On-chain send (`sendcoins`) + hot confirmation + optional limits
- [x] LND on-chain history
- [x] Vault → LND wizard (hot addr + vault PSBT + finalize)
- [x] Invoice + QR + status poll; decode + pay bolt11 (`/v2/router/send`)
- [x] Lightning history (sent + received, 10 per page)
- [x] LND on-chain history paginated (10 per page)
- [x] Channels: connect, open, pending, coop/force close, health
- [x] Human LN errors (e.g. pending channel; short pubkey)

### Verified on regtest (`btc_clients`)

- [x] Loop: Electrum vault (seed off-node) → ui_btc PSBT → Electrum sign → bitcoind broadcast
- [x] LND on-chain addr + balances after init

---

## Product priority (recommended order)

| # | Topic | Status | Why |
|---|-------|--------|-----|
| 1 | Vault detail UI | **done** (1.1) | Closes UX for what already works |
| 1b | Send from vault card + PSBT polish | **done** (1.2–1.3) | Completes the vault loop in the UI |
| 2 | LND on-chain + vault→LND wizard | **done** (no auto-unlock) | Real flow already tried by hand |
| 3 | LN: invoice + pay | **done** (3.1) | 80% of daily Lightning use |
| 4 | Channel open/close | **done** (3.2) | Serious LN; more delicate |
| 5 | Multisig xpubs | pending | “family / 2-of-3” differentiator |
| 6 | Mainnet sync / household polish | pending | When leaving regtest |

---

## Phase 1 — Polish vaults (high ROI, low risk)

Goal: the vault should feel *manageable*, not just “API + JSON”.

### 1.1 Vault detail

- [x] Per-vault detail view (not only a compact list)
- [x] Readable UTXO list (txid:vout, amount, confirmations)
- [x] On-chain transaction history (from BDK)
- [x] Sync height / “in sync with the chain” in human language
- [x] Copy address in one click
- [x] Receive QR

### 1.2 Send from the vault

- [x] Send flow on the vault card (in addition to the old global “Send” panel)
- [x] Preview: amount, estimated fee, change, total inputs
- [x] Download `.psbt` and copy base64 (on the card; global download already existed)
- [x] Clear states: “waiting for signature” / “signed but not finalized” / “broadcast OK + txid”

### 1.3 Improve PSBT / finalize

- [x] Upload `.psbt` file (in addition to paste)
- [x] Friendlier errors (invalid format, spent inputs, wrong network)
- [x] Link or copy of the txid after broadcast (global and/or card)

### 1.4 Light vault admin

- [x] Rename vault
- [x] Edit notes
- [x] Archive (hide without deleting metadata / descriptor)
- [x] Export vault metadata (descriptor + labels; **no** seeds)

### 1.5 Assisted multisig (may overlap phase 5)

- [ ] 2-of-2 / 2-of-3 wizard with several xpubs + paths
- [ ] kind vs descriptor validation already partly covered; guided UI

---

## Phase 2 — LND on-chain (usable petty cash)

Goal: operate LND on-chain without CLI, before touching channels.

- [x] On-chain send from LND (`sendcoins`) with a strong confirmation
- [x] Optional limits (max sat per tx / per day) — `lnd.max_send_sats` / `max_daily_sats`
- [x] LND on-chain history (recent txs)
- [x] Reasonable fee rate sat/vB (regtest + mainnet)
- [ ] Auto-unlock on ui_btc start (**optional**; password in env/keyring, never in git)
- [x] **Vault → LND wizard**: pick vault → generate LND addr → prefilled PSBT → sign off-node → broadcast
- [x] UI labels: “hot / operational” vs vault “cold / watch-only” on every send

---

## Phase 3 — Operational Lightning

Goal: everyday LN receive and pay.

### 3.1 Receive and pay (first)

- [x] Create invoice (amount, memo, expiry) + QR + copy bolt11
- [x] Invoice status (pending / paid / expired) — simple poll or stream
- [x] Decode invoice (payreq) → destination, amount, fee estimate
- [x] Pay invoice with confirmation

### 3.2 Channels and peers

- [x] Connect peer (pubkey@host)
- [x] Open channel (capacity, push, basic fee settings)
- [x] List channels with useful detail (local/remote, active, private, commit fee)
- [x] Cooperative close (and force-close warning)
- [x] Human LN health: graph sync, inactive channels, pending open/close

### 3.3 Later (not a priority)

- [ ] Keysend / AMP (if used in household practice)
- [ ] Loop / swaps / automated liquidity
- [ ] Dual funding / batch open

---

## Phase 4 — Household product and robustness

- [x] “What to do now” dashboard (LND locked, vault behind; light) + Connection card
- [x] Vault sync usable outside regtest via **Electrum** (`--electrum` / `[chain] source = "electrum"`)
- [ ] Sovereign sync (BIP158 / Kyoto) if we want to avoid the indexer
- [ ] Backup/export of all vaults (JSON of descriptors + metadata)
- [ ] Simple alerts (low LND balance, unbalanced channel)
- [ ] Hardening: login rate-limit, recommend Tailscale bind, logs for sensitive actions
- [ ] Document runbook: start `btc_clients` + ui_btc, reset LND, regtest mining

---

## Ideas / icebox (no priority)

- Optional Ledger WebUSB (does not replace Sparrow/Electrum)
- Multiple network profiles in one install (careful with data_dir)
- LAN push/Telegram notifications
- Accessibility (contrast, keyboard) beyond the existing light theme
- i18n: more languages besides ES/EN
- Automated regtest integration tests (bitcoind + LND + PSBT roundtrip)

---

## Definition of done (per item)

A backlog item is done when:

1. It works on **regtest** with local `btc_clients`
2. The UI does not confuse vault with LND (copy + flow)
3. Errors are readable (not just `os error 2` / raw LND JSON)
4. Vault seeds are not stored on the server
5. README or this file updates the checkbox if the change is user-visible

---

## Implementation notes (technical reminders)

- **Vaults:** BDK + one SQLite per vault under `data/bdk/`; signing always off-node
- **LND:** REST + curl today; unlocker without macaroon; Lightning RPC with `admin.macaroon`
- **Electrum:** often returns a signed **tx hex**, not PSBT base64 — already supported in finalize
- **Local node env:** `/home/felipe/projects/btc_clients` (own datadirs, not `~/.bitcoin` / `~/.lnd`)
- Typical regtest paths in ui_btc `config.toml`:
  - cookie: `btc_clients/data/bitcoind/regtest/.cookie`
  - macaroon: `btc_clients/data/lnd/data/chain/bitcoin/regtest/admin.macaroon`
  - tls: `btc_clients/data/lnd/tls.cert`

---

## How to use this file

- Treat each `- [ ]` as a product ticket (can be copied to GitHub issues 1:1)
- When done, mark `- [x]` and, if useful, a line under “Current status”
- Prefer vertical slices (UI + API + regtest) over “backend only”

*Paused 2026-08-14. Next: **1.5 / 5** multisig or LND auto-unlock. Channel 3.2 and LN pay verified on regtest (2 LND).*
