# The InterPlanetary Index (IPI)

## A Trustless Semantic Search Layer for the Decentralized Web

**Whitepaper — Version 1.0 — December 2026**

**Authors: James Mathis & Jay Mathis**

---

## Abstract

The InterPlanetary File System (IPFS) allows anyone to publish content without a host, but it offers no way to discover what has been published: content is reachable only by its content identifier (CID), which must be known in advance. Every search engine built for IPFS to date has either died with its centralized operator or survives only as a single-operator, keyword-only service. This paper specifies the InterPlanetary Index (IPI): a decentralized, trustless semantic search engine in which all indexing is performed by a quorum of hardware-attested validators, all state is content-addressed, and the latest index state is anchored on a public blockchain. Clients verify every artifact they consume — manifest CIDs, quorum signatures, enclave measurements — so that no party, including the index operators, needs to be trusted. Content admission is governed by signed denylist overlays applied at both ingestion and rendering, making abuse mitigation a protocol property rather than an operator's discretion. A publisher identity layer gives any user or organization the ability to cryptographically sign published content, enabling provenance, reputation, and curation without accounts or a central certificate authority. The protocol is designed to be operated progressively: a single honest operator can run the full pipeline today, and decentralization is achieved by widening the validator quorum rather than by any architectural leap.

---

## 1. Introduction

### 1.1 The discovery gap

IPFS succeeds as a storage and transport layer: files are addressed by the cryptographic hash of their content, published without a host, and remain retrievable as long as any node holds a copy. What it lacks is a card catalog. A user who does not already possess a CID has no way to find the content they want, and the network's growth as a publication medium is capped by that gap.

Search is the missing application layer. But search is also the web's most concentrated utility: centralized engines control ranking, observe every query, and are the single points of failure and capture that the decentralized web exists to escape. Building IPFS search as a centralized service would reproduce that structure one layer up — and history supports the concern. **ipfs-search**, the best-known prior engine, was shut down in 2023 when its funding ended; **Deece** and **Admarus** were abandoned with their maintainers; **darksearch.xyz** survives as a single-operator, keyword-only, HTML-only service. Each failure follows the same pattern: an operator-dependent service with no mechanism for succession. No prior system offered semantic search, and none allowed its users to verify its results.

### 1.2 Positioning

IPI is a semantic index over IPFS content: queries are embedded as vectors and matched against content vectors, so users can search by meaning rather than exact keyword. IPI is complementary to — and named deliberately apart from — the InterPlanetary Network Indexer (IPNI): *IPNI tells you where content lives; IPI tells you what it means.* IPNI answers routing questions ("which providers hold this CID?"); IPI answers discovery questions ("which CIDs match this meaning?").

### 1.3 What trustless means here

A search engine asks its users for three kinds of trust: that results are honest (not censored or manipulated), that the operator is incorruptible (not profiling, not selling, not censoring), and that the service is durable. IPI removes the need for the first two by construction and the third by succession mechanics:

- Every index state is content-addressed and signature-verified by each client.
- The latest state is anchored on a public blockchain, providing a global, tamper-evident clock without a trusted server.
- Validation runs inside attested execution environments (TEEs), with the expected measurement published on-chain and checked by clients.
- Any party may run the validator software and join the quorum as it widens; the protocol is designed so that no single operator is ever load-bearing.

---

## 2. Design Principles

1. **Verify, don't trust.** Every artifact a client consumes — shard CIDs, manifest, quorum signatures, enclave measurements, denylist overlays — is verified locally from public data.
2. **Client-side everything.** Queries are embedded on the user's device and never leave it unvectorized. Personalization, taste profiles, and verifier/denylist composition are local state. Telemetry is off by default; the client observes nothing it does not need.
3. **Compliance as protocol.** Abuse handling is signed, forkable data (denylist overlays) plus client-side enforcement — not an operator's unilateral discretion. The index can be run by anyone while remaining abuse-resistant.
4. **Demand-driven persistence.** Content lives while anyone values it enough to hold a copy; the index reflects this reality rather than fighting it. The index tombstones; it never deletes.
5. **Progressive decentralization.** The same validator binary runs as one process on one machine or as a threshold quorum across many. The network strengthens by widening the quorum, not by a big-bang transition.
6. **The index mirrors; it never vouches.** IPI indexes content and publisher claims; it does not certify them. Likewise the validator quorum anchors epochs; it is not a certificate authority.

