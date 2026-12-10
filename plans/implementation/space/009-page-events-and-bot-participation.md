# Space M009 - Page events and bot participation

Status: **closed** (2026-12-10) - schema 71, portable format 13, on top of [M008](008-living-checklists.md) (the toggle that produces the first real event). [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) was accepted on 2026-12-09 and authorizes bot page authorship and the `page_event` trigger; this plan implements it and nothing else. The migration takes slot 71, after Space M010's slot 70. Evidence and deviations: [closure record](../../closure/space/009-status.md); the browser gate named in that record passed on 2026-12-10 (the owner-surface watch gate green on Chromium; the bot-authored revision and the degraded notification are proven by the Rust suites).

Repository baseline: `ade97d4`, schema 69, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots and wakes), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) (notifications), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decisions 6 and 8 as amended, [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md).

Primary class: capability (autonomy), with one schema migration and one surface widening.

## 1. Objective

A page interaction tells a bot that it happened, and a bot can act on a page from its wake. Concretely: checking an item, writing a page, or deciding a proposal records a bounded event; every bot watching that page is notified by a wake whose reason names the event; the bot can then read and write that page through the existing page tools, attributed as the bot; and an event storm, a paused bot or an exhausted budget degrades to one notification instead of a loop.

## 2. Readiness and dependencies

HARD: ADR-0044 accepted; Space M008 closed. INTERFACE: `page_events` and `pages`/`page_revisions` (this migration and 0064); the wake queue `enqueue_bot_wake` (`crates/eggui-store/src/lib.rs:6788-6830`), `bot_wakes` (`0028_bot_wakes.sql:26-42`) and the wake brief (`crates/eggui-server/src/bots/brief.rs:281`); the dispatcher loop in `bots/wakes.rs` (`start_due`, `reconcile`, `watchdog`); notifications (`NewNotification`, `lib.rs:873-883`); the tool availability facts (`catalog.rs:252`, `:270-291`) and the page entries (`catalog.rs:755-830`); the store's author rule (`lib.rs:13065-13077`). OPERATIONAL: a fixture bot with a model binding, a page chat, and a Chromium gate.

## 3. Inspected current-state evidence

- A bot wake already holds the page write tools. `surfaces()` returns CHAT union BOT for a bot identity (`catalog.rs:270-291`), `resolve_run_surface` maps a wake to `RunSurface::Bot` (`main.rs:19945-19956`), all seven page entries are Discoverable, and `tool_search` is enabled on every surface (`catalog.rs:1692`). ADR-0040 decision 8 nonetheless excludes bot-authored pages, so the capability is live ahead of its decision (review finding F8).
- That write cannot be attributed to the bot: the page tool path passes author kind agent with the run id (`main.rs:4694`, `:4830`), and the store refuses a run id on any kind but agent (`lib.rs:13065-13077`). Finding F7.
- There is no event record. `page_events` does not exist; the only append-only logs near pages are `page_revisions` and `page_proposals` (`0064_pages.sql`, `0066_page_sources.sql`).
- The trigger vocabulary is closed. `bot_wakes.trigger` allows exactly timer, standing, task, notification, owner, manual and dream (`0028_bot_wakes.sql:29-30`), and `validate_wake_trigger` refuses anything else (`lib.rs:20415-20421`). Adding a value is a table rebuild, not an ALTER.
- The wake path is already the right transport. `enqueue_bot_wake` validates an active bot, a bounded reason (2,000 characters) and day bounds, and it coalesces with an open wake instead of stacking one (`lib.rs:6788-6830`). The reason reaches the run as a `Trigger: ... Reason: ...` line in the brief (`bots/brief.rs:281`), so a dispatcher only has to produce a good reason.
- Notifications support exactly what a degraded dispatch needs: a kind of system, a bounded title and body, a source URL, and a dedupe key (`0019_scheduled_tasks.sql:73-90`; `NewNotification`, `lib.rs:873-883`). The dedupe does not come from the index: `notifications_task_dedupe` is unique on `(task_id, dedupe_key)` (`0042_lead_autonomy_and_lifecycle.sql:113-114`), and SQLite treats NULLs as distinct, so it cannot dedupe a row whose `task_id` is NULL. What actually dedupes is an explicit lookup inside `create_notification`, which selects an existing row by `dedupe_key` under `((task_id IS NULL AND ?2 IS NULL) OR task_id=?2)` before inserting (`lib.rs:15957-15975`; the SELECT is at `:15960`). A page-event notification carries no task id, so this plan relies on that lookup and must test it.
- The bot budget is the cost authority and already pauses a bot that exhausts it (Bots M002). A dispatcher must not create a second budget; it needs a dispatch cap only.

