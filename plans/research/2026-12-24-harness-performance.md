# Harness performance opportunities — 2026-12-24

Status: source-level research note; no code change proposed as proven remediation.
Repository baseline: HEAD `84a4e99`. The ranking is directional: impact is expected leverage if the path is hot, not a measured gain.

## Method and limits

Read the current server, store, provider, worker, and web paths plus the existing capacity/readiness notes. This was static inspection only: no runtime profiling, long benchmark, SQL `EXPLAIN QUERY PLAN`, frontend build, or browser trace was run. The supplied current bundle estimate (~1.71 MB JS / ~510 kB gzip) was not re-measured. Therefore query/index, attachment-reuse, worker-polling, and rendering items are hypotheses with explicit measurement gates.

Impact and effort are relative estimates (H/M/L), not results. Prefer a short release-profile microbenchmark or representative fixture before implementing any candidate. Preserve request payloads, context-limit behavior, event sequence/replay correctness, search semantics, worker pickup latency, and streaming UI output.

## Ranked opportunities

### 1. Serialize provider context once per round — H impact / L effort

**Evidence.** In the provider-round path, `main.rs:25038-25044` records `provider_messages_bytes(&messages)` and then checks `context_exceeds_budget(&messages)`. Both helpers serialize the full message slice (`main.rs:26611-26620`), so the same round serializes it twice. Large contexts are allowed up to the existing 900 KiB guard.

**Small change to test.** Compute the exact serialized byte count once and use that value for both run accounting and the budget decision; do not change which message representation is measured.

**Verification.** Count serializations and compare CPU/allocations for short and near-limit contexts. Assert identical recorded byte counts, and test just below/at/above `MAX_CHAT_CONTEXT_BYTES` plus the existing compaction/preflight cases.

### 2. Reuse stable provider attachment materialization — H impact / M effort (conditional)

**Evidence.** Provider message construction calls `provider_content` (`main.rs:14864-14869`). For each attachment part it reads attachment bytes and, for supported images, Base64-encodes them into a data URL (`main.rs:26560-26597`). Repeated construction of the same run context could repeat disk reads and encoding; source inspection did not establish the call frequency or cache hit rate.

**Small change to test.** First instrument materialization calls/bytes by run and attachment. If repeated identical attachment work is material, cache only stable attachment-derived payloads within a bounded run lifetime; include image capability and content identity in the key, and keep the per-round widget/text policy separate.

**Verification.** Exercise a multi-round run with a repeated image attachment; compare provider payloads byte-for-byte and count reads/encoded bytes. Check invalidation, memory bounds, and behavior when the attachment is missing or image support is unknown. Do not add a cache without demonstrated repetition.

### 3. Allocate event sequence in the append operation — H impact / M effort

**Evidence.** `next_event_sequence` calls `run_refresh`/`get_run` to read `last_sequence` (`main.rs:14368-14376,15281-15288`), then callers separately append the event; the provider-delta flush does this pair (`main.rs:15252-15268`). This is an extra store operation on persisted events after the existing delta buffering.

**Small change to test.** Consider a store operation that allocates and persists the next sequence atomically and returns the persisted event/sequence, rather than a read-then-append pair. Preserve run locking and the deferred concurrent-tool-event path.

**Verification.** Compare store operations and event throughput on a short synthetic stream. Add concurrency/replay checks proving sequences remain monotonic and unique, no event is lost, and reconnects receive the same terminal and delta events. Keep existing buffering/coalescing behavior unchanged.

### 4. Combine idle SSE event and terminal-status reads — M impact / L-M effort

**Evidence.** The SSE stream reads events, and on an empty batch separately calls `get_run`; while active it waits for a notification or one-second keep-alive (`main.rs:26958-26998`). Thus idle streams perform an event read plus a status read per cycle; the second event read is needed only for the terminal-race close path.

**Small change to test.** Explore one store read returning both the next event batch and run terminal state from a consistent snapshot. Do not remove the terminal re-read guarantee or change the one-second heartbeat without separate evidence.

**Verification.** Use existing SSE fetch counters and terminal-race tests to show fewer store reads on idle streams, with no missed final event, clean close, or heartbeat regression.

### 5. Measure page/conversation list query plans before indexing — M impact / M effort (unconfirmed)

**Evidence.** Page listing filters by parent/archive and orders by `position, updated_at_ms, id`; page search also uses `instr(lower(title/body_md), ...)` (`eggui-store/src/lib.rs:14842-14904`). Migration 0064 indexes archive/parent/updated time, while 0070 adds `position` without a position index (`migrations/0064_pages.sql:14-15`; `0070_pages_position.sql:1`). Page-chat listing orders by pinned/updated time (`lib.rs:4361`); migration 0065 has only `conversations_page` (`0065_page_chats.sql:2`). These facts do not prove a slow query or a useful index.

