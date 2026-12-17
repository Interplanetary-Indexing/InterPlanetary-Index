#!/usr/bin/env bash
#
# Download a small real text corpus and scatter it into individual documents so
# the CLI can index it with --dir. The full index search is brute-force
# (linear scan), so this is deliberately tiny: the UCI SMS Spam Collection is a
# 200 KB archive of ~5.5k short messages; by default we keep 300 of them.
#
# Usage:
#   ./scripts/fetch-sample-corpus.sh                 # data/sample, 300 docs
#   ./scripts/fetch-sample-corpus.sh /tmp/sample 100 # custom folder + count
#
# Then:
#   ./target/debug/ipi-cli build data/sample --out data/sample.ipi
#   ./target/debug/ipi-cli search "free entry to win" --dir data/sample --index data/sample.ipi

set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$script_dir/.." && pwd)
source "$root/crates/ipi-core/src/fetch_common.sh"

# UCI SMS Spam Collection (public research data, tab-separated label/text).
URLS=(
    "https://archive.ics.uci.edu/static/public/228/sms+spam+collection.zip"
    "https://archive.ics.uci.edu/ml/machine-learning-databases/00228/smsspamcollection.zip"
)
SHA256=1587ea43e58e82b14ff1f5425c88e17f8496bfcdb67a583dbff9eefaf9963ce3
ARCHIVE=sms-spam-collection.zip

dest=${1:-"$root/data/sample"}
limit=${2:-300}
stamp="$dest/.sample-complete"

if [[ -f $stamp ]]; then
    echo "OK   sample corpus already present in $dest (delete $stamp to refresh)"
    exit 0
fi

PY=$(command -v python3 || command -v python || true)
if [[ -z $PY ]]; then
    echo "python3 is required to unpack the sample corpus." >&2
    echo "Install Python 3, or point --dir at any folder of text files instead." >&2
    exit 1
fi

mkdir -p "$dest"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

ok=0
for url in "${URLS[@]}"; do
    echo "GET  sample corpus from $url"
    if download_verified "$url" "$SHA256" "$tmp/$ARCHIVE"; then
        ok=1
        break
    fi
    rm -f "$tmp/$ARCHIVE"
    echo "WARN download failed (or hash mismatch): $url" >&2
done

if [[ $ok -ne 1 ]]; then
    echo "FAIL could not download/verify the sample corpus." >&2
    exit 1
fi

echo "UNPACK up to $limit documents into $dest"
"$PY" - "$tmp/$ARCHIVE" "$dest" "$limit" <<'PY'
import os
import sys
import zipfile

zip_path, dest, limit = sys.argv[1], sys.argv[2], int(sys.argv[3])
with zipfile.ZipFile(zip_path) as archive:
    member = next(n for n in archive.namelist() if n.endswith("SMSSpamCollection"))
    data = archive.read(member).decode("utf-8", "replace")

written = 0
for line in data.splitlines():
    if "\t" not in line:
        continue
    text = line.split("\t", 1)[1].strip()
    if not text:
        continue
    written += 1
    with open(os.path.join(dest, f"{written:04d}.txt"), "w", encoding="utf-8") as out:
        out.write(text + "\n")
    if written >= limit:
        break
print(written)
PY

count=$(find "$dest" -type f ! -name '.*' | wc -l | tr -d ' ')
if [[ $count -eq 0 ]]; then
    echo "FAIL no documents were written to $dest" >&2
    exit 1
fi
touch "$stamp"

cat <<EOF
OK   sample corpus in $dest ($count documents)

Index and search it (small enough for the brute-force index):
  ./target/debug/ipi-cli build "$dest" --out data/sample.ipi
  ./target/debug/ipi-cli search "free entry to win" --dir "$dest" --index data/sample.ipi
EOF
