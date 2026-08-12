import { api, ApiError } from "./api.js";
import { applyI18n, setLang, t } from "./i18n.js";

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

let currentRoute = "dashboard";
let walletsCache = [];
let lastPsbtBase64 = "";
let createMode = null; // 'xpub' | 'manual' | null

function show(el, on) {
  if (!el) return;
  el.classList.toggle("hidden", !on);
}

function setError(node, err) {
  if (!node) return;
  if (!err) {
    node.hidden = true;
    node.textContent = "";
    return;
  }
  node.hidden = false;
  node.textContent = err instanceof ApiError ? err.message : String(err);
}

function setInfo(node, msg) {
  if (!node) return;
  if (!msg) {
    node.hidden = true;
    node.textContent = "";
    return;
  }
  node.hidden = false;
  node.textContent = msg;
}

function fmtStatus(obj) {
  return JSON.stringify(obj, null, 2);
}

function setCreateMode(mode) {
  createMode = mode;
  $$(".mode-btn").forEach((btn) => {
    const active = btn.dataset.mode === mode;
    btn.classList.toggle("primary", active);
    btn.classList.toggle("ghost", !active);
    btn.classList.toggle("mode-active", active);
  });
  show($("#create-xpub-panel"), mode === "xpub");
  show($("#create-wallet-panel"), mode === "manual");
  if (mode !== "manual") {
    const tgl = $("#toggle-change-desc");
    if (tgl) tgl.checked = false;
    show($("#change-desc-wrap"), false);
  }
}

async function requireAuth() {
  try {
    const me = await api.me();
    $("#user-label").textContent = me.username;
    show($("#nav"), true);
    show($("#btn-logout"), true);
    show($("#view-login"), false);
    return true;
  } catch {
    show($("#nav"), false);
    show($("#btn-logout"), false);
    $("#user-label").textContent = "";
    $$(".view").forEach((v) => show(v, false));
    show($("#view-login"), true);
    return false;
  }
}

function navigate(route) {
  currentRoute = route;
  $$(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.route === route));
  $$(".view").forEach((v) => show(v, false));
  const view = $(`#view-${route}`);
  if (view) show(view, true);
  if (route === "dashboard") loadDashboard();
  if (route === "wallets") loadWallets();
  if (route === "send") loadSendForm();
  if (route === "lightning") loadLightning();
}

async function loadDashboard() {
  $("#status-bitcoin").textContent = t("loading");
  $("#status-lnd").textContent = t("loading");
  try {
    const s = await api.nodeStatus();
    const cfg = {
      configured_network: s.configured_network,
      configured_network_name: s.configured_network_name,
      bitcoind_rpc: s.bitcoind_rpc,
      lnd_rest: s.lnd_rest,
    };
    $("#status-bitcoin").textContent = fmtStatus({ config: cfg, ...s.bitcoin });
    $("#status-lnd").textContent = fmtStatus(s.lightning);
  } catch (e) {
    $("#status-bitcoin").textContent = String(e);
    $("#status-lnd").textContent = String(e);
  }
}

function fmtSats(n) {
  if (n == null) return "—";
  return `${Number(n).toLocaleString("en-US")} sats`;
}

async function refreshNetworkBanner() {
  const el = $("#network-banner");
  if (!el) return;
  try {
    const s = await api.nodeStatus();
    const name = s.configured_network_name || s.configured_network || "?";
    const id = s.configured_network || "";
    const btc = s.bitcoind_rpc || "";
    const live = s.bitcoin?.connected
      ? `bitcoind ✓`
      : `bitcoind ✗`;
    el.innerHTML = `
      <span>${escapeHtml(t("network_badge"))}:</span>
      <span class="net-name">${escapeHtml(name)}</span>
      <span class="badge">${escapeHtml(id)}</span>
      <span class="net-meta">${escapeHtml(btc)} · ${escapeHtml(live)}</span>
      <span class="muted" style="flex-basis:100%;font-size:0.8rem">${escapeHtml(t("network_offline_hint"))}</span>
    `;
    el.classList.remove("hidden");
  } catch {
    el.classList.add("hidden");
  }
}

