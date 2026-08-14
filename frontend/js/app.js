import { api, ApiError } from "./api.js";
import { applyI18n, setLang, t } from "./i18n.js";

const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

let currentRoute = "dashboard";
let walletsCache = [];
/** @type {object|null} last /node/status — paint dashboard instantly on tab switch */
let nodeStatusCache = null;
let vaultPsbtBase64 = "";
let fundPsbtBase64 = "";
let createMode = null; // 'xpub' | 'manual' | null
/** @type {string|null} */
let activeVaultId = null;
let vaultRecvAddress = "";
let vaultArchived = false;
let showArchived = false;
const PAGE_SIZE = 10;
let vaultUtxoRows = [];
let vaultTxRows = [];
let vaultUtxoPage = 0;
let vaultTxPage = 0;
let wizardLndAddr = "";
let liveBolt11 = "";
let liveInvoiceHash = "";
let invoicePoll = null;
let decodedPay = null;
let lndRecvAddr = "";
let lnOnchainRows = [];
let lnOnchainPage = 0;
let lnPayRows = [];
let lnPayPage = 0;
let theme = localStorage.getItem("ui_btc_theme") === "light" ? "light" : "dark";

function applyTheme() {
  document.documentElement.setAttribute("data-theme", theme);
  const btn = $("#btn-theme");
  if (btn) btn.textContent = theme === "dark" ? t("theme_light") : t("theme_dark");
}

function show(el, on) {
  if (!el) return;
  el.classList.toggle("hidden", !on);
}

function shortHex(h) {
  const s = String(h || "");
  if (s.length <= 14) return s;
  return `${s.slice(0, 6)}…${s.slice(-4)}`;
}

function shortenHexIds(msg) {
  return String(msg).replace(/\b[0-9a-fA-F]{16,}\b/g, (h) => shortHex(h));
}

function friendlyErr(err) {
  const msg = err instanceof ApiError ? err.message : String(err);
  const l = msg.toLowerCase();
  if (l.includes("insufficient") || l.includes("not enough")) return t("err_insufficient");
  if (
    l.includes("invalid bitcoin address") ||
    l.includes("invalid address") ||
    l.includes("not valid on this") ||
    l.includes("address network") ||
    l.includes("different bitcoin network")
  ) {
    return t("err_addr_net");
  }
  if (l.includes("invalid format") || l.includes("could not parse") || l.includes("psbt deserialize")) {
    return t("err_psbt_fmt");
  }
  if (l.includes("already spent") || (l.includes("unknown") && l.includes("input"))) {
    return t("err_spent");
  }

  const funding = msg.match(
    /received funding error from\s+([0-9a-fA-F]+)(?::\s*chan_id=[0-9a-fA-F]+)?,?\s*err=(.+)/i,
  );
  if (funding) {
    const peer = shortHex(funding[1]);
    const detail = funding[2].trim();
    if (/pending channels exceed/i.test(detail)) {
      return tf("err_pending_max", { peer });
    }
    return tf("err_funding_peer", { peer, detail: shortenHexIds(detail) });
  }
  if (
    l.includes("pending channels exceed") ||
    l.includes("already has a pending channel")
  ) {
    return t("err_pending_max_plain");
  }

  return shortenHexIds(msg);
}

