#!/usr/bin/env bash
# Stop the Surfpool started by surfpool-e2e.sh / localnet.sh on ${SURFPOOL_PORT:-18899} ONLY.
# Kills by listening port, never by process name: other agents run their own forks on other ports.
set -euo pipefail
PORT=${SURFPOOL_PORT:-18899}
PIDS=$(ss -ltnpH "sport = :$PORT" | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u || true)
if [ -n "$PIDS" ]; then kill $PIDS || true; sleep 1; fi
if ss -ltnH "sport = :$PORT" | grep -q .; then echo "port $PORT still busy"; exit 1; fi
echo "surfpool on $PORT stopped"
