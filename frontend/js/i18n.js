/** Neutral Spanish + English. Preference in localStorage `ui_btc_lang`. */

const STRINGS = {
  es: {
    nav_dashboard: "Panel",
    nav_wallets: "Vaults",
    nav_send: "Enviar (PSBT)",
    nav_lightning: "Lightning",
    logout: "Salir",
    login_title: "Entrar",
    login_hint: "Solo LAN / Tailscale. Las claves privadas nunca entran al nodo.",
    username: "Usuario",
    password: "Contraseña",
    login_submit: "Iniciar sesión",
    login_error: "Usuario o contraseña incorrectos",
    loading: "Cargando…",
    dashboard_title: "Panel",
    lnd_badge: "hot / operativa",
    dash_hint:
      "Los vaults (watch-only + hardware) y la wallet de LND son mundos separados. Capital de trabajo en LND; reserva en vaults con hardware.",
    wallets_title: "Vaults on-chain",
    btn_singlesig: "Single-sig (xpub)",
    btn_manual: "Descriptor manual",
    wallets_intro:
      "Solo observación (watch-only). Sincroniza con bitcoind. Firma el PSBT fuera del nodo (Ledger u otra app).",
    network_badge: "Red de este ui_btc",
    network_offline_hint: "Configurada aunque bitcoind/LND estén apagados. Define el path BIP del vault.",
    network_mismatch: "otra red — no usable aquí",
    empty_wallets:
      "No hay vaults. Use Single-sig (xpub) o descriptor manual.",
    xpub_title: "Nuevo vault single-sig",
    xpub_hint:
      "Solo fingerprint + xpub de cuenta. El path se elige según la red de config.toml (main → coin 0; test/signet/regtest → coin 1) y el tipo de script.",
    name: "Nombre",
    script: "Script",
    script_tr: "Taproot tr (BIP86) — recomendado",
    script_wpkh: "SegWit v0 wpkh (BIP84)",
    fingerprint: "Fingerprint (8 hex)",
    xpub: "xpub / tpub (también zpub/vpub)",
    notes_optional: "Notas (opcional)",
    create_vault: "Crear vault",
    cancel: "Cancelar",
    manual_title: "Nuevo vault (descriptor)",
    manual_hint:
      "Una sola línea de descriptor de recepción es suficiente. El de cambio (…/1/*) se deduce automáticamente si el receive usa …/0/*.",
    kind: "Tipo",
    kind_single: "Single-sig",
    kind_22: "Multisig 2-of-2",
    kind_23: "Multisig 2-of-3",
    descriptor: "Descriptor de recepción",
    advanced_change: "Mostrar descriptor de cambio (avanzado)",
    change_desc: "Descriptor de cambio (opcional)",
    save: "Guardar",
    sync: "Sync",
    syncing: "Sync…",
    new_addr: "Nueva addr",
    delete: "Eliminar",
    confirm_delete: "¿Eliminar este vault de ui_btc? (no borra monedas en cadena)",
    send_title: "Enviar (PSBT + Ledger)",
    send_intro:
      "1) Genere el PSBT en el nodo → 2) Fírmelo con Ledger u otra app → 3) Pegue el PSBT firmado → broadcast.",
    create_psbt: "Crear PSBT",
    vault: "Vault",
    dest_addr: "Dirección destino",
    amount_sats: "Monto (sats)",
    fee_rate: "Fee rate (sat/vB, opcional)",
    generate_psbt: "Generar PSBT",
    psbt_out: "PSBT base64 (copiar / guardar .psbt)",
    download_psbt: "Descargar .psbt",
    finalize_title: "Finalizar + broadcast",
    signed_psbt: "PSBT firmado o tx hex",
    signed_psbt_ph: "PSBT base64 (cHNidP…) o tx firmada en hex (Electrum)…",
    signed_psbt_hint:
      "Acepta PSBT base64 (cHNidP…) o la transacción firmada en hex que exporta Electrum tras firmar.",
    broadcast_check: "Broadcast vía bitcoind",
    finalize: "Finalizar",
    psbt_ready: "PSBT listo",
    ln_title: "Lightning (LND)",
    ln_hint:
      "Wallet operativa del nodo (seed aezeed, caliente). No es el vault de hardware. Deposite desde un vault con PSBT hacia una dirección on-chain de LND.",
    ln_wallet_setup: "Wallet LND",
    ln_init_hint:
      "LND no tiene wallet todavía (NON_EXISTING). Cree una aquí: genera seed aezeed y admin.macaroon.",
    ln_unlock_hint:
      "La wallet LND está bloqueada (LOCKED). Desbloquee con la contraseña de la wallet.",
    ln_wallet_password: "Contraseña de la wallet LND (≥ 8)",
    ln_wallet_password2: "Repetir contraseña",
    ln_aezeed_passphrase: "Passphrase aezeed (opcional)",
    ln_recover_seed: "Recuperar con seed (24 palabras)",
    ln_mnemonic: "Mnemonic aezeed",
    ln_mnemonic_ph: "palabra1 palabra2 … (solo si recuperas)",
    ln_init_submit: "Crear wallet LND",
    ln_unlock_submit: "Desbloquear LND",
    ln_seed_warn: "Guarde este seed ahora. No se volverá a mostrar.",
    ln_seed_done: "Ya lo guardé — continuar",
    ln_password_mismatch: "Las contraseñas no coinciden",
    ln_init_ok: "Wallet LND creada",
    ln_unlock_ok: "LND desbloqueado",
    status: "Estado",
    refresh: "Actualizar",
    ln_balances: "Balances LND",
    ln_new_addr: "Nueva addr on-chain LND",
    channels: "Canales",
    footer: "ui_btc · bitcoind + LND · sin Electrs · PSBT para Ledger",
    conf: "conf",
    utxos: "utxos",
    sync_height: "altura sync",
    lang_es: "ES",
    lang_en: "EN",
  },
  en: {
    nav_dashboard: "Dashboard",
    nav_wallets: "Vaults",
    nav_send: "Send (PSBT)",
    nav_lightning: "Lightning",
    logout: "Log out",
    login_title: "Sign in",
    login_hint: "LAN / Tailscale only. Private keys never enter the node.",
    username: "Username",
    password: "Password",
    login_submit: "Sign in",
    login_error: "Invalid username or password",
    loading: "Loading…",
    dashboard_title: "Dashboard",
    lnd_badge: "hot / operational",
    dash_hint:
      "Vaults (watch-only + hardware) and the LND wallet are separate. Working capital in LND; savings in hardware vaults.",
    wallets_title: "On-chain vaults",
    btn_singlesig: "Single-sig (xpub)",
    btn_manual: "Manual descriptor",
    wallets_intro:
      "Watch-only. Sync against bitcoind. Sign the PSBT off-node (Ledger or another app).",
    network_badge: "Network for this ui_btc",
    network_offline_hint: "Configured even if bitcoind/LND are down. Sets vault BIP path.",
    network_mismatch: "wrong network — not usable here",
    empty_wallets: "No vaults yet. Use Single-sig (xpub) or manual descriptor.",
    xpub_title: "New single-sig vault",
    xpub_hint:
      "Fingerprint + account xpub only. Derivation path follows config.toml network (main → coin 0; test/signet/regtest → coin 1) and script type.",
    name: "Name",
    script: "Script",
    script_tr: "Taproot tr (BIP86) — recommended",
    script_wpkh: "SegWit v0 wpkh (BIP84)",
    fingerprint: "Fingerprint (8 hex)",
    xpub: "xpub / tpub (zpub/vpub also OK)",
    notes_optional: "Notes (optional)",
    create_vault: "Create vault",
    cancel: "Cancel",
    manual_title: "New vault (descriptor)",
    manual_hint:
      "A single receive descriptor line is enough. Change (…/1/*) is derived automatically when receive uses …/0/*.",
    kind: "Type",
    kind_single: "Single-sig",
    kind_22: "Multisig 2-of-2",
    kind_23: "Multisig 2-of-3",
    descriptor: "Receive descriptor",
    advanced_change: "Show change descriptor (advanced)",
    change_desc: "Change descriptor (optional)",
    save: "Save",
    sync: "Sync",
    syncing: "Sync…",
    new_addr: "New addr",
    delete: "Delete",
    confirm_delete: "Delete this vault from ui_btc? (does not remove coins on-chain)",
    send_title: "Send (PSBT + Ledger)",
    send_intro:
      "1) Build PSBT on the node → 2) Sign with Ledger or another app → 3) Paste signed PSBT → broadcast.",
    create_psbt: "Create PSBT",
    vault: "Vault",
    dest_addr: "Destination address",
    amount_sats: "Amount (sats)",
    fee_rate: "Fee rate (sat/vB, optional)",
    generate_psbt: "Generate PSBT",
    psbt_out: "PSBT base64 (copy / save .psbt)",
    download_psbt: "Download .psbt",
    finalize_title: "Finalize + broadcast",
    signed_psbt: "Signed PSBT or raw tx hex",
    signed_psbt_ph: "PSBT base64 (cHNidP…) or signed tx hex (Electrum)…",
    signed_psbt_hint:
      "Accepts PSBT base64 (cHNidP…) or the signed transaction hex Electrum exports after signing.",
    broadcast_check: "Broadcast via bitcoind",
    finalize: "Finalize",
    psbt_ready: "PSBT ready",
    ln_title: "Lightning (LND)",
    ln_hint:
      "Node operational wallet (aezeed seed, hot). Not the hardware vault. Deposit from a vault via PSBT to an LND on-chain address.",
    ln_wallet_setup: "LND wallet",
    ln_init_hint:
      "LND has no wallet yet (NON_EXISTING). Create one here: generates an aezeed seed and admin.macaroon.",
    ln_unlock_hint:
      "LND wallet is locked (LOCKED). Unlock with the wallet password.",
    ln_wallet_password: "LND wallet password (≥ 8)",
    ln_wallet_password2: "Confirm password",
    ln_aezeed_passphrase: "Aezeed passphrase (optional)",
    ln_recover_seed: "Recover from seed (24 words)",
    ln_mnemonic: "Aezeed mnemonic",
    ln_mnemonic_ph: "word1 word2 … (recovery only)",
    ln_init_submit: "Create LND wallet",
    ln_unlock_submit: "Unlock LND",
    ln_seed_warn: "Save this seed now. It will not be shown again.",
    ln_seed_done: "I saved it — continue",
    ln_password_mismatch: "Passwords do not match",
    ln_init_ok: "LND wallet created",
    ln_unlock_ok: "LND unlocked",
    status: "Status",
    refresh: "Refresh",
    ln_balances: "LND balances",
    ln_new_addr: "New LND on-chain addr",
    channels: "Channels",
    footer: "ui_btc · bitcoind + LND · no Electrs · PSBT for Ledger",
    conf: "conf",
    utxos: "utxos",
    sync_height: "sync height",
    lang_es: "ES",
    lang_en: "EN",
  },
};

let lang = localStorage.getItem("ui_btc_lang") || "es";
if (lang !== "es" && lang !== "en") lang = "es";

export function getLang() {
  return lang;
}

export function t(key) {
  return STRINGS[lang][key] ?? STRINGS.en[key] ?? key;
}

export function setLang(next) {
  lang = next === "en" ? "en" : "es";
  localStorage.setItem("ui_btc_lang", lang);
  document.documentElement.lang = lang === "en" ? "en" : "es";
  applyI18n();
}

/** Apply data-i18n / data-i18n-placeholder / data-i18n-title on the document. */
export function applyI18n() {
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (key) el.textContent = t(key);
  });
  document.querySelectorAll("[data-i18n-html]").forEach((el) => {
    const key = el.getAttribute("data-i18n-html");
    if (key) el.innerHTML = t(key);
  });
  document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
    const key = el.getAttribute("data-i18n-placeholder");
    if (key) el.setAttribute("placeholder", t(key));
  });
  document.querySelectorAll(".lang-btn").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.lang === lang);
  });
}