function setError(node, err) {
  if (!node) return;
  if (!err) {
    node.hidden = true;
    node.textContent = "";
    return;
  }
  node.hidden = false;
  node.textContent = friendlyErr(err);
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

function fmtSats(n) {
  if (n == null || n === "") return "—";
  return `${Number(n).toLocaleString("en-US")} sats`;
}

function tf(key, map) {
  let s = t(key);
  for (const [k, v] of Object.entries(map || {})) {
    s = s.replaceAll(`{${k}}`, String(v));
  }
  return s;
}

function escapeHtml(s) {
  return String(s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function shortId(id) {
  const s = String(id || "");
  return s.length > 12 ? `${s.slice(0, 8)}…` : s;
}

function shortTxid(txid) {
  const s = String(txid || "");
  if (s.length <= 16) return s;
  return `${s.slice(0, 8)}…${s.slice(-6)}`;
}

async function copyText(text) {
  if (!text) return false;
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.left = "-9999px";
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand("copy");
      return true;
    } catch {
      return false;
    } finally {
      document.body.removeChild(ta);
    }
  }
}

function flashOk(el) {
  if (!el) return;
  show(el, true);
  setTimeout(() => show(el, false), 1600);
}

function downloadText(filename, text) {
  const blob = new Blob([text], { type: "application/octet-stream" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = filename;
  a.click();
  URL.revokeObjectURL(a.href);
}

async function fileToSignedPayload(file) {
  const buf = await file.arrayBuffer();
  const bytes = new Uint8Array(buf);
  const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes).trim();
  const compact = text.replace(/\s+/g, "");
  if (compact.startsWith("cHNidP") || /^[0-9a-fA-F]+$/.test(compact)) {
    return compact;
  }
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin);
}

function bindDropzone(dropEl, fileEl, textareaEl) {
  if (!dropEl || !fileEl || !textareaEl) return;
  dropEl.addEventListener("click", () => fileEl.click());
  dropEl.addEventListener("dragover", (ev) => {
    ev.preventDefault();
    dropEl.classList.add("over");
  });
  dropEl.addEventListener("dragleave", () => dropEl.classList.remove("over"));
  dropEl.addEventListener("drop", async (ev) => {
    ev.preventDefault();
    dropEl.classList.remove("over");
    const f = ev.dataTransfer?.files?.[0];
    if (f) textareaEl.value = await fileToSignedPayload(f);
  });
  fileEl.addEventListener("change", async () => {
    if (fileEl.files?.[0]) textareaEl.value = await fileToSignedPayload(fileEl.files[0]);
    fileEl.value = "";
  });
}

function setChip(el, kind) {
  if (!el) return;
  const keys = {
    idle: "state_idle",
    waiting: "state_waiting",
    partial: "state_partial",
    broadcast: "state_broadcast",
    finalized: "state_finalized",
  };
  el.textContent = t(keys[kind] || kind);
  el.className = `chip chip-${kind}`;
}

function renderPreview(el, res) {
  if (!el) return;
  if (!res) {
    show(el, false);
    return;
  }
  const feeBits = [];
  if (res.fee_sats != null) feeBits.push(fmtSats(res.fee_sats));
  if (res.fee_rate_sat_vb != null) feeBits.push(`${Number(res.fee_rate_sat_vb).toFixed(1)} sat/vB`);
  const fee = feeBits.length ? feeBits.join(" · ") : "—";
  const change =
    res.change_sats && Number(res.change_sats) > 0 ? fmtSats(res.change_sats) : t("no_change");
  el.innerHTML = `
    <h3>${escapeHtml(t("preview"))}</h3>
    <dl class="preview-dl">
      <dt>${escapeHtml(t("dest_preview"))}</dt><dd class="mono">${escapeHtml(res.dest_address || "")}</dd>
      <dt>${escapeHtml(t("preview_amount"))}</dt><dd class="mono">${escapeHtml(fmtSats(res.amount_sats))}</dd>
      <dt>${escapeHtml(t("preview_fee"))}</dt><dd class="mono">${escapeHtml(fee)}</dd>
      <dt>${escapeHtml(t("preview_change"))}</dt><dd class="mono">${escapeHtml(change)}</dd>
      <dt>${escapeHtml(t("preview_inputs"))}</dt>
      <dd class="mono">${escapeHtml(fmtSats(res.input_sats))} · ${res.input_count ?? "—"}</dd>
    </dl>`;
  show(el, true);
}

function renderTxidBox(el, txid) {
  if (!el) return;
  if (!txid) {
    show(el, false);
    el.innerHTML = "";
    return;
  }
  el.innerHTML = `
    <span class="muted">${escapeHtml(t("txid_label"))}</span>
    <span class="mono">${escapeHtml(txid)}</span>
    <button type="button" class="btn ghost js-copy-txid">${escapeHtml(t("copy_txid"))}</button>`;
  el.querySelector(".js-copy-txid")?.addEventListener("click", async () => {
    if (await copyText(txid)) {
      const btn = el.querySelector(".js-copy-txid");
      if (btn) btn.textContent = t("copied");
    }
  });
  show(el, true);
}

function confirmModal({ title, bodyHtml, okLabel, danger }) {
  return new Promise((resolve) => {
    const modal = $("#modal");
    const ok = $("#modal-ok");
    const cancel = $("#modal-cancel");
    $("#modal-title").textContent = title || t("confirm");
    $("#modal-body").innerHTML = bodyHtml || "";
    ok.textContent = okLabel || t("confirm");
    ok.classList.toggle("danger", !!danger);
    ok.classList.toggle("primary", true);
    show(modal, true);
    const done = (val) => {
      show(modal, false);
      ok.onclick = null;
      cancel.onclick = null;
      document.removeEventListener("keydown", onKey);
      resolve(val);
    };
    const onKey = (ev) => {
      if (ev.key === "Escape") done(false);
    };
    ok.onclick = () => done(true);
    cancel.onclick = () => done(false);
    document.addEventListener("keydown", onKey);
  });
}

function parseHash() {
  const raw = (location.hash || "").replace(/^#/, "");
  if (raw.startsWith("vault/")) {
    return { route: "vault-detail", vaultId: raw.slice(6) };
  }
  const known = ["dashboard", "wallets", "lightning"];
  if (raw === "send") return { route: "wallets" };
  if (known.includes(raw)) return { route: raw };
  return { route: "dashboard" };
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

function navigate(route, opts = {}) {
  const vaultId = opts.vaultId || (route === "vault-detail" ? activeVaultId : null);
  if (route === "vault-detail" && !vaultId) {
    route = "wallets";
  }
  currentRoute = route;
  if (route !== "vault-detail") {
    activeVaultId = null;
    vaultRecvAddress = "";
    vaultPsbtBase64 = "";
  } else {
    activeVaultId = vaultId;
  }
  if (route !== "lightning") stopInvoicePoll();

  $$(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.route === route));
  if (route === "vault-detail") {
    $$(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.route === "wallets"));
  }
  $$(".view").forEach((v) => show(v, false));
  const view = $(`#view-${route}`);
  if (view) show(view, true);

  if (!opts.skipHash) {
    const next = route === "vault-detail" && activeVaultId ? `vault/${activeVaultId}` : route;
    if (location.hash.replace(/^#/, "") !== next) {
      location.hash = next;
    }
  }

  if (route === "dashboard") loadDashboard();
  if (route === "wallets") loadWallets();
  if (route === "lightning") loadLightning();
  if (route === "vault-detail" && activeVaultId) loadVaultDetail(activeVaultId);
}

function openVaultDetail(id) {
  vaultRecvAddress = "";
  vaultPsbtBase64 = "";
  navigate("vault-detail", { vaultId: id });
}

function fmtSyncStatus(detail) {
  const s = detail?.summary;
  if (!s) return { text: "—", cls: "" };
  if (s.network_match === false) {
    return { text: t("sync_mismatch"), cls: "bad-sync" };
  }
  const tip = detail.tip_height ?? s.last_sync_height;
  const chain = detail.chain_tip_height;
  if (tip == null) {
    return { text: t("sync_never"), cls: "warn-sync" };
  }
  if (chain == null) {
    return {
      text: t("sync_unknown_chain").replace("{v}", String(tip)),
      cls: "warn-sync",
    };
  }
  const v = Number(tip);
  const c = Number(chain);
  if (v >= c) {
    return {
      text: t("sync_in_sync").replace("{h}", String(v)),
      cls: "ok-sync",
    };
  }
  const d = c - v;
  return {
    text: t("sync_behind")
      .replace("{v}", String(v))
      .replace("{c}", String(c))
      .replace("{d}", String(d)),
    cls: "warn-sync",
  };
}

function setRecvAddress(addr) {
  vaultRecvAddress = addr || "";
  const empty = $("#vault-recv-empty");
  const box = $("#vault-recv-box");
  const addrEl = $("#vault-recv-addr");
  const qr = $("#vault-recv-qr");
  if (!vaultRecvAddress) {
    show(empty, true);
    show(box, false);
    if (addrEl) addrEl.textContent = "";
    if (qr) qr.removeAttribute("src");
    return;
  }
  show(empty, false);
  show(box, true);
  if (addrEl) addrEl.textContent = vaultRecvAddress;
  if (qr) {
    qr.src = api.qrUrl(vaultRecvAddress);
    qr.alt = vaultRecvAddress;
  }
  show($("#vault-copy-ok"), false);
}

function fmtBlock(height) {
  return height != null && height !== "" ? String(height) : "—";
}

function renderPager(el, page, total, onPrev, onNext) {
  if (total <= PAGE_SIZE) return;
  const from = page * PAGE_SIZE + 1;
  const to = Math.min((page + 1) * PAGE_SIZE, total);
  const cap = tf("showing_of", { from, to, total });
  const pager = document.createElement("div");
  pager.className = "table-pager";
  pager.innerHTML = `
    <span class="muted">${escapeHtml(cap)}</span>
    <div class="row">
      <button type="button" class="btn ghost js-prev" ${page <= 0 ? "disabled" : ""}>${escapeHtml(t("show_prev"))}</button>
      <button type="button" class="btn ghost js-next" ${to >= total ? "disabled" : ""}>${escapeHtml(t("show_next"))}</button>
    </div>`;
  pager.querySelector(".js-prev")?.addEventListener("click", onPrev);
  pager.querySelector(".js-next")?.addEventListener("click", onNext);
  el.appendChild(pager);
}

function renderUtxoTable() {
  const el = $("#vault-utxo-table");
  if (!el) return;
  const utxos = vaultUtxoRows;
  if (!utxos.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("empty_utxos"))}</p>`;
    return;
  }
  const maxPage = Math.max(0, Math.ceil(utxos.length / PAGE_SIZE) - 1);
  if (vaultUtxoPage > maxPage) vaultUtxoPage = maxPage;
  const start = vaultUtxoPage * PAGE_SIZE;
  const rows = utxos
    .slice(start, start + PAGE_SIZE)
    .map((u) => {
      const out = `${u.txid}:${u.vout}`;
      const kind = u.is_change ? t("type_change") : t("type_receive");
      return `<tr>
        <td class="mono copyable" data-copy="${escapeHtml(out)}" title="${escapeHtml(out)}">${escapeHtml(shortTxid(u.txid))}:${u.vout}</td>
        <td class="num mono">${escapeHtml(fmtSats(u.amount_sats))}</td>
        <td class="num">${escapeHtml(fmtBlock(u.confirmation_height))}</td>
        <td class="num">${u.confirmations ?? 0}</td>
        <td>${escapeHtml(kind)}</td>
      </tr>`;
    })
    .join("");
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("col_outpoint"))}</th>
      <th class="num">${escapeHtml(t("col_amount"))}</th>
      <th class="num">${escapeHtml(t("col_block"))}</th>
      <th class="num">${escapeHtml(t("col_confs"))}</th>
      <th>${escapeHtml(t("col_type"))}</th>
    </tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
  renderPager(
    el,
    vaultUtxoPage,
    utxos.length,
    () => {
      vaultUtxoPage = Math.max(0, vaultUtxoPage - 1);
      renderUtxoTable();
    },
    () => {
      vaultUtxoPage += 1;
      renderUtxoTable();
    },
  );
  bindCopyables(el);
}

function renderTxTable() {
  const el = $("#vault-tx-table");
  if (!el) return;
  const txs = vaultTxRows;
  if (!txs.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("empty_txs"))}</p>`;
    return;
  }
  const maxPage = Math.max(0, Math.ceil(txs.length / PAGE_SIZE) - 1);
  if (vaultTxPage > maxPage) vaultTxPage = maxPage;
  const start = vaultTxPage * PAGE_SIZE;
  const rows = txs
    .slice(start, start + PAGE_SIZE)
    .map((tx) => {
      const net = Number(tx.net_sats) || 0;
      const netCls = net > 0 ? "net-pos" : net < 0 ? "net-neg" : "";
      const netStr = net > 0 ? `+${fmtSats(net)}` : fmtSats(net);
      const status = tx.confirmed
        ? `${t("status_confirmed")} (${tx.confirmations})`
        : t("status_unconfirmed");
      return `<tr>
        <td class="mono copyable" data-copy="${escapeHtml(tx.txid)}" title="${escapeHtml(tx.txid)}">${escapeHtml(shortTxid(tx.txid))}</td>
        <td class="num">${escapeHtml(fmtBlock(tx.confirmation_height))}</td>
        <td class="num mono ${netCls}">${escapeHtml(netStr)}</td>
        <td class="num mono">${tx.fee_sats != null ? escapeHtml(fmtSats(tx.fee_sats)) : "—"}</td>
        <td>${escapeHtml(status)}</td>
      </tr>`;
    })
    .join("");
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("col_txid"))}</th>
      <th class="num">${escapeHtml(t("col_block"))}</th>
      <th class="num">${escapeHtml(t("col_net"))}</th>
      <th class="num">${escapeHtml(t("col_fee"))}</th>
      <th>${escapeHtml(t("col_status"))}</th>
    </tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
  renderPager(
    el,
    vaultTxPage,
    txs.length,
    () => {
      vaultTxPage = Math.max(0, vaultTxPage - 1);
      renderTxTable();
    },
    () => {
      vaultTxPage += 1;
      renderTxTable();
    },
  );
  bindCopyables(el);
}

function bindCopyables(root) {
  root.querySelectorAll("[data-copy]").forEach((cell) => {
    cell.addEventListener("click", async () => {
      if (await copyText(cell.dataset.copy)) {
        cell.title = t("copied");
      }
    });
  });
}