**Small change to test.** Run `EXPLAIN QUERY PLAN` and short representative fixtures for root/child/archived page lists, page search, and conversation lists. Add a narrowly matched composite index or search index only if the plan and timing show a meaningful scan/sort bottleneck; preserve substring-search results if considering FTS.

**Verification.** Record plans, row counts, and p50/p95 query time before/after at small and larger fixtures; check writes/migration cost and exact result ordering/filter behavior. If plans already use suitable indexes or timings are negligible, close without a code change.

### 6. Reduce provider SSE frame parse allocation — M impact / M effort

**Evidence.** Each OpenAI-compatible chat frame is deserialized into `serde_json::Value` at `openai.rs:790-795`, then inspected for usage and choices. Streaming delta buffering is already present; this candidate is only parser allocation/CPU, not replay batching.

**Small change to test.** Compare the current parser with a narrowly typed or borrowed frame representation; retain tolerant handling for provider extensions and malformed/error frames.

**Verification.** Benchmark a bounded set of representative text, usage, tool-call, and empty frames. Compare allocations/throughput and run all parser fixtures, especially split tool arguments, missing fields, unknown fields, and malformed JSON.

### 7. Bound repeated Markdown work during live streaming — M impact / M effort

**Evidence.** `MessageBody.svelte:86-89` derives a full `splitMessageSegments(source)` result, while `app-state.svelte.ts:4805-4810` renders message/live text through MarkdownIt. Unlabelled fences use `highlightAuto` (`markdown.ts:41-48`). Updates to a growing message can repeat parsing/highlighting work; no browser trace was run to measure it.

**Small change to test.** Instrument render count/time for a long stream. If material, cache completed immutable segments and limit work to the active segment, with cache keys including evidence/attachment state that affects rendering. Keep current progressive output and chart/widget boundaries.

**Verification.** Compare a fixed streaming corpus (prose, citations, math, labelled/unlabelled code, open/closed chart fences) for render time and DOM output; verify final HTML and interaction behavior are unchanged and live text still updates promptly.

### 8. Gate worker idle polling changes on measured cost — L impact / M effort

**Evidence.** The worker fleet uses a one-second poll interval (`worker_fleet.rs:109-110`) and sleeps on that cadence in its loop (`worker_fleet.rs:1106-1107`). This may create recurring idle queue/heartbeat work; no host-level profile was run.

**Small change to test.** Measure idle query/CPU cost and queued-item pickup latency first. Only if idle work is material, test bounded adaptive backoff or a wake signal, retaining lease renewal and a stated maximum pickup delay.

**Verification.** Compare idle workers and low-rate queues across several worker counts; record DB operations, CPU, and p50/p95 enqueue-to-claim latency. Exercise lease expiry, shutdown/drain, and multi-worker fairness. Reject a savings that worsens the accepted latency target.

### 9. Defer the chat component chunk on non-chat entry — L impact / L-M effort

**Evidence.** `App.svelte:7` statically imports `ChatWorkspace`, while other routed pages are loaded with dynamic imports (`App.svelte:69-80`); the chat branch mounts it at `App.svelte:261-263`. This is a remaining specific split candidate, not a proposal for generic route splitting.

**Small change to test.** Build and inspect the chunk graph, then consider a dynamic chat import only if direct non-chat routes avoid meaningful initial transfer/parse cost. Chat is a primary route, so its usual path may see no gain or a loading trade-off.

**Verification.** Compare production build initial transfer/parse and first interaction for direct chat and non-chat routes; verify navigation back to chat, loading/error recovery, and cache behavior. Re-measure the supplied bundle estimate rather than assuming it is current.

## Explicit non-goals and exclusions

- Do not reopen existing hosting work 007-010 (store connection lifecycle, capacity instrumentation, due-work scheduling, event journal coalescing/replay batching) or tools work 003, 005-007 (concurrency, surface budget, consolidation, progressive exposure). Do not duplicate SQLite pooling, provider-delta/SSE replay batching, or tool concurrency/exposure proposals.
- Do not propose a new database backend, broad store rewrite, changing queue/heartbeat semantics without a latency target, or generic route splitting. Static asset delivery and non-chat route lazy loading already exist; only the remaining eager `ChatWorkspace` import is listed.
- Do not claim any candidate is a confirmed production bottleneck or assign numeric savings from source inspection. Runtime/query-plan/build profiling remains future verification, not evidence in this note.
