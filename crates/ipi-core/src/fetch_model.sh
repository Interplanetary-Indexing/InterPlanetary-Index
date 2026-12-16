#!/usr/bin/env bash
#
# Download and verify model weights into crates/ipi-core/models/.
#
# Usage:
#   ./fetch_model.sh              # fetch/verify every model in MODELS
#   ./fetch_model.sh <name> ...   # fetch/verify only the named models
#
# Pinned to immutable commit SHAs (not `main`) so the expected hashes are
# stable. To bump a model: pick a new revision SHA, read its lfs.oid from
#   https://huggingface.co/api/models/<org>/<repo>/tree/<sha>/<dir>
# (lfs.oid is the sha256), and update the URL + hash pair below.

set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd)
source "$script_dir/fetch_common.sh"
cd "$script_dir/.."

# local filename -> "<url> <sha256>"
declare -A MODELS=(
    ["$MODEL_FILE"]="https://huggingface.co/nomic-ai/nomic-embed-text-v1.5/resolve/${NOMIC_REV}/onnx/model.onnx 147d5aa88c2101237358e17796cf3a227cead1ec304ec34b465bb08e9d952965"
)

fetch() {
    local name=$1
    local url sha out
    read -r url sha <<< "${MODELS[$name]}"
    out="models/$name"

    if [[ -f $out ]] && [[ $(sha256_of "$out") == "$sha" ]]; then
        echo "OK   $name (already present, hash verified)"
        return 0
    fi

    echo "GET  $name"
    # Download to a temp file so a failed/short transfer never clobbers a
    # previously-good file, then verify before publishing it.
    if ! download_verified "$url" "$sha" "$out.tmp"; then
        rm -f "$out.tmp"
        echo "FAIL $name: file discarded." >&2
        return 1
    fi
    mv -f "$out.tmp" "$out"
    echo "OK   $name (downloaded, hash verified)"
}

mkdir -p models

if [[ $# -eq 0 ]]; then
    targets=("${!MODELS[@]}")
else
    targets=("$@")
fi

rc=0
for m in "${targets[@]}"; do
    if [[ -z ${MODELS[$m]+set} ]]; then
        echo "Unknown model: $m (known: ${!MODELS[*]})" >&2
        rc=1
        continue
    fi
    fetch "$m" || rc=1
done
exit "$rc"