async function loadVaultDetail(id) {
  const err = $("#vault-detail-error");
  setError(err, null);
  $("#vault-detail-title").textContent = "…";
  $("#vault-detail-balance").textContent = t("loading");
  $("#vault-utxo-table").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  $("#vault-tx-table").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  $("#vault-detail-sync").textContent = t("loading");
  $("#vault-detail-sync").className = "sync-status";
  setChip($("#vault-send-state"), vaultPsbtBase64 ? "waiting" : "idle");

  try {
    const detail = await api.getVaultDetail(id);
    const s = detail.summary || {};
    vaultArchived = !!s.archived;
    $("#vault-detail-title").textContent = s.name || shortId(id);
    $("#vault-detail-balance").innerHTML = `${escapeHtml(fmtSats(s.balance_sats))}
      <span class="muted">· ${escapeHtml(t("conf"))} ${escapeHtml(fmtSats(s.confirmed_sats))} · ${escapeHtml(t("utxos"))} ${s.utxo_count ?? "—"}</span>`;
    $("#vault-detail-meta").innerHTML = `id <span class="mono">${escapeHtml(s.id || id)}</span>
      · <span class="badge badge-cold">${escapeHtml(s.kind || "")}</span>
      · <span class="badge">${escapeHtml(s.network || "?")}</span>
      ${s.archived ? `· <span class="badge">${escapeHtml(t("archived"))}</span>` : ""}`;
    $("#vault-detail-notes").textContent = s.notes || "";
    if ($("#vault-admin-name")) $("#vault-admin-name").value = s.name || "";
    if ($("#vault-admin-notes")) $("#vault-admin-notes").value = s.notes || "";
    const archBtn = $("#btn-vault-archive");
    if (archBtn) archBtn.textContent = s.archived ? t("unarchive") : t("archive");

    const sync = fmtSyncStatus(detail);
    const syncEl = $("#vault-detail-sync");
    syncEl.textContent = sync.text;
    syncEl.className = `sync-status ${sync.cls}`.trim();

    const netOk = s.network_match !== false;
    $("#btn-vault-sync").disabled = !netOk;
    $("#btn-vault-recv").disabled = !netOk;
    $("#btn-vault-send").disabled = !netOk;
    $$("#form-vault-psbt button, #form-vault-finalize button").forEach((b) => {
      b.disabled = !netOk;
    });

    vaultUtxoRows = [...(detail.utxos || [])].sort((a, b) => {
      const ha = a.confirmation_height;
      const hb = b.confirmation_height;
      if (ha == null && hb != null) return -1;
      if (ha != null && hb == null) return 1;
      if (ha != null && hb != null && hb !== ha) return hb - ha;
      return (b.amount_sats || 0) - (a.amount_sats || 0);
    });
    vaultTxRows = detail.transactions || [];
    vaultUtxoPage = 0;
    vaultTxPage = 0;
    renderUtxoTable();
    renderTxTable();

    if (vaultRecvAddress) setRecvAddress(vaultRecvAddress);
    else setRecvAddress("");
  } catch (e) {
    setError(err, e);
    $("#vault-detail-balance").textContent = "—";
    $("#vault-utxo-table").innerHTML = "";
    $("#vault-tx-table").innerHTML = "";
  }
}

function stat(label, value, cls) {
  return `<div class="stat"><span class="stat-k">${escapeHtml(label)}</span>
    <span class="stat-v ${cls || ""}">${escapeHtml(value)}</span></div>`;
}

function hostPort(url) {
  if (!url) return "—";
  try {
    const u = new URL(url.includes("://") ? url : `http://${url}`);
    const port = u.port || (u.protocol === "https:" ? "443" : "80");
    return `${u.hostname}:${port}`;
  } catch {
    return String(url);
  }
}

function paintDashboard(s, wallets) {
  const cEl = $("#dash-connection");
  const bEl = $("#dash-bitcoin");
  const lEl = $("#dash-lnd");
  const aEl = $("#dash-actions");
  if (!s) return;
    const b = s.bitcoin || {};
    const ln = s.lightning || {};
    const src = (s.chain_source || "bitcoind").toLowerCase();
    const srcLabel =
      src === "electrum" || src === "esplora"
        ? t("dash_chain_electrum") || t("dash_chain_esplora")
        : t("dash_chain_bitcoind");
    const btcEp = hostPort(s.chain_endpoint || s.bitcoind_rpc);
    const lndEp = hostPort(s.lnd_rest);
    const lndBackend = s.lnd_bitcoin_backend || "";
    const titleEl = $("#dash-bitcoin-title");
    if (titleEl) titleEl.textContent = srcLabel;
    let lnHealth = t("dash_health_down");
    let lnHealthCls = "error";
    if (ln.needs_init) {
      lnHealth = "NON_EXISTING";
      lnHealthCls = "warn";
    } else if (ln.needs_unlock) {
      lnHealth = t("locked");
      lnHealthCls = "warn";
    } else if (ln.connected) {
      lnHealth = t("dash_health_ok");
      lnHealthCls = "ok";
    }
    if (cEl) {
      cEl.innerHTML =
        stat(t("network_badge"), s.configured_network_name || s.configured_network || "?") +
        stat("id", s.configured_network || "—", "mono") +
        stat(t("dash_listen"), s.listen || "—", "mono") +
        stat(t("dash_rpc"), `${srcLabel} · ${btcEp}`, "mono") +
        stat(t("dash_lnd_rest"), lndEp, "mono") +
        stat(
          srcLabel,
          b.connected ? t("dash_health_ok") : t("dash_health_down"),
          b.connected ? "ok" : "error",
        ) +
        stat("LND", lnHealth, lnHealthCls);
    }
    if (bEl) {
      bEl.innerHTML =
        stat("status", b.connected ? t("dash_health_ok") : t("dash_health_down"), b.connected ? "ok" : "error") +
        stat(t("dash_rpc"), btcEp, "mono") +
        stat(t("height"), b.blocks ?? "—", "mono") +
        (src === "bitcoind" ? stat(t("peers"), b.peers ?? "—", "mono") : "") +
        (b.error ? stat("error", b.error, "error") : "");
    }
    if (lEl) {
      let st = ln.wallet_state || (ln.connected ? "online" : t("offline"));
      let cls = ln.connected ? "ok" : "error";
      if (ln.needs_unlock) {
        st = t("locked");
        cls = "warn";
      }
      if (ln.needs_init) {
        st = "NON_EXISTING";
        cls = "warn";
      }
      lEl.innerHTML =
        stat("status", st, cls) +
        stat(t("dash_lnd_rest"), lndEp, "mono") +
        (lndBackend ? stat(t("dash_lnd_backend"), lndBackend, "mono") : "") +
        stat("alias", ln.alias || "—") +
        stat(t("channels"), ln.num_active_channels ?? "—", "mono") +
        stat(
          "sync",
          ln.synced_to_chain ? t("synced_yes") : t("synced_no"),
          ln.synced_to_chain ? "ok" : "warn",
        ) +
        (ln.error ? stat("error", ln.error, "error") : "");
    }
    if (aEl) {
      const actions = [];
      if (!b.connected) {
        actions.push(
          `<li>${escapeHtml(src === "electrum" || src === "esplora" ? t("action_electrum_down") || t("action_esplora_down") : t("action_btc_down"))}</li>`,
        );
      }
      if (ln.needs_init) {
        actions.push(
          `<li><a data-go="lightning">${escapeHtml(t("action_init"))}</a></li>`,
        );
      } else if (ln.needs_unlock) {
        actions.push(
          `<li><a data-go="lightning">${escapeHtml(t("action_unlock"))}</a></li>`,
        );
      } else if (!ln.connected) {
        actions.push(`<li>${escapeHtml(t("action_lnd_down"))}</li>`);
      }
      const live = (wallets || []).filter((w) => !w.archived);
      if (!live.length) {
        actions.push(`<li><a data-go="wallets">${escapeHtml(t("action_no_vaults"))}</a></li>`);
      } else if (
        live.some(
          (w) =>
            w.network_match !== false &&
            s.bitcoin?.blocks != null &&
            w.last_sync_height != null &&
            Number(w.last_sync_height) < Number(s.bitcoin.blocks),
        )
      ) {
        actions.push(`<li><a data-go="wallets">${escapeHtml(t("action_sync"))}</a></li>`);
      }
      if (!actions.length) {
        actions.push(`<li class="muted">${escapeHtml(t("action_all_good"))}</li>`);
      }
      aEl.innerHTML = actions.join("");
      aEl.querySelectorAll("[data-go]").forEach((a) => {
        a.addEventListener("click", () => navigate(a.dataset.go));
      });
    }
}