async function loadWallets() {
  const list = $("#wallet-list");
  list.innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  refreshNetworkBanner();
  try {
    walletsCache = await api.listWallets();
    if (!walletsCache.length) {
      list.innerHTML = `<p class="muted">${escapeHtml(t("empty_wallets"))}</p>`;
      return;
    }
    list.innerHTML = "";
    for (const w of walletsCache) {
      const card = document.createElement("article");
      card.className = "card wallet-item";
      card.innerHTML = `
        <div class="wallet-main">
          <h3>${escapeHtml(w.name)} <span class="badge">${escapeHtml(w.kind)}</span></h3>
          <div class="wallet-meta">id ${w.id}</div>
          <div class="wallet-balance">${fmtSats(w.balance_sats)}
            <span class="muted">· ${escapeHtml(t("conf"))} ${fmtSats(w.confirmed_sats)} · ${escapeHtml(t("utxos"))} ${w.utxo_count ?? "—"}</span>
          </div>
          <div class="wallet-meta">${escapeHtml(t("sync_height"))}: ${w.last_sync_height ?? "—"}
            · <span class="badge">${escapeHtml(w.network || "?")}</span>
            ${w.network_match === false ? `<span class="error"> ${escapeHtml(t("network_mismatch"))}</span>` : ""}
          </div>
          ${w.notes ? `<p class="muted">${escapeHtml(w.notes)}</p>` : ""}
          <p class="addr-out muted mono" data-addr-out="${w.id}"></p>
        </div>
        <div class="wallet-actions">
          <button type="button" class="btn primary" data-sync="${w.id}" ${w.network_match === false ? "disabled" : ""}>${escapeHtml(t("sync"))}</button>
          <button type="button" class="btn ghost" data-addr="${w.id}" ${w.network_match === false ? "disabled" : ""}>${escapeHtml(t("new_addr"))}</button>
          <button type="button" class="btn danger" data-del="${w.id}">${escapeHtml(t("delete"))}</button>
        </div>
      `;
      list.appendChild(card);
    }
    list.querySelectorAll("[data-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        if (!confirm(t("confirm_delete"))) return;
        try {
          await api.deleteWallet(btn.dataset.del);
          loadWallets();
        } catch (e) {
          alert(e.message || e);
        }
      });
    });
    list.querySelectorAll("[data-sync]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        btn.disabled = true;
        btn.textContent = t("syncing");
        try {
          await api.syncWallet(btn.dataset.sync);
          await loadWallets();
        } catch (e) {
          alert(e.message || e);
          btn.disabled = false;
          btn.textContent = t("sync");
        }
      });
    });
    list.querySelectorAll("[data-addr]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        try {
          const r = await api.newAddress(btn.dataset.addr);
          const out = list.querySelector(`[data-addr-out="${btn.dataset.addr}"]`);
          if (out) out.textContent = r.address;
        } catch (e) {
          alert(e.message || e);
        }
      });
    });
  } catch (e) {
    list.innerHTML = `<p class="error">${escapeHtml(e.message || String(e))}</p>`;
  }
}

function fillWalletSelects() {
  for (const sel of [$("#psbt-wallet-select"), $("#finalize-wallet-select")]) {
    if (!sel) continue;
    const prev = sel.value;
    sel.innerHTML = walletsCache
      .map((w) => `<option value="${w.id}">${escapeHtml(w.name)} (${w.kind})</option>`)
      .join("");
    if (prev) sel.value = prev;
  }
}

async function loadSendForm() {
  try {
    walletsCache = await api.listWallets();
  } catch {
    walletsCache = [];
  }
  fillWalletSelects();
}

function setLndSetupUi(ws) {
  const setup = $("#lnd-wallet-setup");
  const initForm = $("#form-lnd-init");
  const unlockForm = $("#form-lnd-unlock");
  const seedOnce = $("#lnd-seed-once");
  const ops = $("#lnd-ops");
  const channels = $("#lnd-channels-card");
  const hint = $("#lnd-wallet-setup-hint");

  // Keep seed panel if we're showing the one-time mnemonic.
  if (seedOnce && !seedOnce.classList.contains("hidden")) {
    show(setup, true);
    show(initForm, false);
    show(unlockForm, false);
    show(ops, false);
    show(channels, false);
    return;
  }

  const needsInit = !!ws?.needs_init || ws?.state === "NON_EXISTING";
  const needsUnlock = !!ws?.needs_unlock || ws?.state === "LOCKED";
  const showSetup = needsInit || needsUnlock;

  show(setup, showSetup);
  show(initForm, needsInit);
  show(unlockForm, needsUnlock);
  show(ops, !showSetup);
  show(channels, !showSetup);
  if (hint) {
    hint.textContent = needsInit
      ? t("ln_init_hint")
      : needsUnlock
        ? t("ln_unlock_hint")
        : "";
  }
}

