# ADR-0030 — Harness-owned local embedding runtime

Status: **accepted**, 2026-11-22 (proposed and accepted the same day). Acceptance settles the runtime, the model family and the query-embedding cost. It does **not** authorize implementation, a dependency in the workspace, a model download by the product, or a retrieval-version change; those still wait on the recorded M004 gate miss in decision 1.

Related: [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md) (no mandatory vector store), [ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md) (hybrid stays behind the gate; an owner-supplied provider was the assumed embedder), [Memory M010](../implementation/memory/010-bot-memory-evaluation-at-scale.md), [M014](../implementation/memory/014-harness-local-embedding-channel.md).
Research note: [2026-11-22 harness-local embeddings](../research/2026-11-22-harness-local-embeddings.md).

## Context

Memory retrieval is lexical FTS5, version 4. The M004 gate has not been met. Large-corpus paraphrase recall@5 is `0.864` against a `0.80` floor, and the miss rate is `0.091` against a `0.15` ceiling. The long-range clause was not measured because no LongMemEval or LoCoMo file was supplied.

ADR-0027 already added `memory_embeddings` (schema 43) and settings `memory_hybrid_enabled` (default off), `memory_embedding_model` (default empty), and `memory_second_pass_enabled`. It assumed an owner-supplied embedding provider. A provider sends memory text off the machine. ADR-0008 rejected an external memory service and a required native vector extension.

The owner asked what a small local model would require if the harness itself ran it, in Rust, with no Python sidecar and no network call at retrieval time. That is a different decision from ADR-0027's provider clause. It is an external hard dependency and a licensing choice, so it is an ADR even though the gate still forbids turning it on.

## Decision

Accepted. Decision 1 still withholds implementation until the gate is recorded as missed.

1. **Do not implement the channel until both of these are true.** The owner accepts this ADR, and a later measurement shows the M004 gate missed on the unchanged thresholds. An unmeasured long-range clause does not accept this ADR. A passed gate does not accept it either.

2. **The embedder is in-process Rust, not a provider and not ONNX Runtime.** The harness (`eggui-server`) loads a small BERT embedding model through `candle` on CPU, and on Metal only where the candle build already supports it. Document embedding never happens on the retrieval path: a background job writes float32 blobs into the existing `memory_embeddings` table, and a missing vector ranks on lexical only. The query is embedded once per prompt assembly; decision 6 accepts that cost.

3. **The default model is `BAAI/bge-small-en-v1.5`.** It is MIT-licensed, ungated, 384-dimensional, and already the usual small English retrieval model. `sentence-transformers/all-MiniLM-L6-v2` (Apache-2.0, ungated, 384-dimensional) is the smaller fallback if the BGE weight or prefix rule is awkward in candle. Neither weight is vendored in git. The owner supplies a local directory, or the server performs one explicit download the owner requested. An offline build must not fetch.

4. **Reject these for the default path.** A provider API (egress). A Python sidecar. `ort` / ONNX Runtime as the harness runtime (C++ shared library, `download-binaries` packaging, conflicts with offline local-first builds). `sqlite-vec` or another SQLite extension (ADR-0008; a few thousand 384-d vectors do not need it). EmbeddingGemma (Gemma license, gated clickwrap). A 0.6B or larger model as the default.

5. **ADR-0027's provider clause is superseded for the local path by this acceptance.** The owner-supplied provider remains a rejected alternative. Hybrid still stays off, and no embedding crate is added, until decision 1's gate miss is recorded.

6. **The query embed is accepted on the request path, at the measured cost.** Hybrid scoring needs a query vector, and a query vector cannot be precomputed. Measured on CPU at 384 dimensions: p50 `20 ms` for a 16-token query, `41 ms` at 82, `84 ms` at 161, `199 ms` at 322, against a current retrieval p95 of `4.3 ms`. The owner accepted this on 2026-11-22. It is prompt-assembly cost, not retrieval cost: the run snapshot records that hybrid was used and how long the query embed took, so the number is visible rather than inferred. The document job stays off the request path. A query-vector cache is an optimisation to measure later, not a prerequisite.

## Consequences if later accepted

- One new crate dependency (`candle-core`, `candle-nn`, `candle-transformers`, `tokenizers`), pinned, offline-buildable from `Cargo.lock`.
- A model directory outside the repository, named in config, never in an export.
- Vectors stay derived. Export does not include them. Import rebuilds them or leaves them absent.
- `MEMORY_RETRIEVAL_VERSION` becomes 5 only after the gate is remeasured with the channel on and the owner accepts the result. Until that measurement, the setting can exist and still default off.
- No new table. `memory_embeddings` already has the shape.

## Alternatives considered

1. **Owner-supplied provider, as ADR-0027 wrote.** Still available if this ADR is rejected. It is the egress path the local-first boundary was meant to avoid.
2. **fastembed on `ort`.** Turnkey ONNX models, including BGE and MiniLM. Rejected as the harness runtime because the inference engine is ONNX Runtime, not Rust, and the binary download feature fights the offline package. A later plan may reconsider only if candle cannot load the chosen BERT and the packaging is proven on macOS arm64 and Linux without a network fetch at runtime.
3. **sqlite-vec / sqlite-vector.** Rejected at this scale and by ADR-0008. Brute-force cosine over the candidate subset is the proposed search, after FTS has already limited the set, with a full scan only inside one folder.
4. **Wait forever.** Rejected as a planning outcome. The research and the blocked plan exist so the gate, when it fails, has a runtime ready to accept. They do not turn the channel on early.

## Compatibility

Acceptance changes no runtime behaviour on its own. Existing memories, FTS, and retrieval version 4 stay until the gate miss is recorded and the channel is implemented. The change is additive when it comes: no new table, no new setting, no export format change.

## Residual risks

- **Gate margin.** `0.864` at 4,436 synthetic items is not a long history. The realistic loader is the measurement that matters.
- **Candle API drift.** Resolved for one version pair on one platform: `candle-core`/`candle-nn`/`candle-transformers` `0.11.0` with `tokenizers` `0.22.2` built offline and loaded BGE-small on macOS arm64 CPU on 2026-11-22. A different pin, a cold registry cache, or a Linux build is still unproven, and numerical parity with the reference `sentence-transformers` vectors has not been checked.
- **English bias.** BGE-small and MiniLM are English-first. Memory FTS already assumes English (Porter). A multilingual default is a later decision.
- **Weight supply.** A model that is not on disk means lexical-only, not a silent download.
- **Prefix sensitivity.** BGE expects a query prefix. Forgetting it makes the dense channel worse than lexical. The plan must test that, not assume it.

## Affected subsystems

Memory (retrieval, evaluation, export), Bots (root folder only; no special case), Autonomy (agent folders use the same job), Local Ops (backup must not treat vectors as canonical; model files stay out of the portable bundle).
