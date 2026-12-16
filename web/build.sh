#!/usr/bin/env bash
#
# Deprecated alias for scripts/build-wasm.sh.

set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
exec bash "$root/scripts/build-wasm.sh" "$@"
