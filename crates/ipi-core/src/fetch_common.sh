#!/usr/bin/env bash
# Shared constants/helpers for the fetch_*.sh scripts.

NOMIC_REV=e9b6763023c676ca8431644204f50c2b100d9aab
MODEL_FILE=nomic-embed-text-v1.5-fp32.onnx
TOKENIZER_FILE=tokenizer.json

sha256_of() {
    sha256sum "$1" | awk '{print $1}'
}

# download_verified <url> <sha256> <dest>
download_verified() {
    local url=$1 sha=$2 dest=$3
    curl -fL --retry 3 -o "$dest" "$url"
    local got
    got=$(sha256_of "$dest")
    if [[ $got != "$sha" ]]; then
        echo "SHA256 mismatch (expected $sha, got $got) for $url" >&2
        return 1
    fi
}
