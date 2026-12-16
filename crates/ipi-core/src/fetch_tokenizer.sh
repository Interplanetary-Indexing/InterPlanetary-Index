#!/usr/bin/env bash
#
# Download and verify the tokenizer files into crates/ipi-core/models/.
#
# Usage:
#   ./fetch_tokenizer.sh              # fetch/verify every file in FILES
#   ./fetch_tokenizer.sh <name> ...   # fetch/verify only the named files
#
# Pinned to an immutable commit SHA (not `main`) so the expected hashes are
# stable. These files are not stored in LFS, so their hash must be taken from
# the downloaded bytes (sha256sum), not the Hugging Face tree API.

set -euo pipefail
cd "$(dirname "$0")/.."

NOMIC_REV=e9b6763023c676ca8431644204f50c2b100d9aab

# local filename -> "<url> <sha256>"
declare -A FILES=(
    ["tokenizer.json"]="https://huggingface.co/nomic-ai/nomic-embed-text-v1.5/resolve/${NOMIC_REV}/tokenizer.json d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66"
    ["tokenizer_config.json"]="https://huggingface.co/nomic-ai/nomic-embed-text-v1.5/resolve/${NOMIC_REV}/tokenizer_config.json d7e0000bcc80134debd2222220427e6bf5fa20a669f40a0d0d1409cc18e0a9bc"
    ["special_tokens_map.json"]="https://huggingface.co/nomic-ai/nomic-embed-text-v1.5/resolve/${NOMIC_REV}/special_tokens_map.json 5d5b662e421ea9fac075174bb0688ee0d9431699900b90662acd44b2a350503a"
    ["vocab.txt"]="https://huggingface.co/nomic-ai/nomic-embed-text-v1.5/resolve/${NOMIC_REV}/vocab.txt 07eced375cec144d27c900241f3e339478dec958f92fddbc551f295c992038a3"
)

sha256_of() {
    sha256sum "$1" | awk '{print $1}'
}

fetch() {
    local name=$1
    local url sha out
    read -r url sha <<< "${FILES[$name]}"
    out="models/$name"

    if [[ -f $out ]] && [[ $(sha256_of "$out") == "$sha" ]]; then
        echo "OK   $name (already present, hash verified)"
        return 0
    fi

    echo "GET  $name"
    curl -fL --retry 3 -o "$out.tmp" "$url"
    local got
    got=$(sha256_of "$out.tmp")
    if [[ $got != "$sha" ]]; then
        rm -f "$out.tmp"
        echo "FAIL $name: SHA256 mismatch (expected $sha, got $got); file discarded." >&2
        return 1
    fi
    mv -f "$out.tmp" "$out"
    echo "OK   $name (downloaded, hash verified)"
}

mkdir -p models

if [[ $# -eq 0 ]]; then
    targets=("${!FILES[@]}")
else
    targets=("$@")
fi

rc=0
for f in "${targets[@]}"; do
    if [[ -z ${FILES[$f]+set} ]]; then
        echo "Unknown file: $f (known: ${!FILES[*]})" >&2
        rc=1
        continue
    fi
    fetch "$f" || rc=1
done
exit "$rc"

