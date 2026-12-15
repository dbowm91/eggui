# Hosting H008 — Event journal coalescing and batched replay: closure record

Status: **conditionally closed** (2026-12-11; reconciled 2026-12-15 with H022 evidence). The buffer, the renumbered sequences,
the batched replay and the cancellation handshake are implemented and covered by
passing tests. **Five of the six acceptance items are met**; item 10.5 cannot be
proved retroactively because H006 recorded no baseline to compare against. H022
added the two missing metric families and measured current first-event and replay
p95 as the new baseline; the historical regression against H006 remains unproved.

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
| 10.5 p95 first-event latency does not regress by more than 50 ms against the H006 baseline | **not proved retroactively; current baseline measured** — H006 recorded no baseline, so no before/after comparison is possible and none is claimed. H022 measured current completion p95 for stream-10 at 117.2 / 87.9 / 89.6 ms and stream-50 at 1,293.9 / 1,126.1 / 1,171.7 ms (200 / 1,000 / 10,000 stored accounts), with replay-10 p95 75.9 / 107.2 / 79.1 ms and replay-50 816.4 / 1,113.0 / 1,558.2 ms; see [the H022 baseline note](../../research/2026-12-14-capacity-baseline.md). |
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

- **Missing metric families — resolved by H022.** Section 5 asked for
  `eggui_events_appended_total`, `eggui_event_flush_ms` and
  `eggui_sse_replay_batches_total`. At H008 close the H006 registry held 16 families
  and the first two were absent; H022 commit `82b8ec8` added the two missing event
  families plus `eggui_control_ops_total` and `eggui_store_busy_total`
  (`eggui_sse_replay_batches_total` already existed), and the baseline scrapes
  report 40 events/10 flushes at 10 streams and 200 events/50 flushes at 50 streams.
- **Capacity runs — partly discharged by H022.** H022 ran release `stream-10` and
  `stream-50` at 200, 1,000 and 10,000 stored accounts, plus `replay-10` and
  `replay-50`; a separate `replay-500` row was not run. Those reports record real
  first-event, completion and replay percentiles and event/flush deltas; see the
  [H022 baseline note](../../research/2026-12-14-capacity-baseline.md).
- **The sequence is renumbered from the store, not taken from the provider.** The plan
  says "the next sequence, using the existing `next_event_sequence` once per emitted
  event", which is what shipped; it is worth stating explicitly that this makes the
  provider's own sequence number advisory from this point on.

## H022 reconciliation (2026-12-15)

H022's [capacity baseline](../../research/2026-12-14-capacity-baseline.md) records
current stream/replay first-event and completion p95, `eggui_events_appended_total`
and `eggui_event_flush_ms` deltas, and replay-batch counts on the named host and
release binaries. It supplies the missing current baseline but cannot reconstruct
the pre-H008 comparison H006 never recorded, so item 10.5 remains conditional.
The integrated branch passed `cargo fmt --all -- --check`, warnings-denied clippy,
and the full server suite (1,525 passed, 0 failed, 10 ignored).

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
second and commits per second. **This milestone did not produce them.** H022 has
since added the append/flush metrics and produced release stream/replay reports
for 10 and 50 streams; a separate `replay-500` row remains unmeasured, and the
historical H006-first-event comparison stays unprovable.
