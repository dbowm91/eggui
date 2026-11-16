# Bots M003 — Autonomous wakes and continuation

Status: **ready**; hard dependency on [M002](002-bot-token-budget-and-pause-controls.md). [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) accepted 2026-11-13. No implementation started.

Repository baseline: planning at `1ddadd3` with 18 uncommitted files in the tree. M001 lands schema 26 and M002 schema 27; this milestone takes schema 28. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) (durable claim, watchdog, coalescing), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).

Primary class: capability.

## 1. Objective

Let a bot work without the owner typing: it wakes on a timer it set, on standing work that is due, on a finished task, on a notification, or on a manual "wake now"; each wake is one ordinary run with a bounded brief; it can schedule its next wake; and it continues the work it left off after a pause, a restart or a budget reset.

This milestone covers the wake queue, the scheduler integration, the wake brief, the self-scheduling tool, continuation and the wake UI. It does not add budgets (M002), context compaction or dreaming (M004), or capability grants (M005).

## 2. Readiness and dependencies

HARD: M002 closed (`budget_paused`, remaining-budget query, charge path).

INTERFACE: `scheduled_tasks::spawn`/`tick`/`watchdog`/`reconcile_running` (`crates/eggui-server/src/scheduled_tasks.rs:40-64` and the watchdog at `:283`); `start_run` (`crates/eggui-server/src/main.rs:4661`) and `begin_run`'s one-active-run-per-conversation rule (`crates/eggui-store/src/lib.rs:6664`); `dispatch_run` (`:10103`); `notify_owner` gating (`:8272`); `build_brief` (`crates/eggui-server/src/coding/host.rs:1903`); the notifications table; the bots change signal (M001).

SOFT: M004 replaces the brief's context section with a summary-aware builder; M003 must leave that seam explicit.

OPERATIONAL: a fixture provider that returns a `bot_schedule_wake` call and then completes; a controllable clock or a short interval for scheduler tests; a browser for "wake now" and the wake indicator.

## 3. Inspected current-state evidence

- The task scheduler is a single tick loop: `spawn` sleeps `TICK`, then `tick` runs `reconcile_running`, `watchdog`, periodic `maintenance` and `start_due` (`crates/eggui-server/src/scheduled_tasks.rs:40-64`). Claiming is transactional and the watchdog finalizes a run that never settled (`:283-320`).
- A scheduled run is an ordinary run: it has a run id, a terminal event, a watchdog deadline and a cancellation path (`run_now`, `:1136`). This is the pattern a wake reuses.
- `begin_run` enforces one active run per conversation (`crates/eggui-store/src/lib.rs:6664` region), so a wake and an owner message in the same bot conversation cannot overlap; the wake must wait or coalesce.
- `schedule_task` is available only in ordinary chat (`schedule_allowed` requires `scheduled_task.is_none()`, `crates/eggui-server/src/main.rs:10427`), and `notify_owner` only in scheduled runs (`:8272`). A bot needs its own scheduling tool and must be allowed to notify.
- The coding brief (`build_brief`, `crates/eggui-server/src/coding/host.rs:1903`) shows the bounded-brief pattern: fixed preamble, request, constraints, last instruction, attachments, manifest instruction, hard byte cap.
- `start_run` validates the connection, resolves the composer tool and calls `begin_run` (`:4661-4700` region); a wake can reuse it or call the store directly, but must set a bot-specific trigger so the run is attributable.
- There is no wake table, no per-bot schedule and no notion of "continue where I left off"; the conversation itself is the only state.
- The bots change signal (M001) lets the sidebar show a working indicator; notifications already carry `conversation_id` and `read_at_ms`.

## 4. Invariants and non-goals

Invariants: one open wake per bot (queued, claimed or running) — later triggers merge into it rather than queueing a second; a wake is one run with one terminal outcome; a wake never starts without remaining budget (M002) and is marked `skipped` with reason `budget` rather than left queued; the wake brief is bounded and states the trigger, the standing instructions, the open loops and the remaining budget; a bot cannot schedule a wake sooner than the minimum interval or beyond the daily wake cap; the scheduler never fabricates a completion; a wake that outlives its deadline is cancelled and recorded; a restart reconciles claimed wakes whose run is gone; the owner's message always wins over a queued wake.

Non-goals: event triggers from external services (webhooks, email, GitHub); multi-bot collaboration; a second scheduler; sub-minute timers; wake priorities beyond oldest-due-first; background execution while the server is stopped; a bot that runs its own daemon.

## 5. Expected changes

Storage (schema 28):