async function loadLightning() {
  $("#ln-status").textContent = t("loading");
  $("#ln-balances").textContent = t("loading");
  $("#ln-channels").textContent = t("loading");
  try {
    const ws = await api.lnWalletState().catch((e) => ({
      state: "UNKNOWN",
      error: e.message || String(e),
    }));
    setLndSetupUi(ws);

    if (ws.needs_init || ws.needs_unlock || ws.state === "NON_EXISTING" || ws.state === "LOCKED") {
      $("#ln-status").textContent = fmtStatus(ws);
      $("#ln-balances").textContent = "—";
      $("#ln-channels").textContent = "—";
      return;
    }

    const [st, bal, ch] = await Promise.all([
      api.lnStatus(),
      api.lnBalances(),
      api.lnChannels().catch((e) => ({ error: e.message })),
    ]);
    // If status reports init/unlock, show setup even if /wallet raced.
    if (st.needs_init || st.needs_unlock) {
      setLndSetupUi({
        needs_init: st.needs_init,
        needs_unlock: st.needs_unlock,
        state: st.wallet_state || ws.state,
      });
      $("#ln-status").textContent = fmtStatus(st);
      return;
    }
    setLndSetupUi({ needs_init: false, needs_unlock: false, state: st.wallet_state || ws.state });
    $("#ln-status").textContent = fmtStatus(st);
    $("#ln-balances").textContent = fmtStatus(bal);
    $("#ln-channels").textContent = fmtStatus(ch);
  } catch (e) {
    $("#ln-status").textContent = String(e);
  }
}

