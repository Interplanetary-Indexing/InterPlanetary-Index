#!/usr/bin/env bash
#
# Build the wasm app into `web/` (the site root) and link in the model files.
# Usage: ./web/build.sh

set -euo pipefail
cd "$(dirname "$0")"
root=$(cd .. && pwd)

command -v wasm-pack >/dev/null || {
    echo "wasm-pack not found. Install with: cargo install wasm-pack" >&2
    exit 1
}

wasm-pack build "$root/crates/ipi-wasm" --target web --out-dir "$root/web/pkg"

mkdir -p models
for f in nomic-embed-text-v1.5-fp32.onnx tokenizer.json; do
    src="$root/crates/ipi-core/models/$f"
    [[ -e "models/$f" ]] && continue
    if [[ ! -e $src ]]; then
        echo "Missing $src — run crates/ipi-core/src/fetch_model.sh and fetch_tokenizer.sh" >&2
        exit 1
    fi
    ln -s "../../crates/ipi-core/models/$f" "models/$f" 2>/dev/null || cp "$src" "models/$f"
done

echo
echo "Built. Serve the site root with:"
echo "  python3 -m http.server 8080 --directory web"
echo "Then open http://localhost:8080/"
