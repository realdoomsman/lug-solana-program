#!/usr/bin/env bash
# Release gate (internal review 7, R7-I6; RUNBOOK-DEPLOY §2 step 1, READINESS P-7).
# The `devnet-gates` compile guard (lib.rs) only lets a lowered-gates build compile with
# DEVNET_PROGRAM_ID, so it protects mainnet only once the mainnet build's `declare_id!` is a
# different key. This check fails while `declare_id!` or Anchor.toml `[programs.mainnet]`
# still name the devnet key, or if DEVNET_PROGRAM_ID itself was edited.
# Run from any copy of program/ before the release builds:  bash scripts/check-release-id.sh
# Until P-7 lands it fails by design (the RC still carries the dev key).
set -euo pipefail
cd "$(dirname "$0")/.."
DEV=5ngdqLkba9i6Vy8Yaj7bq2d7CUZCZ7RyQ4MHcBrXgiBC
id=$(sed -n 's/^declare_id!("\([1-9A-HJ-NP-Za-km-z]*\)");.*/\1/p' programs/vouch/src/lib.rs)
const=$(sed -n 's/^pub const DEVNET_PROGRAM_ID: Pubkey = pubkey!("\([1-9A-HJ-NP-Za-km-z]*\)");.*/\1/p' programs/vouch/src/constants.rs)
mainnet=$(awk '/^\[programs\.mainnet\]/{f=1;next} /^\[/{f=0} f && /^vouch *=/{gsub(/[" \r]/,"",$0); sub(/^vouch=/,"",$0); print}' Anchor.toml)
fail=0
[ -n "$id" ] || { echo "check-release-id: no declare_id! found in lib.rs" >&2; exit 2; }
if [ "$const" != "$DEV" ]; then
  echo "FAIL: constants::DEVNET_PROGRAM_ID is '$const', must stay $DEV (P-7 never edits it)" >&2; fail=1
fi
if [ "$id" = "$DEV" ]; then
  echo "FAIL: declare_id! is still the devnet key $DEV (P-7 not done)" >&2; fail=1
fi
if [ -z "$mainnet" ]; then
  echo "FAIL: Anchor.toml has no [programs.mainnet] vouch entry" >&2; fail=1
elif [ "$mainnet" != "$id" ]; then
  echo "FAIL: Anchor.toml [programs.mainnet] vouch = $mainnet differs from declare_id! $id" >&2; fail=1
fi
[ "$fail" = 0 ] || exit 1
echo "check-release-id: OK (declare_id! $id, DEVNET_PROGRAM_ID $const)"