async function loadDashboard() {
  const cEl = $("#dash-connection");
  const bEl = $("#dash-bitcoin");
  const lEl = $("#dash-lnd");
  const aEl = $("#dash-actions");
  if (nodeStatusCache) {
    paintDashboard(nodeStatusCache, walletsCache);
  } else {
    if (cEl) cEl.textContent = t("loading");
    if (bEl) bEl.textContent = t("loading");
    if (lEl) lEl.textContent = t("loading");
    if (aEl) aEl.innerHTML = `<li class="muted">${escapeHtml(t("loading"))}</li>`;
  }
  try {
    const [s, wallets] = await Promise.all([
      api.nodeStatus(),
      api.listWallets(true).catch(() => []),
    ]);
    nodeStatusCache = s;
    walletsCache = wallets || walletsCache;
    paintDashboard(s, walletsCache);
  } catch (e) {
    if (nodeStatusCache) return;
    if (bEl) bEl.textContent = String(e);
    if (lEl) lEl.textContent = String(e);
  }
}

function paintNetworkBanner(s) {
  const el = $("#network-banner");
  if (!el || !s) return;
    const name = s.configured_network_name || s.configured_network || "?";
    const id = s.configured_network || "";
    const src = (s.chain_source || "bitcoind").toLowerCase();
    const srcLabel = src === "electrum" || src === "esplora" ? "Electrum" : "bitcoind";
    const btc = s.chain_endpoint || s.bitcoind_rpc || "";
    const live = s.bitcoin?.connected ? `${srcLabel} ✓` : `${srcLabel} ✗`;
    el.innerHTML = `
      <span>${escapeHtml(t("network_badge"))}:</span>
      <span class="net-name">${escapeHtml(name)}</span>
      <span class="badge">${escapeHtml(id)}</span>
      <span class="net-meta">${escapeHtml(btc)} · ${escapeHtml(live)}</span>
      <span class="muted" style="flex-basis:100%;font-size:0.8rem">${escapeHtml(t("network_offline_hint"))}</span>
    `;
    el.classList.remove("hidden");
}

async function refreshNetworkBanner() {
  const el = $("#network-banner");
  if (!el) return;
  if (nodeStatusCache) paintNetworkBanner(nodeStatusCache);
  try {
    const s = await api.nodeStatus();
    nodeStatusCache = s;
    paintNetworkBanner(s);
  } catch {
    if (!nodeStatusCache) el.classList.add("hidden");
  }
}

async function loadWallets() {
  const list = $("#wallet-list");
  list.innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  refreshNetworkBanner();
  try {
    walletsCache = await api.listWallets(showArchived);
    if (!walletsCache.length) {
      list.innerHTML = `<p class="muted">${escapeHtml(t("empty_wallets"))}</p>`;
      return;
    }
    list.innerHTML = "";
    for (const w of walletsCache) {
      const card = document.createElement("article");
      card.className = `card wallet-item${w.archived ? " archived" : ""}`;
      card.innerHTML = `
        <div class="wallet-main">
          <h3 data-open="${w.id}">${escapeHtml(w.name)}
            <span class="badge badge-cold">${escapeHtml(w.kind)}</span>
            ${w.archived ? `<span class="badge">${escapeHtml(t("archived"))}</span>` : ""}
          </h3>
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
          <button type="button" class="btn primary" data-open="${w.id}">${escapeHtml(t("open_detail"))}</button>
          <button type="button" class="btn ghost" data-sync="${w.id}" ${w.network_match === false ? "disabled" : ""}>${escapeHtml(t("sync"))}</button>
          <button type="button" class="btn ghost" data-addr="${w.id}" ${w.network_match === false ? "disabled" : ""}>${escapeHtml(t("new_addr"))}</button>
          <button type="button" class="btn danger" data-del="${w.id}">${escapeHtml(t("delete"))}</button>
        </div>
      `;
      list.appendChild(card);
    }
    list.querySelectorAll("[data-open]").forEach((el) => {
      el.addEventListener("click", () => openVaultDetail(el.dataset.open));
    });
    list.querySelectorAll("[data-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        if (!confirm(t("confirm_delete"))) return;
        try {
          await api.deleteWallet(btn.dataset.del);
          loadWallets();
        } catch (e) {
          alert(friendlyErr(e));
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
          alert(friendlyErr(e));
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
          alert(friendlyErr(e));
        }
      });
    });
  } catch (e) {
    list.innerHTML = `<p class="error">${escapeHtml(friendlyErr(e))}</p>`;
  }
}

function usableWallets() {
  return walletsCache.filter((w) => w.network_match !== false && !w.archived);
}

function fillWalletSelects() {
  const sel = $("#fund-vault-select");
  if (!sel) return;
  const prev = sel.value;
  sel.innerHTML = usableWallets()
    .map((w) => `<option value="${w.id}">${escapeHtml(w.name)} (${w.kind})</option>`)
    .join("");
  if (prev) sel.value = prev;
}

function setLndSetupUi(ws) {
  const setup = $("#lnd-wallet-setup");
  const initForm = $("#form-lnd-init");
  const unlockForm = $("#form-lnd-unlock");
  const seedOnce = $("#lnd-seed-once");
  const ops = $("#lnd-ops");
  const hint = $("#lnd-wallet-setup-hint");

  if (seedOnce && !seedOnce.classList.contains("hidden")) {
    show(setup, true);
    show(initForm, false);
    show(unlockForm, false);
    show(ops, false);
    return;
  }

  const needsInit = !!ws?.needs_init || ws?.state === "NON_EXISTING";
  const needsUnlock = !!ws?.needs_unlock || ws?.state === "LOCKED";
  const showSetup = needsInit || needsUnlock;

  show(setup, showSetup);
  show(initForm, needsInit);
  show(unlockForm, needsUnlock);
  show(ops, !showSetup);
  if (hint) {
    hint.textContent = needsInit
      ? t("ln_init_hint")
      : needsUnlock
        ? t("ln_unlock_hint")
        : "";
  }
}

function renderLnStatus(st) {
  const el = $("#ln-status");
  if (!el) return;
  if (!st || st.error && !st.connected) {
    el.innerHTML = stat("status", st?.error || t("offline"), "error");
    return;
  }
  el.innerHTML =
    stat("alias", st.alias || "—") +
    stat("state", st.wallet_state || (st.connected ? "online" : t("offline")), st.connected ? "ok" : "error") +
    stat(t("height"), st.block_height ?? "—", "mono") +
    stat(t("channels"), `${st.num_active_channels ?? "—"} · ${st.num_peers ?? 0} ${t("peers")}`, "mono") +
    stat("chain", st.synced_to_chain ? t("synced_yes") : t("synced_no"), st.synced_to_chain ? "ok" : "warn") +
    stat("graph", st.synced_to_graph ? t("synced_yes") : t("synced_no"), st.synced_to_graph ? "ok" : "warn");
}

function renderLnBalances(bal) {
  const el = $("#ln-balances");
  if (!el) return;
  if (!bal || bal.error) {
    el.innerHTML = `<p class="error">${escapeHtml(String(bal?.error || t("offline")))}</p>`;
    return;
  }
  el.innerHTML =
    stat("on-chain", fmtSats(bal.onchain_confirmed_sats), "mono") +
    stat("unconf", fmtSats(bal.onchain_unconfirmed_sats), "mono") +
    stat("LN local", fmtSats(bal.channel_local_sats), "mono") +
    stat("LN remote", fmtSats(bal.channel_remote_sats), "mono");
}

