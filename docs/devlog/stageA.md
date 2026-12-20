# Stage A

## Goal: local text-only search

### TODO (Stage A)

Done:

- [x] Pin + hash-verify model, tokenizer, ONNX Runtime (fetch scripts)
- [x] Shared embedding + index in `ipi-core` (native + wasm)
- [x] Local index build + query over `docs/` (CLI and web)
- [x] Chunk long documents (`chunk_text`, ≤512 tokens per chunk)
- [x] Store chunk snippets (≤400 bytes) + byte offsets; document-level results
- [x] Persist the index (bincode; CLI `build`/`search` with `index.ipi`)
- [x] Define determinism scope: **per platform** — native and wasm may differ
  slightly (different ORT versions); acceptable (see 2026-12-16)
- [x] Golden retrieval test (per platform): unique planted phrase ranks exactly its chunk first
- [X] Run the inference test on Windows CI (and macOS if supported)
- [X] WASM runtime test (headless browser) + browser-side index persistence
- [X] Document limitations: i32 quantization, fp32 model, 512-token cap,
  per-platform (not cross-platform) determinism
- [X] Evaluate retrieval quality on a small labeled corpus (recall@k)

Stage A implementation status:

- [x] Fixed-point k-means clustering (i64, scale 10⁶; deterministic seeding + Lloyd loop)
- [x] Multi-probe (Voronoi cell/radius) retrieval (CLI `--probes`, wasm
  `searchDocumentsProbed`, probe/prune stats in both clients)
- [x] Repeated same-platform builds are byte-identical (regression test +
  `sha256` check; see ADR-0001)
- [ ] Cross-platform byte-identical output — intentionally out of scope per
  ADR-0001: native ORT 1.31 vs wasm `ort-web` api-24 differ slightly, and the
  native client is the canonical index producer.

### 2026-12-15

Finished whitepaper + companion. Set up project workspace and CI/CD workflow on GitHub.

### 2026-12-16

I wanted to mention that this project was born out of my frustration with what web3 had become. Its original driving principles were decentralization and user-owned data, but bad actors overran the legitimate privacy products. Now, web3 has become synonomous with NFTs and rugpull scams to the layperson. IPI is my attempt to execute the core web3 principles in architecture, with none of the corruption.

I realized that the search results will only be deterministic per platform since the native and wasm builds use different ORT versions and I don't want to downgrade the native version. Results varying slightly between native and web is acceptable.

### 2026-12-17

The browser engine kept running out of memory trying to process the docs whole, so I had to split each doc into 512-token chunks. This is done in both builds because it improves recall and to maintain portability, but it does increase the size of the index and thus the time to search. Indexing now accepts any text-compatible file (detected by content, not extension) so the model can ingest code, JSON, config, license text, and other UTF-8 documents, while binaries are skipped.

## 2026-12-19

K-means clustering was... fun. The object structure got quite complicated (at least trying to keep track in my head) and I will likely make a diagram to visualize it. I also realized that the Voronoi cells need to be assigned by directional similarity rather than plain Euclidean distance because the query probes by that. It was a minor difference but would have likely caused recall to dip.

## 2026-12-20

I have finished implementing multiprobing and pruning.