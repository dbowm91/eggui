# Memory M014 — Harness-local embedding channel

Status: **blocked**. Do not implement. Repository baseline `fd9f245`, schema 46.
Blocker:

- The M004 gate has not been met. Large-corpus paraphrase recall@5 is `0.864` (floor `0.80`) and the miss rate is `0.091` (ceiling `0.15`). The long-range clause is unmeasured and, as written, not computable by the current harness.

Cleared 2026-11-22: [ADR-0030](../../adrs/ADR-0030-harness-local-embedding-runtime.md) is **accepted**, including the query-embedding cost. That settles which runtime and model to use. It does not authorize implementation, and this plan stays blocked until the gate is recorded as missed.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Research: [2026-11-22 harness-local embeddings](../../research/2026-11-22-harness-local-embeddings.md).
This plan supersedes the deferred dense half of [A005](../autonomy/005-memory-hierarchy-and-hybrid-retrieval.md) only after the blockers clear. Until then A005's "no embedding adapter" deferral stands.
Primary class: capability.

## 1. Objective

When, and only when, the blockers clear, add an optional in-process embedding channel that the harness runs itself. Vectors are derived, scoped, and absent from the retrieval hot path. Lexical retrieval remains the default and the fallback.

This document is the handoff for that future pass. It is not permission to start it.

## 2. Readiness and dependencies

HARD, one unmet:

