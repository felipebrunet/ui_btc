#!/usr/bin/env bash
# Light profile: vault Electrum + LND Neutrino. Does not start LND.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BTC_CLIENTS="${BTC_CLIENTS:-$HOME/projects/btc_clients}"
LNDDIR="$BTC_CLIENTS/data/lnd-mainnet"
PASSWORD="${1:-}"

if [[ -z "$PASSWORD" ]]; then
  echo "usage: $0 <ui-password>" >&2
  echo "Start LND first:  $BTC_CLIENTS/start-lnd-mainnet-neutrino.sh" >&2
  exit 1
fi

MAC="$LNDDIR/data/chain/bitcoin/mainnet/admin.macaroon"
TLS="$LNDDIR/tls.cert"
if [[ ! -f "$TLS" ]]; then
  echo "LND tls.cert not found at $TLS" >&2
  echo "Start Neutrino LND:  $BTC_CLIENTS/start-lnd-mainnet-neutrino.sh" >&2
  exit 1
fi

cd "$ROOT"
exec cargo run -- \
  --mainnet --electrum --lnd-neutrino \
  --password "$PASSWORD" \
  --lnd-macaroon "$MAC" \
  --lnd-tls-cert "$TLS"
