# Stage B

## Goal: the real pipeline — content-addressed shards and on-disk search at scale

Stage B deliverable (whitepaper §16):

> CAR shard I/O, on-disk vector search at scale, full determinism test suite
> (property tests, fuzzing, benchmarks).

Starting point: Stage A produces an in-memory index and serializes the whole
thing to one bincode file (`index.ipi`). Multi-probe selection, cosine-radius
pruning, and the probe/prune stats already exist and should be reused rather
than replaced.

### TODO (Stage B)

#### Formats & addressing

- [x] Write an ADR/spec for the Stage B on-disk format (versioning, endianness,
      integer scaling, limits) — ADR-0002 (Proposed)
- [ ] Define the shard layout: track namespace, shard/cell metadata, vectors,
      chunk snippets, and entry metadata
- [x] Implement a deterministic CAR encoder/decoder in `ipi-core` (no
      platform-dependent ordering or floating point)
- [x] Compute and verify shard CIDs; reject bytes that do not match their CID
- [ ] Define the GlobalMap manifest schema as DAG-CBOR
- [ ] Emit a manifest listing tracks, cells (centroid, radius, member count,
      preview snippet), and shard CIDs
- [ ] Parse/validate a manifest and resolve shard CIDs to shard bytes
- [x] Add CAR round-trip tests (encode → decode → byte-identical)
- [x] Handle malformed/truncated CAR input without panics (manifest still open)

#### Index storage at scale

- [ ] Build indexes into per-track shard files instead of one monolithic
      `index.ipi`
- [ ] Enforce the ~50 MB shard cap and report cap-driven splits
- [ ] Add a streaming shard writer so building does not require holding the
      whole corpus/index in memory
- [ ] Add a memory-mapped shard reader (`mmap`) for native queries
- [ ] Add a per-shard on-disk vector structure (Vamana graph via `diskann-rs`,
      or a documented flat-scan baseline if the dependency is not ready)
- [ ] Wire centroid probing and radius pruning to shard selection so only
      surviving shards are fetched/searched
- [ ] Merge candidates across probed shards and rank identically to the
      in-memory path
- [ ] Add CLI tooling: `pack`, `unpack`, `inspect-shard`, `inspect-manifest`,
      and query against a shard directory
- [ ] Benchmark recall and latency vs. the Stage A flat index at increasing
      corpus sizes

#### Determinism & validation

- [ ] Property tests: CAR and manifest round-trips, ordering/idempotence,
      quantization invariants, and split/merge equivalence
- [ ] Fuzz the CAR and manifest decoders (no panics, bounded allocations, clear
      errors)
- [ ] Determinism suite: repeated same-platform builds produce byte-identical
      shards and manifests (per ADR-0001)
- [ ] Verify shard/manifest CIDs and byte hashes in native and wasm paths
- [ ] Criterion benchmarks: embedding, clustering, CAR pack/unpack, manifest
      encode/decode, probe/scan, mmap graph search
- [ ] CI: property/fuzz smoke tests, benchmark compilation, and per-platform
      regression gates
- [ ] Recall/cost regression gates for probe counts and shard sizes

#### Clients

- [ ] Native client searches a packed shard directory through the manifest
- [ ] Report fetch/search cost in probe stats (shards and bytes fetched, not
      just scanned)
- [ ] Fetch and parse a manifest in the wasm client; stream only probed shards
      when the host provides byte ranges/IPFS
- [ ] Keep the browser fallback working for a single local index artifact
- [ ] Document the Stage B CLI and browser workflow in `docs/README.md`

#### Exit criteria

- [ ] A corpus can be packed to CAR shards + manifest, inspected, and queried
- [ ] Query results match the in-memory Stage A index for the same vectors
- [ ] Repeated native builds are byte-identical; CIDs verify
- [ ] Property tests, fuzz smoke tests, benchmarks, and recall gates run in CI
- [ ] On-disk search meets a documented latency/recall target at the largest
      test corpus

### 2026-12-20

Stage A is closed under the per-platform determinism scope in ADR-0001
(embedding, fixed-point k-means, multi-probe retrieval, byte-identical repeated
native builds). Stage B starts by replacing the single bincode artifact with
CAR shards and a manifest, then layering on-disk search and the full
determinism/benchmark suite.