## 4. Invariants and non-goals

Invariants: an event is append-only and bounded; an event is written in the same transaction as the change it describes, so a committed toggle can never lack its event; the rule that decides what a bot does lives in the bot's instructions or the task, never in page text; a wake reason carries structural facts and a bounded quote labelled as page content, never an instruction; one open wake per (bot, page) coalesces further events; dispatch is capped per bot per local day; a bot that cannot run produces at most one notification per event; page writes from a wake are attributed `bot` with the run id and are reversible through the existing revision restore; no event, no watch and no attribution is exported.

Non-goals: an event bus for every subsystem, webhooks, event triggers for scheduled tasks, cross-page watches, per-event bot instructions stored on the page, a second scheduler, and bot writes from delegated agents or imports.

## 5. Expected changes

### 5.1 Schema (one additive migration, next free slot)

```sql
CREATE TABLE page_events (
  id TEXT PRIMARY KEY,
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN
    ('checkbox_checked','checkbox_unchecked','page_written','proposal_applied','proposal_rejected')),
  revision INTEGER NOT NULL CHECK(revision >= 1),
  actor_kind TEXT NOT NULL CHECK(actor_kind IN ('owner','agent','bot')),
  actor_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  item_hash TEXT CHECK(item_hash IS NULL OR length(item_hash) = 64),
  excerpt TEXT CHECK(excerpt IS NULL OR length(excerpt) <= 200),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX page_events_page ON page_events(page_id, created_at_ms DESC);

CREATE TABLE page_watches (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, bot_id)
);
```

`bot_wakes` is rebuilt with the eight-value check that adds `page_event`, preserving every column and row; the rebuild runs inside the migration transaction and is followed by `PRAGMA foreign_key_check`. The store rule for attribution becomes: agent and bot revisions require a source run; owner and import revisions forbid one (`lib.rs:13065-13077`).

### 5.2 Event writes

Every page write path that already exists emits its event in the same store transaction: the owner save and the toggle (owner), a tool write (agent, or bot when the run is a bot wake), and a proposal decision (owner). The excerpt is a bounded structural fact: the item text for a toggle, the revision note for a write, the proposal title for a decision. No body text enters an event.

### 5.3 The dispatcher

After the transaction commits, the server enqueues a wake for each enabled watch on that page, with trigger `page_event` and a reason of the form "Page <title> revision <n>: <actor> <verb> <excerpt>". A second event for the same (bot, page) while a `page_event` wake is open updates that wake's reason to name the newest event only if it carries a distinct kind, and never stacks a second row. Dispatch is capped at 24 wakes per bot per local day (counted over `bot_wakes` with the `page_event` trigger) and at one wake per (bot, page) per five minutes.

When a watched bot cannot run - inactive, paused, budget-paused, or no model binding - the dispatcher writes one notification with kind system, a body naming the page and the event, and a dedupe key of the event id, and enqueues nothing. The dedupe key is the event id and the one-per-event guarantee comes from the `create_notification` lookup described in section 3, not from `notifications_task_dedupe`; this milestone adds a store test that two calls with the same event id and a NULL `task_id` insert exactly one row. If that lookup is ever replaced by a plain insert, this migration adds a partial unique index `ON notifications(dedupe_key) WHERE task_id IS NULL` rather than changing dedupe for task notifications.

### 5.4 Bot attribution and the surface

The page entries `page_read`, `page_search`, `page_create`, `page_append`, `page_replace_section`, `page_attach` and `page_check_item` widen from CHAT (or CHAT union SCHEDULED for the read pair) to include BOT. `page_propose_revision` is unchanged on the scheduled side. A bot write records `author_kind = bot`, `author_id = bot id` and `source_run_id`; the revision history and the M007 receipt then name the bot. The revision row's badge currently appears for `agent` only (`PageDetails.svelte:162`), so the row gains a bot badge and the bot id beside the run id.

### 5.5 The owner's control

The page gains a **Notify bots** section in the details column: one row per bot with a switch, a one-line explanation that the instructions live on the bot, and a link to that bot's settings. A bot with a disabled switch is not dispatched to. Archiving a page disables its watches in the same transaction and restores them on restore, matching the M003 refresh pause.

### 5.6 The bot's side

The wake brief already prints the trigger and reason. The bot's default instruction gains one sentence: a `page_event` wake is a notification about a page, not an order, and the bot should read the page before acting. No new tool is needed for a bot to read, append or check an item.

