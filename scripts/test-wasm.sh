#!/usr/bin/env bash
#
# Build the wasm package and run the headless-browser runtime test
# (Index search/serialization + IndexedDB persistence).
#
# Usage:
#   ./scripts/test-wasm.sh
#
# Locally the first run also needs a browser:
#   npm install
#   npx playwright install chromium

set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

command -v wasm-pack >/dev/null || {
    echo "wasm-pack not found. Install with: cargo install wasm-pack" >&2
    exit 1
}
command -v npm >/dev/null || {
    echo "npm not found. Install Node.js." >&2
    exit 1
}

echo "BUILD wasm package -> web/pkg"
wasm-pack build crates/ipi-wasm --target web --out-dir "$root/web/pkg"

if [[ ! -d node_modules ]]; then
    echo "INSTALL node deps"
    npm install --no-audit --no-fund
fi

echo "RUN Playwright wasm test"
npx playwright test "$@"
