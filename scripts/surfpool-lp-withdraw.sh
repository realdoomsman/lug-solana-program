#!/usr/bin/env bash
# F-5: PumpSwap withdraw payout check on a Surfpool mainnet fork (no VOUCH deploy needed).
# Run inside WSL from the build copy: bash scripts/surfpool-lp-withdraw.sh
# Surfpool only reads mainnet; every write (the LP account handover, the withdraw) stays local.
set -euo pipefail
cd "$(dirname "$0")/.."
WIN=/mnt/c/tech/lend-lab/program
PORT=${SURFPOOL_PORT:-18899}
RPC=http://127.0.0.1:$PORT
if ss -ltn | grep -q ":$PORT "; then
  echo "port $PORT busy: stop the old Surfpool first (bash scripts/stop-surfpool.sh)"; exit 1
fi
LOG=$(mktemp -d)/surfpool.log
surfpool start --no-tui --no-studio --no-deploy -y \
  --rpc-url "${UPSTREAM_RPC:-https://api.mainnet-beta.solana.com}" \
  --port "$PORT" --ws-port $((PORT + 1)) --tpu-quic-port 0 >"$LOG" 2>&1 &
SP=$!
trap 'kill $SP 2>/dev/null || true' EXIT
for i in $(seq 1 60); do
  curl -s -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' "$RPC" | grep -q ok && break
  sleep 1
done
export NVM_DIR="$HOME/.nvm"; . "$NVM_DIR/nvm.sh" >/dev/null
cd "$WIN/clients/ts"
npm run build >/dev/null
SURFPOOL_RPC=$RPC node e2e/surfpool-lp-withdraw.mjs
