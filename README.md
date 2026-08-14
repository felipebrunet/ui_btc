# ui_btc

UI local estilo **Voyager** para un nodo doméstico: **bitcoind** + **LND** + vaults on-chain **watch-only** (PSBT / Ledger).

Un solo binario Rust sirve la API y el frontend (HTML / CSS / JS vanilla).

## Qué es / qué no es

| Sí | No |
|----|-----|
| Vaults watch-only por **descriptor** (single-sig, 2-of-2, 2-of-3) | Keys privadas en el servidor |
| Flujo **PSBT** (exportar → firmar en Ledger/Sparrow → importar → broadcast) | Electrs / Electrum server |
| Lightning doméstico vía **LND** (wallet operativa **separada**) | Mezclar fondos del vault con LND |
| LAN + **Tailscale** | Exposición a Internet pública |
| Seed LND = **aezeed** (documentado) | Tratar LND como vault familiar BIP39 |

## Arquitectura

```
[Navegador LAN/Tailscale]
        │
        ▼
[ ui_btc  (Axum + static UI) ]
   ├── Auth (sesión cookie + Argon2)
   ├── Vaults metadata (SQLite) → BDK+bitcoind (próximo)
   ├── PSBT create/finalize     → BDK + broadcast bitcoind (próximo)
   ├── Node status              → bitcoind RPC  ✓
   └── Lightning                → LND REST      ✓ (status/balances/channels/addr)
        │              │
        ▼              ▼
     bitcoind         LND (hot)
```

## Requisitos

- Rust 1.85+
- `bitcoind` y `LND` en la misma máquina (o alcanzables)
- `curl` en el PATH (cliente REST de LND en esta fase)
- Navegador moderno

## Configuración

```bash
cp config.example.toml config.toml
cargo run -- hash-password 'tu-secreto'
# pegar el hash en auth.password_hash

# editar rutas de cookie bitcoind y macaroon/tls de LND
```

## Ejecutar (caso personal / Voyager)

```bash
# Red + auth en una línea (localhost, puertos y cookies por defecto)
cargo run -- --regtest --password 'tu-secreto'

cargo run -- --testnet4 --password 'tu-secreto'
cargo run -- --mainnet --password-hash '$argon2id$...'
```

Flags de red (elige uno):

| Flag | bitcoind RPC | cookie por defecto |
|------|--------------|--------------------|
| `--mainnet` | `127.0.0.1:8332` | `~/.bitcoin/.cookie` |
| `--testnet3` / `--testnet` | `:18332` | `~/.bitcoin/testnet3/.cookie` |
| `--testnet4` | `:48332` | `~/.bitcoin/testnet4/.cookie` |
| `--signet` | `:38332` | `~/.bitcoin/signet/.cookie` |
| `--regtest` | `:18443` | `~/.bitcoin/regtest/.cookie` |

LND por defecto: REST `https://127.0.0.1:8080`, macaroon  
`~/.lnd/data/chain/bitcoin/<red>/admin.macaroon`, cert `~/.lnd/tls.cert`.

Overrides opcionales: `--bitcoind-rpc-port`, `--lnd-rest-port`, `--bitcoind-cookie`, etc.  
`ui_btc --help` lista todo.

También puedes usar `config.toml` (ver `config.example.toml`); el flag de red manda sobre el default del archivo.

```bash
# http://<host>:38443
```

## Estado del desarrollo

**Hecho:**

- Servidor Axum + auth
- UI: login, dashboard, vaults, enviar PSBT, Lightning
- bitcoind status + **broadcast**
- LND REST: getinfo, balances, channels, newaddress
- **BDK watch-only** por vault (`data/bdk/{id}.sqlite`)
  - sync bloque-a-bloque vía `bdk_bitcoind_rpc` (ideal **regtest**)
  - balance / UTXOs / tip height
  - nueva dirección receive
  - crear PSBT (base64) → firmar fuera → finalize + broadcast
  - **vista detalle**: UTXOs, historial on-chain, sync legible, QR + copiar addr
- Asistente **single-sig**: fingerprint + xpub → descriptors `tr`/`wpkh`

**Siguiente (opcional):**

- Flujo de envío embebido en la ficha del vault + preview fee
- Invoices / abrir-cerrar canales en UI
- Multisig asistido (varios xpubs)
- Acelerar sync mainnet (filtros BIP158) si algún día se usa fuera de regtest

## Ledger

No hay integración WebUSB obligatoria. Flujo soportado:

1. Generar PSBT en la UI  
2. Firmar con Ledger (Sparrow, Ledger Live compatible, etc.)  
3. Pegar/subir PSBT firmado en ui_btc → broadcast  

## Seguridad (doméstica)

- No exponer el puerto fuera de LAN/Tailscale  
- Password Argon2id en config  
- Cookie `HttpOnly` + `SameSite=Strict`  
- Vault ≠ LND en la UI y en la cabeza del operador  

## Licencia

MIT (uso personal / familiar).