- ~~ADR-0030 accepted by the owner.~~ **Met 2026-11-22.** Accepted with decision 6, which accepts the measured query-embed cost on prompt assembly.
- A recorded M004 miss on the unchanged thresholds. An unmeasured long-range clause still cannot authorize the change. A miss on the synthetic paraphrase slice is necessary but not sufficient without that clause, and the clause needs harness work before it can be measured at all — see [blocker 2 analysis](../../research/2026-11-22-harness-local-embeddings.md#why-blocker-2-is-harder-than-it-looks).

INTERFACE, already present and frozen:

- `memory_embeddings(kind, ref_id, model, dim, vector, created_at_ms)` in migration 0043. `vector` is float32, `length(vector) = dim * 4`, `dim` between 8 and 8192. Delete triggers already remove vectors with their source row.
- Settings `memory_hybrid_enabled` (default 0), `memory_embedding_model` (default empty), `memory_second_pass_enabled` (default 1, unimplemented).
- `MEMORY_RETRIEVAL_VERSION = 4`.

SOFT: M011, M012 and M013. They improve the lexical path. Their results do not clear these blockers.

OPERATIONAL, only after acceptance: a local model directory the owner placed or explicitly asked the server to download; macOS arm64 and Linux build hosts that can compile the pinned candle crates offline from `Cargo.lock`.

## 3. Inspected current-state evidence

- No `candle`, `ort`, `fastembed`, or `onnx` dependency exists in any `Cargo.toml`.
- Schema 43 already has the vector table and the cleanup triggers. Schema is 46. A second vector table would be a mistake.
- A005 closed the lexical half and left the dense channel unwired because no provider was configured and the gate had not been remeasured.
- External research on 2026-11-22, recorded in the research note and ADR-0030: candle can host a BERT embedder in-process; fastembed's default path is ONNX Runtime; BGE-small is MIT and ungated; MiniLM-L6 is Apache-2.0 and ungated; EmbeddingGemma is gated under the Gemma license.
- A second 2026-11-22 pass, still research only, compiled `candle-core`/`candle-nn`/`candle-transformers` `0.11.0` with `tokenizers` `0.22.2` **offline** from the local registry cache in a throwaway `/tmp` crate, and loaded `BAAI/bge-small-en-v1.5` on CPU: 19.2 s dev build, 406 ms load, 384 dimensions, CLS pooling, 127.3 MiB of safetensors, 250 MB peak RSS. Batched document embedding runs at about 3 ms per item; a single query embed costs 20 ms at 16 tokens and 84 ms at 161 tokens. Brute-force cosine over 5,000 vectors is 0.8 ms. No workspace dependency was added and no weight was committed.
- **Unresolved by the documents:** hybrid scoring needs a query vector on every retrieval, and the query cannot be precomputed. The measured 20–200 ms query embed is 5–20× the current retrieval p95 of 4.3 ms, so the §4 invariant "no network call on the retrieval path" and the §5 sentence "it does not run on the request path" describe the document job only. The ADR must either accept the query cost, specify a query-vector cache, or state a different retrieval shape before this plan can be implemented.

## 4. Invariants and non-goals

Invariants, binding on the future implementer:

- The channel ships off. A missing model, a failed load, or a missing vector is lexical retrieval with a recorded reason. Chat does not wait on the embedder.
- No provider call and no network call on the retrieval path. No network call at all unless the owner explicitly requested a one-time download. The query embed is local, bounded by the constants below, and recorded in the run snapshot with its duration.
- Vectors are derived. They are not exported. Import leaves them absent until the job rebuilds them.
- Scope isolation is unchanged. A vector is retrieved only with its source row, and the source row's folder policy still applies.
- The model file is never mounted in the workspace VM and never written into the portable bundle.
- Weights are not committed to git.
- `MEMORY_RETRIEVAL_VERSION` stays 4 until a measured hybrid run is accepted. A version-5 snapshot records its version.
- The M004 thresholds are not edited to make the channel look necessary, and they are not edited to make hybrid look successful.

Non-goals:

- Implementing any of this while the status is blocked.
- A Python service, an external vector database, or sqlite-vec.
- Embedding deep-research runs, incognito chats, or wake briefs.
- A multilingual model, a reranker, or the unimplemented second pass. Those are later plans.
- Vendoring LongMemEval.

## 5. Expected changes, after the blockers clear

Crate and runtime:

- Add pinned `candle-core`, `candle-nn`, `candle-transformers`, and `tokenizers`. Prove the pin against the real crate API with a tiny in-tree test that embeds two fixed strings and checks the dimension. Do not trust a blog snippet.
- Load `BAAI/bge-small-en-v1.5` from an owner-supplied directory of safetensors plus tokenizer. Apply the model's query prefix on queries and the passage prefix on documents. If that prefix cannot be implemented correctly, stop and use MiniLM-L6 rather than shipping an unprefixed BGE.
- Device is CPU by default. Metal is allowed only if the same vectors, within a recorded tolerance, match the CPU vectors on a fixture. A GPU mismatch falls back to CPU.
- One model in memory for the process. The job is serialised and never runs on the request path. The query embed does run during prompt assembly, once per retrieval, at the cost accepted in ADR-0030 decision 6: roughly `20 ms` at 16 tokens and `84 ms` at 161 on CPU. It is measured, recorded in the snapshot, and skipped entirely when the setting is off.

Job:

- A bounded background job embeds `memory`, `episode`, and `summary` rows that lack a vector for the configured model id. Idempotent on `(kind, ref_id, model)`. A changed source invalidates the vector by deleting it in the same transaction as the source update, then the job refills.
- Batch size and a per-pass row cap are constants. A pass that exceeds its time budget stops and resumes. Memory paused means the job does not run.

Retrieval, still off by default:

- When `memory_hybrid_enabled` is on and the model id matches stored vectors, candidates are the FTS top 64 plus the dense top 64 inside the same scope. Merge on `(kind, ref_id)`. Score `0.55 * lexical + 0.45 * cosine`, then the existing version-4 components. These weights are a candidate. The eval picks the pair. They are not a default to sneak in.
- Dense search is brute-force cosine over the scope's vectors, not a SQLite extension. At a few thousand 384-d rows this is a sequential read. If a scope ever exceeds a recorded threshold (propose 50,000 vectors; measure before changing it), stop and write a new plan. Do not add sqlite-vec inside this one.
- Version becomes 5 only in the closure record of the gate remeasure, after the owner accepts the numbers.

Config:

- Model directory and model id live in the local config, not in `providers.toml` as a network provider. Empty directory means off.

## 6. Ordered work packages

Do not start these while blocked.

1. Pin candle and prove a two-string embed offline from a fixture weight, or stop if the weight cannot be supplied without a network fetch the owner did not ask for.
2. Background job into `memory_embeddings`, with fallback tests.
3. Hybrid candidate merge behind the setting, default off.
4. Eval matrix on Standard, Large, and the realistic loader if a dataset is present. Record the gate decision. Do not flip the default inside this package.
5. Docs, export exclusion test, and a closure record. Only then may a follow-up plan propose default-on.

## 7. Crash, cancel, error and concurrency semantics

The job is idempotent. A crash resumes. A model-load failure disables the channel for the process and records the reason; retrieval stays lexical. Two passes do not embed the same key concurrently. Deleting a memory deletes its vectors by the existing trigger. Pausing memory cancels a queued pass and does not delete vectors.

## 8. Migration and compatibility

No new migration while the table and settings exist. A future model id is a new `model` key, not a schema change. Old exports import with no vectors. Retrieval version 4 remains the default until the closure record says otherwise.

## 9. Focused tests

Write these only after the blockers clear.

- Setting off: a run snapshot is version 4 and identical to lexical on a fixture.
- Missing model: lexical, with the reason recorded, and no download.
- One folder cannot see another folder's nearest vector.
- A wake brief is not embedded.
- Export contains no vector blob and no model file.
- Query prefix: a BGE query without the prefix must not be the tested path.

## 10. Broad tests and verification commands

After the blockers clear:

```sh
cargo test --offline -p eggui-server memory_eval -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server -- --test-threads=1
```

Offline means the model directory is local. A test that fetches Hugging Face fails the milestone.

## 11. Documentation

When implemented: `architecture/memory.md` describes the off-by-default channel, the model id, the fallback, and the version rule. The ADR status moves only when the owner accepts it, not when the code compiles.

## 12. Acceptance criteria

None of these can be met while the plan is blocked.

1. ADR-0030 is accepted and the gate miss is recorded first.
2. With the setting off, behaviour is version 4.
3. With the setting on and a local model, hybrid is measured, scoped, and absent from exports.
4. No ONNX Runtime dylib, no sqlite-vec, no provider egress, no vendored weights.

## 13. Stop conditions

Stop immediately if implementation starts while the M004 gate has not been recorded as missed. Stop if candle cannot load the chosen model without a runtime network fetch or a C++ inference library. Stop rather than switching to `ort` inside this plan; that is a new ADR. Stop rather than lowering a threshold, and stop rather than redefining the long-range clause after seeing its number.

## 14. Closure and handoff

Closure record, when the blockers have cleared and the work is done: `plans/closure/memory/014-status.md`. Until then there is nothing to close. M011–M013 do not wait on this plan.
