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
   ├── Vaults metadata (SQLite) → BDK + bitcoind  ✓
   ├── PSBT create/finalize     → BDK + broadcast  ✓
   ├── Node status              → bitcoind RPC     ✓
   └── Lightning                → LND REST         ✓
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

## systemd (opcional)

Un binario, un unit por red. El script clona (si hace falta), compila, pide **una** contraseña de UI, escribe `/etc/ui_btc/<red>.toml` con rutas estándar de bitcoind (`~/.bitcoin/…`) y LND (`~/.lnd/…`) y deja los servicios **sin arrancar ni habilitar**.

```bash
./scripts/install-systemd.sh
sudo systemctl start ui_btc@regtest   # cuando bitcoind+LND de esa red estén arriba
```

Instancias: `mainnet` `:38443`, `testnet3` `:38444`, `testnet4` `:38445`, `signet` `:38446`, `regtest` `:38447`. LND REST por defecto `:8080` en todas (un LND a la vez). Bind `127.0.0.1` (editar el toml para Tailscale/LAN).

**Qué instala** (no todo queda en `/etc/ui_btc`):

| Qué | Dónde |
|-----|--------|
| Config por red | `/etc/ui_btc/<red>.toml` |
| Unit | `/etc/systemd/system/ui_btc@.service` |
| Binario | `/usr/local/bin/ui_btc` |
| Frontend | `/usr/local/share/ui_btc/frontend` |
| Datos (SQLite, vaults BDK) | `/var/lib/ui_btc/<red>/` |
| Clone / build | `~/src/ui_btc` si el script clona |

**Dependencias del script:** `git`, `sudo`, `cargo` (Rust) y un toolchain C (`build-essential` / `gcc`) para compilar. Sin Rust, el script falla al buscar `cargo`. En runtime, Lightning usa `curl` (si falta, bitcoind sigue; LND no). El script **no** instala bitcoind ni LND.

**bitcoind / LND apagados o sin sync:** ui_btc **arranca igual**. La UI responde; el Panel muestra el endpoint y que el servicio está offline, locked o desfasado. Cuando bitcoind y LND suban, recargue el Panel: **no hace falta reiniciar** ui_btc. Solo hace falta `systemctl restart ui_btc@…` si cambia el toml (red, puertos, cookie, macaroon).

## Estado del desarrollo

**Hecho:**

- Servidor Axum + auth; ES/EN; tema oscuro / claro
- Panel: red, bind, RPC/REST, salud bitcoind/LND, “qué hacer ahora”
- Vaults watch-only (BDK): xpub o descriptor, sync, receive+QR, UTXOs/historial (10 + página, columna de bloque)
- Envío **en la ficha** (PSBT preview, descargar/copiar, subir `.psbt`/hex, finalize + txid). Sin pestaña global “Enviar”
- Admin de vault: renombrar, notas, archivar, export metadatos (sin seeds)
- LND: init/unlock, on-chain send + historial, wizard vault→LND
- Lightning: invoice + QR + poll, decode/pay (`/v2/router/send`), historial in/out
- Canales: conectar peer, abrir, pending, close / force-close, salud
- `scripts/install-systemd.sh` (units por red, no se arrancan solos)

**Siguiente (opcional):**

- Multisig asistido (varios xpubs)
- Auto-unlock LND (password en env/keyring, nunca en git)
- Acelerar sync mainnet (filtros BIP158) si se usa fuera de regtest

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
