# InterPlanetary Index (IPI)

> A search engine for the decentralized web.

## Status: working on Stage A - Local Proof

![CI](https://github.com/Interplanetary-Indexing/InterPlanetary-Index/actions/workflows/ci.yml/badge.svg)

- Goal: deterministic text-track search over a test corpus
- One machine
- All core math proven

## Background

The InterPlanetary File System (IPFS) is a decentralized p2p network capable of storing files that are addressed by a unique content ID (CID). Any kind of file can be stored on IPFS, and it will remain as long as at least one full copy is held by a node.

Search engines such as Google turn natural language queries into a high-dimensional vector that captures the meaning of the query. They then compare this vector to the ones in their massive database of vectors that represent all of the content available through the engine. The content vectors that are nearest to the query vectors represent the content whose meaning most closely relates to that of the query, and are returned to the user as search results.

## Problem

Many search engines hold all of the content they have indexed in centralized servers that they own, meaning they have complete control over what users see. As well, queries are often sent to the server before being vectorized (AKA embedded), allowing the owner to see exactly what users search for and profile them based on it, such as personalized advertising.

Instead, the content can be hosted on IPFS so anyone can grab it directly using its CID. But how can a user know what CID to even grab for their query without being explicitly given it first?

IPI is an attempt to build a semantic search engine for IPFS that allows the common user to discover all the content related to their query while protecting their privacy. The protocol is also designed so that no user has to trust it: every update to the index is performed and signed by an attested quorum, anchored on a blockchain, and independently verifiable by any client.

A few attempts have been made to search IPFS in the past, none of which were semantic. Most have been abandoned when their centralized operator lost funding, interest, or legal footing. The only survivor is run by a single operator and indexes using keywords. IPI has no centralized operator to lose since the index is maintained by a quorum, and abuse is mitigated with denylist filters during both content submission and client rendering of search results.

## Pipeline

Two paths share one embedding step. Documents are embedded and clustered into
shards ahead of time (offline); a query is embedded at search time, used to
score centroids and select the few shards worth searching, then merged into the
final top-k results.

![IPI pipeline: document path vs query path](imgs/IPI-Pipeline-Document-Path-vs-Query-Path.png)

## Build

```bash
./scripts/build-native.sh   # fetch assets + build the native CLI
./scripts/build-wasm.sh     # build the wasm web app into web/
```

Native assets are located via `IPI_MODEL_PATH`, `IPI_TOKENIZER_PATH`, `ORT_DYLIB_PATH`,
then next to the executable (`models/...`), then the build-time path (dev fallback).
For the web app, serve the site root: `python3 -m http.server 8080 --directory web`.

### CLI

```bash
./target/debug/ipi-cli build                 # index text files under docs/ -> index.ipi
./target/debug/ipi-cli build data/sample --k 8 --out data/sample.ipi  # k-means clusters
./target/debug/ipi-cli inspect --index data/sample.ipi                 # show shards/cells/sizes
./target/debug/ipi-cli search "what is IPI"  # query a saved index
./target/debug/ipi-cli search "free entry to win" --index data/sample.ipi --probes 2  # multi-probe (top-2 shards)
./target/debug/ipi-cli search "free entry to win" --index data/sample.ipi --probes 2 --explain  # per-shard scan/prune trace
./target/debug/ipi-cli "what is IPI"         # shorthand (builds index if missing)
./target/debug/ipi-cli eval                  # chunk-level recall@k over the sample corpus (data/sample)
./target/debug/ipi-cli eval --k 3            # same, printing recall@1..recall@3
./target/debug/ipi-cli eval --dir data/sample --limit 50   # custom folder / query count
```

The CLI indexes **any text-compatible file** under the target directory (detected by
content, not extension), so formats like `.rs`, `.json`, `.toml`, and extensionless
text such as `LICENSE` are included; binary files are skipped.

Every search prints a probe summary such as
`probes 2 of 8 | shards scanned 2/8 | pruned by radius 0 | vectors 64/300`.
`--explain` (`-x`) adds one row per probed shard showing its centroid score, cosine
radius, upper bound, and whether it was scanned or pruned. `--probes 0` (the default)
is exact: every shard is eligible, but the radius bound can still skip shards. The
web client exposes the same controls (probes input + "show probes" trace).

`build --k N` requests up to `N` k-means cells. If `N` shards cannot hold the
data under the size cap, `N` is ignored and the builder uses the minimum number
of shards needed.

To use a different corpus, fetch the small real sample dataset (UCI SMS Spam
Collection, capped to a few hundred documents):

```bash
./scripts/fetch-sample-corpus.sh                          # -> data/sample (300 docs, gitignored)
./target/debug/ipi-cli build data/sample --out data/sample.ipi
./target/debug/ipi-cli search "free entry to win" --index data/sample.ipi
# or let search build from that folder if the index is missing:
./target/debug/ipi-cli search "free entry to win" --dir data/sample --index data/sample.ipi
```

`--dir` (alias `--docs`, `-d`) selects the corpus folder; `--index` (`-i`) selects
the index file. The sample script accepts a custom folder and document cap, e.g.
`./scripts/fetch-sample-corpus.sh /tmp/sample 100`.

### Determinism

Embeddings and rankings are deterministic **per platform**. Native and wasm use
different ONNX Runtime versions/backends, so results can differ slightly between
them; that is expected and acceptable. Canonical index artifacts are produced and
signed by the **native client**; the wasm client is for querying and verification.
See [ADR-0001](adr/0001-per-platform-determinism.md).

### Limitations

- **Per-platform determinism** — native and wasm output is not byte-identical;
  canonical artifacts come from the native client
  ([ADR-0001](adr/0001-per-platform-determinism.md)).
- **i32 quantization** — embeddings are scaled by 1e6 and stored as `i32`.
- **fp32 model** — `nomic-embed-text-v1.5-fp32.onnx` (~547 MB).
- **512-token cap** — chunks are truncated to 512 tokens; longer text is lost.
- **Brute-force search** — linear scan over all stored vectors; fixed-point
  k-means / multi-probe retrieval is not implemented yet.
- **Text only** — Stage A covers the text track; the media track is later.