function escapeHtml(s) {
  return String(s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function bindUi() {
  $$(".nav-btn").forEach((btn) => {
    btn.addEventListener("click", () => navigate(btn.dataset.route));
  });

  $$(".lang-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      setLang(btn.dataset.lang);
      // Re-render dynamic lists if visible
      if (currentRoute === "wallets" && !$("#view-wallets").classList.contains("hidden")) {
        loadWallets();
      }
    });
  });

  $("#form-login").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#login-error"), null);
    try {
      await api.login(fd.get("username"), fd.get("password"));
      if (await requireAuth()) navigate("dashboard");
    } catch (e) {
      setError($("#login-error"), e.status === 401 ? t("login_error") : e);
    }
  });

  $("#btn-logout").addEventListener("click", async () => {
    try {
      await api.logout();
    } catch {
      /* ignore */
    }
    await requireAuth();
  });

  $("#btn-show-create-xpub").addEventListener("click", () => {
    setCreateMode(createMode === "xpub" ? null : "xpub");
  });
  $("#btn-show-create-wallet").addEventListener("click", () => {
    setCreateMode(createMode === "manual" ? null : "manual");
  });
  $("#btn-cancel-create-xpub").addEventListener("click", () => setCreateMode(null));
  $("#btn-cancel-create-wallet").addEventListener("click", () => setCreateMode(null));

  $("#toggle-change-desc")?.addEventListener("change", (ev) => {
    show($("#change-desc-wrap"), ev.target.checked);
  });

  $("#form-create-xpub").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#create-xpub-error"), null);
    const body = {
      name: fd.get("name"),
      script_type: fd.get("script_type"),
      fingerprint: fd.get("fingerprint"),
      account_path: null, // server derives from config network + script
      xpub: fd.get("xpub"),
      notes: fd.get("notes") || null,
    };
    try {
      await api.createWalletFromXpub(body);
      ev.target.reset();
      setCreateMode(null);
      loadWallets();
    } catch (e) {
      setError($("#create-xpub-error"), e);
    }
  });

  $("#form-create-wallet").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#create-wallet-error"), null);
    const showChange = $("#toggle-change-desc")?.checked;
    const body = {
      name: fd.get("name"),
      kind: fd.get("kind"),
      descriptor: fd.get("descriptor"),
      change_descriptor: showChange ? fd.get("change_descriptor") || null : null,
      notes: fd.get("notes") || null,
    };
    try {
      await api.createWallet(body);
      ev.target.reset();
      setCreateMode(null);
      loadWallets();
    } catch (e) {
      setError($("#create-wallet-error"), e);
    }
  });

  $("#form-create-psbt").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#create-psbt-error"), null);
    setInfo($("#create-psbt-info"), null);
    const id = fd.get("wallet_id");
    const fee = fd.get("fee_rate_sat_vb");
    const body = {
      address: fd.get("address"),
      amount_sats: Number(fd.get("amount_sats")),
      fee_rate_sat_vb: fee ? Number(fee) : null,
    };
    try {
      const res = await api.createPsbt(id, body);
      lastPsbtBase64 = res.psbt_base64 || "";
      $("#psbt-out").value = lastPsbtBase64;
      $("#btn-download-psbt").disabled = !lastPsbtBase64;
      setInfo($("#create-psbt-info"), res.summary || t("psbt_ready"));
    } catch (e) {
      setError($("#create-psbt-error"), e);
    }
  });

  $("#btn-download-psbt").addEventListener("click", () => {
    if (!lastPsbtBase64) return;
    const blob = new Blob([lastPsbtBase64], { type: "text/plain" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = "ui_btc-unsigned.psbt";
    a.click();
    URL.revokeObjectURL(a.href);
  });

  $("#form-finalize-psbt").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#finalize-psbt-error"), null);
    setInfo($("#finalize-psbt-info"), null);
    const id = fd.get("wallet_id");
    const body = {
      psbt_base64: fd.get("psbt_base64"),
      broadcast: fd.get("broadcast") === "on",
    };
    try {
      const res = await api.finalizePsbt(id, body);
      setInfo(
        $("#finalize-psbt-info"),
        res.txid ? `txid: ${res.txid}` : res.message || "OK",
      );
    } catch (e) {
      setError($("#finalize-psbt-error"), e);
    }
  });

  $("#btn-refresh-ln").addEventListener("click", loadLightning);
  $("#btn-lnd-address").addEventListener("click", async () => {
    try {
      const r = await api.lnAddress();
      if (r.error) {
        $("#lnd-address-out").textContent = r.error;
      } else {
        $("#lnd-address-out").textContent = r.address || JSON.stringify(r);
      }
    } catch (e) {
      $("#lnd-address-out").textContent = e.message || String(e);
    }
  });

  $("#form-lnd-init")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const password = String(fd.get("password") || "");
    const password2 = String(fd.get("password2") || "");
    setError($("#lnd-init-error"), null);
    if (password !== password2) {
      setError($("#lnd-init-error"), t("ln_password_mismatch"));
      return;
    }
    const rawMn = String(fd.get("mnemonic") || "").trim();
    const mnemonic = rawMn
      ? rawMn.split(/\s+/).filter(Boolean)
      : null;
    const aezeed = String(fd.get("aezeed_passphrase") || "").trim();
    const btn = ev.target.querySelector('button[type="submit"]');
    if (btn) btn.disabled = true;
    try {
      const res = await api.lnWalletInit({
        password,
        mnemonic,
        aezeed_passphrase: aezeed || null,
      });
      if (!res.ok) {
        setError($("#lnd-init-error"), res.error || "init failed");
        return;
      }
      if (res.mnemonic && res.mnemonic.length) {
        show($("#form-lnd-init"), false);
        show($("#form-lnd-unlock"), false);
        show($("#lnd-seed-once"), true);
        show($("#lnd-wallet-setup"), true);
        show($("#lnd-ops"), false);
        show($("#lnd-channels-card"), false);
        $("#lnd-seed-words").textContent = res.mnemonic.join(" ");
      } else {
        loadLightning();
      }
    } catch (e) {
      setError($("#lnd-init-error"), e);
    } finally {
      if (btn) btn.disabled = false;
    }
  });

  $("#form-lnd-unlock")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#lnd-unlock-error"), null);
    const btn = ev.target.querySelector('button[type="submit"]');
    if (btn) btn.disabled = true;
    try {
      const res = await api.lnWalletUnlock({ password: String(fd.get("password") || "") });
      if (!res.ok) {
        setError($("#lnd-unlock-error"), res.error || "unlock failed");
        return;
      }
      ev.target.reset();
      loadLightning();
    } catch (e) {
      setError($("#lnd-unlock-error"), e);
    } finally {
      if (btn) btn.disabled = false;
    }
  });

  $("#btn-lnd-seed-done")?.addEventListener("click", () => {
    $("#lnd-seed-words").textContent = "";
    show($("#lnd-seed-once"), false);
    loadLightning();
  });
}

async function boot() {
  applyI18n();
  // Ensure mode buttons start as ghost (neither form open)
  setCreateMode(null);
  bindUi();
  if (await requireAuth()) {
    navigate(currentRoute);
  }
}

boot();