```sql
ALTER TABLE bots ADD COLUMN next_wake_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN wake_cap_per_day INTEGER NOT NULL DEFAULT 48
  CHECK(wake_cap_per_day BETWEEN 1 AND 288);

CREATE TABLE bot_wakes (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  trigger TEXT NOT NULL CHECK(trigger IN ('timer','standing','task','notification','owner','manual','dream')),
  reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 2000),
  state TEXT NOT NULL CHECK(state IN ('queued','claimed','running','completed','failed','cancelled','skipped')),
  scheduled_for_ms INTEGER NOT NULL,
  claimed_at_ms INTEGER,
  started_at_ms INTEGER,
  finished_at_ms INTEGER,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  error_code TEXT,
  error_message TEXT,
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX bot_wakes_due ON bot_wakes(state, scheduled_for_ms);
CREATE UNIQUE INDEX bot_wakes_one_open ON bot_wakes(bot_id)
  WHERE state IN ('queued','claimed','running');
```

Server: a `bots::wakes` module with `enqueue` (coalescing into the open wake), `claim_due`, `finish`, `reconcile` and `watchdog`; a tick integrated into the existing scheduler loop (same interval, bot work before task work or after, deterministically); a `bot_schedule_wake` tool available only to bot runs; `notify_owner` enabled for bot runs; a `build_bot_brief` function (bounded, with a `context` seam M004 fills); `start_run` accepts a wake trigger for internal calls only.

Routes: `POST /api/v1/bots/{id}/wake` (manual), `GET /api/v1/bots/{id}/wakes` (recent history), and `next_wake_at_ms` in the bot payload.

Web: a "wake now" action in the bot menu, a working indicator on the row while a wake runs, and a wake history list in the Settings Bots subsection.

## 6. Ordered work packages

- WP1 — Migration 28, the wake store, coalescing and the one-open-wake index.
- WP2 — Scheduler integration: claim due wakes, global concurrency cap, watchdog, restart reconciliation.
- WP3 — Wake brief: trigger, standing instructions, open loops, remaining budget, "do only what is due; schedule the next wake or stop".
- WP4 — `bot_schedule_wake` tool with interval and daily-cap validation; default continuation when work remains.
- WP5 — Trigger sources: timer, standing work, finished task run, notification, manual wake, owner message (no wake, the message itself runs).
- WP6 — `notify_owner` for bot runs and the pause/resume interaction with M002.
- WP7 — Routes, menu action, working indicator, wake history.
- WP8 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

A crash after claim but before the run starts leaves a `claimed` wake; `reconcile` finds it with no run and requeues it once, then marks it failed on the second attempt. A crash during a run leaves `running` with a run id; the watchdog cancels the run and marks the wake failed. An owner message while a wake is queued cancels the queued wake and records `owner` as the reason on the owner's run. A budget pause skips the due wake with `state='skipped'`, `error_code='budget'`, and M002's auto-resume enqueues a fresh wake when allowance returns. A cancelled wake never charges more than the calls it made. Two ticks cannot claim the same wake: the claim is one conditional update. Coalescing is a single upsert into the open wake with an appended reason.

## 8. Migration and compatibility

Schema 28 is additive. Bots created before this milestone have `next_wake_at_ms` NULL and do not wake until the owner or the bot schedules one. No existing route changes shape. The scheduled-task scheduler and its tables are untouched; the bot tick is additive work in the same loop.

## 9. Focused tests

Wake store: coalescing merges triggers; one open wake per bot; claim is exclusive; skip on budget; watchdog cancels. Scheduler: due order, global cap, restart reconciliation, no duplicate run. Brief: bounded bytes, contains trigger and budget, no secrets. Tool: `bot_schedule_wake` refused outside bot runs, interval and cap validation, schedules the next wake. Continuation: after a completed wake with open work, a next wake exists; after a wake that reports done, none. Web: wake-now action, working indicator, history.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --all-targets -- --test-threads=1`; `npm --prefix web run check`; `npm --prefix web run build`; `npm --prefix web run test`; Playwright for wake-now and the indicator. Restart evidence: a claimed wake recovers exactly once.

## 11. Documentation

The bots architecture doc gains the wake model: triggers, coalescing, the cap, the brief and the continuation rule. The roadmap and registry are updated.

## 12. Acceptance criteria

A bot can be given standing work, schedule its next wake, and wake on its own; each wake is one run with a bounded brief and a terminal outcome; the owner sees a working indicator and can wake it manually; a finished task or a notification can wake it; a pause (owner or budget) stops wakes and a resume continues them; a restart neither loses nor duplicates a wake; a wake never starts without budget.

## 13. Stop conditions

Stop for a duplicated wake, a wake without a terminal outcome, a wake that starts without budget, an unbounded brief, a scheduler that starves tasks or other bots, or scope drift into external event triggers or a second scheduler.

## 14. Closure and handoff

Closure requires `plans/closure/bots/003-status.md` with the requirements-to-evidence matrix, exact commands and results, restart and cancellation evidence, and browser evidence. Then promote M004 and update the registry.
