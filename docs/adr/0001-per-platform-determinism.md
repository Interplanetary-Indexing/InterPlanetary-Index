# ADR-0001: Per-platform determinism (not cross-platform byte-identical)

- **Status:** Accepted
- **Date:** 2026-12-17
- **Related:** `docs/devlog/stageA.md`, `docs/README.md` (Determinism, Limitations),
  IPI whitepaper §16 (Roadmap, Stage A)

## Context

Stage A requires deterministic embeddings and rankings. The native build uses
ONNX Runtime 1.31 (`ort` feature `api-31`) with fp32 kernels, while the wasm
build uses `ort-web` (`api-24`). Different runtime versions/backends, SIMD
paths, and floating-point reduction order produce slightly different
`last_hidden_state` values.

After mean pooling and i32 quantization (scale 1e6), vectors can therefore
differ by a few quantization units between native and wasm. Those small vector
differences can change dot-product scores and, at the margins, rank order.
Byte-identical output across native and wasm is not achievable without pinning
the same runtime **and** backend on both platforms, which the native build
cannot do without a downgrade.

## Decision

Determinism is defined **per platform**:

- Repeated runs on the same platform with the same inputs must be byte-identical.
- Native and wasm builds may differ slightly in vectors and rankings.
- The project does **not** claim cross-platform byte-identical output.

Retrieval-quality thresholds are calibrated per platform, and tests run on each
platform independently.

## Mitigation: canonical producer is the native client

The cross-platform difference is contained by making the **native client the
canonical producer** of index artifacts:

- Publishers and validators build and sign index state (embeddings, shards,
  manifests, quorum signatures) with the **native client** (reference
  implementation). Publishers submitting content to IPI must use the native
  client for the signed/canonical path.
- The wasm client is a **search / verification / rendering** client. It embeds
  queries locally and may rank slightly differently, but it does not produce
  canonical index state.
- Verification is unaffected: content addressing (CIDs/byte hashes) and
  signatures verify exactly on both platforms. Clients verify artifacts produced
  by the native pipeline rather than re-deriving canonical vectors in wasm.
- A wasm-built index may be used for local convenience, but is not submitted as
  canonical quorum state.

This preserves the trust model (clients verify native-signed artifacts
byte-for-byte) while letting the web client use the portable ORT runtime.

## Consequences

**Positive**

- Native and wasm can each use the best available ONNX Runtime version.
- The web tier stays portable (no native binary required).
- Per-platform regression tests remain meaningful.

**Negative / accepted**

- Index bytes are not portable across platforms.
- A wasm-built index cannot be compared byte-for-byte with a native one.
- Cross-platform reproducibility is explicitly out of scope for Stage A.

**Follow-ups**

- Keep recall/regression thresholds per platform (tests already gate per OS).
- Keep the limitation documented (`docs/README.md` → Limitations).
- If cross-platform reproducibility later becomes mandatory, pin one ORT
  version/backend on both platforms and re-validate.

## Alternatives considered

1. **Pin the same ORT version on native and wasm.** Rejected: forces a native
   downgrade for no product benefit.
2. **Run the wasm ORT backend natively for byte parity.** Rejected: significant
   performance loss.
3. **Claim cross-platform determinism and loosen tests.** Rejected: misleading;
   the outputs genuinely differ.
