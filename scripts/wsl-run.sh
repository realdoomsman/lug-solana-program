#!/usr/bin/env bash
# Run a command inside WSL against this checkout's build mirror /root/lend-lab/<checkout-name>
# (program -> /root/lend-lab/program, wt-foo -> /root/lend-lab/wt-foo).
# Usage (from Windows bash): bash scripts/wsl-run.sh '<command>'
# The checkout is synced first with git via /c/tech/lend-lab/scripts/wsl-sync.sh
# (never rsync --delete; TOOLCHAIN.md safety rules). Builds on /mnt/c are slow (TOOLCHAIN gotcha 4).
# Cargo.lock, golden vectors and the generated IDL/types are copied back into this checkout.
set -euo pipefail
CMD="$1"
ROOT=$(cd "$(dirname "$0")/.." && pwd)
NAME=$(basename "$ROOT")
[[ "$NAME" =~ ^[A-Za-z0-9._-]+$ ]] || { echo "wsl-run: bad checkout name '$NAME'" >&2; exit 2; }
P=${ROOT//\\//}
if [[ "$P" =~ ^([A-Za-z]):(/.*)$ ]] || [[ "$P" =~ ^/([A-Za-z])(/.*)$ ]]; then
  D=${BASH_REMATCH[1]}; WIN="/mnt/${D,,}${BASH_REMATCH[2]}"
else
  WIN=""
fi
[ -n "$WIN" ] && [ "$WIN" != / ] || { echo "wsl-run: could not map '$ROOT' into WSL" >&2; exit 2; }
bash /c/tech/lend-lab/scripts/wsl-sync.sh "$ROOT" "$NAME"
# Script goes over stdin: wsl.exe re-parses argv as a Windows command line and mangles quotes.
wsl -d Ubuntu-24.04 -u root -- bash -s -- "/root/lend-lab/$NAME" "$WIN" <<EOF
set -u
MIR="\$1"; WIN="\$2"
[ -n "\$MIR" ] && [ -n "\$WIN" ] && [ "\$WIN" != / ] || exit 2
source /mnt/c/tech/lend-lab/scripts/wsl-env.sh
cd "\$MIR" || exit 2
# stdin is this script itself: give CMD /dev/null so a stdin-reading child (node, surfpool, cat)
# cannot swallow the copy-back lines below. set +u: CMD runs with the old (non-strict) semantics.
set +u
( $CMD ) </dev/null; rc=\$?
cp Cargo.lock "\$WIN/Cargo.lock"
if [ -f programs/vouch/tests/fixtures/golden-vectors.json ]; then cp programs/vouch/tests/fixtures/golden-vectors.json "\$WIN/programs/vouch/tests/fixtures/"; fi
if [ -f target/idl/vouch.json ]; then mkdir -p "\$WIN/idl" && cp target/idl/vouch.json "\$WIN/idl/vouch.json"; fi
if [ -f target/types/vouch.ts ]; then cp target/types/vouch.ts "\$WIN/idl/vouch.ts"; fi
exit \$rc
EOF
