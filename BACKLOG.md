# ui_btc — product backlog

Roadmap de producto doméstico (estilo Voyager). No es un contrato de fechas: prioriza valor y no mezclar **vault frío** con **LND caliente**.

Última actualización: 2026-08-14 (Fases **1.1–1.4**, **2**, **3.1–3.2**; tema claro; historial LN; Panel de conexión; systemd).

**Retomar aquí:** Fase **1.5** / **5** (asistente multisig) o auto-unlock LND (opcional).

---

## Principio de producto (no romper)

| Mundo | Rol | Seed en el servidor |
|-------|-----|---------------------|
| **Vaults** | Reserva fría / familiar (watch-only + firma externa) | **No** — solo xpub / descriptor |
| **LND** | Capital de trabajo caliente (on-chain + Lightning) | **Sí** — aezeed dentro de LND |

La UI debe seguir haciéndolo obvio: “esto es vault” vs “esto es LND”.

**No hacer pronto**

- Meter el seed del vault en el servidor
- Una sola wallet que mezcle vault y LND
- WebUSB Ledger obligatorio (Sparrow / Electrum ya firman)
- LN avanzado (Loop, submarine swaps, dual-funding fancy) antes de invoice/pay simples

---

## Estado actual (hecho)

### Infra / app

- [x] Servidor Axum + auth (cookie, Argon2)
- [x] UI: login, dashboard, vaults, Lightning (tema oscuro / claro, ES/EN)
- [x] `config.toml` + flags de red (`--regtest`, etc.)
- [x] bitcoind status + broadcast raw tx
- [x] Panel: red, IP/puertos, salud; “qué hacer ahora” (ligero)
- [x] `scripts/install-systemd.sh` (un unit por red; no arranca solo)

### Vaults (BDK watch-only)

- [x] Crear vault single-sig (fingerprint + xpub → `tr` / `wpkh`)
- [x] Crear vault por descriptor manual
- [x] Sync bloque-a-bloque vía `bdk_bitcoind_rpc` (ideal regtest)
- [x] Balance / UTXOs (API summary) / tip height
- [x] Nueva dirección receive
- [x] Crear PSBT (base64) → firmar fuera → finalize + broadcast
- [x] Finalize acepta **PSBT base64**, **PSBT hex** y **tx firmada hex** (Electrum)
- [x] Vista de detalle por vault (UTXOs, historial, sync humano, QR receive)
  - API: `GET /wallets/{id}/detail`, `GET /qr?text=…`
  - UI: botón Abrir / click en nombre → ficha con tablas, sync legible, receive+QR
- [x] Envío embebido en la ficha (preview fee/change/inputs, `.psbt`, copiar base64, estados de firma/broadcast)
- [x] UTXOs / historial: últimas 10 + “mostrar siguientes 10” + columna de bloque
- [x] Pestaña global “Enviar (PSBT)” retirada — el flujo vive solo en la ficha del vault (el wizard vault→LND sigue en Lightning)
- [x] Finalize: subir archivo `.psbt` / hex, errores amables, copia de txid
- [x] Admin ligera: renombrar, notas, archivar, export de metadatos (sin seeds)

### LND

- [x] REST: getinfo, balances, channels (lectura), newaddress
- [x] Init wallet (GenSeed + InitWallet) y unlock desde la UI
- [x] Detección de estado `NON_EXISTING` / `LOCKED` / activo
- [x] Enviar on-chain (`sendcoins`) + confirmación hot + límites opcionales
- [x] Historial on-chain LND
- [x] Wizard vault → LND (addr caliente + PSBT del vault + finalize)
- [x] Invoice + QR + poll de estado; decode + pagar bolt11 (`/v2/router/send`)
- [x] Historial Lightning (enviados + recibidos, 10 por página)
- [x] Historial on-chain LND paginado (10 por página)
- [x] Canales: connect, open, pending, coop/force close, salud
- [x] Errores LN en lenguaje humano (p. ej. canal pendiente; pubkey corto)

### Verificado en regtest (btc_clients)

- [x] Loop: vault Electrum (seed fuera) → PSBT ui_btc → firma Electrum → broadcast bitcoind
- [x] Addr on-chain LND + balances tras init

---

## Prioridad de producto (orden recomendado)

| # | Tema | Estado | Por qué |
|---|------|--------|---------|
| 1 | UI detalle vault | **hecho** (1.1) | Cierra la UX de lo que ya funciona |
| 1b | Enviar desde ficha vault + polish PSBT | **hecho** (1.2–1.3) | Completa el loop vault en UI |
| 2 | LND on-chain + wizard vault→LND | **hecho** (sin auto-unlock) | Flujo real ya probado a mano |
| 3 | LN: invoice + pay | **hecho** (3.1) | 80 % del uso Lightning diario |
| 4 | Canales open/close | **hecho** (3.2) | LN serio; más delicado |
| 5 | Multisig xpubs | pendiente | Diferenciador “familia / 2-of-3” |
| 6 | Mainnet sync / polish doméstico | pendiente | Cuando se salga de regtest |

---

## Fase 1 — Pulir vaults (alto ROI, bajo riesgo)

Objetivo: que el vault se sienta *administrable*, no solo “API + JSON”.

### 1.1 Detalle de vault

- [x] Vista de detalle por vault (no solo lista compacta)
- [x] Lista de UTXOs legible (txid:vout, amount, confirmaciones)
- [x] Historial de transacciones on-chain (desde BDK)
- [x] Altura de sync / “al día con bitcoind” en lenguaje humano
- [x] Copiar address con un click
- [x] QR de recepción

### 1.2 Enviar desde el vault

