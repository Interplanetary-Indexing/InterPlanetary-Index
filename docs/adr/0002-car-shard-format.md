# ADR-0002: CAR v1 shard container

- **Status:** Proposed
- **Date:** 2026-12-20
- **Related:** `docs/devlog/stageB.md`, whitepaper §6.2 (Shards), §6.3 (GlobalMap manifest)

## Context

Stage A stores the whole index in one bincode artifact (`index.ipi`). Stage B
needs content-addressed shards that can be written deterministically, verified
independently, and streamed without loading the whole corpus. The container
format must behave identically on native and wasm (integer-only encoding, stable
ordering).

## Decision

- Use **CAR v1** as the shard container.
- Blocks are **CIDv1, raw codec (`0x55`), SHA-256** unless a future schema
  explicitly needs another codec.
- Write blocks in caller-provided order; never rely on map iteration order.
- The root block will be a DAG-CBOR shard header. Its schema is intentionally
  left for the shard-format follow-up.
- Reject a CAR on read if:
  - the header version is not 1,
  - there are no roots,
  - a root block is missing,
  - any block's recomputed CID does not match its stored CID.
- Limits: 1 MiB header, 128 MiB per block (the shard cap remains ~50 MB).
- Shard file naming, track namespacing, entry ordering, vector/snippet layout,
  and the GlobalMap manifest are still open.

## Open questions

1. Root block schema: shard metadata + inline entries, or metadata referencing
   separate vector/snippet blocks?
2. Should metadata use DAG-CBOR while bulk vectors stay raw?
3. Compression: none for v1; revisit only if it preserves determinism.
4. Manifest content-addressing and shard-directory layout.
5. Streaming writer: one block per shard vs. multiple blocks per shard.

## Consequences

- The block layer (`ipi_core::car`) is usable now and is independent of the
  shard schema, so shard packing can be implemented incrementally.
- Every shard read verifies content addressing; corruption and truncation fail
  closed.
- The format is self-describing enough for CID-based fetching, but the manifest
  and shard schema still need to be pinned before this ADR moves to Accepted.