---

## 3. System Overview

IPI consists of five cooperating parts:

| Component | Form | Role |
| --- | --- | --- |
| **Validator network** | Quorum of TEE nodes running the admission gauntlet, embedding, and index construction | Produces signed index epochs |
| **Index** | CAR-encoded shards + a GlobalMap manifest, both content-addressed on IPFS | The searchable corpus |
| **Anchor contracts** | `IpiAnchor`, `NodeRegistry`, `Governance` on an EVM chain (Avalanche) | Global clock, membership, and parameter authority |
| **Clients** | Desktop application and installable web app | Query execution, verification, personalization, abuse filtering |
| **Publisher identity** | Ed25519 keys, signed profiles, and proofs stored as IPFS content | Provenance, reputation, curation |

**Lifecycle of a document.** A publisher acquires a CID (their content on IPFS), optionally signs it with their publisher key, and submits a request referencing the CID and track. Validators check proof-of-work, apply signed denylists, embed the content, verify it against the track's ensemble, and assign the resulting vector to the index. Each epoch, the quorum publishes new/updated shards and a manifest; the manifest CID is anchored on-chain. Clients fetch the manifest, execute queries locally against shards, verify everything, and render results with publisher badges and denylist filtering applied.

---

## 4. Content Admission

Admission is a deterministic gauntlet executed identically by every validator:

1. **Proof-of-work.** Each submission carries hashcash-style PoW. Difficulty is a governance parameter and is tiered by content type; heavier types (large media) pay more. This prices spam without pricing speech.
2. **Denylist overlay check.** Signed denylist overlays — seeded from the community badbits list and extended by governance and third parties — are checked against the CID and file hash *before* content is fetched or embedded. A match rejects the submission outright. Overlays are signed data, independently forkable, and applied by validators at admission and by clients at rendering; each client composes its own overlay set.
3. **Type sampling.** The claimed content type is verified by sampling; mismatched submissions are rejected.
4. **Embedding.** The content is embedded by the model pinned to the submission's track (§5), inside the validator's enclave.
5. **Ensemble verification.** A second, independent model family verifies the embedding for the track (a MiniLM-class verifier for text; a second SigLIP-class model for media). Submissions whose vectors disagree across the ensemble beyond a tolerance are rejected, defeating model-specific embedding attacks.
6. **Centroid gate.** The vector must fall within k (governance parameter, default 3) standard deviations of its nearest cell's running mean (Welford statistics), maintaining coherent clusters and providing an additional anomaly filter.

Only after all checks does a vector enter the index. Every step is deterministic and replayable: two validators processing the same submission must produce byte-identical output or their epochs diverge visibly — and divergence, not agreement, is what consensus detects.

---

## 5. Embedding Models and Modality Tracks

### 5.1 Tracks

IPI's index is partitioned into **modality tracks**: self-contained sub-indexes, each pinned to exactly one embedding model and dimension. A track defines `{modality, model, dimension, centroids, shards}`.

- **Text track:** `nomic-embed-text-v1.5` (768-dimensional), with an independent MiniLM-class verifier in the ensemble.
- **Media track:** a SigLIP-class **dual-encoder** — its image tower embeds images and video keyframes; its text tower embeds queries into the same space. Cross-modal search ("sunset over water" returning photographs) is therefore native to the track, using the model's own joint space.

Vectors from different tracks are never geometrically compared. Two models emitting the same dimension count do not share a space; forcing them together by padding or truncation is numerically possible and semantically meaningless. Cross-track fusion therefore happens at the results-list layer (§7.4), never in vector space.

### 5.2 Why tracks

- **Model quality:** each modality uses the best available specialist rather than one compromised joint model.
- **Independent upgrades:** the text model can be replaced without touching the media index.
- **Deterministic replay:** a track's identity pins its model, so historical shards are always interpretable.
- **Clean migration:** upgrading a model means publishing a new parallel track, redirecting queries, and letting the old track sunset by ordinary liveness rules. Vectors are never re-embedded in place, and no centroid set ever mixes model versions.

A unified cross-track projection space is a research item (§18), rejected for v1: it would introduce a trainable, centrally-produced model into a system whose models are otherwise public and versioned.

