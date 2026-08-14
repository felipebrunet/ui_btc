#!/usr/bin/env bash
# Core / regtest: vault + LND via local bitcoind. Does not start bitcoind/LND.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BTC_CLIENTS="${BTC_CLIENTS:-$HOME/projects/btc_clients}"
PASSWORD="${1:-}"

if [[ -z "$PASSWORD" ]]; then
  echo "usage: $0 <ui-password>" >&2
  echo "Start the stack first:  $BTC_CLIENTS/start-regtest.sh" >&2
  exit 1
fi

cd "$ROOT"
# config.toml (if present) supplies btc_clients cookie/macaroon; flags set the network.
exec cargo run -- --regtest --password "$PASSWORD"
