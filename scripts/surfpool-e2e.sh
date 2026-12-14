#!/usr/bin/env bash
# Surfpool mainnet-fork integration test: real pump AMM + real canonical pool,
# real sell_v2 liquidation CPI. Run inside WSL from the build copy, after
# `anchor build`:  bash scripts/wsl-run.sh 'anchor build && bash scripts/surfpool-e2e.sh'
# Three cases, each on a fresh fork:
#   1. default manipulation k (0.35): a 0.5 SOL loan against ~2.5 SOL (inside the default cap);
#   2. admin raises the market's k to its 0.8 ceiling (set_manip_k): a 2 SOL loan against ~10 SOL;
#   3. Diamond (SPEC §3.6) at the default k: default after maturity + grace and one braked
#      slice through sell_v2, then a −70% crash with no price path and a full repay.
# `--owner-spec`: the owner-spec drills of ops/lug/OWNER-SPEC.md (young coin with no wait +
# FreshBudget rug, self-dump at 83% LTV, gap rug on a coin ≥ 7 d, dust loan), one fresh fork each.
# `--keep` (scripts/localnet.sh): stop after listing + funding a borrower, write
# .keys/localnet-state.json and keep Surfpool running on $PORT.
# Uses throwaway keys in program/.keys (gitignored). Never touches mainnet state:
# Surfpool only *reads* mainnet accounts and keeps every write local.
set -euo pipefail
cd "$(dirname "$0")/.."
BUILD=$PWD
# the Windows checkout this build mirror came from (/root/lend-lab/<name> ← C:\tech\lend-lab\<name>)
WIN=/mnt/c/tech/lend-lab/$(basename "$BUILD")
KEYS=$WIN/.keys
PORT=${SURFPOOL_PORT:-18899}
RPC=http://127.0.0.1:$PORT
mkdir -p "$KEYS"
[ -f "$KEYS/deployer.json" ] || solana-keygen new --no-bip39-passphrase --silent -o "$KEYS/deployer.json"
DEPLOYER=$(solana-keygen pubkey "$KEYS/deployer.json")
export NVM_DIR="$HOME/.nvm"; . "$NVM_DIR/nvm.sh" >/dev/null
# dist/ is gitignored: rebuild it from the current IDL so the client never sends a stale layout
(cd "$WIN/clients/ts" && npm run build >/dev/null)

SP=""
trap '[ -n "$SP" ] && kill $SP 2>/dev/null || true' EXIT
start_fork() {
  if ss -ltn | grep -q ":$PORT "; then
    echo "port $PORT busy: stop the old Surfpool first (bash scripts/stop-surfpool.sh)"; exit 1
  fi
  LOG=$(mktemp -d)/surfpool.log
  surfpool start --no-tui --no-studio --no-deploy -y \
    --rpc-url "${UPSTREAM_RPC:-https://api.mainnet-beta.solana.com}" \
    --port "$PORT" --ws-port $((PORT + 1)) --tpu-quic-port 0 >"$LOG" 2>&1 &
  SP=$!
  for i in $(seq 1 60); do
    curl -s -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getHealth"}' "$RPC" | grep -q ok && break
    sleep 1
  done
  curl -s -X POST -H 'content-type: application/json' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"surfnet_setAccount\",\"params\":[\"$DEPLOYER\",{\"lamports\":100000000000000}]}" "$RPC" >/dev/null
  solana program deploy --use-rpc -u "$RPC" --keypair "$KEYS/deployer.json" \
    --program-id "$KEYS/vouch-keypair.json" --upgrade-authority "$KEYS/deployer.json" \
    "$BUILD/target/deploy/vouch.so"
  solana program show -u "$RPC" "$(solana-keygen pubkey "$KEYS/vouch-keypair.json")"
}
stop_fork() {
  kill "$SP" 2>/dev/null || true
  wait "$SP" 2>/dev/null || true
  SP=""
  for i in $(seq 1 20); do ss -ltn | grep -q ":$PORT " || break; sleep 1; done
}

cd "$WIN/clients/ts"
if [ "${1:-}" = "--keep" ]; then
  start_fork
  SURFPOOL_RPC=$RPC DEPLOYER_KEYPAIR="$KEYS/deployer.json" KEYS_DIR="$KEYS" E2E_MODE=setup node e2e/surfpool-liquidation.mjs
  echo "localnet ready on $RPC (state: $KEYS/localnet-state.json); Ctrl-C to stop"
  wait $SP
elif [ "${1:-}" = "--owner-spec" ]; then
  for drill in ${OWNER_SPEC_DRILLS:-young selfdump rug dust slide}; do
    echo "=== owner-spec drill: $drill"
    start_fork
    SURFPOOL_RPC=$RPC DEPLOYER_KEYPAIR="$KEYS/deployer.json" E2E_DRILL=$drill node e2e/surfpool-owner-spec.mjs
    stop_fork
  done
else
  echo "=== case 1: default k, 0.5 SOL loan"
  start_fork
  SURFPOOL_RPC=$RPC DEPLOYER_KEYPAIR="$KEYS/deployer.json" E2E_PRINCIPAL_SOL=0.5 E2E_COLLATERAL_SOL=2.5 node e2e/surfpool-liquidation.mjs
  stop_fork
  echo "=== case 2: admin-raised k = 0.8 (MAX_MANIP_K_BPS), 2 SOL loan"
  start_fork
  SURFPOOL_RPC=$RPC DEPLOYER_KEYPAIR="$KEYS/deployer.json" E2E_K_BPS=8000 E2E_PRINCIPAL_SOL=2 E2E_COLLATERAL_SOL=10 node e2e/surfpool-liquidation.mjs
  stop_fork
  echo "=== case 3: Diamond default slice, and no liquidation at -70%"
  start_fork
  SURFPOOL_RPC=$RPC DEPLOYER_KEYPAIR="$KEYS/deployer.json" node e2e/surfpool-diamond.mjs
  stop_fork
fi
