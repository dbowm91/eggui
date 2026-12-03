# Bots M028 — closure record

Status: **closed** (2026-12-03). Migration 0063 is additive. Commits: `b45f86d`
(ledger, palette and store), `f3447e2` (round loop, driver injection and check
integration), `4bcc9f7` (the check workspace image), `dffacee` (the `fetch`
adapter's first coverage and §9's live two-URL program) and `bb7d4dd` (this
record's first revision).

Plan: [Bots M028](../../implementation/bots/028-program-tool-calls-and-ledger.md).
Decision: [ADR-0039](../../adrs/ADR-0039-networked-scripts-and-broker-mediated-tool-programs.md)
decisions 4–6, accepted 2026-12-03. Capability grants are not needed because the
palette is read-only ([ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)).

## Implementation scope

- **Storage.** `crates/eggui-store/migrations/0063_bot_program_calls.sql` adds
  `bot_program_calls` with unique `(run_id, seq)`; `SCHEMA_VERSION` is 63.
  `insert_bot_program_call` refuses a sequence that is negative, already taken, or
  whose run does not belong to the named check. `settle_bot_program_call` settles a
  `pending` row exactly once as `completed`, `failed` or `unknown`.
  `list_bot_program_calls` is sequence-ordered, and `sweep_pending_program_calls`
  marks every in-flight row `unknown` with `program_interrupted`; both are
  idempotent.
- **Protocol and palette.** `bots/program.rs` owns the caps (8 rounds, 16 calls,
  300 s total, 60 s per round, 64 KiB result, 8 KiB excerpt, 2,000-character wake
  reason, exit status 78), the `PRELUDE`, the `DRIVER`, the four file-protocol
  messages, palette validation for `fetch` and `memory_search`, the canonical
  sorted-key argument JSON and its SHA-256 digest, the two read-only adapters, and
  the bounded wake reason. `fetch` uses the Eggsearch client; `memory_search`
  uses the bot's folder scope with `folder_memory_mode` and at most eight results.
- **Round loop.** `bots/program_run.rs`: before each round it reads the ledger,
  rebuilds `round.json` from it, clears `request.json`, and runs
  `checks/<id>.driver.py` under `python3 -I` with a 60-second deadline. Exit 78
  carries a call; the harness records the row, executes the adapter under a second
  60-second bound and settles the row, then replays. A terminal `result` request
  ends the run; a normal exit with no request falls through to M027's condition
  logic. A refused name or bad argument shape is recorded as a failed row and ends
  the run. Startup recovery (`scheduled_tasks::recover`) sweeps pending rows, fails
  their runs with `program_interrupted` and wakes nobody.
- **Check integration.** `bots/checks.rs` dispatches a `python` check to
  `run_program_check` and leaves a `sh` check on the one-shot path. A terminal
  wake becomes exactly one `notification` wake through
  `wakes::enqueue_check_wake`; a terminal quiet result stores `quiet` with the
  payload as the excerpt; a program failure stores its coded error and its bounded
  output. `FailureDetail` carries that excerpt. A `python` check only has an
  interpreter because M027 gave checks `CHECK_WORKSPACE_IMAGE`: the coding image
  ships none, and a program in it would exit 127 before the driver runs.
- **Docs and client copy.** `architecture/bots.md` has a "Programs" section
  covering the protocol, ledger, palette, caps, outcomes, failures, recovery and v1
  exclusions. `BotChecksPanel.svelte` names the palette and the round bound.
- **Tests.** Ledger append/settle/sweep and uniqueness in the store; palette,
  digest, caps, file protocol, replay mapping, wake reason and a real-`python3`
  prelude replay in `bots::program`; rounds, refusal, failed call, round cap, round
  timeout, plain script, budget predicate, recovery and settled-run recovery in
  `bots::program_run`; Python dispatch and the wake mapping in `bots::checks`. The
  `fetch` adapter is covered against a recording MCP server: the canonical tool
  name, the web item shape, the returned text and its 64-character digest, and the
  two distinct failure codes. `bots::test_support` owns that fixture and one that
  serves a body per URL.

## Requirements matrix (plan §12)

| # | Requirement | Evidence |
|---|---|---|
| 1 | A program makes three calls, completes, and wakes once with three completed rows | `three_calls_complete_in_four_rounds_and_the_wake_names_the_count`; `a_program_wake_is_one_notification_naming_the_program_and_call_count`; and on a real VM `live_program_calls_round_trip_on_the_vm` (two calls, two completed rows, one wake) |
| 2 | Replaying a run executes no tool twice | `the_driver_replays_a_stored_call_instead_of_requesting_it_again` runs the real prelude and driver under `python3 -I`: round 0 exits 78, round 1 prints the stored value and writes no request; `replay_maps_a_completed_row_and_a_failed_row` |
| 3 | A kill between `pending` and `completed` leaves one `unknown` row, fails the run with `program_interrupted` and wakes nobody | `recovery_fails_the_run_and_marks_the_call_unknown_without_a_wake`; `a_settled_run_is_not_rewritten_by_a_later_recovery`; store ledger tests |
| 4 | `notify_owner` or any non-palette name is refused and recorded | `a_refused_tool_is_recorded_and_ends_the_run`; `palette_accepts_fetch_and_memory_search_and_refuses_unknown_names` |
| 5 | Each cap stops the run with a coded error | rounds: `the_round_limit_stops_a_program_that_never_finishes`; calls: `request_parser_rejects_malformed_unknown_negative_out_of_order_and_refused_calls` (seq 16 → `program_call_limit`); total: `the_total_budget_predicate_stops_at_three_hundred_seconds`; round time: `a_timed_out_round_ends_the_run_with_a_coded_failure`; result bytes: `fetch_result_is_bounded_to_program_result_cap` |
| 6 | The wake reason names the program and the call count and is ≤ 2,000 characters | `the_wake_reason_names_the_program_and_the_call_count_and_is_bounded` |
| 7 | No token is charged; the check stays outside the model budget | `bots/program.rs` and `bots/program_run.rs` reference no provider call, usage row or token field; the only adapters are the Eggsearch fetch and the store memory search |
| 8 | Every §10 command passes | Commands below |

Plan §9's test list is satisfied piece by piece: ledger (store suite), replay
(`the_driver_replays_a_stored_call_…`), crash (`recovery_fails_the_run_…`), palette
(the refusal test, the recording-MCP adapter tests, and the live runs that record
`fetch` and `memory_search` rows), caps (row 5), outcomes (row 1 and 6), and the
real-VM program below.

## Commands and results

    cargo fmt --all -- --check                              passed
    cargo clippy --workspace --all-targets -- -D warnings   passed
    cargo test -p eggui-store -- --test-threads=1           341 passed, 0 failed
    cargo test -p eggui-integrations                        47 passed, 0 failed
    cargo test -p eggui-server -- --test-threads=1          1081 passed, 0 failed, 10 ignored (295 s)
    cargo run -q -p eggui-core --bin client-api-schema      exit 0; no diff
    npm --prefix web run check                              0 errors, 0 warnings
    npm --prefix web run test                               1084 passed (109 files)

The six live tests are among the ten ignored; they run on demand with
`-- --ignored --nocapture --test-threads=1 live_` against the installed runtime.

## Real-VM qualification — recorded

macOS 26 on Apple silicon with the installed runtime 0.1.1 on
`docker.io/library/python:3.12-slim`.

    EGGUI_LIVE_RUNTIME_DIR="$HOME/.local/share/eggui/coding/runtime" \
      cargo test -p eggui-server --bin eggui -- --ignored --nocapture \
      --test-threads=1 live_

1. **The interpreter.** `python3 --version` in a check workspace reports
   `PYTHON_OK 3.12.16`.
2. **Two brokered calls.** A program calls `memory_search` twice: outcome
   `matched`, exit 0, ledger `(0, memory_search, completed)` and
   `(1, memory_search, completed)` both with results, exactly one wake naming
   "2 calls", 1.35 s.
3. **§9's two URLs.** `live_program_polls_two_urls_and_wakes_when_the_second_changes`
   fetches `https://example.com/one` and `https://example.com/two` through the
   broker. The first poll is `quiet` ("second page is unchanged"); after the second
   page is rewritten the poll is `matched` ("second page is new") with exactly one
   wake, and the fixture records four `fetch` calls in URL order. The guest runs
   with `network = none` and still polls, because every call leaves from the host.
   2.9 s for both polls.

The Eggsearch boundary for those runs is a recording MCP server on loopback, which
is where the real client points in tests; nothing about the round loop changes
between the fake and a live Eggsearch.

Not staged live: killing the server between a `pending` insert and its settlement.
The window is covered by `recovery_fails_the_run_and_marks_the_call_unknown_without_a_wake`
against the real store, and plan §9 asks for the sweep, not for a live kill.

## Divergences

- **Python only.** A program is a `python` check. A `sh` check keeps the M027
  one-shot path and cannot call the palette; the plan's script language was
  Python.
- **Driver location.** The driver is `checks/<id>.driver.py` rather than a new
  `.eggui-program` supervisor entry point. It reuses the one validated path shape
  and the existing one-shot launch unchanged; it is written before the run and
  removed after it.
- **Two outcome rules.** A terminal `result` decides the run's outcome, while a
  script with no terminal request keeps M027's condition logic. The plan asks for
  both (§5 step 4 and §8's "a check with no program calls behaves exactly as in
  M027").
- **The call cap is not reachable through rounds.** Each requested call costs one
  round, so at most seven calls complete before the eight-round cap stops a
  program. The ledger still refuses a seventeenth row, which is what
  `program_call_limit` tests. The docs state the effective bound.
- **A failed tool call is data, not a run failure.** It is settled `failed` and
  replayed as `{"error": "<code>"}`; only protocol violations, caps and runner
  errors end the run. The plan's palette acceptance does not require otherwise.
- **The round file is parsed back before publication.** `write_program_round`
  runs `parse_program_round` on its own serialization, so a field-name drift fails
  as `program_round_invalid` instead of a script traceback.
- **`record_failure` carries an optional excerpt.** Program failures keep their
  bounded traceback; the two pre-existing failure call sites pass `None` and keep
  their stored shape.
- **The total budget is checked between rounds.** One slow call can overshoot the
  300-second mark by at most the call's own 60-second bound. The call is bounded
  even when the program is not.
- **`network` does not gate a palette call.** The first revision of this record
  expected a program's `fetch` to fail under `network = none`. It does not, and it
  should not: the call is executed by the broker on the host, so the guest needs no
  route at all. Guest egress is the separate M027 switch for whatever the script
  opens itself (a Python HTTP client, for example), and the two are independent by
  design. The live two-URL program runs with `network = none`.

## Known risks

- Every round boots the check VM and stops it afterwards, so a full program costs
  up to eight VM boots inside the 300-second budget. The measured live runs are
  1.35 s for two calls and 2.9 s for two two-call polls on a warm image, against
  the 300-second cap.
- The prelude, driver, round and request files live in the workspace the script can
  write. A script can tamper with them, but it can already write anywhere in its
  workspace; the ledger and the caps are host-side and unaffected.
- A crash leaves the driver behind. It is overwritten before the next run, and the
  script's own `.eggui-program/state.json` is deliberately preserved.
- Checks have no cancel surface in v1, so a workspace that stops between rounds
  surfaces as a busy attempt rather than `program_interrupted`. `program_interrupted`
  covers a process restart, which is the case the ledger guarantee is about.
- `fetch` and `memory_search` are the whole palette. A program that needs another
  read is refused by name and ends its run; widening the palette is a new
  decision, not a configuration.

## Recommendation

Closed. Storage, loop, palette, check integration, docs, every automated gate and
plan §9's real-VM program are recorded above.
