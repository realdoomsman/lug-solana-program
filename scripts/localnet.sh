#!/usr/bin/env bash
# Long-running Surfpool mainnet fork with VOUCH deployed, initialized, the ANSEM
# market listed + seasoned, and a funded borrower. State: program/.keys/localnet-state.json.
# From Windows: bash scripts/wsl-run.sh 'anchor build && bash scripts/localnet.sh'
exec bash "$(dirname "$0")/surfpool-e2e.sh" --keep
