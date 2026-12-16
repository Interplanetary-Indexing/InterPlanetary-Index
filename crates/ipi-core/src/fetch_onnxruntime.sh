#!/usr/bin/env bash
#
# Download and verify the ONNX Runtime shared library into
# crates/ipi-core/models/onnxruntime/ (Linux: libonnxruntime.so*,
# Windows: onnxruntime.dll + providers dll).
#
# Uses Microsoft's official release (built against old glibc on Linux) so it
# runs on older distros; `ort` loads it dynamically (feature `load-dynamic`).

set -euo pipefail
cd "$(dirname "$0")/.."

ORT_VERSION=1.31.0
dest=models/onnxruntime
mkdir -p "$dest"

case "$(uname -s)" in
    Linux)
        os=linux
        lib=libonnxruntime.so
        archive=ort.tgz
        url="https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-x64-${ORT_VERSION}.tgz"
        sha256=cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57
        dirname=onnxruntime-linux-x64-${ORT_VERSION}
        ;;
    MINGW*|MSYS*|CYGWIN*)
        os=windows
        lib=onnxruntime.dll
        archive=ort.zip
        url="https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-win-x64-${ORT_VERSION}.zip"
        sha256=3958d8a44984160692c1b4ffd0de3cb48f8c39f9d34bb31e433db06e30b82195
        dirname=onnxruntime-win-x64-${ORT_VERSION}
        ;;
    *)
        echo "Unsupported OS: $(uname -s)" >&2
        exit 1
        ;;
esac

if [[ -f "$dest/$lib" ]]; then
    echo "OK   onnxruntime ${ORT_VERSION} (already present)"
    exit 0
fi

echo "GET  onnxruntime ${ORT_VERSION}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fL --retry 3 -o "$tmp/$archive" "$url"

got=$(sha256sum "$tmp/$archive" | awk '{print $1}')
if [[ $got != "$sha256" ]]; then
    echo "FAIL onnxruntime: SHA256 mismatch (expected $sha256, got $got); archive discarded." >&2
    exit 1
fi

if [[ $os == linux ]]; then
    tar -xzf "$tmp/$archive" -C "$tmp"
    cp -a "$tmp/$dirname/lib/"libonnxruntime*.so* "$dest/"
else
    tmp_win=$(cygpath -w "$tmp")
    archive_win=$(cygpath -w "$tmp/$archive")
    if command -v unzip >/dev/null 2>&1; then
        unzip -qo "$tmp/$archive" -d "$tmp"
    elif command -v pwsh >/dev/null 2>&1; then
        pwsh -NoProfile -Command "Expand-Archive -LiteralPath '$archive_win' -DestinationPath '$tmp_win' -Force"
    elif command -v powershell >/dev/null 2>&1; then
        powershell -NoProfile -Command "Expand-Archive -LiteralPath '$archive_win' -DestinationPath '$tmp_win' -Force"
    else
        echo "Need unzip or PowerShell to extract the Windows zip." >&2
        exit 1
    fi
    cp -a "$tmp/$dirname/lib/"*.dll "$dest/"
fi

echo "OK   onnxruntime ${ORT_VERSION} (downloaded, verified)"