## 6. Ordered work packages

**A - Migration.** The two tables, the `bot_wakes` rebuild, the attribution rule, and a test that opens a schema-69 database and migrates it with `foreign_key_check` clean and rows preserved.

**B - Event writes.** Emit from the toggle, the owner save, the tool writes and the proposal decisions, all in the existing transactions; store tests per path, including one that fails the write and proves no event row remains.

**C - The dispatcher.** Wake creation, coalescing, the two caps, the degraded notification, and unit tests with a frozen clock. No new scheduler: it runs from the existing wake settle path.

**D - Attribution and surface.** The store rule, the page tool author literal (`main.rs:4694`, `:4830`), the BOT widening, and a catalog test that a bot wake resolves the page write tools while an agent run does not.

**E - The Notify bots control and the bot instruction line.** The page UI, the archive pause, the settings link.

**F - Evidence and docs.** A fixture bot wake that checks an item and appends a line, a browser gate, the architecture and roadmap notes.

## 7. Crash, cancel, error and concurrency semantics

A crash between the write and the dispatch loses the wake, not the event; a reconcile pass at start-up dispatches events newer than the newest wake for that (bot, page) so a restart heals it. A crash during the migration rolls back the whole transaction. A wake cancelled by the owner leaves the event; the next event may dispatch again. Two events in the same millisecond coalesce by (bot, page). A bot that is mid-wake is not woken again for the same page until the open wake settles. A page archived between the write and the dispatch skips the dispatch and disables the watch.

## 8. Migration and compatibility

Schema advances by one (the next free slot; M010 may take the slot first and this plan then takes the following one). Portable format stays 13: events, watches and bot attribution are instance-local, so an imported page arrives with no events and no watches and its revisions keep the exported author kinds. An older binary refuses a newer database through the version guard, which is the existing behaviour. The `bot_wakes` rebuild must be verified against a copy of a schema-69 database with queued, claimed and running wakes.

## 9. Tests

Focused: migration and rebuild; event emission per write path; no event on a failed write; dispatcher coalescing and caps; degraded notification once, including two calls with the same event id and a NULL `task_id` producing one row through the `create_notification` lookup; attribution per surface; archive pause and restore. Broad: the store, server, bots and Space suites. Browser gate: with a fixture bot watching a page, check an item, wait for the wake, and see the revision the bot wrote attributed to the bot on the page and in the receipt; pause the bot and check another item, and see one notification instead of a wake; confirm the Notify section toggles.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server page -- --test-threads=1
cargo test -p eggui-server bot -- --test-threads=1
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npm run check && npm run test && npm run build
npx playwright test space-checklists.spec.ts space-agent-pane.spec.ts --reporter=list
```

## 11. Docs

`architecture/space.md` gains Page events and bot participation: the event kinds, the watch, the dispatch caps, the attribution rule, the degraded path, and the one-sentence rule that page text is never an instruction. `architecture/scheduled-tasks.md` notes that notifications are reused, not extended. The bots roadmap and the space roadmap record the milestone.

## 12. Acceptance

1. A toggle or a page write commits its event in the same transaction, and a failed write leaves no event.
2. A watching bot is woken with a reason that names the page, the revision, the actor and the excerpt; two events inside the window coalesce to one wake.
3. A bot wake can read, append and check an item on the page, and the revision names the bot.
4. A paused, inactive or out-of-budget bot produces exactly one notification per event and no wake, and a second dispatch attempt for that event inserts no second row through the `create_notification` lookup (a NULL `task_id` alone does not dedupe, because `notifications_task_dedupe` is NULL-distinct).
5. The daily dispatch cap and the five-minute per-page window hold under a scripted burst.
6. Archiving a page stops its dispatches and restoring it resumes them.
7. The migration preserves queued, claimed and running wakes and leaves `foreign_key_check` clean.

## 13. Stop conditions

Stop and report if the `bot_wakes` rebuild cannot be done while the wake supervisor is running without a lease violation; if the dispatcher needs its own scheduler or a second budget; if a wake reason cannot carry the event without including page body text; or if the surface widening changes what an ordinary chat or a scheduled run can call.

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/009-status.md`: commits, a matrix over the seven items, commands, the migration rehearsal on a copy of a schema-69 database, frames (a bot-attributed revision, one notification, the Notify section), known risks (a churning bot, a watch left on an archived page, event volume), and a disposition. This milestone is the last in the line as planned; anything further (per-item identity, bot-authored proposals, watch rules per event kind) is a new decision.
