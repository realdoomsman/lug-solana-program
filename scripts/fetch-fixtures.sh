#!/usr/bin/env bash
# Snapshot mainnet pump accounts + the pump AMM program binary for tests (read-only RPC).
# Run from program/ in WSL (or any shell with python3 + solana CLI).
set -euo pipefail
cd "$(dirname "$0")/.."
python3 tests/fixtures/fetch.py ${1:+"$1"}
solana program dump -u "${RPC_URL:-https://api.mainnet-beta.solana.com}" \
  pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA programs/vouch/tests/fixtures/pump_amm.so
ls -la programs/vouch/tests/fixtures/
# SPL ATA program: litesvm 0.15 ships the ELF but does not load it by default
cp "$(ls ~/.cargo/registry/src/*/litesvm-0.15.0/src/programs/elf/spl_associated_token_account-1.1.1.so | head -1)" \
  programs/vouch/tests/fixtures/spl_ata.so
