# IPI Whitepaper — Reader's Companion

### A plain-language guide for students, recruiters, and evaluators

*Companion to the IPI Whitepaper, Version 1.0 (December 2026). Every section here mirrors the whitepaper's numbering, so the two can be read side by side.*

---

## How to use this document

The whitepaper is a specification: precise, terse, and written for engineers who already speak the vocabulary. This companion is the opposite — it defines every term on first use, explains the *why* behind each design choice, and answers the questions a careful reader will actually ask.

**Three readers, three paths:**

- **The dedicated student.** Read both documents linearly, this one open beside the whitepaper. Every acronym is defined where it appears and again in the glossary (§3).
- **The recruiter or hiring manager.** Read the whitepaper's §1–3 and §10, then this document's §6 — the skill inventory translates the architecture into what it demonstrates about the people building it.
- **The investor or evaluator.** Read the whitepaper's §1, §11–15, and §17, then this document's §5 — the FAQ addresses the moat, the economics, and the honest risks.

---

## 1. The project in one page, with no jargon

**IPFS** is a storage network with no owner: anyone can publish a file, and the file's name is its own fingerprint. Nobody can recall the file, and it survives as long as anyone bothers to hold a copy. But the network has a card-catalog problem — the fingerprint must already be known to find anything. There is no way to *search*.

**IPI is the card catalog.** It reads content on the network, converts it into mathematical representations of meaning, and lets people search by *what things mean* rather than by exact words. That much describes any modern search engine. What makes IPI different is that it is built so that **nobody has to be trusted to run it**:

- Every page of the catalog is published with proof — anyone can check the math and the signatures.
- The catalog's current location is written on a public blockchain, which is a ledger no one can silently edit, so there is also a tamper-proof history of *every version of the catalog ever published*.
- The computers doing the indexing run in hardware-locked private rooms that publish receipts proving what code is inside them.
- Anyone can start running the indexer themselves and join the crew — and the design expects the crew to widen over time.

This matters because **every previous IPFS search engine died**: one shut down when its funding ran out; two more were abandoned by their maintainers; the only survivor is a single person's keyword-only service. Each death had the same cause — the engine *was somebody's server*. IPI's answer is an engine that does not need its operator to be good, to survive, or to exist.

---

## 2. Section-by-section companion

### §1 — Introduction

**Plain English.** IPFS solved publishing but not finding. Search engines that tried to fill the gap were all operator-dependent and died with their operators. IPI is a search layer designed for succession.

**Terms.** *IPFS* — the ownerless storage network. *CID* — a file's fingerprint, which is also its address. *Semantic search* — searching by meaning (vectors), not exact keywords. *IPNI* — a routing index that answers "who has this CID?"; IPI answers "which CIDs mean this?" The two are complements: **IPNI tells you where content lives; IPI tells you what it means.**

**Why this design.** The graveyard is the argument. Centralized search concentrates three powers — ranking control, query surveillance, and the power to die. A decentralized index removes all three at once, or it isn't decentralized.

### §2 — Design Principles

The six principles, in everyday terms:

1. **Verify, don't trust** — don't ask the chef if the meal is good; check the recipe and taste it. Every artifact a client uses is self-checkable.
2. **Client-side everything** — your device does the personal work; the network sees vectors, never words.
3. **Compliance as protocol** — the abuse rules are written in the rulebook (signed, public, forkable data), not left to the referee's discretion.
4. **Demand-driven persistence** — the catalog reflects reality: content exists while anyone values it enough to hold a copy.
5. **Progressive decentralization** — the same engine runs with one driver or many; widening the crew is a setting, not a rebuild.
6. **The index mirrors; it never vouches** — the catalog lists books; it doesn't endorse them.

### §3 — System Overview

Five parts: **validators** (the computers that index), the **index itself** (shards + a manifest), **anchor contracts** (the on-chain pointer and clock), **clients** (where search runs), and **publisher identity** (who published what). A document's lifecycle: submitted → screened → converted to a vector → filed into shards → the manifest listing those shards is signed and anchored → clients search it.

### §4 — Content Admission

