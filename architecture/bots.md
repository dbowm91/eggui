# Bots

A bot is a first-class owner object, not a conversation with a badge. It owns one
conversation, one hidden project folder that acts as its memory scope, and (when
needed) one coding workspace; it appears as its own row in the sidebar, wakes
itself through the existing scheduler, and stops when its token budget is spent.
[ADR-0019](../plans/adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
authorizes the line; the milestones land in order and each section below states
the milestone that introduced it.

A fresh install seeds one unconfigured bot named `Eggbot`, so the sidebar always
starts with a bot to set up; otherwise the owner creates bots explicitly. No bot
wake starts without remaining budget.

## Root agent (A002)

Schema 40 projects every bot into one persistent `main` agent row. The bot
remains canonical for its conversation, hidden memory folder, wake lifecycle and
budget; root name, state, model and token-budget fields stay synchronized. The
root's slot budget bounds active descendants. Leads and subagents share the
root's coding workspace when one exists, while each persistent agent keeps its
own hidden memory folder. See [Agents](agents.md) for hierarchy and work-object
invariants.

Delegation (A003) starts at the root. The root may create leads and subagents,
and a lead may delegate further while its slot and token budgets hold. The root
remains the only agent that speaks to the owner: a child's question travels
through `agent_messages` and wakes its parent, never the owner. The root's own
runs keep `bot_wakes`; non-root agents use the separate `agent_wakes` queue, so
the two queues never claim the same agent.

A004 gives the root authority over the team without changing the root's
owner-facing role. Before each provider call, the root checks the bot's own
allowance and the aggregate root ledger (bot usage plus descendant agent usage).
Exhaustion stops the run and notifies the parent; a root exhaustion pauses the
bot through the existing budget path. The root wake brief and wake context
preview share a bounded Team section (4 KiB, up to eight agents) with state,
active group, spend, unread messages and the one owner-queue item needing
attention. Team data is a status summary, not a transcript. The owner queue is
only the root's questions and team items requiring human attention; a child's
question remains internal to its parent. See Agents (agents.md).

```mermaid
flowchart LR
  Owner[Owner] -->|creates, names, pauses| Bot[bot row]
  Bot --> Conv[conversation]
  Bot --> Folder[hidden project folder]
  Bot --> Budget[daily token budget]
  Bot --> Wakes[wake queue]
  Wakes --> Scheduler[scheduler tick]
  Scheduler --> Run[ordinary run]
  Run -->|Usage events| Budget
  Run -->|memory extraction| Folder
  Conv -->|coding tool| VM[coding workspace VM]
```

## The bot object (M001)

Schema 26 adds `bots` and a nullable `folders.bot_id`.

```sql
CREATE TABLE bots (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 60),
  icon TEXT NOT NULL DEFAULT 'sparkles',
  color TEXT NOT NULL DEFAULT 'slate',
  conversation_id TEXT NOT NULL UNIQUE REFERENCES conversations(id) ON DELETE CASCADE,
  instructions TEXT,
  onboarding TEXT NOT NULL DEFAULT 'pending' CHECK(onboarding IN ('pending','complete')),
  state TEXT NOT NULL CHECK(state IN ('active','paused','retired')),
  pause_reason TEXT,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  retired_at_ms INTEGER
);
ALTER TABLE folders ADD COLUMN bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX folders_bot ON folders(bot_id) WHERE bot_id IS NOT NULL;
```

Invariants:

- one bot owns exactly one conversation (`conversation_id` is unique and cascades
  with the chat);
- one bot owns at most one folder (`folders.bot_id` is unique among non-NULL
  values) and the folder disappears with the bot;
- names are 1–60 characters and unique among non-retired bots;
- at most three non-retired bots; a fourth create, or a re-enlist above the cap,
  is refused with `bot_limit_reached`;
- a retired bot keeps its conversation, workspace and memories: retire is a
  state, never a delete;
- the bot's folder is excluded from `GET /api/v1/folders` and every project
  picker, so it never appears as a project; memory APIs still reach it by id;
- a bot conversation cannot be moved out of its folder and the folder cannot be
  deleted through the generic folder routes;
- the bot's model pair is either both set or both null, and only an existing
  provider connection can be bound (M010);
- the bot delete route is the only path that removes a bot: a generic
  conversation delete is refused with `bot_conversation_locked`, so no delete
  can remove the rows and leave workspace files behind (M010).

### Lifecycle

| Action | Route | Result |
|---|---|---|
| Create | `POST /api/v1/bots` | 201 with a conversation, a `Bot · <name>` folder, the link, the row and one assistant message asking for a name, a profile and the tasks the owner wants help with |
| Read | `GET /api/v1/bots`, `GET /api/v1/bots/{id}` | active first, then paused, then retired |
| Rename / edit | `PATCH /api/v1/bots/{id}` | name, icon, colour, instructions |
| Pause | `POST /api/v1/bots/{id}/pause` | `state = 'paused'`, `pause_reason = 'owner'` |
| Resume | `POST /api/v1/bots/{id}/resume` | `state = 'active'` |
| Retire | `POST /api/v1/bots/{id}/retire` | `state = 'retired'`, `retired_at_ms`; idempotent |
| Re-enlist | `POST /api/v1/bots/{id}/re-enlist` | back to active, subject to the cap |
| Delete | `DELETE /api/v1/bots/{id}` | stops a live coding workspace, then removes the rows and the workspace files; a failure leaves the bot retired |

Creation is one transaction, so a crash cannot leave a bot without its
conversation or folder. When the owner supplies no name the store takes the
first free name among `Assistant`, `Assistant 2`, …; the conversation title is
the bot name and is marked manual so a run never overwrites it.

### Onboarding and renaming

The seeded assistant message asks three things: what the bot should be called, a
short profile of the owner, and the kinds of tasks the owner wants help with. The
owner's reply is an ordinary run. The model may call `set_bot_name`, which is
advertised only when the run's conversation belongs to a bot, refuses outside a
bot run, validates the name, updates the row and the folder name, writes a
`profile` memory in the bot's folder and marks onboarding complete. A rename in
chat therefore changes the sidebar row and the bot's memory at once.

### Sidebar and Settings

Bots render under the "Show archive" control, after a divider, with no
collapsible header and no section chrome: one row per non-retired bot with its
icon, its name and an unread-notification dot. Retired bots never render there.
A bot opens as its conversation. Settings has a Bots subsection that lists active
and retired bots, creates, pauses, resumes, retires, re-enlists and deletes.

## Token budget (M002)

Schema 27 adds the budget columns to `bots` and two accounting tables.

```sql
ALTER TABLE bots ADD COLUMN daily_token_budget INTEGER NOT NULL DEFAULT 500000000;
ALTER TABLE bots ADD COLUMN temp_budget_extra INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN temp_budget_until_ms INTEGER;
ALTER TABLE bots ADD COLUMN budget_paused INTEGER NOT NULL DEFAULT 0;

CREATE TABLE bot_usage_calls (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL, call_index INTEGER NOT NULL, day TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (run_id, call_index)
);
CREATE TABLE bot_usage_days (
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  cached_tokens INTEGER NOT NULL DEFAULT 0,
  model_calls INTEGER NOT NULL DEFAULT 0,
  updated_at_ms INTEGER NOT NULL,
  PRIMARY KEY (bot_id, day)
);
```

The model:

- **Metric**: `input_tokens + output_tokens`. Cached tokens are recorded for
  display and never charged.
- **Window**: one local calendar day. The day key is the local date
  (`YYYY-MM-DD`) from the same timezone helper the scheduler uses.
- **Allowance**: `daily_token_budget` plus `temp_budget_extra` while
  `temp_budget_until_ms > now`. A temporary increase expires at the next local
  midnight from the moment it is set, evaluated from the timestamp, never from a
  timer, and never accumulates across days.
- **Charge**: one row per `(run_id, call_index)`. The insert is idempotent, so a
  replay, a retry or a restart cannot charge the same call twice; the day row is
  updated only when the call row was new.
- **Enforcement**: before each provider call in a bot run the server checks the
  remaining allowance. At zero it terminates the run with `budget_exhausted`,
  marks the bot `budget_paused`, and notifies the owner on the bot conversation.
  Overshoot is bounded by one model call. `start_run` refuses a bot conversation
  at zero with `bot_budget_exhausted`.
- **Return to work**: the maintenance tick clears `budget_paused` when the
  remaining allowance is positive again, but never for a retired or
  owner-paused bot. A new day, a raised budget and a temporary increase all take
  effect on that tick without the owner restarting the bot.
- **Reconciliation**: a crash between the provider call and the charge loses at
  most that call. The Usage event is already durable in the run log, so a
  reconciliation pass can recover a missing charge by scanning Usage events
  without a matching `bot_usage_calls` row.

`budget_paused` is a boolean on `bots` rather than a fourth `state` value: a
retired bot is retired regardless of its budget, and SQLite would otherwise need
a table rebuild to widen the `state` CHECK.

### Budget surface

`GET /api/v1/bots` carries `daily_token_budget`, `temp_budget_extra`,
`temp_budget_until_ms`, `usage_today`, `allowance_today`, `remaining_today`,
`budget_paused`, `unmetered_today`, `memory_work_tokens_today` and
`memory_work_calls_today`. `PATCH /api/v1/bots/{id}` accepts both budget numbers
in `0..=10_000_000_000` (`invalid_budget` outside), `POST
/api/v1/bots/{id}/temp-increase` sets the extra and the expiry, and `GET
/api/v1/bots/{id}/usage?days=N` returns per-day rows.

Schema 34 names the kind of work each charge paid for. `bot_usage_calls` gains
`work_source` (`run | extraction | maintenance`) and its primary key becomes
`(run_id, work_source, call_index)`, so a run's own call and the memory worker's
extraction call for the same run cannot collide. The day aggregate
`bot_usage_days` is unchanged: `usage_today` still sums every work source, and
`memory_work_tokens_today` / `memory_work_calls_today` break out extraction and
maintenance charges for the budget panel. The panel labels this "Background memory
work" and shows its tokens and calls only when the bot has background work.

The sidebar row dims for an owner pause and takes a distinct warning treatment
when the budget is spent, with the state also stated in text. The `...` menu
offers Budget… (an inline field), Temp increase (an inline field with the local
expiry), Pause/Start and Retire; Start is disabled and explained while the
remaining allowance is zero. Settings shows the same values and today's usage.

## Wakes and continuation (M003)

Schema 28 adds the wake queue.

```sql
ALTER TABLE bots ADD COLUMN next_wake_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN wake_cap_per_day INTEGER NOT NULL DEFAULT 48;
ALTER TABLE bots ADD COLUMN model_connection_id TEXT;
ALTER TABLE bots ADD COLUMN model_id TEXT;
ALTER TABLE bots ADD COLUMN next_wake_reason TEXT;
ALTER TABLE bots ADD COLUMN next_wake_trigger TEXT;

CREATE TABLE bot_wakes (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  trigger TEXT NOT NULL,
  reason TEXT NOT NULL,
  state TEXT NOT NULL,
  scheduled_for_ms INTEGER NOT NULL,
  claimed_at_ms INTEGER, started_at_ms INTEGER, finished_at_ms INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  error_code TEXT, error_message TEXT,
  created_at_ms INTEGER NOT NULL
);
CREATE UNIQUE INDEX bot_wakes_one_open ON bot_wakes(bot_id)
  WHERE state IN ('queued','claimed','running');
```

The 48 default shown above is the historical migration. Schema 32 raises the
effective default to 288 and makes the ceiling owner-settable; see "Wake
pacing" for the current policy.

Triggers are `timer`, `standing`, `task`, `notification`, `owner`, `manual` and
`dream`. A wake is one ordinary run with one terminal outcome. One open wake per
bot: a later trigger coalesces into the open row by appending its reason rather
than queueing a second. The claim is a single conditional update, so two ticks
cannot claim the same wake, and a global cap of two bounds concurrent bot wakes. Because the one-open-wake
index counts `running` as open, a wake that schedules its successor during its own
run parks it on `bots.next_wake_reason`/`next_wake_trigger`/`next_wake_at_ms`, and
the transaction that settles the running wake materializes it as the next `queued`
wake. That keeps the index intact and makes continuation exact.

The bot stores its model binding: the model of the owner's first run in the bot
conversation is recorded on the bot, and a wake reuses it. A bot that has never
been engaged has no model, so a wake is skipped with `error_code = 'no_model'`
instead of guessing — the bot does not run until the owner engages it.

The binding is explicit and owner-visible (M010): `BotRecord` carries
`model_connection_id` and `model_id`, and `PATCH /api/v1/bots/{id}` sets or
clears the pair. Both fields must move together (`invalid_model_binding`
otherwise) and the connection must exist (`connection_not_found`); the model id
is 1–200 characters and need not appear in a live discovery list, so an offline
owner can pin a known id. Clearing the pair returns the bot to the `no_model`
skip; a wake never supplies its own model.

The wake brief is bounded: identity and standing instructions, the trigger and
its reason, open loops, remaining budget, and one rule - do only what is due,
then schedule the next wake or stop.

The brief is stored as the wake run's `user` message, so the model reads it as
its instructions. The chat does not show it: a bot's conversation runs for
months, and a long, repeated context block on every wake would bury the
owner's own turns. The marker `[bot-wake-brief]` on the first line is the one
predicate the server uses, and the web filters on the same marker. The brief
stays in the transcript the model reads.

Memory M009: the brief is composed from one `build_bot_context` call, and the
memory snapshot of exactly the block inside it is persisted as the run's
authoritative `runs.memory_snapshot_json` before dispatch. A wake's stored brief
is server-authored text, so extraction excludes it before assigning a role, and a
wake run's assistant prose is always tainted. The run's "Used N memories"
disclosure therefore lists the items the model saw, and the extraction call made
for the bot is charged to the bot's ledger under `work_source = 'extraction'`. A budget pause skips the due wake with
`error_code = 'budget'` and M002's return-to-work tick enqueues a fresh one. The
watchdog cancels a wake that outlives its lease and records the failure (M009
replaces the fixed 30-minute deadline with a heartbeat lease; see "Wake leases
and threshold dreaming"). A restart reconciles a claimed wake with no run by
requeueing it once, then marking it failed.

`bot_schedule_wake` is available only to bot runs and validates a minimum
interval and the daily wake cap (default 288; see "Wake pacing"). `notify_owner`
is enabled for bot runs so a wake can reach the owner. The owner's message
always wins: starting an owner run cancels a queued wake for that bot and
resets the no-progress streak.

## Memory, context and dreaming (M004)

Schema 29 adds the continuity note and the dream schedule.

```sql
ALTER TABLE bots ADD COLUMN continuity TEXT;
ALTER TABLE bots ADD COLUMN continuity_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bots ADD COLUMN dream_hour INTEGER NOT NULL DEFAULT 3;
ALTER TABLE bots ADD COLUMN last_dream_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN dream_token_cap INTEGER NOT NULL DEFAULT 5000000;
```

The bot's hidden folder is its memory scope. Memory M015 composes two labelled
channels from one 12 KiB block: `## Bot memory` from that folder, then a
read-only `## Owner context` from global memory when
`bots.owner_context_enabled` is 1 (the default). The owner channel is capped at
2 KiB and six items and never displaces bot memory or the tail. A bot's
`memory_search` searches its own folder only; owner context is injected, not
searchable. That search also reaches the bot's own episodes (Memory M028), so
the five-line episode tail is not the retrieval boundary. Disabling the toggle omits the owner channel for future runs without
touching a memory row.

A bot wake's provider context is composed, not accumulated: the installed rolling
summary (8 KiB), the continuity note (8 KiB), the recent terminal-wake outcomes
(2 KiB, M012), a bounded recent tail (40 messages or 40 KiB) and the memory block
(12 KiB), inside a 68 KiB context and a 96 KiB brief, with an explicit
`[truncated]` marker at any cut.
`conversation_summaries` already carries `through_message_id`, `version`,
`previous_summary` and `rejected_updates`; the compaction job uses that drift
guard and never deletes or rewrites a stored message. Compaction runs
on the five-minute bot maintenance pass (M009; it was six-hourly in M004) when
more than 200 messages or 96 KiB sit after the installed summary, under a
per-bot lock, in one transaction.

The Memory panel shows the last maintenance pass: when it ran, its rollups,
its demoted episodes and nodes, whether the quota was exceeded and the eligible
bytes it measured. It edits the same bounded quota and retention fields the
PATCH route accepts, validates them against the same bounds and keeps the
stored values when a save is refused. The episode list shows the tool labels
each completed wake recorded, and a wake with no tool activity says so.

A dream is a wake with the `dream` trigger, scheduled through the wake queue
(M009 makes the schedule three triggers with a one-hour interval; see "Wake
leases and threshold dreaming"). It consolidates memory, records a
contradiction as a supersession with evidence rather than overwriting the older
fact, and refreshes the continuity note — a bounded, versioned self-model that the
wake brief carries. A dream is idempotent for the same inputs, is charged to the
budget like any other wake, and is capped at `min(remaining today, dream_token_cap)`
per dream in the same pre-call path as the daily budget. `last_dream_at_ms` is
written in the same transaction that completes the dream; a failed dream leaves the
previous continuity and that timestamp untouched.

## The endless bot chat and the context inspector (M008)

A bot has exactly one conversation and it is endless: the owner's turns and the
autonomous wakes are two entry points into the same thread, and neither entry
point ever sends the raw transcript. Both use the one composition function in
`bots/context.rs`, with two profiles:

| Profile | Used by | Recent tail | Overall budget |
|---|---|---|---|
| `wake` | an autonomous wake (inside the 96 KiB brief) | 40 messages / 40 KiB | 68 KiB |
| `chat` | the owner's turn in the bot conversation | 80 messages / 64 KiB | 96 KiB |

Both profiles share the installed `conversation_summaries` row for the run's
branch (8 KiB), the continuity note (8 KiB) and the memory block (12 KiB), and
both mark every cut with `[truncated]`. The chat profile has no identity or
trigger section: those belong to the wake brief alone. The owner's current
message is left out of the tail and sent as the final user message after the
composed block, so the composed sections are the same before and after a send.

`GET /api/v1/bots/{id}/context-preview?branch_id=` returns the chat profile the
next owner turn will receive, section by section (`summary`, `continuity`,
`outcomes` when the bot has settled wakes, `tail`, `memory`) with each section's
measured bytes, cap, truncation flag and a one-sentence detail (the summary
version and watermark, the continuity version, the terminal-wake count, the tail
message count, the memory item count or why memory is omitted), plus the summary
and continuity versions, the included memory item ids, titles and kinds, the tail
message count and the overall byte budget. It calls the same builder as the run
and stores nothing — no message, no prompt archive, no run. A branch switch
changes which summary, tail and preview the next turn uses.

Bots M012 adds three preview parameters: `profile=chat|wake` (anything else is
`400 invalid_profile`), `reason` for the wake composition, and
`pending_message_id` for the chat composition. `profile=wake` returns the wake
sections, including `outcomes`, and retrieves against the reason; the reason is
truncated with a marker at 2,000 characters rather than refused.
`pending_message_id` excludes that message from the tail while still using it as
the retrieval signal, which is exactly what the send does. The Context panel
exposes the two profiles with an "Owner turn" / "Wake" switch and a reason field.

## Memory harness (M018/M019)

The bot Memory panel has a Harness section: development enabled (default on),
paused (default off), the active and previous profile, the model key, the
resolved source and fallback reason, the last evaluation, the canary and the
recent decisions with predicted versus observed outcomes. The owner can
evaluate a draft, assign it only after a compatible held-out evaluation, roll
back, retire and inspect the full log. There is no per-change approval control:
a passing candidate is applied automatically and a hard-metric regression is
reverted automatically. Disabling resolves the bot to the default memory
system; pausing keeps the current harness active and stops new experiments.
Every overlay is model-keyed; a model change falls back to default. The
current hard gate is a deterministic provider-free synthetic ranking fixture,
not evidence from production failure logs or a full M017 replay; profile changes
leave memory rows untouched.

The Harness panel consumes generated client-contract DTOs for profiles,
evaluations, decisions, per-bot state and the resolved profile. Request and
response field types are generated from `crates/eggui-core` rather than
maintained separately in the web API layer.

The canary is an independent observation rather than a replay of the shadow
gate: it runs its own deterministic fixture and compares a bounded production
health sample across the canary window and an equal-length baseline window.
The panel shows the sample size, the observed and baseline rates, the decision
and the reason a window could not be measured. A window that cannot be
measured is `unmeasured`, never a pass and never a revert. A failed
settlement is retried and, past the deadline, resolves to the previous profile
or the default; the resolver fails closed rather than leaving an unverified
overlay active.

## Dream memory proposals (M013)

The dream is told to reconcile memory, and a wake is told to store a durable
fact it learned. Memory M021 resolves exactly one write path per run: under an
autonomous bot the main agent and every persistent agent in its tree get
`memory_remember` and write active memory in their own folder with a verbatim
quote and provenance; under a non-autonomous bot the main agent gets
`memory_propose` and a persistent agent gets `memory_remember` in quarantine.
An ephemeral agent gets neither. The tool description, wake brief and result
all name the resolved path and outcome, and the owner can inspect, edit, revert
or delete an active row. Schema 36 adds `memory_proposals`; the store, the
quote rules and the owner routes are documented in
[memory](memory.md#memory-proposals-bots-m013).

`memory_propose` takes `action` (`supersede|merge|promote`), `target_id` for the
two replacing actions, `title`, `content`, `kind`, a verbatim `quote` and a
`rationale`. The handler resolves the quote against the run's own branch with the
extraction rule, refuses a brief or tainted-assistant quote, checks the target is
an active memory in this bot's hidden folder, flags a protected target and
creates a pending row. The result says nothing was written and never claims the
memory changed.

The owner reviews the queue in the bot's Memory panel: the candidate, the target
it would replace, the quote with its evidence role, the rationale, a protected
badge and Apply/Reject. Applying a protected target asks first. A resolved
proposal stays visible under its status filter. Deleting a memory nulls the
target and the next five-minute pass marks the proposal `expired`, so the queue
never offers an apply that cannot succeed.

## Continuity durability and wake recall (M012)

Schema 35 keeps one previous continuity note and counts refused rewrites.

```sql
ALTER TABLE bots ADD COLUMN previous_continuity TEXT;
ALTER TABLE bots ADD COLUMN previous_continuity_at_ms INTEGER;
ALTER TABLE bots ADD COLUMN continuity_refusals INTEGER NOT NULL DEFAULT 0;
```

`set_bot_continuity` is one immediate transaction: it reads the current note,
applies the shrink guard, and otherwise rotates the current note into
`previous_continuity` with the timestamp the row last changed, writes the new
text and increments `continuity_version`. A crash leaves either the old state or
the new one, never a note with a missing previous text.

The guard refuses a replacement when the current note is at least 512 bytes and
the new note is smaller than half of it, unless the tool call passes
`allow_shrink=true`. A refusal changes neither text, increments
`continuity_refusals`, and returns the typed `continuity_shrink_refused` with
`previous_bytes` and `proposed_bytes`. It is a size heuristic, not a semantic
diff: it cannot tell a deliberate prune from a model that forgot its goals, which
is why the escape hatch exists and why the previous note is kept and shown. A
note below the floor may shrink freely — there is little to lose. There is no
restore action yet; copying the previous note back is a normal edit.

A wake retrieves against its own trigger and reason (`<trigger>: <reason>`,
bounded to 500 characters) after the owner's text and before the continuity
excerpt. A wake has no pending owner message, so without this its query fell back
to the bot's name and retrieved nothing specific.

The outcomes section is built from the wakes the bot already stores: up to eight
terminal wakes (`completed`, `failed`, `cancelled`, `skipped`), newest first, one
line each —
`- <local time> · <trigger> · <state> · <productive|idle> · <error code or ok> · <reason> · tools: …`.
Tool labels come from one batch query over `run_events` `tool_activity` events,
deduplicated and capped at three per run; they are server-written display
strings, never model text. A reason is flattened to one line so it cannot forge a
second entry. Open wakes stay in the "Open loops" section and never appear here.
The section is capped at 2 KiB, and the whole composition order is `summary`,
`continuity`, `outcomes`, `tail`, `memory` for both profiles.

The 900 KiB `MAX_CHAT_CONTEXT_BYTES` guard stays for ordinary chats only; a bot
run is composed under 96 KiB and never relies on the guard. Memory `off`,
incognito and the global memory pause omit memory content exactly as they do for
a wake, and another bot's or another project's memory is unreachable because the
composition reads only the bot's hidden folder under the existing scope rules.

## Complete metering ledger (M007)

Schema 30 adds the provenance of every charge and the index the unmetered count
reads.

```sql
ALTER TABLE bot_usage_calls ADD COLUMN usage_source TEXT NOT NULL DEFAULT 'provider'
  CHECK(usage_source IN ('provider','none'));
CREATE INDEX bot_usage_calls_bot_source ON bot_usage_calls(bot_id, day, usage_source);
```

The ledger is complete: **every provider call a live bot run makes writes
exactly one charge**, without exception.

- **Main loop, tool subcalls and coding** already appended a `Usage` event to the
  run's durable log; the dispatch loop charges each event by
  `(run_id, call_index)`, where `call_index` is the event's run sequence.
- **Deep research and the search worker** receive a `BotUsageSink` when the run
  belongs to a bot. Each planner, verifier, repair, assessor and synthesizer call
  appends exactly one `Usage` event through the same append path the dispatch
  loop uses — the next sequence is assigned under the run's append lock, so two
  subcalls can never share a call index — and is then charged from that event.
  The sink is a no-op for a run that is not a bot's, so an ordinary chat is
  unchanged.
- **A cancelled run** charges the calls it actually made and records nothing for
  calls it never started.

`usage_source` is the provenance taxonomy:

| Value | Meaning | Charged |
|---|---|---|
| `provider` | The provider reported at least one token counter | `input_tokens + output_tokens` |
| `none` | The provider reported no usage at all | zero |

A `none` charge is written once per `(run_id, call_index)`, records zero tokens,
and is never upgraded to a token charge by a replay or a later reconciliation.
Tokens are never estimated locally: a call with no reported usage is visible as
an unmetered call, not charged.

The routes expose the count additively: `GET /api/v1/bots/{id}/usage` carries
`unmetered_calls` on each day row and `GET /api/v1/bots` (and a single bot
payload) carries `unmetered_today`. The budget editor states "N calls reported
no usage today" when the count is positive.

Reconciliation extends to provenance: a durable `Usage` event without a charge
row is recovered with the source its counters imply, so a lost `none` charge is
recovered as `none` and a lost provider charge keeps its tokens. A crash between
a subcall's event and its charge loses at most that call, and a restart that
re-runs reconciliation never double-charges.

A patched `temp_budget_extra` always carries an expiry: `PATCH
/api/v1/bots/{id}` sets `temp_budget_until_ms` to the next local midnight for a
positive value and clears both the extra and the expiry for zero.
`POST /temp-increase` keeps the same next-local-midnight rule, so no route can
widen a budget permanently.

## Wake leases and threshold dreaming (M009)

Schema 31 adds the lease to the wake queue.

```sql
ALTER TABLE bot_wakes ADD COLUMN heartbeat_at_ms INTEGER;
ALTER TABLE bot_wakes ADD COLUMN lease_token INTEGER NOT NULL DEFAULT 0
  CHECK(lease_token >= 0);
CREATE INDEX bot_wakes_lease ON bot_wakes(state, heartbeat_at_ms);
```

Wake maintenance runs on the existing scheduler loop, on a second cadence: one
**bot maintenance pass every five minutes** owns lease reclamation (the
watchdog), the compaction check and the dream due check. The six-hourly
maintenance keeps its other duties and no longer owns bot compaction or
dreaming. There is still one loop, one process and no sub-minute timer, and task
work still keeps priority in the start phase.

A dream is due on whichever trigger comes first, all measured against
`last_dream_at_ms`, so a failed dream leaves its trigger true and the next pass
retries:

- the `dream_hour` floor has passed since the last completed dream;
- the installed summary's `updated_at_ms` is newer than the last dream — a
  compaction landed, and the pass that installs the summary makes the dream due
  in the same pass without waiting for the floor;
- twelve wakes completed since the last dream.

The three share a one-hour minimum interval, and a dream still never runs while
another wake is open: it retries on the next pass. An explicit dream upgrades an
open wake's trigger to `dream`.

A claim takes a **lease**. `claim_due_bot_wake` increments `lease_token` and sets
`heartbeat_at_ms`; the dispatch heartbeats every 60 s while the run is alive with
`UPDATE ... WHERE id=? AND lease_token=?`. The lease TTL is five minutes and the
hard maximum runtime is two hours. The watchdog cancels a `running` wake whose
heartbeat is older than the TTL, or whose `started_at_ms` is older than the hard
maximum, through the ordinary cancellation path, and records `state = 'failed'`,
`error_code = 'watchdog'` with a plain-sentence `error_message` that the wake
panel shows.

`finish` is fenced: only the current token can settle a claimed or running wake.
A finish with a stale token changes nothing and is recorded as a stale settle
(`tracing::warn!`) rather than applied; reconciliation uses the same rule. The
one-open-wake index, the wake brief, the context builder and the dream token cap
are unchanged.

Schema 31 is additive: existing wakes read `lease_token = 0`, and the migration
seeds `heartbeat_at_ms` from `started_at_ms` for in-flight rows, so the first
watchdog pass after the upgrade does not treat a live wake as expired. A claimed
row has no start yet; the watchdog falls back to its claim time until the run
starts and records one. The wake payload gains `heartbeat_at_ms` (nullable) so
the panel can show how long a run has been going; `lease_token` stays scheduler
state and is never serialized.

## Wake pacing: tokens first

Schema 32 stops the daily wake count from being the binding constraint and
makes a useless loop fade out instead of dying at a count.

```sql
ALTER TABLE bots ADD COLUMN idle_wake_streak INTEGER NOT NULL DEFAULT 0
  CHECK(idle_wake_streak >= 0);
ALTER TABLE bot_wakes ADD COLUMN productive INTEGER NOT NULL DEFAULT 0
  CHECK(productive IN (0,1));
UPDATE bots SET wake_cap_per_day = 288 WHERE wake_cap_per_day = 48;
```

**Tokens are the cost control.** The wake ceiling is a safety rail: a new bot
starts at **288 wakes a day**, the most a five-minute floor allows in one day,
and the owner can set it to any value in **1..=288** through
`PATCH /api/v1/bots/{id}` with `wake_cap_per_day`. Outside that range the patch
is refused with `invalid_wake_cap` and the fixed sentence "The daily wake
ceiling must be between 1 and 288." Every wake is still charged to the daily
token budget exactly like an owner turn, so the budget — not the count — is
what stops a bot that keeps working.

**No-progress backoff.** The first tool call of a wake that is not
`bot_schedule_wake` marks the wake `productive = 1` before it runs; scheduling
the successor is bookkeeping, not progress. When a wake settles `completed`:

- a productive wake resets `bots.idle_wake_streak` to zero;
- an idle wake increments it by one;
- a failed, cancelled, skipped or interrupted wake leaves it unchanged, and so
  does every dream, so a broken run is never mistaken for a useless one.

`materialize_wake_plan` reads that streak and never schedules the successor
earlier than `now + min(5 min × 2^min(streak, 7), 6 h)`. A streak of zero adds
no delay; streak one is ten minutes, two is twenty, and the delay is capped at
six hours. A longer interval the model asked for is kept, so backoff only ever
pushes an eager schedule out.

**Owner reset.** Starting an owner run in the bot conversation resets the streak
to zero, alongside cancelling a queued wake for that bot. The reset happens
whether or not the run also writes the model binding, so the owner re-engaging
a bot restores its normal cadence immediately.

Schema 32 is additive and backfills only the old default 48. There was no owner
control before this schema, so every 48 was the default; a value a fixture or a
manual edit wrote is kept.

## Bot checks (M011)

A check is a deterministic script the bot owns. It is not a wake and makes no
model call: EggUI runs it in the bot's check workspace VM on an interval and
enqueues one wake when the condition matches. Each check has a language (`sh` or
`python`) and a network mode (`none` or `nat`). Existing checks stay `sh`/`none`;
new checks default to `python`/`nat`, with Python launched as `python3 -I`. The
`none` mode remains available for a check that must not reach the network.

**Storage and workspace.** Schema 33 adds `bot_checks`, `bot_check_runs`,
`bot_check_workspaces` and `coding_workspaces.kind`. One check workspace per bot
is created lazily with `kind='check'`, `conversation_id NULL` and the title
`Checks · <name>`; it is a normal workspace row for the file layout, but the
coding manager lists only `kind='coding'`. The workspace cap counts it, and a
create without a free slot is refused rather than evicting a running coding
workspace.

**Security boundary.** The check VM has only the workspace root/home mounted and
no provider descriptor or credentials. Its network mode is stored per check:
existing checks remain `none`, while new checks default to `nat`; `none` is for a
check that must not reach the network. Even with network access, the VM cannot
reach provider credentials, the host filesystem outside the workspace, or the
server process. The script path is derived from the check id (`checks/<id>.sh` or
`checks/<id>.py`); the model never supplies a path. Output is bounded (2 KiB
stored excerpt, 64 KiB capture) and digested. The script is owner-visible, and
the `bot_check` tool is advertised only in bot runs.

**Runner.** The five-minute bot pass runs at most two due checks. A check is
claimed by advancing `next_run_at_ms` before it starts, so a crash cannot
double-run it. The one-shot VM runs Python checks with `python3 -I` and shell
checks with `/bin/sh -lc`; a wrapper writes the exit code, stdout and stderr to
`/workspace/.eggui-check/`. The helper passes guest exit codes through, so the
host has both the status and the bounded output. A stopped workspace is started
for the run and left to the idle policy.
An explicit "Run now" uses the same single-check path and runs immediately.

**Check image.** A check VM is created from `CHECK_WORKSPACE_IMAGE`
(`docker.io/library/python:3.12-slim`), not from the coding workspace image: the
coding image ships no interpreter, so a Python check in it would exit 127 before
its first line. The two references are separate so a coding image change cannot
take Python away from checks, and the image is pulled on first use.

**Conditions and wakes.** `nonzero` matches a non-zero exit; `changed` matches a
digest different from the last run (the first run counts); `always` is a
heartbeat. A matched check still enqueues one wake through the existing
`notification` trigger with the reason
`Check "<name>" matched: exit <code> · <excerpt> · run <id>`; a quiet run
enqueues nothing. A failed run wakes only on the first consecutive
failure, so a broken script does not storm the owner. The wake coalesces, counts
against the daily ceiling and obeys the idle backoff like any other wake.

**Lifecycle.** A paused or retired bot's checks do not run; an explicit owner
"Run now" still does. Deleting one check removes its row and its script file
from the check workspace. Daily maintenance keeps the newest 200 finished check
runs per check; in-flight runs stay, and program calls cascade with a pruned
run. Deleting the bot deletes its checks, runs, mapping and check workspace.
The check still spends no tokens; the one wake from a matched check is charged
normally.

## Programs

A Python check is a program: one script runs in bounded rounds against a
durable call ledger. A `sh` check keeps the one-shot path unchanged.
`crates/eggui-server/src/bots/checks.rs` dispatches Python checks to
`run_program_check`; the round loop is in
`crates/eggui-server/src/bots/program_run.rs`.

Before each round, the harness writes `.eggui-program/round.json` with
`program_id` (the run id), the round number, the run's fixed start instant
(`now_ms`) and replay results from the ledger. It clears
`.eggui-program/request.json`, then runs `checks/<id>.driver.py` under
`python3 -I`. The driver executes the harness-written
`.eggui-program/eggui_program.py` in its own globals, then the owner's script in
fresh globals exposing exactly `tool`, `now`, `log` and `result`
(`crates/eggui-server/src/bots/program.rs`).

Exit status 78 with a `kind: "call"` request runs that tool. A
`kind: "result"` request is terminal. A normal exit with no request behaves
like an M027 script: the check's condition still decides matched versus quiet.
A failed tool call is replayed to the script as
`{"error": "<code>"}` and does not end the run.

Migration 0063 adds the append-only `bot_program_calls` ledger with unique
`(run_id, seq)` rows
(`crates/eggui-store/migrations/0063_bot_program_calls.sql`). A row is recorded
before its call executes and settled once as `completed`, `failed` or `unknown`;
it stores the canonical-arguments digest and a bounded result excerpt. Version 1
is read-only: `fetch` takes one URL and `memory_search` returns at most eight
results. Any other tool name is refused, recorded as a failed row, and ends the
run with `program_tool_not_allowed`.

The caps are 8 rounds, 16 calls in the ledger, 300 seconds total, 60 seconds
per round, 64 KiB per tool result and 8 KiB per ledger excerpt. Each requested
call consumes one round, so a program that always asks for more work completes
at most seven calls before the round cap stops it.

`result(payload)` is a quiet run unless the payload has `outcome="wake"`.
That outcome enqueues exactly one `notification` wake naming the program and
call count, bounded at 2,000 characters. A program spends no tokens and makes no
model call.

On startup, a pending row is marked `unknown` and its run fails with
`program_interrupted`; the call is not retried and no wake is enqueued
(`crates/eggui-server/src/bots/program_run.rs`). Program failures are
`program_round_limit`, `program_call_limit`, `program_budget_exhausted`,
`program_round_timeout`, `program_request_invalid`, `program_request_missing`,
`program_call_out_of_order`, `program_call_sequence_invalid`,
`program_tool_not_allowed`, `program_tool_arguments_invalid`,
`program_result_outcome_invalid`, `program_request_kind_invalid`,
`program_ledger_unavailable`, `program_setup_failed`, `program_script_invalid`
and `program_interrupted`. The errors `program_fetch_failed`,
`program_fetch_unavailable`, `program_memory_search_failed` and
`program_call_timeout` are record-only tool errors: they settle a row but do not
end the run.

Version 1 deliberately excludes write, destructive, external-communication and
approval-sensitive tools, VM-to-host RPC, parallel calls, retries of interrupted
calls, and any program editor or new UI. See
`crates/eggui-server/src/bots/program.rs`,
`crates/eggui-server/src/bots/program_run.rs` and
`crates/eggui-server/src/bots/checks.rs`.

## Corrective line (M007–M010, closed)

The shipped line (M001–M004) had four known gaps; the corrective line closed each
of them, and the milestone sections above describe the implemented design. Each
item below names its closure record.

**M007 — complete ledger** (closed; see the [M007 closure
record](../plans/closure/bots/007-status.md)). Implemented (see "Complete metering
ledger"): every provider call made on a bot's behalf appends its Usage event to
the bot run's log, so deep-research planners/verifiers/synthesizers and
search-worker aspects are charged by the same `(run_id, call_index)` key as the
main loop. A call whose provider reports no usage is recorded with
`usage_source = 'none'`, charges zero, and is counted as unmetered; it is never
estimated. A patched `temp_budget_extra` always sets the next-local-midnight
expiry, so no route can widen a budget permanently. The budget editor and
Settings show the unmetered count.

**M008 — the endless bot chat** (closed; see the [M008 closure
record](../plans/closure/bots/008-status.md)). Implemented (see "The endless bot
chat and the context inspector"): both the autonomous wake and the owner's turn
use the same composed context; the chat profile raises the tail to 80 messages /
64 KiB with a 96 KiB overall budget, while the wake keeps 68 KiB inside its
96 KiB brief. The 900 KiB chat guard remains a backstop that a bot run never
reaches. A read-only Context panel shows the sections, caps, versions and
truncation the next run will use; nothing is stored as a prompt. The bot
conversation is already excluded from Recents and Projects by its hidden folder
link, and the bot surfaces never offer a second conversation.

**M009 — dream cadence and wake leases** (closed; see the [M009 closure
record](../plans/closure/bots/009-status.md)). Implemented (see "Wake leases and
threshold dreaming"): a five-minute bot maintenance pass owns compaction,
dreaming and lease reclamation, replacing the six-hourly hook. A dream is due
after a compaction, after twelve completed wakes, or at the `dream_hour` floor,
with a one-hour minimum interval; it still never runs while another wake is open.
A running wake heartbeats every 60 s and holds a lease token; the TTL is five
minutes, the hard maximum runtime is two hours, and only the current token can
settle the wake, so a long turn survives and a stale owner cannot finish it. The
wake panel shows the running duration and the watchdog sentence.

**M010 — identity and lifecycle** (closed; see the [M010 closure
record](../plans/closure/bots/010-status.md)). Implemented: the bot's model pair
is part of `BotRecord` and `PATCH /api/v1/bots/{id}`, visible and changeable in
Settings; the pair is both-set or both-null, only an existing connection binds,
and a wake still refuses with `no_model` when nothing is bound. A rename
supersedes the previous profile note instead of appending: the old note keeps its
content and gains `status = 'superseded'`, `valid_to_ms` and `superseded_by`, so
exactly one `Bot name` note is live. The generic conversation delete refuses a
bot conversation with `bot_conversation_locked`, so the bot delete route remains
the only path that stops the workspace and removes its files.

## The pet companion (Pets M001)

A bot can have a pet: a small pixel character that floats above the workspace
and follows the bot around. The pet is a companion, not a second assistant —
it says what the bot said, and it takes the owner back to the message.

### What the pet is

- A pet is a sprite sheet: one PNG in the atlas format, with a row per
  animation. Every pet is a sheet, so every pet in the menu is drawn the same
  way.
- The owner chooses a pet per bot, from the list in the pet's own menu. The
  choice is kept beside the rest of the pet's state, in the browser.
- The binding between a bot and its pet is local: the binding, the position and
  the expanded state are kept in the browser, and the server never learns
  which bot has which pet. The art itself is the owner's: it ships with the
  app or it sits in the owner's own data directory.
- The bot's row in the sidebar shows the pet, miniaturised. Clicking it opens
  the pet onto the screen; the row's name still opens the chat.
- A pet is dragged anywhere on the screen, with the pointer or the arrow keys.
  It is clamped to the window, and its place is remembered.
- The pet is hidden from its own menu: a right click on the pet opens a menu
  with one entry, "Hide the pet". The sidebar icon opens it again. The menu
  grows as the pet gains more ways to be set up.

### The shape of a pet

A pet that is a sheet follows the atlas format, version 2. The format is the
one a pet made with ChatGPT arrives in, so a pet can be imported as it was
drawn rather than redrawn.

- The sheet is one PNG of 1536 by 2288 pixels: eight columns of cells, each
  cell 192 by 208 pixels, and eleven rows of them. One row is one animation.
- The rows are the animations, and each row holds its own number of frames:
  idle (six), running right (eight), running left (eight), waving (four),
  jumping (five), failed (eight), waiting (six), running (six) and review
  (six). The last two rows hold the sixteen look directions, in steps of
  22.5 degrees. EggUI keeps those two rows in the format and does not turn
  the head yet.
- The sheet carries no timing, so the pace of each animation is the app's. The
  quiet ones move slowly enough to be a glance; the busy ones move fast
  enough to read as work rather than as a picture that is stuck.
- A cell is drawn as it is: the art keeps the shape the sheet gives it, so a
  bird is not stretched to fill a square that was drawn for something else.
- The state of the pet and the art that shows it are the same thing. A pet
  whose run failed shows the failed row, a pet being dragged runs the way it
  is being pulled, a pet with an answer to hand shows the review row, a pet
  whose bot is working runs, and a pet with something waiting shows the
  waiting row.

### Where a pet comes from

- A pet that ships with the app is installed by a script:
  `node scripts/import-pet.mjs <folder>`, where the folder is the one the pet
  was made in. The script finds the sheet in the folder, checks that it is a
  sheet of the right size, and writes it and a manifest into
  `web/src/lib/pets/assets/`. The app finds the pets there; nothing keeps a
  list of them, so installing one is a matter of dropping its files in.
- The pets that ship are the pigeon, which the app opens with, and the ones
  that came with it: Percy, Inky, Ferris the Crab and Egg. Each is a sheet in
  the atlas format, so every pet in the menu is drawn the same way.
- A pet the owner brings is a sheet the server keeps, under `pets/` in the
  data directory. The owner adds one from the same list: the sheet is read by
  the browser and sent to the server, which checks it is a PNG of the right
  size before it keeps it. A sheet of the wrong size is refused, because it
  would be drawn from the wrong cells. The sheet and its manifest count against
  the account's storage quota: an upload that would exceed it is refused before
  any file is written, and replacing the same pet name counts only the
  difference.
- A pet that the owner brought is served to every browser on the machine, so
  the pet is the same pet in every tab rather than a picture in one of them.
- The two kinds of pet live apart: a pet the owner brought has an id that
  starts with `uploaded-`, so a pet the owner brings with the same name as one
  that ships is still a choice of its own.
- The binding between a bot and its pet is still local to the browser. The
  server holds the sheet, because the owner put it there; it never learns
  which bot has which pet.

### The dock under the pet

- Under the pet sits a small dock of icons, and the dock is only there while
  the owner is near the pet. It is the same box the whole time: the icons sit
  in it, and the composer grows out of it.
- The dock holds two or three buttons: write to the bot, the notifications
  that are waiting, and the window of the bot's chat. The bell only appears
  when something is waiting, and it carries the count.
- The dock touches the pet, so the pointer never crosses a gap on its way
  from the sprite to the buttons. The owner can reach the buttons.
- Clicking away from the pet folds the dock back to its icons and closes the
  window.

### What the pet says

- The pet raises a short bubble over its head when its bot says something new.
  The bubble is cut to one short line, holds for six seconds and fades.
- The first thing a pet sees is its baseline, not news: it does not replay the
  messages it missed while it was hidden.
- Clicking the bubble opens the bot's chat at that message.
- The pet reads `GET /api/v1/conversations/{id}/latest-message`, which returns
  the newest assistant message on the conversation's selected branch. It is one
  message, not the transcript: a bot chat can run for months.
- The wake brief is never spoken by the pet: the brief is a user message, and
  the pet only speaks assistant messages.
- A message the owner was already reading is not a notification. The pet only
  keeps what the bot said while the owner was elsewhere.
- While the bot is working the pet shows three breathing dots over its head
  instead of a bubble, and it holds its talking sprite frame. The pet is the
  glance that says the answer is on its way, so the owner does not have to
  open the chat to find out that the bot is at work.
- The pet reads `GET /api/v1/conversations/{id}/latest-run`: a run that is
  queued or streaming means the bot is working. The layer looks every two
  seconds while a bot is busy and every six seconds otherwise, and sending
  from the pet says so at once rather than at the next look.

### The notifications

- What the pet keeps waits in a stack over its head. The stack is folded
  until the owner clicks it, and the bell is what closes it again.
- Every waiting message is a title and a message: the bot's name, and the
  message cut to one line.
- Clicking a waiting message opens the bot's chat at that message, and the
  message stops waiting.
- Opening the chat window reads the waiting messages away: the owner is
  looking at the conversation, so nothing is waiting any more.

### Where the panels sit

- The pet may sit at the very top of the screen, above the bar of the app. The
  bubble that says over the pet's head moves under the pet when there is no
  room for it above, and the dock moves down to make room for it. How much
  room the bubble needs depends on how much the pet has to say, so the bubble
  is measured rather than guessed.
- The pet is a fixed point that the owner drags anywhere on the screen, so the
  panels around it are placed in code rather than in CSS. The rules are in
  this order: the messages go over the pet and the input box goes under it;
  when the pet is too high for the messages to fit over it, the messages go
  under the pet, above the input box; and when neither side has room for
  everything, the panels go over the pet as one block, the messages first
  and the input box under them.
- Every arrangement keeps all of it on the screen. The window is the size it
  asks for unless the screen says otherwise, and the dock touches the pet, so
  the pointer never crosses a gap on its way to the buttons.

### The window of the bot's chat

- The chat button opens a small window of the bot's own conversation over the
  pet. The owner reads a few turns there and can answer from it.
- The turns are the window and the input box is the dock: the conversation
  floats over the pet and the composer sits under it, so the two read as one
  column with the pet in the middle of them.
- The window has no box: the turns float over the workspace as bubbles that
  are a little see-through. The scrollbar is minimal, and it is brighter
  while the owner scrolls.
- The window shows the newest forty turns and scrolls back through them. It
  keeps the turns it already shows while it asks for the newest ones, so a
  refresh never blanks the conversation.
- The window looks for new turns now and then, and on the moment the pet
  notices that its bot spoke. A refresh that changes nothing changes
  nothing: the window must not ask the server for the same transcript for
  as long as it is open, or the owner could never read it.
- The window follows the conversation while the owner is at the end of it.
  A scroll up is a reading position and is kept: a turn that arrives then
  waits at the end of the conversation, and a small cue over the window says
  how many turns are waiting. A turn that arrives out of sight must never
  look like a turn that never came.
- The window reads `GET /api/v1/conversations/{id}/messages?limit=N`, which
  returns the newest turns of the conversation's selected branch. The server
  leaves the wake briefs out: a brief is context, not a turn, and it is far
  too long to show in a window.
- The window renders the turns with the chat's own markdown renderer, at the
  size of the window, so the bot's answer reads the way it reads in the chat.
- The window shows the same dots at the end of the transcript while the bot
  is working, and they go away when the answer lands.
- A window that cannot fetch the turns says so and offers a retry. It never
  says there is nothing to read: an empty window that looks like a quiet bot
  is a lie, and a server that is an older build has no transcript endpoint
  at all.
- What the owner sends from the window goes into the bot's own conversation,
  so the answer lands where the owner reads it.

### Talking to the bot

- The pet's composer is hidden until the owner asks for it, by clicking the
  write button. Opening the chat window brings the composer back under the
  pet, so the owner can answer without reaching for the chat.
- The send button is an arrow, and it sends what the owner typed. The turn
  appears in the window at once: a question that has not appeared yet reads
  as a broken window.
- The owner's own turn stays in the window until the server has it. A
  refresh in between keeps the turn at the end rather than dropping it, so
  the owner's message never blinks out of the window.
- The bot's explicit model binding wins. A bot with no binding uses the
  connection and model the chat is already using, and refuses to send when
  there is neither.

### Limits stated in the UI

- A pet is local to this device and this owner; there is no shared pet.
- A pet never runs the model: it only reads what its bot already said.
- A pet keeps at most twenty waiting messages. Older ones fall off the stack.

## Limits stated in the UI

- A bot does not run while the EggUI server is stopped.
- The daily budget is a local-day window; cached tokens are recorded but not
  charged.
- The daily wake ceiling defaults to 288 and is settable from 1 to 288. It is a
  safety rail, not the cost control: tokens are. A completed wake that did no
  work backs off exponentially, to at most six hours between wakes.
- A bot's VM follows the coding idle policy and is not kept warm between wakes.
- Bots are local to this device and this owner; there is no shared or remote bot.
- A manual wake is claimed on the next scheduler tick (15 s). A running wake
  heartbeats every minute, is reclaimed if its heartbeat stops for five minutes,
  and is cancelled at two hours at most.
- A dream is due at the `dream_hour` floor, within five minutes of a compaction,
  or after twelve completed wakes, at most once an hour; a queued dream still
  never holds the one-open-wake slot for another trigger.
- The composed context applies to every bot run: an owner turn uses the chat
  profile (80 messages / 64 KiB tail, 96 KiB overall) and a wake uses the wake
  profile (40 messages / 40 KiB tail, 68 KiB inside its 96 KiB brief). The
  900 KiB branch guard is a backstop for ordinary chats only.
- The Context panel shows the composed sections, caps, versions and truncation
  the next owner turn will use. It is read-only and never becomes a message.
- A bot's wake uses its explicit model binding; the owner can change it in
  Settings, and a bot with no binding does not wake.
- A bot conversation can only be deleted with the bot, so the workspace files
  are removed with it.
- A deep-research or search-worker call made inside a bot run is charged to the
  bot's token budget like the main loop; a call whose provider reports no usage
  is counted as unmetered and charges nothing.

The corrective line M007–M010 is closed: it removed the subcall metering gap, the
unbounded owner chat, the six-hour dream lateness and the fixed 30-minute wake
deadline. The server and web halves of all four are in the tree, and the closure
records hold the evidence ([M007](../plans/closure/bots/007-status.md),
[M008](../plans/closure/bots/008-status.md),
[M009](../plans/closure/bots/009-status.md),
[M010](../plans/closure/bots/010-status.md)).

## Context continuity (Bots M015–M017)

- **Effective context, not stored bytes.** Every run records the bytes it
  actually sent in `runs.context_bytes`. `GET /api/v1/conversations/{id}/context`
  returns that number with the applicable cap and a measure: `composed` for a
  bot conversation and `assembled` for every other run. The composer reads the
  server measure; it never derives a budget from stored messages and never blocks
  a send on a heuristic.
- **Background turns are not owner chat.** Wake and dream turns write to a
  deterministic background branch (`<conversation>:background`), created
  idempotently by `INSERT OR IGNORE`. The owner selected branch, branch loaders
  and effective-context accounting never include it. The brief and its answer
  remain reachable in the bot panels; the chat timeline stays owner turns and the
  replies to them.
- **A background failure backs off.** A dream that cannot start (no model, no
  provider connection, no allowance) is never enqueued: it writes no transcript
  message, spends no wake and does not count as a failure. A dream that started
  and failed increments `bots.dream_consecutive_failures` inside the wake
  settlement transaction and waits 5 m, 15 m, 1 h, 6 h. Five consecutive failures
  pause dreaming and write exactly one owner notice; a model-binding change
  resets the episode.
- Schema 55 adds the three dream columns and `runs.context_bytes`. Both are
  additive with defaults, so an existing database behaves as before.

## Visible compaction and metered summaries (Bots M018/M019)

M018 keeps up to eight visible owner/assistant messages in the maintenance
compaction tail, with a 64 KiB budget on visible text. Wake briefs count toward
neither limit; briefs after the summary watermark may remain live, while earlier
briefs close with the prefix. If no visible message is pending, compaction leaves
the current marker and watermark alone until a visible turn exists. This archive
tail is separate from the bot chat profile's 80-message/64 KiB context tail.

M019 may use a model handoff only for an active bot's selected owner branch. It
requires an existing model binding and connection, an unpaused bot budget, and
positive remaining allowance. The prompt contains at most 48 KiB of closed
transcript text and 4 KiB of previous-summary context; the call has no tools,
uses temperature 0 and times out after 20 seconds. A trimmed, non-empty response
must be at most 4,096 bytes and pass the existing summary drift guard. Any gate,
provider, size, empty-output or drift failure leaves the deterministic digest as
the fallback. Reported input/output usage is charged once per bot/branch/watermark
under `work_source='maintenance'`, including on failed calls; absent counters are
recorded as unmetered. Ordinary chats, agent branches and background branches
stay on the deterministic path. See [Bots M018](../plans/implementation/bots/018-visible-archive-boundary-and-admission.md)
and [Bots M019](../plans/implementation/bots/019-metered-model-assisted-summary.md).

## One owner for the summary row (Bots M020/M021)

`conversation_summaries` holds one row per conversation and branch, and that row
now has one owner. The watermark `through_message_id` is the archive boundary:
everything up to it is archived, and only the archiving compaction writer may
create, move or lower it. A non-archiving write may install summary text on a
row no compaction has claimed, and it may never create, move or lower a
watermark; on a claimed row the write is refused and counted, so the
compaction's rolling summary survives an extraction. The third writer, which
moved the watermark without archiving, is gone, and the store enforces the rule
at the write site rather than by convention.

The maintenance pass closes a prefix that a watermark claims but the store never
archived, independently of the tail threshold: the claimed prefix minus the M018
keep-tail is archived, and the boundary moves to the end of the archived prefix.
The repair rewrites neither the summary text nor its version. When the claimed
prefix is the keep-tail itself there is nothing to close, and the boundary is
realigned with the archived prefix instead; a branch that was never compacted
keeps its boundary, because its summary already covers those turns.

See [ADR-0034](../plans/adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md),
[ADR-0035](../plans/adrs/ADR-0035-summary-writer-ownership.md),
[Bots M020](../plans/implementation/bots/020-archive-boundary-ownership-and-repair.md)
and [Bots M021](../plans/implementation/bots/021-summary-writer-ownership.md).

## Wake run envelope (Bots M024)

A bot wake starts with the existing Thorough run profile: up to 60 provider
requests, 50 tool calls, 20 searches and 30 fetches, with the existing
web_search_thorough_deadline_seconds setting (600 seconds by default, clamped
to 300–1,200 seconds). Setting web_search_max_tier to standard keeps wakes on
Standard. The profile only bounds work per run; the bot's daily token budget
remains the cost authority and can stop a wake first. Owner chats in a bot
conversation keep the ordinary chat profile, and deep research remains
exhaustive. See [Bots M024](../plans/implementation/bots/024-surface-run-budgets.md).
