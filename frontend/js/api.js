/** Thin fetch wrapper: cookies (session) + JSON. */

export class ApiError extends Error {
  constructor(status, body) {
    super(body?.message || body?.error || `HTTP ${status}`);
    this.status = status;
    this.body = body;
  }
}

async function request(path, options = {}) {
  const opts = {
    credentials: "same-origin",
    headers: {
      Accept: "application/json",
      ...(options.body ? { "Content-Type": "application/json" } : {}),
      ...options.headers,
    },
    ...options,
  };
  if (opts.body && typeof opts.body === "object" && !(opts.body instanceof FormData)) {
    opts.body = JSON.stringify(opts.body);
  }
  const res = await fetch(`/api${path}`, opts);
  const text = await res.text();
  let data = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { message: text };
    }
  }
  if (!res.ok) {
    throw new ApiError(res.status, data);
  }
  return data;
}

export const api = {
  health: () => request("/health"),
  login: (username, password) =>
    request("/auth/login", { method: "POST", body: { username, password } }),
  logout: () => request("/auth/logout", { method: "POST" }),
  me: () => request("/auth/me"),
  nodeStatus: () => request("/node/status"),
  /** @returns {{ configured_network, configured_network_name, chain_source, chain_endpoint, bitcoind_rpc, lnd_rest, lnd_bitcoin_backend, bitcoin, lightning }} */
  listWallets: (includeArchived = false) =>
    request(`/wallets${includeArchived ? "?include_archived=true" : ""}`),
  createWallet: (body) => request("/wallets", { method: "POST", body }),
  createWalletFromXpub: (body) => request("/wallets/from_xpub", { method: "POST", body }),
  updateWallet: (id, body) => request(`/wallets/${id}`, { method: "PATCH", body }),
  exportWallet: (id) => request(`/wallets/${id}/export`),
  deleteWallet: (id) => request(`/wallets/${id}`, { method: "DELETE" }),
  getVaultDetail: (id) => request(`/wallets/${id}/detail`),
  syncWallet: (id) => request(`/wallets/${id}/sync`, { method: "POST" }),
  newAddress: (id) => request(`/wallets/${id}/address`, { method: "POST" }),
  createPsbt: (id, body) => request(`/wallets/${id}/psbt`, { method: "POST", body }),
  finalizePsbt: (id, body) =>
    request(`/wallets/${id}/psbt/finalize`, { method: "POST", body }),
  /** Auth-protected QR as SVG (use as <img src>). */
  qrUrl: (text) => `/api/qr?text=${encodeURIComponent(text)}`,
  lnStatus: () => request("/lightning/status"),
  lnBalances: () => request("/lightning/balances"),
  lnChannels: () => request("/lightning/channels"),
  lnPending: () => request("/lightning/channels/pending"),
  lnPeers: () => request("/lightning/peers"),
  lnConnectPeer: (body) => request("/lightning/peers", { method: "POST", body }),
  lnOpenChannel: (body) => request("/lightning/channels/open", { method: "POST", body }),
  lnCloseChannel: (body) => request("/lightning/channels/close", { method: "POST", body }),
  lnAddress: () => request("/lightning/address", { method: "POST" }),
  lnWalletState: () => request("/lightning/wallet"),
  lnWalletInit: (body) => request("/lightning/wallet/init", { method: "POST", body }),
  lnWalletUnlock: (body) =>
    request("/lightning/wallet/unlock", { method: "POST", body }),
  lnSendCoins: (body) => request("/lightning/sendcoins", { method: "POST", body }),
  lnTransactions: () => request("/lightning/transactions"),
  lnLimits: () => request("/lightning/limits"),
  lnAddInvoice: (body) => request("/lightning/invoices", { method: "POST", body }),
  lnListInvoices: () => request("/lightning/invoices"),
  lnLookupInvoice: (rHash) => request(`/lightning/invoices/${encodeURIComponent(rHash)}`),
  lnDecodePayReq: (pay_req) =>
    request("/lightning/payreq/decode", { method: "POST", body: { pay_req } }),
  lnPay: (body) => request("/lightning/pay", { method: "POST", body }),
  lnHistory: () => request("/lightning/history"),
};