function renderLnTxs() {
  const el = $("#ln-tx-table");
  if (!el) return;
  const txs = lnOnchainRows;
  if (!txs.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("empty_lnd_txs"))}</p>`;
    return;
  }
  const maxPage = Math.max(0, Math.ceil(txs.length / PAGE_SIZE) - 1);
  if (lnOnchainPage > maxPage) lnOnchainPage = maxPage;
  const start = lnOnchainPage * PAGE_SIZE;
  const rows = txs
    .slice(start, start + PAGE_SIZE)
    .map((tx) => {
      const amt = Number(tx.amount_sats) || 0;
      const cls = amt > 0 ? "net-pos" : amt < 0 ? "net-neg" : "";
      const status =
        (tx.confirmations || 0) > 0
          ? `${t("status_confirmed")} (${tx.confirmations})`
          : t("status_unconfirmed");
      return `<tr>
        <td class="mono copyable" data-copy="${escapeHtml(tx.txid)}" title="${escapeHtml(tx.txid)}">${escapeHtml(shortTxid(tx.txid))}</td>
        <td class="num mono ${cls}">${escapeHtml((amt > 0 ? "+" : "") + fmtSats(amt))}</td>
        <td class="num mono">${tx.fee_sats != null ? escapeHtml(fmtSats(tx.fee_sats)) : "—"}</td>
        <td>${escapeHtml(status)}</td>
      </tr>`;
    })
    .join("");
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("col_txid"))}</th>
      <th class="num">${escapeHtml(t("col_amount"))}</th>
      <th class="num">${escapeHtml(t("col_fee"))}</th>
      <th>${escapeHtml(t("col_status"))}</th>
    </tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
  renderPager(
    el,
    lnOnchainPage,
    txs.length,
    () => {
      lnOnchainPage = Math.max(0, lnOnchainPage - 1);
      renderLnTxs();
    },
    () => {
      lnOnchainPage += 1;
      renderLnTxs();
    },
  );
  bindCopyables(el);
}

function fmtUnix(ts) {
  const n = Number(ts);
  if (!n) return "—";
  const d = new Date(n * 1000);
  if (Number.isNaN(d.getTime())) return "—";
  return d.toLocaleString();
}

function lnPayStatusLabel(st) {
  const u = String(st || "").toUpperCase();
  if (u === "SUCCEEDED" || u === "SETTLED") return t("pay_st_succeeded");
  if (u === "FAILED" || u === "CANCELED") return t("pay_st_failed");
  if (u === "IN_FLIGHT") return t("pay_st_inflight");
  if (u === "OPEN") return t("pay_st_open");
  return st || "—";
}

function renderLnPayHistory() {
  const el = $("#ln-pay-table");
  if (!el) return;
  const rowsAll = lnPayRows;
  if (!rowsAll.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("empty_ln_pays"))}</p>`;
    return;
  }
  const maxPage = Math.max(0, Math.ceil(rowsAll.length / PAGE_SIZE) - 1);
  if (lnPayPage > maxPage) lnPayPage = maxPage;
  const start = lnPayPage * PAGE_SIZE;
  const rows = rowsAll
    .slice(start, start + PAGE_SIZE)
    .map((p) => {
      const incoming = p.direction === "in";
      const amt = Number(p.amount_sats) || 0;
      const signed = incoming ? amt : -amt;
      const cls = incoming ? "net-pos" : "net-neg";
      const dir = incoming ? t("dir_in") : t("dir_out");
      return `<tr>
        <td>${escapeHtml(dir)}</td>
        <td class="num mono ${cls}">${escapeHtml((signed > 0 ? "+" : "") + fmtSats(signed))}</td>
        <td class="num mono">${p.fee_sats != null ? escapeHtml(fmtSats(p.fee_sats)) : "—"}</td>
        <td>${escapeHtml(lnPayStatusLabel(p.status))}</td>
        <td class="muted">${escapeHtml(p.memo || "—")}</td>
        <td class="mono copyable" data-copy="${escapeHtml(p.payment_hash)}" title="${escapeHtml(p.payment_hash)}">${escapeHtml(shortHex(p.payment_hash))}</td>
        <td class="muted">${escapeHtml(fmtUnix(p.time))}</td>
      </tr>`;
    })
    .join("");
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("col_dir"))}</th>
      <th class="num">${escapeHtml(t("col_amount"))}</th>
      <th class="num">${escapeHtml(t("col_fee"))}</th>
      <th>${escapeHtml(t("col_status"))}</th>
      <th>${escapeHtml(t("invoice_memo"))}</th>
      <th>${escapeHtml(t("col_txid"))}</th>
      <th>${escapeHtml(t("col_when"))}</th>
    </tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
  renderPager(
    el,
    lnPayPage,
    rowsAll.length,
    () => {
      lnPayPage = Math.max(0, lnPayPage - 1);
      renderLnPayHistory();
    },
    () => {
      lnPayPage += 1;
      renderLnPayHistory();
    },
  );
  bindCopyables(el);
}

function pendingKindLabel(kind) {
  const map = {
    pending_open: "kind_pending_open",
    pending_close: "kind_pending_close",
    force_close: "kind_force_close",
    waiting_close: "kind_waiting_close",
  };
  return t(map[kind] || kind);
}

function flattenPending(p) {
  if (!p) return [];
  return [
    ...(p.pending_open || []),
    ...(p.pending_close || []),
    ...(p.pending_force_close || []),
    ...(p.waiting_close || []),
  ];
}

function renderLnHealth(st, channels, pending, peers) {
  const el = $("#ln-health");
  if (!el) return;
  const items = [];
  if (st && st.synced_to_graph === false) items.push(t("health_graph"));
  const nPeers = (peers || []).length;
  const nCh = (channels || []).length;
  const nInactive = (channels || []).filter((c) => !c.active).length;
  const nOpen = (pending?.pending_open || []).length;
  const nClose =
    (pending?.pending_close || []).length +
    (pending?.pending_force_close || []).length +
    (pending?.waiting_close || []).length;
  if (!nPeers) items.push(t("health_no_peers"));
  if (!nCh && !nOpen) items.push(t("health_no_channels"));
  if (nInactive) items.push(tf("health_inactive", { n: nInactive }));
  if (nOpen) items.push(tf("health_pending_open", { n: nOpen }));
  if (nClose) items.push(tf("health_pending_close", { n: nClose }));
  if (!items.length) items.push(t("health_ok"));
  el.innerHTML = items.map((s) => `<li>${escapeHtml(s)}</li>`).join("");
}

function renderPending(pending) {
  const el = $("#ln-pending");
  if (!el) return;
  const rows = flattenPending(pending);
  if (!rows.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("ch_pending_empty"))}</p>`;
    return;
  }
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("col_status"))}</th>
      <th>${escapeHtml(t("ch_peer"))}</th>
      <th class="num">${escapeHtml(t("ch_cap"))}</th>
      <th>${escapeHtml(t("col_txid"))}</th>
    </tr></thead>
    <tbody>${rows
      .map((c) => {
        const peer = c.remote_pubkey || "";
        return `<tr>
          <td>${escapeHtml(pendingKindLabel(c.kind))}</td>
          <td class="mono" title="${escapeHtml(peer)}">${escapeHtml(shortTxid(peer))}</td>
          <td class="num mono">${escapeHtml(fmtSats(c.capacity_sats))}</td>
          <td class="mono copyable" data-copy="${escapeHtml(c.channel_point)}" title="${escapeHtml(c.channel_point)}">${escapeHtml(shortTxid(c.channel_point))}</td>
        </tr>`;
      })
      .join("")}</tbody>
  </table>`;
  bindCopyables(el);
}

function renderPeers(peers) {
  const el = $("#ln-peers");
  if (!el) return;
  if (!peers || !peers.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("ch_peers_empty"))}</p>`;
    return;
  }
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("ch_peer"))}</th>
      <th>host</th>
      <th></th>
    </tr></thead>
    <tbody>${peers
      .map((p) => {
        const dir = p.inbound ? t("ch_inbound") : t("ch_outbound");
        return `<tr>
          <td class="mono" title="${escapeHtml(p.pubkey)}">${escapeHtml(shortTxid(p.pubkey))}</td>
          <td class="mono">${escapeHtml(p.address || "—")}</td>
          <td>${escapeHtml(dir)}</td>
        </tr>`;
      })
      .join("")}</tbody>
  </table>`;
}

function renderChannels(ch) {
  const el = $("#ln-channels");
  if (!el) return;
  if (ch?.error) {
    el.innerHTML = `<p class="error">${escapeHtml(ch.error)}</p>`;
    return;
  }
  const list = ch?.channels || [];
  if (!list.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("channels_empty"))}</p>`;
    return;
  }
  const rows = list
    .map((c) => {
      const peer = c.remote_pubkey || "";
      const flags = [
        c.active ? t("ch_active") : t("ch_inactive"),
        c.private ? t("ch_private") : null,
        c.commit_fee_sats != null ? `${t("ch_commit")} ${fmtSats(c.commit_fee_sats)}` : null,
      ]
        .filter(Boolean)
        .join(" · ");
      const cp = c.channel_point || "";
      return `<tr>
        <td class="mono" title="${escapeHtml(peer)}">${escapeHtml(shortTxid(peer))}</td>
        <td class="num mono">${escapeHtml(fmtSats(c.capacity_sats ?? c.capacity))}</td>
        <td class="num mono">${escapeHtml(fmtSats(c.local_sats ?? c.local_balance))}</td>
        <td class="num mono">${escapeHtml(fmtSats(c.remote_sats ?? c.remote_balance))}</td>
        <td>${escapeHtml(flags)}</td>
        <td class="row">
          <button type="button" class="btn ghost" data-close="${escapeHtml(cp)}">${escapeHtml(t("ch_close"))}</button>
          <button type="button" class="btn danger" data-force="${escapeHtml(cp)}">${escapeHtml(t("ch_force"))}</button>
        </td>
      </tr>`;
    })
    .join("");
  el.innerHTML = `<table class="data-table">
    <thead><tr>
      <th>${escapeHtml(t("ch_peer"))}</th>
      <th class="num">${escapeHtml(t("ch_cap"))}</th>
      <th class="num">${escapeHtml(t("ch_local"))}</th>
      <th class="num">${escapeHtml(t("ch_remote"))}</th>
      <th></th>
      <th></th>
    </tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
  el.querySelectorAll("[data-close]").forEach((btn) => {
    btn.addEventListener("click", () => closeChannelFlow(btn.dataset.close, false));
  });
  el.querySelectorAll("[data-force]").forEach((btn) => {
    btn.addEventListener("click", () => closeChannelFlow(btn.dataset.force, true));
  });
}

