#!/usr/bin/env bash
# Build the gitignored test fixtures that are not fetched from mainnet
# (scripts/fetch-fixtures.sh fetches the rest):
#   - fake on-chain programs for test_malicious_cpi.rs
#       programs/vouch/tests/fake_programs/{fake_amm,fake_token} -> fixtures/fake_*.so
#   - the upgrade baseline for test_upgrade.rs: the frozen pre-deploy layout
#       commit $OLD_COMMIT -> fixtures/vouch_$OLD_COMMIT.so (layouts freeze at the first
#       deploy; move this to the deployed commit once there is one)
# Run inside WSL from any copy of program/ (TOOLCHAIN.md). The old build needs git history:
# VOUCH_GIT names a checkout with a .git directory (default: this copy if it has one,
# else /mnt/c/tech/lend-lab/program).
#   - the mainnet release binary for test_upgrade.rs's Limits leg: copied from MAINNET_SO
#       (default: the bda5988 rollback artifact) -> fixtures/vouch_bda5988.so, SHA-256 checked
# Usage: bash scripts/build-test-fixtures.sh [fakes|old|mainnet|all]
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
FIX=$ROOT/programs/vouch/tests/fixtures
FAKES=$ROOT/programs/vouch/tests/fake_programs
OLD_COMMIT=e09c1ae
WHAT=${1:-all}
mkdir -p "$FIX"

build_fake() { # crate feature(optional) output-name
  local crate=$1 feature=$2 out=$3
  local dir="$FAKES/$crate/target/deploy-${feature:-default}"
  cargo-build-sbf --arch v3 --manifest-path "$FAKES/$crate/Cargo.toml" --sbf-out-dir "$dir" \
    ${feature:+--features "$feature"}
  cp "$dir/$crate.so" "$FIX/$out"
}

if [ "$WHAT" = fakes ] || [ "$WHAT" = all ]; then
  for f in nopay reenter_repay reenter_liquidate drain drain_noclose; do
    build_fake fake_amm "$f" "fake_amm_$f.so"
  done
  build_fake fake_token "" fake_token.so
fi

if [ "$WHAT" = old ] || [ "$WHAT" = all ]; then
  GIT=${VOUCH_GIT:-}
  if [ -z "$GIT" ]; then
    if [ -d "$ROOT/.git" ]; then GIT=$ROOT; else GIT=/mnt/c/tech/lend-lab/program; fi
  fi
  g() { git -c safe.directory='*' -C "$GIT" "$@"; }
  SRC=$(mktemp -d "/tmp/vouch-$OLD_COMMIT-XXXXXX")
  rmdir "$SRC"
  g worktree add --detach "$SRC" "$OLD_COMMIT"
  trap 'g worktree remove --force "$SRC" || true' EXIT
  # Build outside /mnt/c (TOOLCHAIN gotcha 4); seed deps from this copy's target/.
  BUILD=${OLD_BUILD_DIR:-$HOME/vouch-build-$OLD_COMMIT}
  mkdir -p "$BUILD"
  rsync -a --delete --exclude target --exclude .git --exclude node_modules "$SRC/" "$BUILD/"
  if [ ! -d "$BUILD/target" ] && [ -d "$ROOT/target" ]; then cp -r "$ROOT/target" "$BUILD/"; fi
  (cd "$BUILD" && anchor build --no-idl)
  cp "$BUILD/target/deploy/vouch.so" "$FIX/vouch_$OLD_COMMIT.so"
fi

if [ "$WHAT" = mainnet ] || [ "$WHAT" = all ]; then
  SRC_SO=${MAINNET_SO:-/mnt/c/tech/lend-lab/ops/mainnet/rollback/bda5988/vouch.so}
  WANT=18031ce5a1e63091bdc7fd5fb7b77500b4dd88b4184cbb5d31152b459a617634
  GOT=$(sha256sum "$SRC_SO" | cut -d' ' -f1)
  [ "$GOT" = "$WANT" ] || { echo "mainnet fixture: $SRC_SO has sha256 $GOT, want $WANT" >&2; exit 3; }
  cp "$SRC_SO" "$FIX/vouch_bda5988.so"
fi

ls -la "$FIX"
