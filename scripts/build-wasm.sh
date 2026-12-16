#!/usr/bin/env bash
#
# Build the wasm web app: fetch model + tokenizer, build with wasm-pack, and
# link the assets into the site root (web/).
# Usage: ./scripts/build-wasm.sh

set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

bash crates/ipi-core/src/fetch_model.sh
bash crates/ipi-core/src/fetch_tokenizer.sh

command -v wasm-pack >/dev/null || {
    echo "wasm-pack not found. Install with: cargo install wasm-pack" >&2
    exit 1
}

wasm-pack build crates/ipi-wasm --target web --out-dir "$root/web/pkg"

source "$root/crates/ipi-core/src/fetch_common.sh"
mkdir -p web/models
for f in "$MODEL_FILE" "$TOKENIZER_FILE"; do
    [[ -e "web/models/$f" ]] && continue
    ln -s "../../crates/ipi-core/models/$f" "web/models/$f" 2>/dev/null \
        || cp "crates/ipi-core/models/$f" "web/models/$f"
done

# Expose docs/ to the web app and generate a manifest for auto-indexing.
[[ -e web/docs ]] || ln -s ../docs web/docs 2>/dev/null || cp -r docs web/docs
if command -v python3 >/dev/null 2>&1; then
    python3 - > web/docs.json <<'PY'
import json, os
entries = []
for dirpath, dirnames, filenames in os.walk("docs"):
    dirnames[:] = sorted(d for d in dirnames if not d.startswith("."))
    for name in sorted(filenames):
        if name.startswith("."):
            continue
        if os.path.splitext(name)[1].lower() not in (".md", ".txt"):
            continue
        path = os.path.join(dirpath, name).replace(os.sep, "/")
        entries.append({"title": name, "url": "/" + path})
print(json.dumps(entries))
PY
fi

echo
echo "Serve the site root with:"
echo "  python3 -m http.server 8080 --directory web"
echo "Then open http://localhost:8080/"