**Plain English.** Getting into the index means passing a gauntlet of automated checks: prove you burned some electricity (spam pricing), prove the content isn't on a signed block-list (checked by fingerprint, before anything is even downloaded), prove it is the type of file you claim, and pass a two-model agreement test (the same content processed by two independent AI models must produce compatible results — this defeats inputs crafted to fool one specific model).

**Terms.** *PoW / proof-of-work* — paying for submission in CPU time. *Hashcash* — the specific puzzle format. *Denylist overlay* — a digitally signed block-list, seeded from the community "badbits" list, extendable by anyone with a signing key. *Ensemble verification* — two independent models cross-checking each other. *Centroid gate* — a statistical outlier filter on the resulting vector.

**Why this design.** Every check is deterministic — two honest validators processing the same submission get byte-identical results. That property is the foundation of everything in §9: validators don't *vote* on truth; they each recompute it, and any disagreement is visible.

### §5 — Embedding Models and Modality Tracks

**Plain English.** "Embedding" means converting content into a long list of numbers (a *vector*) such that similar meanings end up close together — so "sunset over water" lands near photographs of sunsets even with zero shared words. Searching then means "find the stored vectors nearest my query vector."

IPI uses two model families, each in its own **track** (self-contained sub-index):

- **Text track** — `nomic-embed-text-v1.5` (made by Nomic AI, open weights, 768 numbers per item).
- **Media track** — a **SigLIP-class dual-encoder** (Google Research): a model with two trained halves — an *image tower* that embeds pictures and a *text tower* that embeds words — deliberately trained so both halves map into **the same number-space**. That shared space is the trick that lets a text query find images.

**The rule:** vectors from different tracks are never compared to each other. Two models that both emit 768 numbers don't produce *the same* 768-number space — comparing across them is mathematically meaningless. So "text" and "images" are separate territories with separate maps, and merging happens when results are displayed (top results from each list), never in the math.

**Why this design.** Each modality gets the best specialist model; each model can be upgraded independently by publishing a *new parallel track* and retiring the old one — vectors are never recomputed in place, and no map ever mixes model versions.

### §6 — Index Construction

**Plain English.** The index is grouped like a well-organized warehouse: similar vectors are clustered around a center point (*k-means* clustering, *centroids*), and each cluster's territory is a *Voronoi cell* — the region of number-space closer to that center than any other. A search only has to look at the few territories nearest the query (*multi-probe*), skipping territories whose recorded *radius* (the furthest member ever seen) rules them out.

**Terms.** *Fixed-point arithmetic (i64)* — doing decimal math with big integers (×1,000,000) instead of floating-point, because floating-point gives *slightly different answers on different chips*, and byte-identical output across validators is the consensus requirement. *Shard* — a ~50 MB chunk of the index stored as a *CAR* (a standard IPFS archive file). *Split* — when a shard fills, it divides in two. *Incremental assignment* — new arrivals join the nearest existing cluster; wholesale re-organization almost never happens. *diskann-rs / Vamana graph* — the library that organizes vectors into a graph for fast nearest-neighbor search without scanning everything; *mmap* (memory mapping) keeps big shards on disk but instantly readable. *GlobalMap manifest* — the table of contents: which tracks exist, their cells, radii, and shard fingerprints.

### §7 — Query Execution