async function closeChannelFlow(channelPoint, force) {
  if (!channelPoint) return;
  const ok = await confirmModal({
    title: force ? t("confirm_force_ch") : t("confirm_close_ch"),
    danger: force,
    bodyHtml: `
      <p class="warn-line">${escapeHtml(force ? t("ch_force_warn") : t("ch_close_warn"))}</p>
      <dl class="preview-dl">
        <dt>${escapeHtml(t("col_txid"))}</dt><dd class="mono">${escapeHtml(channelPoint)}</dd>
      </dl>`,
    okLabel: force ? t("ch_force") : t("ch_close"),
  });
  if (!ok) return;
  try {
    const res = await api.lnCloseChannel({ channel_point: channelPoint, force });
    alert(res.message || t("ch_closed"));
    loadLightning();
  } catch (e) {
    alert(friendlyErr(e));
  }
}

function invoiceStateLabel(inv) {
  const st = (inv.state || "").toUpperCase();
  if (inv.settled || st === "SETTLED") return { text: t("invoice_paid"), cls: "chip-broadcast" };
  if (st === "CANCELED") return { text: t("invoice_canceled"), cls: "chip-idle" };
  if (inv.expiry && inv.creation_date) {
    const exp = Number(inv.creation_date) + Number(inv.expiry);
    if (Date.now() / 1000 > exp) return { text: t("invoice_expired"), cls: "chip-idle" };
  }
  return { text: t("invoice_pending"), cls: "chip-waiting" };
}

function renderInvoiceList(invoices) {
  const el = $("#invoice-list");
  if (!el) return;
  if (!invoices || !invoices.length) {
    el.innerHTML = `<p class="muted">${escapeHtml(t("invoice_empty"))}</p>`;
    return;
  }
  el.innerHTML = invoices
    .map((inv) => {
      const st = invoiceStateLabel(inv);
      return `<div class="invoice-item">
        <div class="row between">
          <strong>${escapeHtml(fmtSats(inv.value_sats))}</strong>
          <span class="chip ${st.cls}">${escapeHtml(st.text)}</span>
        </div>
        <div class="muted">${escapeHtml(inv.memo || "—")}</div>
        <div class="row">
          <button type="button" class="btn ghost" data-copy-bolt="${escapeHtml(inv.payment_request)}">${escapeHtml(t("copy_bolt11"))}</button>
        </div>
      </div>`;
    })
    .join("");
  el.querySelectorAll("[data-copy-bolt]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (await copyText(btn.dataset.copyBolt)) btn.textContent = t("copied");
    });
  });
}

function showLiveInvoice(inv) {
  liveBolt11 = inv.payment_request || "";
  liveInvoiceHash = inv.r_hash_hex || "";
  const box = $("#invoice-live");
  show(box, !!liveBolt11);
  const st = invoiceStateLabel(inv);
  const chip = $("#invoice-state");
  if (chip) {
    chip.textContent = st.text;
    chip.className = `chip ${st.cls}`;
  }
  const bolt = $("#invoice-bolt11");
  if (bolt) bolt.textContent = liveBolt11;
  const qr = $("#invoice-qr");
  if (qr && liveBolt11) {
    qr.src = api.qrUrl(liveBolt11);
    qr.alt = liveBolt11;
  }
}

function stopInvoicePoll() {
  if (invoicePoll) {
    clearInterval(invoicePoll);
    invoicePoll = null;
  }
}

function startInvoicePoll(rHash) {
  stopInvoicePoll();
  if (!rHash) return;
  invoicePoll = setInterval(async () => {
    try {
      const inv = await api.lnLookupInvoice(rHash);
      showLiveInvoice(inv);
      const st = (inv.state || "").toUpperCase();
      if (inv.settled || st === "SETTLED" || st === "CANCELED") {
        stopInvoicePoll();
        api.lnListInvoices().then((r) => renderInvoiceList(r.invoices || [])).catch(() => {});
      }
    } catch {
      /* keep polling */
    }
  }, 3000);
}

function renderDecodedPay(dec) {
  const el = $("#pay-decoded");
  if (!el) return;
  if (!dec) {
    show(el, false);
    return;
  }
  el.innerHTML = `
    <h3>${escapeHtml(t("decoded"))}</h3>
    <dl class="preview-dl">
      <dt>${escapeHtml(t("pay_dest"))}</dt><dd class="mono">${escapeHtml(dec.destination || "—")}</dd>
      <dt>${escapeHtml(t("preview_amount"))}</dt><dd class="mono">${escapeHtml(fmtSats(dec.num_satoshis))}</dd>
      <dt>${escapeHtml(t("invoice_memo"))}</dt><dd>${escapeHtml(dec.description || "—")}</dd>
      <dt>${escapeHtml(t("invoice_expiry"))}</dt><dd class="mono">${dec.expiry ?? "—"}</dd>
    </dl>`;
  show(el, true);
}

function renderLimits(lim) {
  const el = $("#ln-limits");
  if (!el) return;
  if (!lim || (!lim.max_send_sats && !lim.max_daily_sats)) {
    el.textContent = t("limits_none");
    return;
  }
  const bits = [];
  if (lim.max_send_sats) bits.push(tf("limits_tx", { n: Number(lim.max_send_sats).toLocaleString("en-US") }));
  if (lim.max_daily_sats) {
    bits.push(
      tf("limits_day", {
        spent: Number(lim.spent_today_sats || 0).toLocaleString("en-US"),
        max: Number(lim.max_daily_sats).toLocaleString("en-US"),
      }),
    );
  }
  el.textContent = bits.join(" · ");
}

async function loadLightning() {
  $("#ln-status").textContent = t("loading");
  $("#ln-balances").textContent = t("loading");
  $("#ln-channels").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  if ($("#ln-pending")) $("#ln-pending").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  if ($("#ln-peers")) $("#ln-peers").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  if ($("#ln-health")) $("#ln-health").innerHTML = `<li class="muted">${escapeHtml(t("loading"))}</li>`;
  if ($("#ln-pay-table")) $("#ln-pay-table").innerHTML = `<p class="muted">${escapeHtml(t("loading"))}</p>`;
  try {
    walletsCache = await api.listWallets(false).catch(() => []);
    fillWalletSelects();
    const ws = await api.lnWalletState().catch((e) => ({
      state: "UNKNOWN",
      error: e.message || String(e),
    }));
    setLndSetupUi(ws);

    if (ws.needs_init || ws.needs_unlock || ws.state === "NON_EXISTING" || ws.state === "LOCKED") {
      $("#ln-status").textContent = ws.state || t("offline");
      return;
    }

    const [st, bal, ch, pendingWrap, peersWrap, txs, invoices, hist, limits] = await Promise.all([
      api.lnStatus(),
      api.lnBalances(),
      api.lnChannels().catch((e) => ({ error: e.message, channels: [] })),
      api.lnPending().catch(() => ({ pending: {} })),
      api.lnPeers().catch(() => ({ peers: [] })),
      api.lnTransactions().catch(() => ({ transactions: [] })),
      api.lnListInvoices().catch(() => ({ invoices: [] })),
      api.lnHistory().catch(() => ({ payments: [] })),
      api.lnLimits().catch(() => null),
    ]);
    if (st.needs_init || st.needs_unlock) {
      setLndSetupUi({
        needs_init: st.needs_init,
        needs_unlock: st.needs_unlock,
        state: st.wallet_state || ws.state,
      });
      return;
    }
    setLndSetupUi({ needs_init: false, needs_unlock: false, state: st.wallet_state || ws.state });
    renderLnStatus(st);
    renderLnBalances(bal);
    const pending = pendingWrap?.pending || {};
    const peers = peersWrap?.peers || [];
    renderLnHealth(st, ch.channels || [], pending, peers);
    renderPending(pending);
    renderChannels(ch);
    renderPeers(peers);
    lnOnchainRows = txs.transactions || [];
    lnOnchainPage = 0;
    renderLnTxs();
    renderInvoiceList(invoices.invoices || []);
    lnPayRows = hist.payments || [];
    lnPayPage = 0;
    renderLnPayHistory();
    renderLimits(limits);
    if (wizardLndAddr) {
      const addrEl = $("#fund-addr");
      if (addrEl) {
        addrEl.textContent = wizardLndAddr;
        show(addrEl, true);
      }
    }
  } catch (e) {
    $("#ln-status").textContent = String(e);
  }
}

function psbtBodyFromForm(fd) {
  const fee = fd.get("fee_rate_sat_vb");
  return {
    address: String(fd.get("address") || "").trim(),
    amount_sats: Number(fd.get("amount_sats")),
    fee_rate_sat_vb: fee ? Number(fee) : null,
  };
}

