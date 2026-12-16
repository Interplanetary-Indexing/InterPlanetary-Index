#!/usr/bin/env bash
#
# Build the native CLI: fetch (pinned, hash-verified) assets, then build.
# Usage: ./scripts/build-native.sh [extra cargo args]

set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

bash crates/ipi-core/src/fetch_model.sh
bash crates/ipi-core/src/fetch_tokenizer.sh
bash crates/ipi-core/src/fetch_onnxruntime.sh

cargo build -p ipi-cli "$@"