### 5.3 Normalization

Vectors are length-normalized (CL2) within their track before indexing and querying.

---

## 6. Index Construction

### 6.1 Deterministic clustering

Cluster centroids are computed in **fixed-point arithmetic** (i64, scale 10⁶) rather than floating point. Floating-point results vary across compilers, CPUs, and optimization levels; fixed-point results are bit-identical everywhere. K-means is seeded deterministically and iterated to a fixed schedule so that every validator computes the same centroids. This byte-identical property is the load-bearing wall of IPI's consensus: validators do not vote on index state; they each recompute it and sign what they computed.

### 6.2 Shards

- The index is partitioned into **shards** encoded as CAR files on IPFS, namespaced by track.
- A shard that reaches the size cap (~50 MB, governance parameter) is split into two by k-means (k=2) over its members; children inherit frozen centroids thereafter.
- Between splits, new vectors are assigned to their nearest existing centroid — incremental assignment keeps per-epoch work proportional to batch size. Global re-clustering never happens on the update path; full repacks are rare, governance-scheduled events with new track-style succession.
- Each shard carries a searchable on-disk structure (a Vamana-graph index, memory-mapped via `diskann-rs`) so clients stream only the cells they probe.

### 6.3 GlobalMap manifest

Each epoch's manifest is a small DAG-CBOR document listing tracks, their Voronoi cells (centroid, radius, member count), preview snippets, and shard CIDs. Per-cell radii make client-side pruning possible (§7.2). The manifest CID is the epoch's identity; it is what the anchor contract publishes and what clients cache.

---

## 7. Query Execution

### 7.1 Client-side embedding

The query is embedded **on the client** with the text tower of each track being searched. Raw queries never leave the device; only vectors do. No server ever sees what the user typed.

### 7.2 Multi-probe cell selection

For each track:

1. Compute the query's centroid distance to all cells; take the top-m cells (m is a client-tunable accuracy/cost knob).
2. Prune cells whose stored radius rules out top-k membership.
3. Fetch and search the surviving shards, merge candidates, rank by cosine similarity.

### 7.3 Personalization: taste profiles

Clients may hold any number of named **taste profiles** — `{name, taste vector (EMA of previously visited result vectors), weight, source CIDs}` — blended into the query vector before cell selection, per track. Profiles are client-local, hot-swappable, and syncable as an encrypted IPFS blob. Personalization is invisible to the network: because it modifies only the client's own query vector, the protocol carries no personalization signal at all.

### 7.4 Cross-track fusion

Distances are comparable only within a track. Results from multiple tracks are fused at the list level — top-k per track, interleaved by the client's presentation rules — which mirrors the familiar documents/images presentation of conventional engines.

### 7.5 Zero telemetry

The client reports nothing by default. There is no query log, no impression log, no identifier. The protocol's quality feedback loop (§13) is the only opt-in signal channel, and it is designed to be aggregate and privacy-preserving.

---

## 8. Publisher Identity

Anyone — individual or organization — can be a first-class, verifiable publisher without an account.

### 8.1 Keys and signatures

A publisher generates an **Ed25519 keypair** client-side (the same key may serve as their IPNS identity — one key, two uses). At submission, the publisher signs the **CID** — a cryptographic commitment to the content — and the submission record carries `{publisher public key, signature}`, roughly 100 bytes. Validators verify the signature and carry it in the record; they never hold publisher private keys. Clients re-verify the signature at display. The signature does not participate in index construction, so determinism is unaffected.

### 8.2 Profiles

A publisher profile is a small (~1–5 KB), signed, self-certifying DAG-CBOR document on IPFS:

```jsonc
{
  "format": "ipi-publisher-profile/1",
  "key": "<ed25519 public key>",
  "name": "display label (a claim, not a fact)",
  "bio": "…", "icon": "<CID>", "links": ["…"],
  "proofs": [{ "type": "https-well-known | dns-txt", "domain": "…" }],
  "created_epoch": 137,
  "prev": "<prior profile CID>",
  "sig": "<signature by key over the document>"
}
```

Design rules: profiles are deliberately **low-churn** (each edit is a new CID and signature); they contain only claims the publisher would put on a business card; they never contain index-derived data (reputation, counts) that the publisher could not legitimately write. Pseudonymity is the default: a profile of `{key, name, created_epoch}` with no proofs is fully functional.

