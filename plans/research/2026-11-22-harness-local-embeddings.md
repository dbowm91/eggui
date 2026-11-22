# Harness-local embeddings

Research note, 2026-11-22, first pass, plus a second pass that compiled the
crates and ran the model. Not a plan and not an ADR. The decision, accepted
2026-11-22, is [ADR-0030](../adrs/ADR-0030-harness-local-embedding-runtime.md).
The blocked handoff is
[Memory M014](../implementation/memory/014-harness-local-embedding-channel.md).

The first pass changed no code and compiled nothing. The second pass built a
throwaway crate under `/tmp`, outside the repository, and ran
`BAAI/bge-small-en-v1.5` on CPU. **No repository code changed, no dependency was
added to the workspace, and no weight was committed.** The measurements are in
[Measured spike](#measured-spike-2026-11-22-second-pass) below. They do not
clear the remaining blocker: the M004 gate is still not missed.

## What has to be true before any embedding work

The lexical gate has not failed. On the large synthetic corpus, paraphrase recall@5 is 0.864 against a 0.80 floor, and the miss rate is 0.091 against a 0.15 ceiling. The long-range clause was never run: the ignored loader looks for an owner-supplied LongMemEval or LoCoMo file and skips when it is absent. ADR-0008 forbids a mandatory vector store. ADR-0027 keeps hybrid off until that gate fails, and it assumed an owner-supplied provider, which is an egress path.

A local runtime does not waive the gate. It only answers which runtime to use if the gate later fails. The owner accepted ADR-0030 on 2026-11-22; that acceptance settles the runtime and the query cost, and it does not waive the gate.

## What "the harness runs it" rules out

The harness is the Rust server. A fit runtime loads inside that process and embeds documents on a background job, not on the retrieval path; the query vector is the exception the measurement below exposes. A missing vector falls back to FTS. That shape is already sketched: schema 43 has `memory_embeddings` as float32 blobs keyed by `(kind, ref_id, model)`, and the hybrid settings default off. There is no `candle`, `ort`, `fastembed`, or ONNX dependency in the workspace.

These do not fit:

- A provider embedding API. It sends memory text off the machine. That is the residual risk ADR-0027 already names.
- A Python sidecar or a separate memory service. ADR-0008 rejected Mem0, Letta, and Zep for that reason.
- ONNX Runtime via `ort` or fastembed's default backend. fastembed 7.7 is a real Rust API and it lists BGE-small and MiniLM, but its default engine is ONNX Runtime through `ort`, with a `download-binaries` build feature. That is a C++ shared library and a packaging problem for an offline, local-first binary. fastembed's candle backend is a different feature, used for some larger models, not a reason to take the ONNX default. The ort release notes were read as a search snippet, not as a compiled API. Do not adopt ort until someone builds it offline on macOS arm64 and Linux and records the dylib story. ADR-0030 does not choose that experiment.
- sqlite-vec or sqlite-vector. A native SQLite extension, which ADR-0008 already rejected. A few thousand 384-dimensional vectors are a sequential cosine over one folder after FTS has limited the set. An extension is a packaging cost for a problem this store does not have. If a scope ever passes a measured tens-of-thousands threshold, that is a new plan.
- EmbeddingGemma 300M. The model card requires accepting Google's Gemma license and is gated. That is a clickwrap, not a weight the harness can ship or fetch unattended.
- A 0.6B-class model as the default. Qwen3-Embedding-0.6B is exposed by fastembed behind a candle feature. Its license card was not opened in this pass, and its size is the wrong default for a memory job that must stay off the request path. It can be a later owner-selected model. It is not the recommendation.

## What fits

`candle` is the runtime that matches the constraint: Rust, in-process, CPU everywhere, Metal only where the same vectors match CPU on a fixture. The candle BERT example is the published path for `sentence-transformers/all-MiniLM-L6-v2` (the huggingface candle `bert` example, also mirrored by the pgvector-rust candle example). The second pass compiled it and loaded BGE-small through `candle_transformers::models::bert`, so this is now a measured path rather than a cited one — see below.

Two ungated models are small enough and licensed for a default:

| Model | License seen this pass | Dim | Why it is or is not the default |
|---|---|---|---|
| `BAAI/bge-small-en-v1.5` | MIT, ungated, from the Hugging Face model API | 384 | Recommended default. English retrieval model, fastembed's usual default, query/passage prefixes that the plan must implement and test. |
| `sentence-transformers/all-MiniLM-L6-v2` | Apache-2.0, ungated, from the Hugging Face model API | 384 | Fallback if BGE's prefix or weight does not load in candle. Smaller BERT. Weaker retrieval than BGE on public MTEB-style comparisons; that comparison was not re-run here. |
| `nomic-ai/nomic-embed-text-v1.5` | Apache-2.0, from the model card snippet | 768, matryoshka down to 64; 137M parameters as reported by a Dell/Hugging Face card | Too large for the default. 8k context is attractive and unused, because memories and episodes are already capped far below that. |

On-disk byte sizes, measured from the files the second pass downloaded to `/tmp`, with the safetensors byte count matching the Hub tree API:

| File | Bytes |
|---|---|
| BGE-small `model.safetensors` | `133,466,304` (127.3 MiB) |
| BGE-small `tokenizer.json` | `711,396` |
| BGE-small `config.json` | `743` |
| MiniLM-L6 `model.safetensors` | `90,868,376` (86.7 MiB) |
| MiniLM-L6 `tokenizer.json` | `466,247` |

BGE-small is about 128 MiB on disk; MiniLM-L6 is about 87 MiB. The BGE
`config.json` deserializes into candle's `bert::Config` unchanged — every field
the struct requires (`vocab_size`, `hidden_size`, `num_hidden_layers`,
`num_attention_heads`, `intermediate_size`, `hidden_act`, `max_position_embeddings`,
`type_vocab_size`, `initializer_range`, `layer_norm_eps`, `pad_token_id`,
`position_embedding_type`, `use_cache`, `classifier_dropout`, `model_type`) is
present — so no config translation layer is needed. Pooling is CLS
(`1_Pooling/config.json`: `pooling_mode_cls_token: true`, dimension 384), not mean
pooling; an implementer who assumes mean pooling gets different vectors.

Weights stay out of git. The owner supplies a directory, or asks for one download. An offline `cargo` build must succeed with no model present; the channel then stays lexical. Export does not include vectors or the model file. Import rebuilds vectors or leaves them missing.

## Measured spike (2026-11-22, second pass)

A throwaway crate under `/tmp/m014-spike`, outside the repository, with
`candle-core`, `candle-nn`, `candle-transformers` at `0.11.0` and
`tokenizers` `0.22.2` (feature `onig`), on `rustc 1.89.0`, macOS arm64,
14 cores. Nothing here is a repository change.

**Offline build: yes.** `cargo metadata --offline` resolved and
`cargo build --offline` finished in **19.2 s** (dev) against the machine's
existing registry cache; the release build of the spike took **31.4 s**. The
transitive closure — `safetensors 0.8.0`, `gemm 0.19.0`, `half 2.7.1`,
`rayon`, `onig`, `esaxx-rs`, `spm_precompiled` — was already present. No
network was used for the build, and no ONNX Runtime dylib was involved. This
clears the "candle API drift" residual risk for this version pair and this
machine; it does not prove a cold-cache or Linux build.

**Load: 406 ms** to mmap the safetensors and build `BertModel` on CPU. Output
is 384-dimensional, CLS-pooled and L2-normalized, which matches the model card's
retrieval recipe.

**Query latency, single short text, release, 15 samples after warm-up:**

| Tokens | p50 | p95 |
|---|---|---|
| 16 | 20.0 ms | 21.7 ms |
| 82 | 41.5 ms | 45.8 ms |
| 161 | 83.8 ms | 109.4 ms |
| 322 | 199.0 ms | 410.9 ms |

**Document throughput, batched, release:** 16 texts 67 ms, 32 texts 107 ms,
64 texts 192 ms — about **3 ms per item** at batch 64. A 4,436-item corpus is
therefore roughly 13 s of one-time background work, not a per-request cost.

**Memory:** peak resident set **250 MB** for the process with the model loaded
and a batch in flight.

**Cosine scan:** 5,000 vectors of 384 dimensions scored in **0.8 ms**, so the
proposed 50,000-vector ceiling would be about 8 ms of sequential scan and the
plan's "do not add sqlite-vec yet" holds.

**Prefix:** on one hand-written pair the query prefix changed the vectors
measurably — target cosine `0.6226` with the prefix against `0.6262` without,
and the target-minus-distractor margin `0.1225` against `0.1021`. One pair is
not evidence that the prefix helps; it is evidence that omitting it changes
results, which is why the plan must test the prefixed path and nothing else.

### The gap this measurement exposes

M014 §5 says the model "does not run on the request path", and §4 says a
missing vector falls back to lexical. Both are true of the *document* job. But
hybrid scoring needs a **query** vector on every retrieval, and that vector
cannot be precomputed. At 20 ms for a 16-token query and 84 ms for a 161-token
query, against a current retrieval p95 of **4.3 ms**, a request-path query
embed is a 5–20× increase in retrieval time whenever the setting is on.

That is not necessarily fatal — prompt assembly happens once per run, and a run
costs seconds — but it is a decision the ADR does not make and the plan does not
budget. Before implementation, M014 needs one of:

1. an explicit acceptance that hybrid retrieval adds a query embed of roughly
   20–200 ms to prompt assembly, recorded in the snapshot and measured in the
   eval matrix; or
2. a query-vector cache keyed by `(model, hash(query))`, with its own bound and
   eviction rule; or
3. a different retrieval shape that never embeds a query, which this note does
   not have.

The invariant "no retrieval-hot-path model call" should be reworded to name
document embedding specifically, or dropped, rather than left to mean two
different things.

## Why blocker 2 is harder than it looks

The rule, quoted from Memory M010 §5.5: a material long-range gap is
`recall@5 < 0.80` on the realistic paraphrase slice, **or** `recall@5 < 0.60`
on the long-range slice with a gap of at least `0.20` against the lexical
baseline. Measured today: `0.955` / miss `0.045` at 612 items, `0.864` / miss
`0.091` at 4,436 items. Neither trips it. Four problems sit underneath that
sentence.

### 1. The paraphrase slice is 22 probes, so the gate flips on two items

`0.864` is `19/22`. The `0.80` floor is crossed at `17/22 = 0.773`. The `0.15`
miss ceiling is crossed at `4/22 = 0.182`, up from `2/22 = 0.091`. Both
thresholds therefore turn on **the same two probes**. A recorded miss at this
granularity is two corpus items, which is inside the noise of how probes happen
to be worded. That does not make the gate wrong, but it does mean the paraphrase
route produces fragile evidence, and adding probes until it fails would be
fitting the corpus to the answer.

### 2. The long-range clause cannot be computed by the current harness

Not "has not been run" — **cannot produce the number as written**, even with a
dataset file. Three code-level reasons:

- **No distance bucketing.** `run_bench_instances`
  (`crates/eggui-server/src/memory_eval.rs:4765`) groups results by the ability
  string only (`question_type`/`type`/`category`). Nothing measures how far back
  the evidence turn sits in the history. There is no long-range slice to report,
  only per-ability numbers that mix near and far evidence together.
- **The age gradient is erased.** Every turn is written through `create_memory`,
  which stamps `created_at_ms` with the current clock. All turns in an instance
  therefore look equally recent, so the recency component (weight `0.5`) cannot
  prefer newer turns. The exact failure mode the clause exists to detect — old
  evidence losing to recent noise — is absent by construction. The loader would
  most likely *overestimate* long-range recall.
- **Targets are chosen lexically.** `bench_targets` (`:4747`) requires at least
  two stemmed content keys of three or more characters shared between the answer
  and a turn, and caps at three targets. LongMemEval answers are frequently
  short (`"blue"`, `"3"`), which yields fewer than two keys, and the instance is
  silently skipped (`skipped += 1`) rather than reported. `n` shrinks to the
  verbose-answer instances and the surviving recall is optimistic.

### 3. "A gap of at least 0.20 against the lexical baseline" has no definition

If the long-range slice is measured with lexical retrieval, that measurement
*is* the lexical baseline and the gap has nothing to compare against. If it
means a semantic run must beat lexical by `0.20`, then the gate demands the
channel it is gating — circular. One of the two readings must be written down
before a number is recorded, or the closure record cannot honestly say the
clause was met or missed.

### 4. Only the scale route can run today

Degradation is real but slow: `0.955` at 612 items to `0.864` at 4,436, miss
rate `0.045` to `0.091`, about `0.09` of recall per 7× of history. Another
order of magnitude is plausibly enough to reach the floor, and that is exactly
the condition M010 named. It is also cheap: the 4,436-item corpus took 32 s, so
a 30k-item tier is minutes, not hours.

### What clearing it would take, in order

1. Choose the route: scale, or long-range with a supplied dataset. They are not
   equivalent — scale measures distractor pressure, long-range measures age.
2. If long-range: place the file at `EGGUI_MEMORY_BENCH_DIR`, then change the
   harness in three places — bucket by evidence distance, stamp turns with
   ordered timestamps that preserve their age, and select targets in a way that
   either matches paraphrased answers or reports the skipped count openly.
3. If scale: add a larger `CorpusScale` tier and keep the 22-probe paraphrase
   slice unchanged, so the numbers stay comparable.
4. Write the `0.20` gap definition down before running anything.
5. Record the result in a closure-style record with dataset provenance, command,
   `n`, `skipped`, per-ability numbers, and the decision.

### The structural point

Every lexical improvement moves this gate further away. M011–M013 raised the
lexical path; M014's precondition is that the lexical path is insufficient. That
is by design, not a defect, but it means M014 will not become ready by waiting
for the corpus to age. If the owner concludes the gate measures the wrong thing,
that is a new ADR about the gate itself — not a threshold edit, which M014 §4
and §13 both forbid.

## What the channel must not do even after it exists

Retrieval stays a read of stored blobs. The job is serial, idempotent, and paused when memory is paused. Hybrid scoring, if the setting is on, merges an FTS top 64 with a dense top 64 inside one scope. The 0.55/0.45 mix in A005 is a candidate for the eval, not a number to ship because it was written down. Version 5 happens only after that eval, and only if the owner accepts the result. Version 4 remains the default until then.

BGE without its query prefix is a known way to make a dense channel worse than the lexical one it was meant to repair. The first test of the channel is that prefix, not a leaderboard.

## What the implementation still needs that the plan does not name

Inspected in the current tree, after M011–M013. These are the concrete gaps a
future implementer would hit; none of them is a reason to start early.

1. **The merge point is inside `eggui-store`, which must not depend on candle.**
   `retrieve_memories_with_policy_at` (`crates/eggui-store/src/lib.rs:3958`)
   collects candidates and scores them inside one blocking `call`, so the dense
   top-64 has nowhere to enter. Either the store gains an entry point that
   accepts a precomputed dense candidate set, or the merge moves up into
   `eggui-server`. The M005 plan declares this signature a frozen interface, so
   the change is additive and documented, not a rewrite.
2. **The score types have no semantic slot.** `MemoryWeights` and
   `MemoryScoreComponent` carry ten components and none is dense similarity;
   `MemorySnapshot` records them for later explanation. Blending relevance into
   `0.55 * lexical + 0.45 * cosine` silently changes what `components.relevance`
   means in a stored snapshot. A new defaulted field plus a version-5 rule is
   cheaper than redefining an existing one.
3. **The maintenance queue has no job kind.** `memory_maintenance_jobs`
   (migration 0017) keys a single live job per `(scope, folder)` and has no
   `kind` column. The no-migration path is to embed as a third step of the
   existing consolidation job, beside the key backfill at
   `crates/eggui-server/src/memory_worker.rs:206`. Anything else is a schema
   change, which M014 says it does not want.
4. **Vectors are invalidated on delete only.** Migration 0043 installs delete
   triggers and no update triggers. A content change therefore has to delete the
   vector in the same transaction, at every write site: `update_memory`
   (`lib.rs:3861`), the four supersession paths (`lib.rs:5097`, `:5991`,
   `:8740`, `:9095`), the key backfill (`lib.rs:9165`), quarantine acceptance
   (`agent_grants.rs:1068`), `upsert_summary_node` (`agent_memory.rs:519`) and
   `insert_task_episode`. Missing one leaves a vector that no longer describes
   its row, which is worse than a missing vector.
5. **`memory_embeddings` has no scope column.** `kind` and `ref_id` only, so
   "dense top 64 inside the same scope" needs a join to the source row before
   ranking, not a `WHERE folder_id`. At a few thousand rows that is fine; it
   should be stated rather than discovered.
6. **The embedded text is undefined.** Title plus content, or content only?
   Episodes have `title` and `summary`; summaries have `title` and `summary`.
   BGE expects the passage prefix on documents and the query prefix on queries,
   and a document whose title carries the entity names but whose body does not
   will embed differently depending on the answer.

## What was not done

No candle or ort crate was added to the workspace, and no weight was committed.
The model was downloaded to `/tmp` for the spike and is not part of the build.
Numerical parity with the reference `sentence-transformers` implementation was
**not** checked — there is no PyTorch in this environment — so "candle produces
the same vector as the Python stack" remains an assumption the first real test
must settle. Metal was not exercised; only CPU. No Linux build was attempted.
The realistic memory loader was still not run, because no LongMemEval or LoCoMo
file exists here, so the long-range clause remains unmeasured and the M004 gate
is still not missed. Those are the conditions under which this note refuses to
recommend turning hybrid on.