**Plain English.** Your words are converted to a vector **on your own device** — the network never sees the sentence, only numbers. Your device then: picks the few most promising cells, prunes by radius, fetches and searches only those shards, and ranks by vector similarity. If you use a *taste profile* (a running average of vectors you've visited before, blended into your query), that happens entirely on your device too — the protocol carries no personalization signal at all, so there is nothing to leak.

**Terms.** *EMA* — exponential moving average; recent things count more. *Zero telemetry* — the client phones home with nothing, ever.

### §8 — Publisher Identity

**Plain English.** Anyone can generate a keypair — two matched numbers where the *private key* signs and the *public key* verifies — and cryptographically sign what they publish. The signature travels with the record (~100 bytes), and any client can check it. This gives the web something content-addressing quietly removed: **authorship**.

The hard question is naming: a signature proves *the same key published this*, never *this key is who it claims to be*. So organizations bind their key with a **domain proof**: they publish their public key on their own existing website (`/.well-known/ipi-pubkey.json`) or in their DNS records, and clients fetch it from the domain the user already trusts. No central vouching authority (a *CA*, certificate authority) is needed — this is the same pattern the Nostr social protocol proved at scale (its "NIP-05" identifier) and that Keybase pioneered.

Publishers also have **profiles** — small signed documents (name, bio, proof links) — that are pseudonymous by default: a profile can be just a key and a name and still be fully functional. Identity survives **key rotation** by having the old and new keys both sign the change. **Reputation accrues to keys**: a new key starts with low trust and higher spam pricing (like a new email sender) and earns standing through history. Abusing the network burns an identity that took time to build — the first real cost for fake accounts in a system that collects no personal data.

### §9 — Anchoring and Trust

**Plain English.** A *blockchain* is a public ledger enforced by thousands of independent computers; a *smart contract* is a small program deployed onto it that runs exactly as written and cannot be edited after deployment — not even by its authors. IPI stores one tiny record there per publishing cycle (*epoch*): the current catalog's fingerprint, the hardware receipt (see §10), the sign-off rule, and a timestamp. That record is a **pointer and a clock**: tamper-proof, globally visible, and cheap. Reading it is free; only the occasional write costs a small fee (*gas*).

**The sign-off is a threshold signature**: of the n currently registered validator keys, at least t must sign (like a vault needing 2-of-3 managers). Crucially, **there is no shared secret anywhere in the design** — no master key to steal, no recovery authority to subpoena. Each validator holds only its own key, generated inside its own hardware.

**Terms.** *Avalanche C-Chain* — the public blockchain used (EVM-compatible, meaning it runs the same standard contract format as Ethereum). *Fuji* — its free test network. *EVM / Solidity / Foundry* — the contract CPU, the language, and the standard developer toolkit. *secp256k1* — the signature curve (same family Ethereum uses). *RFC 6979* — a standard making the random-seeming part of each signature deterministic, eliminating a classic key-leak class. *multisig + timelock* — governance execution: m-of-n keys required, plus a public waiting period before changes take effect.

### §10 — Validator Network

**Plain English.** Validators run inside a **TEE — a trusted execution environment**: a hardware-enforced private room inside the processor. Even the machine's owner cannot see inside or alter what runs there. Each run produces **attestation** — a signed receipt containing the **MRENCLAVE**, a fingerprint of the exact code inside the room. That fingerprint is published every epoch on-chain; clients compare it to the expected value derived from the public build. Wrong fingerprint = don't trust the epoch.

The deployment platform for the first quorum is **Chainlink's CRE — the Chainlink Runtime Environment** — a framework for running custom computation across a decentralized network of TEE nodes, with **Vault DON** (Chainlink's encrypted secrets-management service; a *DON* is Chainlink's term for a coordinated oracle node set). The design deliberately keeps Chainlink swappable: **all validation logic is a plain Rust library; the platform is a thin removable adapter** — enforced by CI, which must always be able to build and run the same logic standalone. Chainlink is a hosting choice, not an architectural dependency.

**The progressive ladder:** one operator on one machine (the epoch clock is literally a timer) → the same code as a CRE workflow → more operators joining, thresholds widening. And each epoch, validators run **liveness sweeps** — checking whether indexed content still exists anywhere on the network — and **tombstone** entries that have vanished: zeroed, not deleted, so re-uploading the same content at the same fingerprint resurrects it with its reputation intact.

### §11 — Governance

**Plain English.** A small set of parameters (spam pricing, size limits, thresholds) and powers (delisting, node admission) must be changeable. Changing them is an on-chain transaction executed by a **multisig** (m-of-n keys required) with a **timelock** (a mandatory public delay, so every change is visible before it takes effect). Delistings additionally land in a **public transparency log** — suppression is itself public record.

There is deliberately **no governance token**: token voting means wealth voting (whales buy governance), and selling tokens to fund development is the exact securities-law exposure the project refuses. Instead, **seats come from running validators** — you earn a vote by contributing compute to the commons, not by buying influence.

### §12 — Compliance Architecture

**Plain English.** A public index will attract abuse; the design treats handling it as a **protocol obligation**, not an operator's mercy. Six mechanisms, in order: signed block-lists checked *before content is ever downloaded*; the same signed lists applied by each client at display (each client chooses its list set — filtering authority is plural and contestable); abuse-term queries return warnings and help resources, not results; governance delisting with a public log; the **never-fetch principle** — reports are verified by fingerprint-matching against known-bad lists, *no human ever opens the file*, and mandatory reports to NCMEC (the US child-safety clearinghouse) are filed electronically with fingerprint and metadata by a person, with 90-day record retention; and a registered DMCA agent + published takedown policy, placing the system in the US safe-harbor framework for search engines (§512(d)).

**Terms.** *DMCA* — US copyright law; its §512(d) shields "information location tools" that register an agent and act expeditiously on notices. *NCMEC CyberTipline* — the federal reporting clearinghouse. *§2258A* — the mandatory-reporting statute (which explicitly does not require proactive scanning).

**Organizations.** The protocol needs no legal entity. At public availability, a small compliance nonprofit (via fiscal sponsorship) becomes the answerable counterparty — registered agent, reporting accounts, log host. At first revenue, a separate LLC holds the hosted services. The two are firewalled: the commercial side may read the index but never steer it.

### §13 — Content Lifecycle

**Plain English.** The catalog is honest about physics: content lives while someone values it. Unpopular content fades by tombstone (revivable); spam and abandoned data self-clean because nobody pins them; an opt-in, aggregate **quality registry** feeds ranking and revalidation. Creators who want persistence guaranteed rather than earned can buy it (§15).

### §14 — Client Applications

**Plain English.** The same Rust core ships two ways: a desktop app, and a **web app compiled to WASM** — WebAssembly, a format browsers run natively — delivered as a **PWA** (progressive web app: a website that installs like an app and works offline, using the browser's local database, *IndexedDB*, and a *service worker* for caching). No backend exists; visiting is installing. The web client inherits every privacy property because it literally runs the same code under the same rules.

### §15 — Sustainability and Economics

**Plain English.** The protocol is free forever. Revenue comes only from services around it: **managed publishing** — pinning, automatic re-submission, key custody, and re-signing content as it changes ("we keep your site verifiably yours as it updates") — a search API for integrators later, and support/deployment. Four permanent prohibitions: no paid submission, no paid ranking, no sale of query data (none exists), no protocol token.

**Licensing.** Core code: **Apache-2.0** (permissive; anyone may run, embed, and build on it — chosen to maximize adoption and auditors). Hosted-services code: **AGPL-3.0** (network use must share modifications — the correct copyleft bite for server code). The name and logo are protected separately as trademark.

### §16 — Roadmap

**Plain English.** Six stages, each a working slice: local search proof → real storage pipeline → single-operator live network → on-chain anchoring (test network first) → published on IPFS → decentralized quorum. Publisher identity and the media track ride alongside. The principle is **centralize first, decentralize last**: each stage is independently demoable, and the decentralizing steps are additions, not rewrites.

### §17 — Open Questions

The whitepaper lists its genuine unknowns — platform portability, model choices, fusion UX, key custody UX — as open items. Treat this as a feature: it marks the boundary between what is designed and what is honestly being researched.

---

## 3. Glossary

| Term | Definition |
|---|---|
| **AGPL / Apache-2.0** | Open-source licenses; Apache is permissive (use freely), AGPL forces server operators to share modifications. |
| **Avalanche C-Chain** | The public blockchain hosting IPI's contracts; EVM-compatible. *Fuji* is its free test network. |
| **badbits** | The IPFS community's shared list of known-bad content fingerprints. |
| **CA** | Certificate authority — a trusted middleman vouching for identities. IPI has none by design. |
| **CAR** | Content Addressable aRchive — IPFS's standard container file. Shards are CARs. |
| **CID** | Content Identifier — a file's cryptographic fingerprint, which doubles as its address. |
| **CL2 normalization** | Rescaling vectors to unit length so comparisons measure direction only. |
| **CRE** | **Chainlink Runtime Environment** — Chainlink's platform for running custom computation across TEE nodes. |
| **DAG-CBOR** | IPFS's canonical binary format for structured data (like JSON, but hash-consistent). |
| **DMCA §512(d)** | US copyright safe harbor for search engines: registered agent + policy + expeditious removal. |
| **DNS TXT** | A text record in a domain's settings; usable as a place to publish a key proof. |
| **DON** | Chainlink's term for a decentralized oracle network — a coordinated node set. |
| **dual-encoder** | A model with two trained halves (image + text) mapping into one shared space — enables text→image search. |
| **Ed25519 / secp256k1** | Two standard digital-signature schemes; Ed25519 for publisher keys, secp256k1 for validator keys (chain-compatible). |
| **EMA** | Exponential moving average — a running average weighting recent items more. |
| **ensemble verification** | Two independent models must agree on an embedding; defeats single-model attacks. |
| **epoch** | One publishing cycle of the index (like a magazine issue). |
| **EVM / Solidity / Foundry** | The contract virtual machine, its language, and its standard toolkit. |
| **eth_call / gas** | Free blockchain reads / paid blockchain writes. |
| **hashcash / PoW** | Proof-of-work: burn CPU time on a puzzle to price spam in electricity. |
| **IPFS / Kubo** | The ownerless storage network / its standard node software. |
| **IPNI** | Routing index answering "who has this CID?" Complementary to IPI. |
| **IPNS** | IPFS's signed mutable pointer for changing content; optional mirror in IPI. |
| **k-means / centroid / Voronoi cell** | Clustering algorithm / a cluster's center / the region nearest that center. |
| **manifest (GlobalMap)** | The per-epoch table of contents: tracks, cells, radii, shard fingerprints. |
| **mmap** | Memory mapping — files accessed as if they were RAM. |
| **MRENCLAVE / attestation** | Fingerprint of the exact code inside a TEE / the signed receipt proving it's really running. |
| **multisig / timelock** | m-of-n keys required to act / a mandatory public delay before changes take effect. |
| **NCMEC CyberTipline** | The US child-safety report clearinghouse. |
| **nomic-embed-text-v1.5** | The text embedding model (768-dim, open weights). |
| **NIP-05** | Nostr's standard for binding a key to a domain — the domain-proof precedent. |
| **ONNX** | An open format for running neural networks without the original training framework. |
| **PWA / service worker / IndexedDB** | Installable website / its offline-caching script / the browser's local database. |
| **radius / multi-probe** | A cell's recorded max member distance / search only the most promising cells. |
| **RFC 6979** | Standard for deterministic signature nonces; kills a key-leak bug class. |
| **shard / split** | ~50 MB index chunk as a CAR / dividing a full shard in two. |
| **SigLIP** | Google Research's image-text dual-encoder family (the media track). |
| **TEE / enclave** | Trusted execution environment — a hardware-enforced private room in the CPU. |
| **tombstone** | A dead-but-revivable entry: zeroed, not deleted. |
| **Vamana / diskann-rs** | The graph index for fast nearest-neighbor search at disk scale. |
| **WASM** | WebAssembly — sandboxed bytecode browsers run natively; the web client's format. |
| **Welford statistics** | One-pass running mean and standard deviation; powers the outlier gate. |
| **zero telemetry** | The client reports nothing, ever; there is no identifier to report. |

---

## 4. Vendor and platform map

| Piece | Who makes it | What it is to IPI | Swappable? |
|---|---|---|---|
| Storage network | IPFS / Kubo (Protocol Labs, open source) | The content layer IPI indexes | It's the substrate, not a choice |
| Routing lookups | IPNI (cid.contact) | Liveness sweeps | Yes — any routing method works |
| Blockchain | Avalanche (Ava Labs) | Hosts the anchor contracts | Yes — any EVM chain; one redeploy |
| TEE platform | Chainlink CRE + Vault DON | First quorum's hosting + secrets | Yes — the portability rule (CI-enforced) |
| Text model | Nomic AI (open weights) | Text embeddings | Yes — via new parallel track |
| Verifier model | MiniLM-class (Microsoft, open) | Ensemble cross-check | Yes — same |
| Media model | SigLIP-class (Google Research, open) | Image/video embeddings | Yes — same |
| Vector search | diskann-rs (open source, from Microsoft DiskANN) | Nearest-neighbor index | Yes — library swap |
| Language | Rust | All of it; one core, three targets | — |

The pattern: **every dependency is open source, an open standard, or behind a swappable adapter.** The two parties with real leverage (Chainlink, Avalanche) sit behind CI-enforced portability and a one-command redeploy respectively.

---

## 5. FAQ — the questions evaluators actually ask

**Why not just run a normal search engine?** Because every one that tried on this network died with its operator, and a centralized index also re-creates the two problems the decentralized web exists to escape: ranking control and query surveillance. IPI's index cannot be quietly steered (clients verify everything) and cannot die with a person (anyone can run the validator).

**What stops validators from lying?** Three stacked mechanisms: (1) the gauntlet and index math are *deterministic*, so two honest validators always agree byte-for-byte — a lie produces an epoch that fails verification; (2) the epoch must be threshold-signed by a quorum of independently-keyed nodes; (3) every client re-verifies signatures, fingerprints, and the hardware receipt. There is no "trust the server" anywhere in the path.

**What stops the index filling with abuse?** Layered: spam is priced in electricity (proof-of-work); known-bad fingerprints are rejected before download (signed block-lists); abuse-term queries return help resources, not results; a delisting path exists and is publicly logged; and content nobody pins decays from the index on its own. Media indexing is deliberately *gated* behind stronger protections until they exist.

**Why does this need a blockchain at all?** For exactly one job: a tamper-evident global pointer and clock ("the current catalog fingerprint, as of when") without a trusted server. That's the whole on-chain footprint — a tiny record, a few dollars of writes per epoch, free reads.

**What's the moat?** Open source, so the moat is participation, not secrecy: a verified corpus, publisher reputation graphs, and epoch history compound with use, and every participant (validators, clients, publishers) strengthens the network a competitor would have to rebuild from zero. The data is forkable — the trust graph isn't.

**What's the biggest risk?** Bootstrapping: the index is useful when publishers are present, and publishers come when the index is used — the classic two-sided cold start, addressed by starting with a single operator and a focused content niche. The second risk is legal attention on the media tier, which is precisely why media is gated behind stronger abuse protections before it goes public.

**Who pays, for what?** Submitters pay in compute (proof-of-work); validators are enthusiasts and service providers; searchers pay nothing. Commercial revenue comes from managed publishing services around a free protocol.

**Is this legal to run?** The whitepaper devotes its §12 to this: safe-harbor registration, published takedown policy, mandatory-reporting workflow with a never-open-the-file rule, and answerable entities at the right stages. The graveyard in §1 is exactly what that architecture is engineered to avoid.

---

## 6. What building this demonstrates (for recruiters)

The architecture, read as a résumé, evidences:

- **Systems engineering in Rust** — deterministic numerics across platforms, memory-mapped structures, subprocess and platform abstraction.
- **Machine learning & information retrieval** — embedding pipelines, approximate nearest-neighbor search, ensemble verification, calibration and drift awareness.
- **Distributed systems judgment** — content addressing, consensus-by-identical-recomputation, epoch design, failure and succession analysis.
- **Smart contract engineering** — minimal no-funds contracts, threshold signatures, multisig/timelock governance, test-first deployment (Foundry).
- **Security engineering** — hardware attestation, key hygiene (deterministic nonces), abuse economics, and a security posture designed against real precedent rather than slogans.
- **Product and legal judgment** — sequencing (centralize first, decentralize last), trigger-based organizational planning, and the discipline to write open questions down.

The roadmap's shape matters as much as the content: it is a sequence of independently demoable vertical slices, built to be executed by a very small team, in public.

---

## 7. Verifying the claims

The whitepaper's central claim is that you don't have to trust its authors. The companion's suggestion: take that literally. When the milestones ship, every claim is checkable in public — the code repository and its CI, the test-network contracts, the manifest fingerprints (fetch and hash them yourself), and the delisting transparency log. **The project is designed to be audited by strangers; this document is written so that strangers can start.**

---

*Companion to the IPI Whitepaper v1.0 (December 2026) — James Mathis & Jay Mathis. Released under CC BY 4.0.*