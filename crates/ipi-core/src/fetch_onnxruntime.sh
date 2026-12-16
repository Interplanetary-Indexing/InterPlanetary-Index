#!/usr/bin/env bash
#
# Download and verify the ONNX Runtime shared library into
# crates/ipi-core/models/onnxruntime/.
#
# Uses Microsoft's official release (built against old glibc) so it runs on
# older distros; `ort` loads it dynamically (feature `load-dynamic`).

set -euo pipefail
cd "$(dirname "$0")/.."

ORT_VERSION=1.31.0
URL="https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-x64-${ORT_VERSION}.tgz"
SHA256=cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57

dest=models/onnxruntime
mkdir -p "$dest"

if [[ -f "$dest/libonnxruntime.so" ]]; then
    echo "OK   onnxruntime ${ORT_VERSION} (already present)"
    exit 0
fi

echo "GET  onnxruntime ${ORT_VERSION}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fL --retry 3 -o "$tmp/ort.tgz" "$URL"

got=$(sha256sum "$tmp/ort.tgz" | awk '{print $1}')
if [[ $got != "$SHA256" ]]; then
    echo "FAIL onnxruntime: SHA256 mismatch (expected $SHA256, got $got); archive discarded." >&2
    exit 1
fi

tar -xzf "$tmp/ort.tgz" -C "$tmp"
cp -a "$tmp/onnxruntime-linux-x64-${ORT_VERSION}/lib/"libonnxruntime*.so* "$dest/"
echo "OK   onnxruntime ${ORT_VERSION} (downloaded, verified)"