### 8.3 Name→key binding without a CA

A signature proves continuity ("the same key published this"), never meaning ("this key is who it says it is"). Binding therefore anchors in proofs **external to the keypair**:

- **Organizations:** domain proofs. The org publishes its key at `https://<domain>/.well-known/ipi-pubkey.json` or as a DNS TXT record. Any client can fetch and verify the binding. This reuses trust the verifier has already extended to the domain — it introduces no new authority. (The same pattern is proven at scale by Nostr's NIP-05.)
- **Pseudonymous publishers:** no binding is required. The key *is* the identity; continuity and history supply reputation. Following a publisher means pinning their key — a decentralized follow graph with no accounts.
- **On-chain registry (optional, later):** a `PublisherRegistry` can cache current profile CIDs and serve revocations, providing liveness without authority: the chain orders events; it cannot certify truth.

The client renders this honestly: a **green badge** (verified external proof, or a key in the user's own trust cache) versus a **gray badge** (signed, continuity known, binding unverified) versus no badge (unsigned).

### 8.4 Key rotation and revocation

Rotation: the new profile is signed by **both** old and new keys, chaining identity across keys. Revocation is **epoch-stamped** — the anchor chain is IPI's global clock, which is precisely the facility self-sovereign key systems historically lack. A key compromised "as of epoch N" has a well-defined validity horizon.

### 8.5 Key reputation

Reputation accrues to keys through the quality registry: a key's history of accepted, non-tombstoned, positively-signaled submissions builds weight; fresh keys start at zero weight with higher PoW friction and lower rank — the new-sender treatment familiar from email. Denylists may target keys, not only CIDs, so abuse burns an identity that took epochs to build — the first real sybil cost in the design, achieved with no accounts and no personal data.

---

## 9. Anchoring and Trust

### 9.1 The anchor contract

`IpiAnchor` (an Ethereum-compatible contract on Avalanche C-Chain; Fuji for the testnet) stores one record per epoch:

```text
{ manifestCid, enclaveMeasurement (MRENCLAVE), threshold, total, timestamp }
```

`publish()` accepts a manifest CID only with valid threshold signatures from the currently registered nodes (t-of-n). The contract is deliberately minimal: it is a **pointer and a clock**, not a data store. Reads (`eth_call`) are free; clients cache the manifest CID and re-check the anchor rarely. Only epoch publishes and governance actions cost gas.

### 9.2 Per-node keys, no shared secret

Each validator node holds its own **secp256k1 key** with deterministic nonces (RFC 6979), generated inside its enclave. Epoch publication is threshold-signed; there is no shared secret, no key-splitting ceremony, and no central recovery authority to attack or subpoena. Compromising n nodes yields n keys, none of which alone can forge an epoch.

`NodeRegistry` maps registered keys to membership (admission via governance); `Governance` (multisig + timelock, §11) adjusts parameters, threshold, and the denylist signer set.

### 9.3 The client verification chain

A client that has fetched an anchor record can verify, without trusting any server: that the manifest CID was published by a threshold of currently registered keys (`eth_call` to `NodeRegistry`), that the manifest matches its CID, that every shard matches its manifest entry, that the recorded enclave measurement matches the expected measurement, and that every displayed result's signature verifies. IPNS remains available as an optional mirror for manifest discovery, but the chain is the trust root.

---

## 10. Validator Network

### 10.1 Attested execution

Validators run the admission gauntlet and index construction inside TEE enclaves. The enclave measurement (MRENCLAVE) is published per epoch in the anchor record; clients verify it against the expected measurement derived from the public, reproducible build. Secrets handling (entropy for k-means seeding and any future key material) uses the deployment platform's secret store. The platform for v1 is Chainlink's CRE (Chainlink Runtime Environment) with its Vault DON for secrets.

### 10.2 The portability rule

The validation logic is a **plain Rust crate**; the deployment platform is a thin adapter (secret fetch, trigger, attestation) behind a trait with two implementations: CRE and self-hosted. The standalone target must always build and run — enforced in CI — so the platform remains a hosting choice, not an architectural dependency. Platform migration is a re-registration of a new enclave measurement and new node keys, not a protocol change.

### 10.3 Progressive operation

The same binary runs the entire ladder:

1. **Single operator.** One machine, a fixed timer as the epoch clock, Kubo for IPFS. The operator is, functionally, the whole quorum — and clients still verify everything, so the system is already honest-by-construction.
2. **Hosted quorum.** The same logic deployed as a CRE workflow; secrets move into the Vault DON.
3. **Widening quorum.** Additional operators join via governance; thresholds scale (1-of-1 → 2-of-3 → 3-of-5 as membership grows). Every widening is a governance transaction, not a redesign.

### 10.4 Liveness and tombstones

Each epoch, validators run **liveness sweeps** via delegated routing and IPNI lookups. An entry with zero providers across N consecutive epochs is **tombstoned**: its vector is zeroed and its snippet dropped, but the record remains — re-pinning the content at the same CID resurrects it with its reputation intact. The index reflects the network's reality (content lives only while someone values it) and self-cleans spam and abandoned data for free, without any deletion authority existing anywhere in the protocol.

---

## 11. Governance

Governance is exercised through on-chain contracts (multisig + timelock) and covers: protocol parameters (PoW tiers, size caps, cell-gate k, tombstone N), node admission and threshold, denylist signer membership, delisting, and model migrations. All actions are public transactions with a delay period.

**Delisting** is the most sensitive power and is deliberately proceduralized: delistings are signed transactions referencing a denylist overlay entry, recorded in a public transparency log, and reversible by composition — any client or downstream service may verify the chain of custody of every suppression. Governance is the DAO's machinery in functional form: as node operators join, governance seats widen to include them; a formal wrapper (legal or cryptographic) is only appropriate when the seat count is large, and a governance token is explicitly out of scope unless a full securities analysis precedes it.

---

## 12. Compliance Architecture

IPI's position is that abuse mitigation is a *protocol obligation*, not an operator's mercy. The design's specific mechanisms:

1. **Admission filtering.** Signed denylist overlays (seeded from badbits; extended by governance and by independent third parties) are checked before content is fetched — hash-based rejection requires no human ever to view the material.
2. **Display filtering.** Clients apply their composed overlay set at rendering; suppression is the client's decision, made from signed data. Because overlays are forkable, filtering authority is plural and contestable rather than singular and absolute.
3. **Query-side handling.** Abuse-term queries return a warning and help resources, not results.
4. **Delisting.** Governance delisting with a public transparency log (§11), designed to be expeditious, visible, and logged.
5. **The never-fetch principle.** Reports are handled without possession: staff of the supporting organization verify by hash-list membership and metadata — never by retrieving content — and file electronic reports to NCMEC's CyberTipline containing the CID, hash, and facts. A human files the report; automation handles detection, routing, and record-keeping (90-day retention). This discharges the mandatory reporting duty while keeping every human in the loop outside the blast radius of possession offenses.
6. **Safe-harbor posture.** A designated DMCA agent with the Copyright Office, a published takedown policy, and expeditious removal place the system within the §512(d) framework for information-location tools.

**Organizational plan.** The protocol and reference code need no legal entity. At public availability, a small compliance nonprofit (via fiscal sponsorship) serves as the answerable counterparty: registered DMCA agent, reporting accounts, transparency log host. At first revenue, an operating LLC holds the hosted services (§15). The two are firewalled: the commercial entity may read the index but never steer it; no user data flows between them. These entities exist to hold money and answer notices — personal protection derives from the workflow posture above (never-fetch, hash-report), not from corporate structure.

---

## 13. Content Lifecycle and Quality

**Demand-driven persistence** is the protocol's honest statement of physics: content on IPFS lives while anyone values it enough to hold a copy. IPI makes this a feature:

- Unpopular content decays from the index by tombstone, with resurrection by re-pin.
- Spam and abandoned data self-clean; storage economics do the moderation work.
- The **quality registry** — the protocol's only opt-in signal channel — aggregates client feedback into per-key, per-content quality scores used for ranking and as a revalidation signal during liveness sweeps. It is aggregate by design and carries no identifiers.
- **Managed publishing** (§15) is the market answer for creators who want persistence guaranteed rather than earned.

---

## 14. Client Applications

- **Desktop client.** The reference Rust application embeds the query towers, verifies everything, and runs a local node or gateway path.
- **Web client.** The same core compiled to `wasm32`, shipped as a static installable PWA: no backend, IndexedDB for local state, service worker for offline behavior. Visiting is installing. This shape is chosen deliberately: the web tier inherits all privacy properties because the same code runs on the same terms.
- **Seamlessness.** The design goal is that a lay user switching from a centralized engine notices better results and no accounts, and nothing else: autocomplete, streaming results, dead-link handling, and browser search-engine registration are first-class client features.

---

## 15. Sustainability and Economics

**The protocol is free forever.** Indexing, search, and publication cost nothing beyond PoW and gas, both governed toward negligible user cost. Revenue supports the network only through hosted services:

- **Managed publishing** — the flagship service: pinning, scheduled re-broadcast, automatic embedding/submission, and (with §8) key custody and re-signing on update: *"we keep your site verifiably yours as it changes."*
- **Search API** for integrators (later phase).
- Bandwidth/replication tiers, support and deployment services, sponsorships and public-goods grants.

Explicit prohibitions, permanent: no paid submission, no paid ranking, no sale of query or user data (there is none to sell), and no protocol token. The monetization surface is labor and uptime — the business of a service bureau for a commons, not a toll on it.

**Licensing.** Protocol, client, and reference implementations: **Apache-2.0** with a lightweight CLA (preserving relicensing freedom). Hosted-services code: **AGPL-3.0** — network-service use must share modifications, which is precisely the competitive threat for that code. The IPI name and marks are trademark, protected separately from copyright.

---

## 16. Roadmap

The build proceeds as vertical slices, each independently demoable, decentralizing last:

| Stage | Deliverable |
| --- | --- |
| **A — Local proof** | Text-track search over a test corpus: embedding, fixed-point k-means, multi-probe retrieval; byte-identical repeated builds per platform demonstrated (native is the canonical producer — see ADR-0001) |
| **B — Real pipeline** | CAR shard I/O, on-disk vector search at scale, full determinism test suite (property tests, fuzzing, benchmarks) |
| **C — Single-operator network** | One validator on one host, timer-driven epochs, real submissions, clients verifying the full chain |
| **D — Anchored** | `IpiAnchor`, `NodeRegistry`, `Governance` deployed on Fuji; epoch publishes on-chain |
| **E — Published** | Shards and manifests live on IPFS with redundant pinning; third-party clients search without our involvement |
| **F — Decentralized** | CRE workflow live; quorum widened beyond the founding operator; thresholds scaled |
| **Parallel** | Publisher identity layer (signatures → profiles → domain proofs) after Stage C; media track after its gating conditions (denylist coverage, per-type PoW, dual-verifier) are live; web tier alongside |

Media entries go public only when: the signed denylist overlays cover known-bad media, media PoW tiers are set, and the second SigLIP-class verifier is integrated and calibrated per-track.

---

## 17. Open Questions

Stated openly, as research and engineering items rather than commitments:

- **Platform spike:** CRE workflow portability and secrets-freshness mechanics, timeboxed.
- **Per-track verifier selection:** final choice of the text and media second-verifier models; per-track centroid calibration.
- **Cross-track fusion UX:** presentation-layer interleaving rules given non-comparable score scales.
- **Delta shards:** append-log shards for update efficiency between splits.
- **Hash-list licensing:** access to a commercial media hash list for the admission overlays.
- **Key-store UX:** long-term key custody for non-technical publishers in the web tier; rotation recovery flows.
- **Scale calibration:** hubness mitigation and cell statistics as corpus composition shifts.
- **Governance wrapper:** the legal form (if any) appropriate when seat count grows large.

---

## 18. Concluding Remarks

Every search engine that has died on this web died of the same disease: it was somebody's server. IPI's contribution is not a better index — it is an index that does not need its operator to be good, or to survive, or to exist. The verification stack makes honesty the path of least resistance; the epoch chain makes the index's history public property; the publisher layer restores the authorship the content-addressed web quietly removed; and the compliance architecture makes the whole thing runnable by people with names, inside legal systems, without pretending either can be wished away.

The web does not need another search engine. It needs a search layer nobody can hold hostage — least of all its own authors.

---

**Authors.** James Mathis & Jay Mathis. The authors may be reached via the project repository. This document is released under CC BY 4.0; protocol and reference code under Apache-2.0.

*© 2026 James Mathis & Jay Mathis.*
