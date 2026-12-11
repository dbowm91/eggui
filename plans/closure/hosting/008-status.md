# Hosting H008 — Event journal coalescing and batched replay: closure record

Status: **conditionally closed** (2026-12-11). The buffer, the renumbered sequences,
the batched replay and the cancellation handshake are implemented and covered by
passing tests. **Five of the six acceptance items are met**; item 5 is not measured,
because H006 recorded no baseline to compare against. Three divergences are recorded
below, one of which leaves the append and flush paths without a metric.

Plan: [008](../../implementation/hosting/008-event-journal-coalescing-and-batched-replay.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No schema, no event-version change, and `synchronous=FULL` unchanged.

## Implementation commits on this branch

| Commit | Subject |
|---|---|
| `03d28e3` | feat(events): coalesce text deltas and replay the fetched batch (H008) |

## What changed

| Area | Change |
|---|---|
| Write side | `DeltaBuffer` in the drain loop: append `TextDelta.text` to a string, flush when it reaches 8 KiB, when 100 ms have elapsed since the first buffered delta, when any non-delta event arrives, on cancellation, on channel close and before a terminal event. A flush emits one `TextDelta` with the accumulated text. `round_text` accumulates from the buffer, so round finalisation is untouched. |
| Sequence | The persisted sequence is renumbered from `next_event_sequence` **once per emitted event** instead of trusting the provider's counter, and every consumer of that sequence (usage charge, bot charge, terminal) uses the same value. This is required, not cosmetic: one emitted event can carry hundreds of provider deltas, so the provider counter no longer matches the store's row count. |
| Read side | `run_events` turns the fetched `Vec` into a stream element instead of taking one and dropping the rest, so **one query serves up to 500 events**. A `Notify` is armed *before* the read, so an append between the read and the wait cannot be lost with `notify_waiters`. An idle stream waits on the notify and uses a **one-second keep-alive** instead of polling every 150 ms with empty bytes. A client that reconnects still re-reads from its cursor. |
| Cancellation | The HTTP cancel signals the active drain, waits for its dispatch registration to clear so the **buffered text is flushed before the terminal event**, and only then appends the terminal transaction. A queued run, which has no drain, keeps the direct `cancel_run` path. |
| Docs | `architecture/generation-event-v1.md` states that a `text_delta` is a coalesced chunk, not one provider token, so consumers must not assume token granularity. |

## Requirements-to-evidence matrix

| Plan section | Status and evidence |
|---|---|
| 10.1 a 1,000-delta answer produces at most one fifth of today's events and commits, with byte-identical text | **met** — `provider_drain_coalesces_thousand_deltas_without_changing_assistant_text` asserts `stored.len() <= 200` for 1,000 deltas and asserts the text is identical in the streamed deltas, in `Completed.final_text` and in `run.partial_text`. **Before:** the pre-change drain appended one event and one commit per provider delta, so 1,000 deltas meant 1,000 events. **After:** at most 200, the bound the test asserts. The observed count is **not printed** by the test, so this record quotes the bound, not a number. |
| 10.2 `last_sequence` is contiguous, including an interleaved tool event and a mid-buffer cancellation | **met for the interleaved case** — `provider_drain_keeps_sequences_contiguous_around_tool_events` feeds provider sequences 70–73 and asserts stored sequences `[1, 2, 3, 4]` in order. The cancelled case is covered for ordering by `active_cancel_flushes_pending_text_before_terminal_event`, which asserts the buffered text is persisted **before** the terminal event; it does not assert the sequence vector. |
| 10.3 a 200-event run replays with at most five queries | **met** — `run_events_replays_a_batch_and_preserves_the_after_cursor` appends 200 events, replays them as ids 1–200 in one response, and asserts `query_count <= 5` measured on `eggui_store_ops_total{op="events_after"}`. It also resumes from cursor 199 and asserts `eggui_sse_replay_batches_total` moved. |
| 10.4 an idle open stream issues no query for at least one second | **met** — `idle_sse_keepalive_waits_about_one_second`; the test itself takes about a second. |
| 10.5 p95 first-event latency does not regress by more than 50 ms against the H006 baseline | **not measured** — H006 recorded no baseline, so there is no number to compare and none is claimed. |
| 10.6 every existing run, event, cancellation and research test passes unchanged | **met** — see the gate output below. No existing test was edited to accommodate the change. |

## Exact commands and results

`sh
cargo fmt --all -- --check                                    # clean
cargo clippy --workspace --all-targets -- -D warnings          # clean
cargo test -p eggui-store -- --test-threads=4                   # 426 passed, 0 failed
cargo test -p eggui-server --bin eggui -- --test-threads=4      # 1317 passed, 0 failed, 10 ignored
cargo test -p eggui-server --bin eggui -- --test-threads=4 event  # 24 passed, 0 failed
`

The implementer reported one watched-page wake assertion failing under
`--test-threads=4`, and it was reproduced here as a **passing** 24 of 24 in the event
filter and 1317 of 1317 in the full binary suite. It does not reproduce, so this
record does not carry it as a known failure.

The six new tests are `provider_delta_buffer_tracks_size_and_first_delta_deadline`,
`provider_drain_coalesces_thousand_deltas_without_changing_assistant_text`,
`provider_drain_keeps_sequences_contiguous_around_tool_events`,
`active_cancel_flushes_pending_text_before_terminal_event`,
`run_events_replays_a_batch_and_preserves_the_after_cursor` and
`idle_sse_keepalive_waits_about_one_second`.

## Divergences from the plan

- **Two of the three metric families the plan names do not exist.** Section 5 asks for
  `eggui_events_appended_total`, `eggui_event_flush_ms` and
  `eggui_sse_replay_batches_total` "(H006 names)". The H006 registry holds 16
  families and **neither of the first two is among them**, so the plan's parenthetical
  was wrong. Only `eggui_sse_replay_batches_total` is produced. The consequence is
  real: the append rate and the flush cost are **unobservable**, so the plan's own
  item 5 comparison has no producer, and a later capacity run cannot report flush
  cost. Adding those two families is the first task for whichever milestone next
  touches the event path.
- **No capacity run.** Work package 6 asks for `stream-10`, `stream-50` and
  `replay-500` against H006. They were **not re-run**: the harness starts the server
  by building this crate, and a later milestone held it. No events-per-answer,
  commits-per-answer or replay-query number from a real run is recorded here.
- **The sequence is renumbered from the store, not taken from the provider.** The plan
  says "the next sequence, using the existing `next_event_sequence` once per emitted
  event", which is what shipped; it is worth stating explicitly that this makes the
  provider's own sequence number advisory from this point on.

## Known risks and what this record does not claim

- **A hard crash can lose up to one flush window** — 8 KiB or 100 ms of an answer. The
  drain flushes on cancellation, on channel close and before a terminal event, so an
  orderly stop loses nothing; a killed process loses the window. This is the cost the
  capacity review named, and it is not eliminated here.
- `partial_text` is written per flush rather than per delta, so a crash leaves at most
  one window of a run's partial text unwritten.
- The one-second keep-alive is a backstop, not the delivery path: an append notifies the
  stream directly, so a terminal event is not delayed by up to a second.
- The cancellation handshake waits for the drain's registration to clear. That is bounded
  in practice because the drain selects on the cancel signal and the provider receiver is
  handed over synchronously; it is not bounded by a timer, which this record states
  rather than hides.

## Handoff

H012's per-node capacity accounting and H015's write ceiling need measured events per
second and commits per second. **This milestone did not produce them.** The next
milestone that touches this path should (a) add the two missing metric families, and
(b) run `stream-10`, `stream-50` and `replay-500` to produce the first real
numbers in this line.
