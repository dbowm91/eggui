# Bots M028 — Program tool calls and the call ledger

Status: **closed** (2026-12-03). The ledger, palette, round loop, driver injection
and check integration are in place at schema 63 (additive), the automated gates
pass, and §9's real-VM program — two URLs, waking when the second changes — is
recorded with the rest of the evidence in the [closure
record](../closure/bots/028-status.md). Repository baseline `cc0b7a4`.

Source roadmap: [bots-roadmap](../subsystems/bots-roadmap.md).
Applicable ADRs: ADR-0039 decisions 4–6;
[ADR-0020](../adrs/ADR-0020-owner-bot-capability-grants.md) (grants; v1 needs none
because the palette is read-only); ADR-0019 (the wake and budget model).
Reference: CodeGG `plans/subsystems/tool-programs-roadmap.md` and
`plans/adrs/ADR-0001-programmatic-tool-execution-authority.md` (closed line).
Process: [planning process](../003-planning-process.md) §2.

Primary class: capability — durable program execution with a brokered call ledger.

## 1. Objective

Let a check script call a small, approved set of tools without a model turn, and
record every call durably. The bot writes one Python program; the harness runs it in
rounds against a ledger; the program's final output is either a wake or a quiet
result.

This is the owner's "programmatic tool calling on a cron" reduced to the smallest
honest slice: read-only tools, deterministic replay, no VM-to-host RPC, and no write
authority in v1.

## 2. Readiness and dependencies

- **Hard:** ADR-0039 decisions 4–6 accepted; M027 closed (Python checks with
  network).
- **Interface:** the check workspace mount and the one-shot exec
  (`run_check_once`); the check run record (`bot_check_runs`); the Eggsearch
  client's `fetch`; the memory search path.
- **Operational:** a real-VM qualification on alternate ports; no owner data.

## 3. Inspected current-state evidence

- `bots/checks.rs` runs a script, stores `exit_code`, `output_digest`,
  `output_excerpt` and `outcome`, and enqueues a wake only on a match. There is no
  place to record a nested call.
- Every model-facing tool handler takes `&mut ToolRunState`
  (`main.rs:10585`ff), which carries the run's tool set, budgets and approvals.
  There is no caller identity for a script, so a program cannot call a handler
  directly.
- `EggsearchClient::fetch` returns extracted text and a hash for one URL
  (`crates/eggui-integrations/src/eggsearch.rs`); it needs no run state.
- `memory_search` needs the bot's memory scope and a result cap; both are
  available from the bot record.
- The check VM has a single workspace mount and no proven route back to the host,
  which is why v1 cannot use RPC.
- CodeGG's line records the reason it rejected unrestricted Python with injected
  tool functions: interpreter state is hard to checkpoint and static bounds are
  unreliable. This plan takes the checkpoint property from replay and the bounds
  from explicit caps, without porting its IR.

## 4. Invariants and non-goals

**Invariants.** A tool call is authorized by the program's frozen palette, never by
the tool name alone. A completed call is never executed twice, including after a
crash, a retry or a restart. The ledger is append-only; a correction is a new row.
Every call has a finite bound (rounds, calls, wall clock, per-result bytes). The
program's only outputs are a wake request and a bounded result. The script cannot
name a host path, read a provider credential, or call a tool outside the palette.
A program is a check: it spends no tokens.

**Non-goals.** Write, destructive, external-communication or approval-sensitive
tools. VM-to-host RPC. Arbitrary JS. Child jobs or parallel tool calls. A program
editor or a UI beyond the existing check panel. Retrying an interrupted call. A
restricted-Python frontend or an IR (deferred; see ADR-0039 alternative C).

## 5. Design

