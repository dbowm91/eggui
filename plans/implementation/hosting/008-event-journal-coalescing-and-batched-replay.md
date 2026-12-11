# H008 — Event journal coalescing and batched replay

Status: **ready** (2026-12-11). Planning only; no code or schema change is implemented.
Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. The event JSON, its version and its sequence contract are unchanged;
this plan changes how many events a stream writes and how replay reads them.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: streaming performance.

## 1. Objective

Cut the durable work per streamed answer by an order of magnitude without changing
what a client can observe. Coalesce adjacent `TextDelta` events in the provider drain
loop into one event per flush window, and make run replay emit the batch it already
fetched instead of one event per query.

## 2. Readiness and dependencies

- **Hard:** none.
- **Soft:** H006 measures the before and after; H007 reduces the connection cost of
  each remaining commit, so the two compound.
- **Interface:** `GenerationEvent`, `append_event_tx`, `events_after`,
  `GET /api/v1/runs/{id}/events` and every client that replays it.

## 3. Inspected current-state evidence

- The drain loop receives one provider event at a time and appends each one
  (`main.rs:12580-12667`). A `TextDelta` is appended like any other event.
- The sequence is read from the database for every append:
  `next_event_sequence` calls `run_refresh` → `get_run`
  (`main.rs:12475-12483`, `:11519-11526`). That is a second store call per event,
  before the append itself.
- `append_event_tx` requires `event.sequence == last_sequence + 1` and rejects a gap
  (`lib.rs:17755-17820`), so coalescing must renumber emitted events; it cannot
  simply drop intermediate numbers.
- Replay fetches up to 500 events per query (`lib.rs:15844-15857`,
  `MAX_EVENT_REPLAY = 500` at `lib.rs:84`), but the stream emits exactly one per
  iteration and discards the rest of the batch (`main.rs:23514-23581`). It then
  polls every 150 ms while waiting (`main.rs:23549-23555`).
- `synchronous=FULL` is the effective mode for every connection (§H007 evidence);
  each append is therefore one fsync. This plan does **not** change that.
- `recover_incomplete_runs` reconstructs partial text from stored events
  (`lib.rs:15859-15874`), so the transcript is a function of what was committed.

## 4. Invariants and non-goals

- **Identical transcript.** The concatenated text of the coalesced events equals the
  concatenated text of the events the provider produced. A test compares the final
  assistant text, not only the event count.
- **Contiguity.** `last_sequence` remains gap-free and monotonically increasing; every
  emitted event takes `last_sequence + 1`.
- **Terminal ordering.** A terminal event is appended only after the pending buffer is
  flushed, and the run settles only after that commit.
- **Usage exactness.** `Usage` events are never merged, delayed past their own append
  or deduplicated.
- **Replay contract.** The SSE `id` is still the sequence, `after` still means
  "greater than", and a reconnect receives every event after the cursor in order.
- **Durability unchanged in pass 1.** FULL stays; a weaker `synchronous` policy is
  explicitly deferred to a measured follow-up, not smuggled in.
- **Non-goals:** reasoning deltas (a separate event kind and a candidate follow-up),
  tool-call batching, event schema changes, compression of stored events, and any
  change to the terminal-event transaction.

## 5. Expected changes

**Write side.** A `DeltaBuffer` in the drain loop: append `TextDelta.text` to a
string; flush when the buffer reaches 8 KiB, when 100 ms have elapsed since the first
buffered delta, when any non-delta event arrives, on cancellation, on channel close
and before a terminal event. A flush emits one `TextDelta` with the accumulated text
and the next sequence, using the existing `next_event_sequence` once per emitted
event. `round_text` accumulates from the buffer so the existing round finalisation
is unchanged.

**Read side.** `run_events` turns the fetched `Vec<GenerationEvent>` into a stream
element instead of taking `.next()`, so a batch of up to 500 is emitted by one
query. While idle, it waits on `event_notify` and uses a one-second keepalive
instead of 150 ms polling; a client that reconnects still re-reads from its cursor.

**Instrumentation.** `eggui_events_appended_total`, `eggui_event_flush_ms` and
`eggui_sse_replay_batches_total` (H006 names) plus the existing store metrics on the
append path.

**Docs.** `architecture/generation-event-v1.md` states that a text delta is a
coalesced chunk, not necessarily one provider token, and that consumers must not
assume token granularity.

## 6. Work packages

1. **Buffer and flush policy.** A pure, unit-tested buffer with the time and size
   thresholds, cancellation flush and terminal flush; no I/O in the buffer.
2. **Drain-loop integration.** Replace the per-event append with buffer-or-append;
   keep `round_text`, research completion and bot charge semantics unchanged.
3. **Sequence handling.** One read per emitted event through the existing helper; a
   test that `last_sequence` remains contiguous across an interleaved tool event.
4. **Batched replay.** Emit the fetched batch, one-second keepalive, wake on notify;
   a test that a 200-event run replays in fewer than five queries.
5. **Documentation and contract.** Event-granularity note, SSE semantics unchanged,
   client contract untouched.
6. **Measurement.** Re-run `stream-10`, `stream-50` and `replay-500`; record
   events per answer, commits per answer and queries per replay against H006.

## 7. Crash, cancel and concurrency semantics

A cancel flushes the pending text, then appends `Cancelled`; the client sees the
partial text it would have seen today. A crash loses at most the current 100 ms
window; the next open writes `Interrupted` at the next sequence and reconstructs
partial text from what was committed, which is the existing recovery path. Two writers
to one run (the drain loop and a concurrent tool-event flush) keep the existing
`next_event_sequence` read; the store's contiguity check still rejects a collision
rather than corrupting the journal. No lock is held across an await.

## 8. Migration and compatibility

No schema change and no event-version change. Old events replay unchanged; new events
are valid `TextDelta` values with larger strings. A client that assumed one token per
delta still renders the same text. The `id` field keeps its meaning, so a browser
holding a cursor across the deploy resumes correctly.

## 9. Tests and verification

Focused: buffer thresholds; transcript equality against a synthetic provider emitting
1,000 one-character deltas; contiguity with an interleaved tool event; cancel flush;
reconnect after a mid-run deploy; replay query count. Browser: the streamed-answer and
regenerate flows, plus a reconnect.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=4 event
cargo test -p eggui-server --bin eggui -- --test-threads=4 event
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web test -- --run src
`@

## 10. Acceptance

1. A synthetic 1,000-delta answer produces at most one fifth of today's events and
   commits, and the final assistant text is byte-identical to the pre-change text.
2. `last_sequence` is contiguous for every test run, including one with an
   interleaved tool event and one cancelled mid-buffer.
3. A 200-event run replays with at most five database queries instead of one per
   event, measured by `eggui_store_ops_total{op="events_after"}`.
4. An idle open stream issues no query for at least one second at a time.
5. p95 first-event latency for a stream does not regress by more than 50 ms against
   the H006 baseline.
6. Every existing run, event, cancellation and research test passes unchanged.

## 11. Stop conditions

Stop and re-scope if: any transcript differs from the pre-change text; a sequence gap
or collision reaches the store; a terminal event can be observed before its buffered
text; usage accounting changes; or the batching requires a schema or event-version
change.

## 12. Closure evidence and handoff

The closure record names the flush thresholds, event and commit counts before and
after, replay query counts, the transcript-equality evidence and the full gate output.
It states that `synchronous` is unchanged. H012's per-node capacity accounting uses
the measured events/s and commits/s; H015 uses the measured write ceiling per tenant.