function bindUi() {
  $("#btn-theme")?.addEventListener("click", () => {
    theme = theme === "dark" ? "light" : "dark";
    localStorage.setItem("ui_btc_theme", theme);
    applyTheme();
  });

  $$(".nav-btn").forEach((btn) => {
    btn.addEventListener("click", () => navigate(btn.dataset.route));
  });

  $$(".lang-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      setLang(btn.dataset.lang);
      applyTheme();
      if (currentRoute === "wallets") loadWallets();
      if (currentRoute === "vault-detail" && activeVaultId) loadVaultDetail(activeVaultId);
      if (currentRoute === "dashboard") loadDashboard();
      if (currentRoute === "lightning") loadLightning();
    });
  });

  window.addEventListener("hashchange", () => {
    const parsed = parseHash();
    if (parsed.route === currentRoute && parsed.vaultId === activeVaultId) return;
    if (parsed.route === "vault-detail") {
      navigate("vault-detail", { vaultId: parsed.vaultId, skipHash: true });
    } else {
      navigate(parsed.route, { skipHash: true });
    }
  });

  $("#btn-vault-back")?.addEventListener("click", () => navigate("wallets"));

  $("#btn-vault-sync")?.addEventListener("click", async () => {
    if (!activeVaultId) return;
    const btn = $("#btn-vault-sync");
    btn.disabled = true;
    btn.textContent = t("syncing");
    try {
      await api.syncWallet(activeVaultId);
      await loadVaultDetail(activeVaultId);
    } catch (e) {
      setError($("#vault-detail-error"), e);
    } finally {
      btn.disabled = false;
      btn.textContent = t("sync");
    }
  });

  $("#btn-vault-recv")?.addEventListener("click", async () => {
    if (!activeVaultId) return;
    try {
      const r = await api.newAddress(activeVaultId);
      setRecvAddress(r.address);
    } catch (e) {
      setError($("#vault-detail-error"), e);
    }
  });

  $("#btn-vault-send")?.addEventListener("click", () => {
    $("#vault-send-card")?.scrollIntoView({ behavior: "smooth", block: "start" });
    $("#form-vault-psbt input[name=address]")?.focus();
  });

  $("#btn-copy-addr")?.addEventListener("click", async () => {
    if (!vaultRecvAddress) return;
    if (await copyText(vaultRecvAddress)) flashOk($("#vault-copy-ok"));
  });
  $("#vault-recv-addr")?.addEventListener("click", async () => {
    if (!vaultRecvAddress) return;
    if (await copyText(vaultRecvAddress)) flashOk($("#vault-copy-ok"));
  });

  $("#form-login").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#login-error"), null);
    try {
      await api.login(fd.get("username"), fd.get("password"));
      if (await requireAuth()) navigate(parseHash().route === "login" ? "dashboard" : parseHash().route, {
        vaultId: parseHash().vaultId,
      });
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
  $("#toggle-archived")?.addEventListener("change", (ev) => {
    showArchived = !!ev.target.checked;
    loadWallets();
  });

  $("#form-create-xpub").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#create-xpub-error"), null);
    try {
      await api.createWalletFromXpub({
        name: fd.get("name"),
        script_type: fd.get("script_type"),
        fingerprint: fd.get("fingerprint"),
        account_path: null,
        xpub: fd.get("xpub"),
        notes: fd.get("notes") || null,
      });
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
    try {
      await api.createWallet({
        name: fd.get("name"),
        kind: fd.get("kind"),
        descriptor: fd.get("descriptor"),
        change_descriptor: showChange ? fd.get("change_descriptor") || null : null,
        notes: fd.get("notes") || null,
      });
      ev.target.reset();
      setCreateMode(null);
      loadWallets();
    } catch (e) {
      setError($("#create-wallet-error"), e);
    }
  });

  $("#form-vault-psbt")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    if (!activeVaultId) return;
    setError($("#vault-psbt-error"), null);
    try {
      const res = await api.createPsbt(activeVaultId, psbtBodyFromForm(new FormData(ev.target)));
      vaultPsbtBase64 = res.psbt_base64 || "";
      $("#vault-psbt-out").value = vaultPsbtBase64;
      $("#btn-vault-dl-psbt").disabled = !vaultPsbtBase64;
      $("#btn-vault-copy-psbt").disabled = !vaultPsbtBase64;
      renderPreview($("#vault-psbt-preview"), res);
      setChip($("#vault-send-state"), "waiting");
    } catch (e) {
      setError($("#vault-psbt-error"), e);
    }
  });

  $("#btn-vault-dl-psbt")?.addEventListener("click", () => {
    if (vaultPsbtBase64) downloadText("ui_btc-unsigned.psbt", vaultPsbtBase64);
  });
  $("#btn-vault-copy-psbt")?.addEventListener("click", async () => {
    if (vaultPsbtBase64 && (await copyText(vaultPsbtBase64))) flashOk($("#vault-psbt-copied"));
  });

  $("#form-vault-finalize")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    if (!activeVaultId) return;
    const fd = new FormData(ev.target);
    setError($("#vault-finalize-error"), null);
    setInfo($("#vault-finalize-info"), null);
    try {
      const res = await api.finalizePsbt(activeVaultId, {
        psbt_base64: fd.get("psbt_base64"),
        broadcast: fd.get("broadcast") === "on",
      });
      if (!res.finalized) {
        setChip($("#vault-send-state"), "partial");
        setInfo($("#vault-finalize-info"), res.message || t("state_partial"));
        return;
      }
      if (res.broadcasted && res.txid) {
        setChip($("#vault-send-state"), "broadcast");
        setInfo($("#vault-finalize-info"), res.message || t("state_broadcast"));
        renderTxidBox($("#vault-txid-box"), res.txid);
      } else {
        setChip($("#vault-send-state"), "finalized");
        setInfo($("#vault-finalize-info"), res.message || t("state_finalized"));
        renderTxidBox($("#vault-txid-box"), res.txid);
      }
    } catch (e) {
      setError($("#vault-finalize-error"), e);
    }
  });

  $("#form-vault-admin")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    if (!activeVaultId) return;
    setError($("#vault-admin-error"), null);
    try {
      await api.updateWallet(activeVaultId, {
        name: $("#vault-admin-name").value,
        notes: $("#vault-admin-notes").value,
      });
      $("#vault-admin-ok").textContent = t("vault_saved");
      flashOk($("#vault-admin-ok"));
      await loadVaultDetail(activeVaultId);
    } catch (e) {
      setError($("#vault-admin-error"), e);
    }
  });

  $("#btn-vault-archive")?.addEventListener("click", async () => {
    if (!activeVaultId) return;
    const next = !vaultArchived;
    if (next) {
      const ok = await confirmModal({
        title: t("archive"),
        bodyHtml: `<p>${escapeHtml(t("confirm_archive"))}</p>`,
        okLabel: t("archive"),
      });
      if (!ok) return;
    }
    try {
      await api.updateWallet(activeVaultId, { archived: next });
      if (next) navigate("wallets");
      else loadVaultDetail(activeVaultId);
    } catch (e) {
      setError($("#vault-admin-error"), e);
    }
  });

  $("#btn-vault-export")?.addEventListener("click", async () => {
    if (!activeVaultId) return;
    try {
      const data = await api.exportWallet(activeVaultId);
      downloadText(`ui_btc-vault-${activeVaultId}.json`, JSON.stringify(data, null, 2));
      $("#vault-admin-ok").textContent = t("export_ok");
      flashOk($("#vault-admin-ok"));
    } catch (e) {
      setError($("#vault-admin-error"), e);
    }
  });

  bindDropzone($("#vault-psbt-drop"), $("#vault-psbt-file"), $("#vault-signed-psbt"));
  bindDropzone($("#fund-drop"), $("#fund-file"), $("#fund-signed"));

  $("#form-ln-peer")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#ln-peer-error"), null);
    setInfo($("#ln-peer-info"), null);
    try {
      await api.lnConnectPeer({ peer: String(fd.get("peer") || "").trim() });
      setInfo($("#ln-peer-info"), t("ch_connected"));
      ev.target.reset();
      loadLightning();
    } catch (e) {
      setError($("#ln-peer-error"), e);
    }
  });

  $("#form-ln-open")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const peer = String(fd.get("peer") || "").trim();
    const local = Number(fd.get("local_sats"));
    const push = Number(fd.get("push_sats") || 0);
    const rate = fd.get("sat_per_vbyte") ? Number(fd.get("sat_per_vbyte")) : null;
    const priv = fd.get("private") === "on";
    setError($("#ln-open-error"), null);
    setInfo($("#ln-open-info"), null);
    const extra = push > 0 ? `<p class="warn-line">${escapeHtml(t("ch_push_warn"))}</p>` : "";
    const ok = await confirmModal({
      title: t("confirm_open_ch"),
      danger: true,
      bodyHtml: `
        <p class="warn-line">${escapeHtml(t("ch_open_warn"))}</p>
        ${extra}
        <dl class="preview-dl">
          <dt>${escapeHtml(t("ch_peer"))}</dt><dd class="mono">${escapeHtml(peer)}</dd>
          <dt>${escapeHtml(t("ch_capacity"))}</dt><dd class="mono">${escapeHtml(fmtSats(local))}</dd>
          <dt>${escapeHtml(t("ch_push"))}</dt><dd class="mono">${escapeHtml(fmtSats(push))}</dd>
          <dt>${escapeHtml(t("fee_sat_vb"))}</dt><dd class="mono">${escapeHtml(rate || t("fee_none"))}</dd>
        </dl>`,
      okLabel: t("ch_open_btn"),
    });
    if (!ok) return;
    try {
      const res = await api.lnOpenChannel({
        peer,
        local_sats: local,
        push_sats: push,
        sat_per_vbyte: rate,
        private: priv,
      });
      setInfo($("#ln-open-info"), t("ch_opened"));
      renderTxidBox($("#ln-open-txid"), res.funding_txid || res.channel_point);
      ev.target.reset();
      loadLightning();
    } catch (e) {
      setError($("#ln-open-error"), e);
    }
  });

  $("#btn-refresh-ln").addEventListener("click", loadLightning);

  $("#btn-lnd-address").addEventListener("click", async () => {
    try {
      const r = await api.lnAddress();
      if (r.error) {
        $("#lnd-address-out").textContent = r.error;
        return;
      }
      lndRecvAddr = r.address || "";
      $("#lnd-address-out").textContent = lndRecvAddr;
      const box = $("#lnd-recv-box");
      show(box, !!lndRecvAddr);
      const qr = $("#lnd-recv-qr");
      if (qr && lndRecvAddr) qr.src = api.qrUrl(lndRecvAddr);
    } catch (e) {
      $("#lnd-address-out").textContent = friendlyErr(e);
    }
  });
  $("#btn-copy-lnd-addr")?.addEventListener("click", async () => {
    if (lndRecvAddr) await copyText(lndRecvAddr);
  });
  $("#lnd-address-out")?.addEventListener("click", async () => {
    if (lndRecvAddr) await copyText(lndRecvAddr);
  });

  $("#form-lnd-send")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const address = String(fd.get("address") || "").trim();
    const amount = Number(fd.get("amount_sats"));
    const rate = fd.get("sat_per_vbyte") ? Number(fd.get("sat_per_vbyte")) : null;
    setError($("#lnd-send-error"), null);
    setInfo($("#lnd-send-info"), null);
    const ok = await confirmModal({
      title: t("confirm_send_hot"),
      danger: true,
      bodyHtml: `
        <p class="warn-line">${escapeHtml(t("send_hot_hint"))}</p>
        <dl class="preview-dl">
          <dt>${escapeHtml(t("dest_preview"))}</dt><dd class="mono">${escapeHtml(address)}</dd>
          <dt>${escapeHtml(t("preview_amount"))}</dt><dd class="mono">${escapeHtml(fmtSats(amount))}</dd>
          <dt>${escapeHtml(t("fee_sat_vb"))}</dt><dd class="mono">${escapeHtml(rate || t("fee_none"))}</dd>
        </dl>`,
      okLabel: t("ln_send"),
    });
    if (!ok) return;
    try {
      const res = await api.lnSendCoins({
        address,
        amount_sats: amount,
        sat_per_vbyte: rate,
      });
      setInfo($("#lnd-send-info"), res.note || "OK");
      renderTxidBox($("#lnd-send-txid"), res.txid);
      ev.target.reset();
      loadLightning();
    } catch (e) {
      setError($("#lnd-send-error"), e);
    }
  });

  $("#btn-fund-addr")?.addEventListener("click", async () => {
    setError($("#fund-error"), null);
    try {
      const r = await api.lnAddress();
      if (r.error) {
        setError($("#fund-error"), r.error);
        return;
      }
      wizardLndAddr = r.address || "";
      const el = $("#fund-addr");
      if (el) {
        el.textContent = wizardLndAddr;
        show(el, !!wizardLndAddr);
      }
    } catch (e) {
      setError($("#fund-error"), e);
    }
  });

  $("#form-fund-psbt")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    setError($("#fund-error"), null);
    if (!wizardLndAddr) {
      setError($("#fund-error"), t("fund_gen_addr"));
      return;
    }
    const vaultId = $("#fund-vault-select")?.value;
    if (!vaultId) return;
    const fd = new FormData(ev.target);
    try {
      const res = await api.createPsbt(vaultId, {
        address: wizardLndAddr,
        amount_sats: Number(fd.get("amount_sats")),
        fee_rate_sat_vb: fd.get("fee_rate_sat_vb") ? Number(fd.get("fee_rate_sat_vb")) : null,
      });
      fundPsbtBase64 = res.psbt_base64 || "";
      $("#btn-fund-dl").disabled = !fundPsbtBase64;
      $("#btn-fund-copy").disabled = !fundPsbtBase64;
      renderPreview($("#fund-preview"), res);
      const hint = $("#fund-sign-hint");
      if (hint) hint.hidden = false;
    } catch (e) {
      setError($("#fund-error"), e);
    }
  });

  $("#btn-fund-dl")?.addEventListener("click", () => {
    if (fundPsbtBase64) downloadText("ui_btc-vault-to-lnd.psbt", fundPsbtBase64);
  });
  $("#btn-fund-copy")?.addEventListener("click", async () => {
    if (fundPsbtBase64) await copyText(fundPsbtBase64);
  });

  $("#form-fund-finalize")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const vaultId = $("#fund-vault-select")?.value;
    const signed = $("#fund-signed")?.value;
    setError($("#fund-fin-error"), null);
    setInfo($("#fund-fin-info"), null);
    if (!vaultId || !signed) return;
    try {
      const res = await api.finalizePsbt(vaultId, { psbt_base64: signed, broadcast: true });
      setInfo($("#fund-fin-info"), res.message || "OK");
      renderTxidBox($("#fund-txid"), res.txid);
      if (res.broadcasted) loadLightning();
    } catch (e) {
      setError($("#fund-fin-error"), e);
    }
  });

  $("#form-ln-invoice")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    setError($("#invoice-error"), null);
    try {
      const inv = await api.lnAddInvoice({
        amount_sats: Number(fd.get("amount_sats")),
        memo: fd.get("memo") || null,
        expiry_secs: fd.get("expiry_secs") ? Number(fd.get("expiry_secs")) : 3600,
      });
      showLiveInvoice(inv);
      startInvoicePoll(inv.r_hash_hex);
      api.lnListInvoices().then((r) => renderInvoiceList(r.invoices || [])).catch(() => {});
    } catch (e) {
      setError($("#invoice-error"), e);
    }
  });

  $("#btn-copy-bolt11")?.addEventListener("click", async () => {
    if (liveBolt11 && (await copyText(liveBolt11))) {
      $("#btn-copy-bolt11").textContent = t("copied");
      setTimeout(() => {
        $("#btn-copy-bolt11").textContent = t("copy_bolt11");
      }, 1500);
    }
  });

  $("#btn-decode-pay")?.addEventListener("click", async () => {
    const payReq = $("#pay-req-input")?.value.trim();
    setError($("#pay-error"), null);
    if (!payReq) return;
    try {
      decodedPay = await api.lnDecodePayReq(payReq);
      renderDecodedPay(decodedPay);
    } catch (e) {
      decodedPay = null;
      setError($("#pay-error"), e);
    }
  });

  $("#form-ln-pay")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const payReq = String(fd.get("pay_req") || "").trim();
    const feeLimit = fd.get("fee_limit_sats") ? Number(fd.get("fee_limit_sats")) : null;
    setError($("#pay-error"), null);
    setInfo($("#pay-info"), null);
    try {
      if (!decodedPay) {
        decodedPay = await api.lnDecodePayReq(payReq);
        renderDecodedPay(decodedPay);
      }
      const ok = await confirmModal({
        title: t("confirm_pay_ln"),
        danger: true,
        bodyHtml: `
          <p class="warn-line">${escapeHtml(t("send_hot_hint"))}</p>
          <dl class="preview-dl">
            <dt>${escapeHtml(t("pay_dest"))}</dt><dd class="mono">${escapeHtml(decodedPay?.destination || "—")}</dd>
            <dt>${escapeHtml(t("preview_amount"))}</dt><dd class="mono">${escapeHtml(fmtSats(decodedPay?.num_satoshis))}</dd>
            <dt>${escapeHtml(t("invoice_memo"))}</dt><dd>${escapeHtml(decodedPay?.description || "—")}</dd>
            <dt>${escapeHtml(t("pay_fee_limit"))}</dt><dd class="mono">${escapeHtml(feeLimit != null ? fmtSats(feeLimit) : t("fee_none"))}</dd>
          </dl>`,
        okLabel: t("pay_submit"),
      });
      if (!ok) return;
      const res = await api.lnPay({ pay_req: payReq, fee_limit_sats: feeLimit });
      setInfo(
        $("#pay-info"),
        res.payment_hash ? `${t("pay_ok")} · ${res.payment_hash}` : t("pay_ok"),
      );
    } catch (e) {
      setError($("#pay-error"), e);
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
    const mnemonic = rawMn ? rawMn.split(/\s+/).filter(Boolean) : null;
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
  applyTheme();
  setCreateMode(null);
  bindUi();
  if (await requireAuth()) {
    const parsed = parseHash();
    navigate(parsed.route, { vaultId: parsed.vaultId, skipHash: true });
  }
}

boot();