**Files in the workspace.** The harness writes `.eggui-program/round.json`
(round number, program id, last result) and reads
`.eggui-program/request.json` (the script's next request or its final result). The
script may keep its own state under `.eggui-program/state.json`. The directory is
inside the check workspace and is not part of any artifact export.

**Prelude.** The harness writes `.eggui-program/eggui_program.py` (never the
model). It exposes:

- `tool(name, **arguments)` — memoized by `(seq, name, sha256(arguments))`. If
  the ledger has the result, return it; otherwise write a call request and exit the
  process with a reserved status.
- `now()` — the run's fixed start instant, so replay is deterministic.
- `log(message)` — bounded progress output.
- `result(payload)` — the program's terminal value.

**Rounds.** The runner executes at most N rounds (default 8):

1. Write `round.json` with the results appended since the previous round.
2. Run `python3 -I checks/<id>.py` with a per-round deadline (default 60 s).
3. If the process exits with the reserved "call requested" status, read the
   request, validate the tool and arguments, record a `pending` ledger row, execute
   the tool, record `completed` or `failed`, and go to 1.
4. If it exits normally, read `request.json`; a `result` payload ends the run
   with a quiet outcome, a `wake` payload enqueues a wake with a bounded reason.
5. Any other exit is a failure; record it and stop.

**Ledger — migration 0063.**

    CREATE TABLE bot_program_calls (
      id TEXT PRIMARY KEY,
      check_id TEXT NOT NULL REFERENCES bot_checks(id) ON DELETE CASCADE,
      run_id TEXT NOT NULL REFERENCES bot_check_runs(id) ON DELETE CASCADE,
      seq INTEGER NOT NULL CHECK(seq >= 0),
      tool TEXT NOT NULL,
      arguments_json TEXT NOT NULL,
      arguments_digest TEXT NOT NULL,
      state TEXT NOT NULL CHECK(state IN ('pending','completed','failed','unknown')),
      result_json TEXT,
      result_digest TEXT,
      error_code TEXT,
      started_at_ms INTEGER NOT NULL,
      finished_at_ms INTEGER
    );
    CREATE UNIQUE INDEX bot_program_calls_seq ON bot_program_calls(run_id, seq);

**Palette v1.** `fetch` (one URL, 64 KiB cap) and `memory_search` (bounded
results). Both are read-only and need no ADR-0020 capability. A call to any other
name is refused and recorded.

**Caps.** 8 rounds, 16 calls, 300 s total, 60 s per round, 64 KiB per tool result,
8 KiB per ledger result excerpt, and the existing 2 KiB wake reason. Exceeding a cap
ends the run with a coded error and no wake.

**Recovery.** On startup, a `pending` call with no terminal row is marked
`unknown` and the run fails with `program_interrupted`. It is never retried in
v1; a read-only palette makes retry safe in principle, but the ledger rule is
stronger than the optimism.

## 6. Ordered work packages

**WP1 — Ledger and store.** Migration 0063, row types, append and settle, the
unique seq, the startup sweep. Acceptance: two rows with the same seq are refused;
an interrupted run leaves one `unknown` row.

**WP2 — Prelude and round loop.** The prelude, the reserved status, the round
driver, the per-round deadline. Acceptance: a script that calls `fetch` twice and
prints a result completes in three rounds with two completed ledger rows.

**WP3 — Broker and palette.** A `ProgramToolContext` (bot id, memory scope,
Eggsearch client) and two adapters. Refusal for any name outside the palette.
Acceptance: `fetch` returns extracted text; `memory_search` respects the scope;
`notify_owner` is refused.

**WP4 — Wake and quiet outcomes.** Map `result` to `quiet` and `wake` to the
existing enqueue path with a bounded reason that names the program and the call
count. Acceptance: one wake per matched program; no wake on a quiet result.

**WP5 — Tests, docs and qualification.** Replay, crash, caps, refusal, scope; the
architecture section; a real-VM run.

## 7. Crash, cancel, error and concurrency semantics

A cancel between rounds stops before the next call; a cancel during a call is
recorded as `failed` with `cancelled` and the run fails. A crash leaves the
in-flight call `pending`; the sweep marks it `unknown`. Repeated failures
increment `consecutive_failures`; the check pauses after the existing threshold.
One program runs per check at a time, enforced by the existing claim. Tool calls
are sequential in v1.

## 8. Migration and compatibility

Migration 0063 is additive. A check with no program calls behaves exactly as in
M027. The prelude is written per run, so a workspace from an older build is not
reused with a new contract.

## 9. Tests

- Ledger: uniqueness, append-only, settle, sweep.
- Replay: run the same script twice; the second run returns the stored results and
  performs no tool execution.
- Crash: kill between `pending` and `completed`; the sweep marks `unknown`;
  the run fails with the coded error and no wake.
- Palette: `fetch`, `memory_search`, and a refused name, each with a ledger row.
- Caps: round limit, call limit, wall clock, result bytes.
- Outcomes: quiet, wake, and a wake whose reason is bounded.
- Real VM: a program that polls two URLs and wakes on the second changing.

## 10. Verification commands (planned)

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test -p eggui-store -- --test-threads=1
    cargo test -p eggui-server -- --test-threads=1
    cargo run -q -p eggui-core --bin client-api-schema
    npm --prefix web run check

## 11. Docs

`architecture/bots.md`: a "Programs" section covering the round model, the
prelude, the ledger, the palette, the caps and the recovery rule. The check panel
copy names the palette and the round bound.

## 12. Acceptance

1. A program loops over three URLs, calls `fetch` three times, and wakes once; the
   ledger has exactly three completed rows.
2. Replaying the same run executes no tool twice.
3. A kill between `pending` and `completed` leaves one `unknown` row, fails the
   run with `program_interrupted` and wakes nobody.
4. `notify_owner` or any non-palette name is refused and recorded.
5. Each cap (8 rounds, 16 calls, 300 s, 64 KiB) stops the run with a coded error.
6. The program's wake reason names the program and the call count and is ≤ 2,000
   characters.
7. No token is charged; the check remains outside the model budget.
8. Every command in §10 passes.

## 13. Stop conditions

Stop if the pilot cannot validate a tool's arguments before execution; if a call can
be executed twice across a restart under any path; if the script needs a host path
or a credential to work; or if a reviewer adds a write tool to v1 — that is a new
plan under ADR-0020.

## 14. Follow-on

A write-capable palette is a separate plan. It needs ADR-0020's grant and approval
surface, per-call idempotency keys, and a rule for an interrupted write that cannot
be safely retried. Do not widen M028 to cover it.

## 15. Closure and handoff

Closure needs the implementation commit, the migration ids (0063), the requirements
matrix, the commands and results, the crash/replay evidence, the real-VM evidence,
and a statement of what the palette deliberately excludes.