- [x] Flujo de envío en la ficha del vault (además del panel global “Enviar”)
- [x] Preview: monto, fee estimada, change, total inputs
- [x] Descargar `.psbt` y copiar base64 (en ficha; descarga global ya existe)
- [x] Estados claros: “esperando firma” / “firmado pero no finalizado” / “broadcast OK + txid”

### 1.3 Mejorar PSBT / finalize

- [x] Subir archivo `.psbt` (además de pegar)
- [x] Mensajes de error más amables (formato inválido, inputs gastados, red incorrecta)
- [x] Link o copia del txid tras broadcast (global y/o ficha)

### 1.4 Administración ligera de vaults

- [x] Renombrar vault
- [x] Editar notas
- [x] Archivar (ocultar sin borrar metadatos / descriptor)
- [x] Export de metadatos del vault (descriptor + labels; **sin** seeds)

### 1.5 Multisig asistido (puede solaparse con fase 5)

- [ ] Asistente 2-of-2 / 2-of-3 con varios xpubs + paths
- [ ] Validación de kind vs descriptor ya parcialmente cubierta; UI guiada

---

## Fase 2 — LND on-chain (caja chica usable)

Objetivo: operar LND on-chain sin CLI, sin meterse aún en canales.

- [x] Enviar on-chain desde LND (`sendcoins`) con confirmación fuerte
- [x] Límites opcionales (max sat por tx / por día) — `lnd.max_send_sats` / `max_daily_sats` en config
- [x] Historial on-chain LND (txs recientes)
- [x] Fee rate sat/vB razonable (regtest + mainnet)
- [ ] Auto-unlock al arrancar ui_btc (**opcional**; password en env/keyring, nunca en git)
- [x] **Wizard vault → LND**: elegir vault → generar addr LND → PSBT pre-rellenado → firmar fuera → broadcast
- [x] Etiquetas en UI: “hot / operativa” vs vault “cold / watch-only” en cada acción de envío

---

## Fase 3 — Lightning operativo

Objetivo: cobros y pagos LN cotidianos.

### 3.1 Cobrar y pagar (primero)

- [x] Crear invoice (monto, memo, expiry) + QR + copiar bolt11
- [x] Estado de invoice (pendiente / pagada / expirada) — poll o stream simple
- [x] Decode invoice (payreq) → mostrar destino, monto, fee estimate
- [x] Pagar invoice con confirmación

### 3.2 Canales y peers

- [x] Conectar peer (pubkey@host)
- [x] Abrir canal (capacity, push, fee settings básicos)
- [x] Listar canales con detalle útil (local/remote, active, private, commit fee)
- [x] Cerrar canal cooperativo (y aviso de force-close)
- [x] Salud LN en lenguaje humano: graph sync, canales inactivos, pending open/close

### 3.3 Más adelante (no prioritario)

- [ ] Keysend / AMP (si se usa en la práctica doméstica)
- [ ] Loop / swaps / liquidez automatizada
- [ ] Dual funding / batch open

---

## Fase 4 — Producto doméstico y robustez

- [x] Dashboard “qué hacer ahora” (LND locked, vault desfasado; ligero) + tarjeta Conexión
- [ ] Sync vault usable fuera de regtest (filtros BIP158 / acelerar mainnet)
- [ ] Backup/export de todos los vaults (JSON de descriptors + metadata)
- [ ] Alertas simples (balance LND bajo, canal desbalanceado)
- [ ] Hardening: rate-limit login, bind recomendado a Tailscale, logs de acciones sensibles
- [ ] Documentar runbook: arranque `btc_clients` + ui_btc, reset LND, regtest mining

---

## Ideas / icebox (sin prioridad)

- Integración WebUSB Ledger opcional (no reemplaza Sparrow/Electrum)
- Múltiples perfiles de red en la misma instalación (cuidado con data_dir)
- Notificaciones push/Telegram en LAN
- Accesibilidad (contraste, teclado) más allá del tema claro ya hecho
- i18n: más idiomas además de ES/EN
- Tests de integración regtest automatizados (bitcoind + LND + PSBT roundtrip)

---

## Definition of done (por ítem)

Un ítem del backlog se considera hecho cuando:

1. Funciona en **regtest** con `btc_clients` local
2. La UI no confunde vault con LND (copy + flujo)
3. Errores legibles (no solo `os error 2` / JSON crudo de LND)
4. No se almacenan seeds de vault en el servidor
5. README o este archivo actualiza el check si el cambio es visible de producto

---

## Notas de implementación (recordatorios técnicos)

- **Vaults:** BDK + SQLite por vault en `data/bdk/`; firma siempre fuera del nodo
- **LND:** REST + curl hoy; unlocker sin macaroon; Lightning RPC con `admin.macaroon`
- **Electrum:** suele devolver **tx hex** firmada, no PSBT base64 — ya soportado en finalize
- **Entorno local de nodos:** `/home/felipe/projects/btc_clients` (datadirs propios, no `~/.bitcoin` / `~/.lnd`)
- Paths típicos regtest en `config.toml` de ui_btc:
  - cookie: `btc_clients/data/bitcoind/regtest/.cookie`
  - macaroon: `btc_clients/data/lnd/data/chain/bitcoin/regtest/admin.macaroon`
  - tls: `btc_clients/data/lnd/tls.cert`

---

## Cómo usar este archivo

- Tratar cada `- [ ]` como ticket de producto (se puede copiar a issues de GitHub 1:1)
- Al completar, marcar `- [x]` y, si aplica, una línea en “Estado actual”
- Preferir rebanadas verticales (UI + API + regtest) sobre “solo backend”

*Pausa 2026-08-14. Al volver: **1.5 / 5** multisig o auto-unlock LND. Canales 3.2 y pay LN verificados en regtest (2 LND).*
