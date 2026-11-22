# Harness-local embeddings

Research note, 2026-11-22. Not a plan and not an ADR. The decision, still proposed, is [ADR-0030](../adrs/ADR-0030-harness-local-embedding-runtime.md). The blocked handoff is [Memory M014](../implementation/memory/014-harness-local-embedding-channel.md). No code was changed. No crate was compiled. No model file was downloaded.

## What has to be true before any embedding work

The lexical gate has not failed. On the large synthetic corpus, paraphrase recall@5 is 0.864 against a 0.80 floor, and the miss rate is 0.091 against a 0.15 ceiling. The long-range clause was never run: the ignored loader looks for an owner-supplied LongMemEval or LoCoMo file and skips when it is absent. ADR-0008 forbids a mandatory vector store. ADR-0027 keeps hybrid off until that gate fails, and it assumed an owner-supplied provider, which is an egress path.

A local runtime does not waive the gate. It only answers which runtime to use if the gate later fails and the owner accepts ADR-0030.

## What "the harness runs it" rules out

The harness is the Rust server. A fit runtime loads inside that process, embeds on a background job, and never on the retrieval path. A missing vector falls back to FTS. That shape is already sketched: schema 43 has `memory_embeddings` as float32 blobs keyed by `(kind, ref_id, model)`, and the hybrid settings default off. There is no `candle`, `ort`, `fastembed`, or ONNX dependency in the workspace.

These do not fit:

- A provider embedding API. It sends memory text off the machine. That is the residual risk ADR-0027 already names.
- A Python sidecar or a separate memory service. ADR-0008 rejected Mem0, Letta, and Zep for that reason.
- ONNX Runtime via `ort` or fastembed's default backend. fastembed 7.7 is a real Rust API and it lists BGE-small and MiniLM, but its default engine is ONNX Runtime through `ort`, with a `download-binaries` build feature. That is a C++ shared library and a packaging problem for an offline, local-first binary. fastembed's candle backend is a different feature, used for some larger models, not a reason to take the ONNX default. The ort release notes were read as a search snippet, not as a compiled API. Do not adopt ort until someone builds it offline on macOS arm64 and Linux and records the dylib story. ADR-0030 does not choose that experiment.
- sqlite-vec or sqlite-vector. A native SQLite extension, which ADR-0008 already rejected. A few thousand 384-dimensional vectors are a sequential cosine over one folder after FTS has limited the set. An extension is a packaging cost for a problem this store does not have. If a scope ever passes a measured tens-of-thousands threshold, that is a new plan.
- EmbeddingGemma 300M. The model card requires accepting Google's Gemma license and is gated. That is a clickwrap, not a weight the harness can ship or fetch unattended.
- A 0.6B-class model as the default. Qwen3-Embedding-0.6B is exposed by fastembed behind a candle feature. Its license card was not opened in this pass, and its size is the wrong default for a memory job that must stay off the request path. It can be a later owner-selected model. It is not the recommendation.

## What fits

`candle` is the runtime that matches the constraint: Rust, in-process, CPU everywhere, Metal only where the same vectors match CPU on a fixture. The candle BERT example is the published path for `sentence-transformers/all-MiniLM-L6-v2` (the huggingface candle `bert` example, also mirrored by the pgvector-rust candle example). It was not compiled here. The implementer pins the crates and runs them. A snippet is not a dependency.

Two ungated models are small enough and licensed for a default:

| Model | License seen this pass | Dim | Why it is or is not the default |
|---|---|---|---|
| `BAAI/bge-small-en-v1.5` | MIT, ungated, from the Hugging Face model API | 384 | Recommended default. English retrieval model, fastembed's usual default, query/passage prefixes that the plan must implement and test. |
| `sentence-transformers/all-MiniLM-L6-v2` | Apache-2.0, ungated, from the Hugging Face model API | 384 | Fallback if BGE's prefix or weight does not load in candle. Smaller BERT. Weaker retrieval than BGE on public MTEB-style comparisons; that comparison was not re-run here. |
| `nomic-ai/nomic-embed-text-v1.5` | Apache-2.0, from the model card snippet | 768, matryoshka down to 64; 137M parameters as reported by a Dell/Hugging Face card | Too large for the default. 8k context is attractive and unused, because memories and episodes are already capped far below that. |

On-disk byte sizes were not measured. The future plan must record them from the files the owner supplied. Do not quote a blog's megabyte figure as a measured size.

Weights stay out of git. The owner supplies a directory, or asks for one download. An offline `cargo` build must succeed with no model present; the channel then stays lexical. Export does not include vectors or the model file. Import rebuilds vectors or leaves them missing.

## What the channel must not do even after it exists

Retrieval stays a read of stored blobs. The job is serial, idempotent, and paused when memory is paused. Hybrid scoring, if the setting is on, merges an FTS top 64 with a dense top 64 inside one scope. The 0.55/0.45 mix in A005 is a candidate for the eval, not a number to ship because it was written down. Version 5 happens only after that eval, and only if the owner accepts the result. Version 4 remains the default until then.

BGE without its query prefix is a known way to make a dense channel worse than the lexical one it was meant to repair. The first test of the channel is that prefix, not a leaderboard.

## What was not done

No candle or ort crate was added. No model was downloaded. No latency was measured on this machine. The realistic memory loader was not run. Those are the conditions under which this note refuses to recommend turning hybrid on.
