# Agents 004 — Long-horizon continuity and wake resilience

Status: **closed** (evidence recorded 2026-12-17). M013's unified indexing,
subject-scoped awareness and query-conditioned agent context make
per-span summaries and root summaries retrievable. Closure record:
[004-status](../../closure/agents/004-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0052 is provisional if M011–M014 and Agents 003 take 0047–0051; take
the next free number at implementation.

Source roadmap: [autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable ADRs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: long-horizon continuity, wake reliability and owner questions.

## 1. Objective

Keep an autonomous bot or agent able to continue after a transient failure and
after many compactions, without holding a shared wake slot while it waits for
the owner. The audit found that a failed wake ends the chain with no retry,
that `ask_question` blocks a wake and one of two global slots for 30 minutes,
that the scheduler has no fairness ordering, that compaction overwrites one
conversation summary node and does not ensure extraction for the span it
replaces. This plan adds:

- bounded retry with backoff for transient wake failures, preserving the
  one-open-wake, pause, retire and budget rules;
- deterministic fair scheduling and a configurable wake concurrency (default
  two, range one to eight);
- durable, non-blocking bot questions with owner answer, expiry,
  double-answer refusal and a notification wake;
- one durable level-1 summary node per compaction span with unique ids and no
  overwrite, a fail-open extraction-before-compaction marker and a retry path;
- additive wake observability and the existing question UI, with browser
  evidence.

No memory ranking, retrieval version, dense channel or auto-apply change is in
this plan.

## 2. Readiness and dependencies

HARD: Memory M013 closed (unified index for episodes and summary nodes,
subject-scoped awareness, query-conditioned agent context and the tool
contract). Agents 004's summaries and root context must be retrievable through
M013 before the replay can measure them.

INTERFACE: `bot_wakes` and the wake functions in
`crates/eggui-store/migrations/0028_bot_wakes.sql`,
`crates/eggui-store/src/lib.rs` and `crates/eggui-server/src/bots/wakes.rs`;
the `ask_question` handler and in-memory `QuestionRegistry` in
`crates/eggui-server/src/main.rs`; the conversation questions routes and
`QuestionCard.svelte`; `compact_bot` in `crates/eggui-server/src/bots/compaction.rs`;
`apply_conversation_summary` and the summary-node upserts in
`crates/eggui-store/src/agent_memory.rs`; the `memory_jobs` extraction queue
and worker in `crates/eggui-store/src/lib.rs`; the bot brief in
`crates/eggui-server/src/bots/brief.rs`; the additive ADR-0029 contract.

SOFT: Agents 003 updates the closing rule and root tool evidence; it is not a
hard dependency for retry, questions or summaries. Memory M011's awareness map
and M014's cold tier/hide summaries can consume the new per-span nodes later.
Memory M015 replays months of compactions and wakes against this plan.

OPERATIONAL: browser evidence for the durable bot question card and answer
flow. No provider call is required; tests use fixture runs and stored wakes.

## 3. Inspected current-state evidence

- `bot_wakes` has `attempts INTEGER NOT NULL DEFAULT 0`, `run_id`,
  `error_code` and `error_message`, but no retry linkage or retry schedule
  (`crates/eggui-store/migrations/0028_bot_wakes.sql:26-46`). The one-open
  partial unique index is at `0028_bot_wakes.sql:45-46`.
- `finish_for_run` maps a failed run to a failed wake and commits it; there
  is no retry or backoff path (`crates/eggui-server/src/bots/wakes.rs:125-190`).
  The scheduler claims a due wake up to the global cap of two
  (`wakes.rs:478-495`); `MAX_CONCURRENT_WAKES = 2` is a constant at
  `wakes.rs:28`. There is no per-bot fairness ordering or concurrency setting.
- `ask_question` has a 30-minute wait (`QUESTION_WAIT_TIMEOUT`, 
  `crates/eggui-server/src/main.rs:10377`), waits on the in-memory
  `QuestionRegistry` in the handler (`main.rs:10392-10480`), and is
  rejected only for scheduled task runs. A bot wake can call it; while waiting,
  it occupies a run and one of the two wake slots. Questions are in memory only;
  `GET /api/v1/questions/{id}` and
  `GET /api/v1/conversations/{id}/questions` read the registry
  (`main.rs:16495-16566`).
- Compaction thresholds are 200 messages and 96 KiB
  (`crates/eggui-server/src/bots/compaction.rs:13-22`); `compact_bot`
  computes the bounded digest and installs the summary (`compaction.rs:60-115`)
  without checking whether extraction covers the pending span.
- `upsert_conversation_node` uses one deterministic id
  `summary:conversation:{agent}:{conversation}:{branch}` and updates it in
  place with an increasing version; `upsert_project_node` uses one id per
  folder (`crates/eggui-store/src/agent_memory.rs:299-350`). M013 indexes
  these nodes, but an overwritten node cannot preserve the earlier span.
- `memory_jobs` stores extraction jobs by conversation, branch and
  `through_message_id`, with coalescing and idempotency
  (`crates/eggui-store/src/lib.rs:8373-8450`). No table records the span a
  compaction replaced or whether extraction covered it.
- The existing `QuestionCard.svelte` renders a `QuestionSet` and posts answers
  to `/api/v1/questions/{id}/answer`; sidebar pending markers read the
  conversation questions route. The UI can display durable bot questions if the
  routes return the same shape.

## 4. Invariants and non-goals

Invariants:

- **One open wake per bot.** The partial unique index stays authoritative. A
  retry is a new queued wake with a `retry_of` link when no open wake exists;
  if an open wake already exists, no second open row is created. The existing
  successor parking on the bot row is used when a wake is running.
- **Retries are bounded and transient only.** At most four retries per wake
  chain, with backoff 60 seconds, 5 minutes, 30 minutes and 2 hours. Retry only
  a transient provider/transport/timeout/rate-limit/service failure. Never
  retry a cancelled, paused, retired, budget-paused, no-model, auth, policy or
  invalid-request failure. A bot that is inactive, paused or over budget at
  schedule or claim time is not retried. Dream wakes follow the same rule.
- **Fair scheduling.** When more wakes are due than slots, the oldest-served
  bot (or a never-served bot) is claimed first; ties break by scheduled time,
  creation time and id. No bot may be starved by another bot's retries. The
  global concurrency cap is configurable from 1 to 8, default 2; one bot still
  has at most one open wake. Claiming remains lease-fenced and atomic.
- **Non-blocking owner questions.** A bot wake's `ask_question` stores a
  durable pending question set and returns immediately; it never sleeps, never
  holds a wake slot and never times out in memory. The owner answer is stored
  atomically, wakes the bot at most once with a notification trigger and
  refuses a second answer. An expired question cannot be answered. A scheduled
  task run still cannot ask. An ordinary chat's blocking question flow is
  unchanged. A bot has at most one pending question set and at most five
  questions per set.
- **The answer wake is bounded.** Its reason is bounded to the existing
  2,000-byte wake reason limit, carries the question id and the owner's
  answer summary, and never includes another bot's content. If the bot is
  paused, retired, archived or cannot accept a wake, the answer is stored but
  no wake is scheduled. The enqueue path uses the existing trigger coalescing
  and successor parking, so one open wake is never violated.
- **Extraction before compaction.** Before a rolling summary advances over a
  span, the store ensures a `memory_jobs` extraction job covers the span's
  `through_message_id`. If no job exists it enqueues one. Compaction does not
  wait for model extraction; the job remains durable for the worker. If the
  job cannot be enqueued, the span is recorded with an explicit
  `unextractable` marker and compaction continues fail-open. A marker is
  never silently reported as extracted.
- **Per-span summaries are durable.** A compaction inserts a new level-1
  summary node with a deterministic id that includes the span's through
  message; a retry of the same span is idempotent and never overwrites a
  different span. Existing nodes are never rewritten. The rolling conversation
  summary stays within 4 KiB and the drift guard remains in force; a rejected
  rolling update writes no span node and advances no watermark. The project
  summary remains a single level-2 node derived from the latest span; project
  summary must stay within 4 KiB.
- **Scope, privacy and reference data.** A summary node belongs to the agent
  and folder that wrote it; a parent, sibling or descendant cannot read it
  except through the existing root oversight route. A bot question and answer
  are visible only to the owner and that bot; they are local coordination
  data, never exported, never memory evidence and never another bot's context.
  Stored question or summary text is reference data, not instructions.
- **Version and compatibility.** `MEMORY_RETRIEVAL_VERSION` stays 4; M012's
  v5 setting remains default-off; no embedding, model call in scheduling or
  new HTTP route is added. Existing wake, question and chat behavior outside
  the changed paths remain. Question and wake DTO changes are additive.
- **Fail-open.** A retry scheduling failure leaves the failed wake settled and
  logs without crashing; a question lookup or answer failure reports an error
  without losing the stored answer; a summary-node or extraction-marker failure
  must not break the chat or the compaction job.

Non-goals:

- Changing the rolling 4 KiB summary, its 200-message/96 KiB thresholds or its
  drift guard; deleting or rewriting raw messages.
- Infinite retries, retrying non-transient failures, or bypassing pause,
  retire, budget or no-model rules.
- A new owner question UI component or a new HTTP route; existing routes and
  `QuestionCard.svelte` are reused. A new owner queue page is out of scope.
- Auto-answering questions, answering on the bot's behalf, or exposing a
  question to a child agent.
- Per-span summary cold marking, retention deletion or summarization by a
  model (M014 and M013 own cold and retrieval).
- Changes to memory write evidence, proposal auto-apply or tool grants
  (Agents 003 WP5 and a new ADR own those).

## 5. Expected changes

### 5.1 Wake retry schema and behavior (migration 0052)

Add a migration, provisional `0052_wake_continuity.sql`, that adds
`retry_of TEXT REFERENCES bot_wakes(id) ON DELETE SET NULL` and
`attempt INTEGER NOT NULL DEFAULT 0 CHECK(attempt BETWEEN 0 AND 4)` to
`bot_wakes`, plus an index on `(bot_id, created_at_ms)` for fairness.
Add a `bot_wake_concurrency` setting to `app_settings`, default `2`, with
a store getter and setter constrained to 1–8.

After a wake settles failed, call the retry helper in the same wake-settlement
flow. It classifies the failure through one shared predicate; for a transient
failure, an active bot, no existing open wake and `attempt < 4`, it inserts a
queued wake with the original trigger, `retry_of` = the failed wake id,
`attempt` = failed attempt + 1, and a bounded reason starting with the
attempt number and the transient code, preserving the original reason within
the 2,000-byte limit. Backoff is 60 s, 5 min, 30 min and 2 h for attempts
1–4. A retry is not created for a non-transient code, an inactive or paused
bot, an exhausted budget, a missing model or an already open wake; the failed
wake's outcome is still recorded. The start/claim path re-checks the bot state
and budget so a queued retry cannot bypass them.

### 5.2 Fair scheduling and configurable concurrency

Replace the scheduler's constant-only claim with a setting read at the start
of each tick; the default remains 2 and the allowed range is 1–8. The claim
query orders due wakes by the bot's last wake time (never-served bots first,
then least recently served), then `scheduled_for_ms`, `created_at_ms` and
id, and claims up to the free slot count in one transaction. It retains the
lease token and partial-index protections. A retry wake is a normal queued
wake for ordering, so a bot cannot crowd out another bot with retries. The
wake list DTO exposes `retry_of` and `attempt` additively; the wake outcome
label includes the attempt only when it is greater than zero.

### 5.3 Durable non-blocking bot questions

Add `bot_questions(id TEXT PRIMARY KEY, bot_id TEXT NOT NULL REFERENCES
bots(id) ON DELETE CASCADE, conversation_id TEXT, run_id TEXT, wake_id TEXT,
questions_json TEXT NOT NULL, answers_json TEXT, status TEXT NOT NULL
CHECK(status IN ('pending','answered','expired','cancelled')), created_at_ms
INTEGER NOT NULL, expires_at_ms INTEGER NOT NULL, answered_at_ms INTEGER)`
with indexes on `(bot_id, status, created_at_ms)` and
`(conversation_id, status)`. The stored question set uses the existing
`QuestionSet`/question shape and at most five questions; both JSON columns
are byte-bounded.

In `handle_ask_question`, after the scheduled-task refusal, detect a bot wake
with the existing `bot_wake_for_run` lookup. For an ordinary chat run, keep
the current in-memory blocking path unchanged. For a bot wake, validate the
questions, create at most one pending set for that bot (with a 7-day expiry)
and return immediately with `pending`, the question id and a sentence that
the owner will be notified and an answer will arrive as a notification wake;
the run may finish and free its slot. If a pending set already exists, do not
create another; return the existing id and `pending`. If memory is off or
the bot is not active, refuse as the policy requires. The tool result is not
a memory write and creates no evidence.

Owner routes reuse the existing paths and shape: `GET
/api/v1/questions/{id}` returns an in-memory registry question or a pending
durable bot question; `GET /api/v1/conversations/{id}/questions` merges
pending registry and durable questions; `POST /api/v1/questions/{id}/answer`
validates the answers, transitions the durable row from pending to answered in
one transaction, refuses a second answer with `409 question_not_pending`,
refuses an expired row with `409 question_expired` and returns the existing
`{ answered: true }` shape plus an optional `wake_scheduled` boolean. The
existing `QuestionCard.svelte` and sidebar pending marker need no new
component.

On a successful answer, enqueue a wake with the `notification` trigger and a
bounded reason through the existing `enqueue_bot_wake` path (which merges
into a queued wake or parks a successor for a running wake). The reason
contains the question id, a bounded summary of the question and answer and
never exceeds 2,000 bytes. If the bot is inactive, paused or retired, or the
enqueue fails, the answer stays stored and the response says
`wake_scheduled: false`; the owner can see that no wake was scheduled. A
pending question that expires is lazily marked expired on read or answer; an
expired row is not listed as pending and cannot be answered. Answered and
expired rows are retained for 30 days and pruned in a bounded maintenance
pass; pending rows are never pruned. Questions are local and not exported.

### 5.4 Per-span summary nodes and extraction markers

Add `memory_compaction_spans(id TEXT PRIMARY KEY, agent_id TEXT NOT NULL
REFERENCES agents(id) ON DELETE CASCADE, conversation_id TEXT NOT NULL,
branch_id TEXT NOT NULL, through_message_id TEXT NOT NULL, message_count
INTEGER NOT NULL, summary_node_id TEXT, extraction_job_id TEXT,
extraction_state TEXT NOT NULL CHECK(extraction_state IN
('queued','done','failed','unextractable')), created_at_ms INTEGER NOT NULL,
UNIQUE(agent_id, conversation_id, branch_id, through_message_id))` with an
index on `(agent_id, created_at_ms)`. The table is local coordination data
and is not exported.

In the compaction path, before installing a rolling summary, call a store
helper that checks `memory_jobs` for a job covering the span's
`through_message_id` (queued, running or done). If none covers it, enqueue a
job through the existing idempotent path; if enqueue fails, record
`extraction_state='unextractable'` and continue. After the rolling summary
is accepted, insert one new level-1 `memory_summary_nodes` row with a unique
id containing the through message (for example
`summary:span:{agent}:{conversation}:{branch}:{through}`) and the bounded
summary, then insert the span row with the summary id and extraction state in
the same transaction. A retry of the same span is idempotent via the unique
constraint and never updates an existing node. If the drift guard rejects the
rolling summary, no node or span row is written; the extraction job remains
queued and the next pass retries. The rolling summary stays within 4 KiB and
the drift guard is unchanged.

Add a bounded maintenance sweep that retries `unextractable` or `failed`
spans when the bot now has a model, up to a fixed attempt count, and updates
the marker truthfully. A summary node is never deleted by this sweep.
M013's unified index indexes the new nodes; the project summary node remains
one level-2 row per folder and stays within 4 KiB.

### 5.5 Observability, brief and protocol

Extend the bot wake DTO with optional `retry_of` and `attempt`; include the
attempt in the recent outcomes line only when non-zero, within the existing
outcome byte budget. The wake reason states the retry attempt and transient
code. The question routes return the existing shapes with only the optional
`wake_scheduled` field; the `QuestionCard` displays the existing card and
its answer error states. No new HTTP route, frontend component or export
format is added. Generated client types are regenerated for the additive
fields; `MEMORY_RETRIEVAL_VERSION` stays 4.

## 6. Ordered work packages

- **WP1 — Retry schema and classification.** Add migration 0052 columns and
  setting; implement the transient classifier, backoff, bounded retry insert,
  open-wake check and inactive/budget guard; test all terminal classes.
- **WP2 — Fair claim and concurrency.** Replace the constant claim with the
  setting and deterministic fairness order; add multi-bot starvation tests and
  concurrency range tests; keep lease fencing.
- **WP3 — Durable bot questions.** Add the `bot_questions` table, the bot
  branch in `handle_ask_question`, durable read/answer handling on the existing
  routes, expiry and double-answer refusal, and bounded notification enqueue.
- **WP4 — Questions UI evidence.** Verify the existing `QuestionCard` renders
  and answers durable bot questions, the sidebar pending marker clears after
  answer, the error states are announced and keyboard access works; add
  browser evidence.
- **WP5 — Extraction-before-compaction and spans.** Add the span table, store
  helper, per-span summary node insert, `unextractable` marker, retry sweep
  and tests for unique ids, fail-open behavior and drift-guard rejection.
- **WP6 — Observability, docs and closure.** Add the additive wake fields and
  outcome display, regenerate client types, update architecture, roadmap and
  registry, record the migration number and the closure evidence.

## 7. Crash, cancel, error and concurrency semantics

- **Wake settle and retry.** Settlement is fenced by the lease token; a stale
  settle is ignored and schedules no retry. The failed update and the retry
  insert run in one transaction: a crash either leaves the wake failed with no
  retry (reconciled later) or leaves both the failed wake and its queued retry.
  The one-open index prevents a duplicate retry.
- **Concurrent retries.** Two settlements or a scheduler claim racing with a
  retry insert use the immediate transaction and the open-wake check; only one
  retry row can be inserted. A retry claimed as the bot is paused or retired
  is skipped by the existing claim guard.
- **Questions.** Ask creation is one transaction and the per-bot pending check
  is inside it, so two asks cannot both create pending sets. Answer is one
  transaction: one of two concurrent answers succeeds and the other receives
  `question_not_pending`. Expiry is checked in the same transaction as the
  answer. A crash after storing the answer but before enqueue loses no answer;
  the wake is then absent and the response reports it or a retry of the answer
  is refused as already answered. The owner can see the stored answer and the
  bot's conversation; no duplicate wake is created.
- **Question wake coalescing.** The notification enqueue runs after the
  answer transaction; a failure to enqueue leaves the answer answered with
  `wake_scheduled: false`. If the bot is running, the existing successor
  parking merges the reason into the planned wake; if queued, the existing
  row merges. A cancelled run does not receive a wake; a paused or retired
  bot does not receive a wake.
- **Compaction.** The extraction-job check/enqueue and the rolling update are
  separate store steps: a crash after enqueue before the summary leaves a
  job that will extract the span and no summary advance; the next compaction
  retries. The span node and span row are inserted in the summary transaction;
  a crash rolls both back. A drift-guard rejection writes neither node nor
  span and keeps the job queued. A unique-span conflict on retry is treated
  as success without overwriting the node.
- **Maintenance sweep.** The marker retry is bounded, idempotent and
  transactional per span; a crash leaves the previous marker. A span whose
  messages or agent were deleted is skipped or cascade-removed. No sweep
  deletes a summary node.

## 8. Migration and compatibility

Migration 0052 adds nullable/derived wake columns, a setting, a questions
table, a local span table and indexes; existing wake rows keep
`retry_of = NULL`, `attempt = 0`. Existing `bot_wakes`, question and
compaction rows remain valid. The new `bot_questions` table does not change
the in-memory registry; both are read through the existing routes, and a
question id resolves to one storage. No export format changes: wake retry
columns, questions and spans are local and omitted; summary nodes already
travel in formats 9 and 10. Imported summaries have no spans and remain
searchable through M013. Existing ordinary-chat questions, per-item UI and
per-bot actions are unchanged. Wake DTO additions are optional fields; the
generated web client is regenerated. `MEMORY_RETRIEVAL_VERSION` remains 4
and no retrieval ranking changes.

## 9. Focused tests

- Retry classification: each transient code schedules a retry with the
  expected 60 s/5 min/30 min/2 h delay and attempt; each terminal code
  (cancel, pause, retire, budget, no model, auth, policy, invalid) creates no
  retry; attempt 4 creates no fifth retry; a failed dream wake follows the
  same rules; a wake with an open successor creates no second open row.
- Wake safety: a paused, retired, archived, budget-paused or model-less bot
  is not scheduled a retry; a queued retry is skipped if the bot becomes
  inactive before claim; the retry reason stays within 2,000 bytes and carries
  no raw provider body.
- Fairness: three bots with due wakes and concurrency 2 produce a
  deterministic least-recently-served order over ten ticks; no bot starves;
  ties break by scheduled time, creation time and id; concurrency 1, 2 and 8
  behave as configured; a retry does not jump the order.
- Durable questions: a bot wake ask returns immediately, stores one pending
  set and does not wait; a second ask returns the existing id; an ordinary
  chat question still blocks and is answered through the registry; a
  scheduled task is still refused; memory-off/paused rules refuse.
- Owner answer: one answer transitions pending to answered and enqueues one
  notification wake with a bounded reason; a second answer returns
  `question_not_pending`; an expired answer returns `question_expired`;
  inactive or paused bots answer with `wake_scheduled: false`; an open wake
  receives the answer via the existing successor/merge path; no other bot sees
  the question or answer; no memory or export record is created.
- Questions UI: the question card renders a durable pending bot question,
  submitting answers updates the card and clears the sidebar marker, a
  double-answer and expired state show accessible errors, and keyboard focus
  reaches every control.
- Compaction spans: a compaction enqueues/ensures extraction for the span
  before the rolling update; a missing model records `unextractable` and
  does not block; a second pass is idempotent; two different spans create two
  distinct level-1 nodes; no node is overwritten; the rolling summary stays
  within 4 KiB; a drift-guard rejection writes no span node; the project
  summary stays a single level-2 node; a retried span does not duplicate.
- Retrieval and regression: M013 indexes each new span node and root bot
  context sees the latest project summary; no descendant text crosses scope;
  wake and question DTO changes are additive; existing chat, compaction and
  retrieval tests pass; `MEMORY_RETRIEVAL_VERSION` remains 4.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked bot_wake -- --nocapture`;
`cargo test -p eggui-server --locked bot_wake -- --nocapture`;
`cargo test -p eggui-server --locked ask_question -- --nocapture`;
`cargo test -p eggui-server --locked compaction -- --nocapture`;
`cargo test -p eggui-store --locked agent_memory -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. Browser gate: open a seeded bot chat with a
durable pending question, answer it in the question card, observe the wake
recorded as notification, verify the sidebar marker clears, check the
double-answer and expired errors and the keyboard/accessibility tree, and
record screenshots. No provider call is made.

## 11. Documentation

Update `architecture/agents.md` and `architecture/memory.md` with retry and
backoff, fair scheduling and the concurrency setting, durable questions and
their expiry, retention and notification wake, per-span summary nodes,
extraction markers and the no-overwrite rule; update the wake and question
contract descriptions, the autonomy roadmap and the registry. The closure record
contains the migration number, focused/broad/browser commands and results,
known limits and the handoff to M015.

## 12. Acceptance criteria

- A transient failed wake is retried at most four times with the defined
  backoff and attempt link; non-transient and inactive/budget/model failure
  classes are never retried; one open wake per bot holds.
- The scheduler claims least-recently-served bots deterministically, honours a
  concurrency setting of 1–8 with default 2, and does not starve a bot.
- A bot wake's `ask_question` returns immediately and stores one durable
  pending set; the owner answers through the existing routes/card; a second
  answer is refused, an expired question is refused, an active bot gets one
  bounded notification wake, and an inactive bot gets none while the answer
  is kept.
- A compaction ensures extraction for its span or records an explicit
  `unextractable` marker, writes one unique level-1 summary node per span
  without overwriting, keeps the rolling summary at 4 KiB with the drift
  guard, and never deletes a node.
- Wake DTO fields are additive; no new HTTP route or UI component is added;
  browser evidence covers the durable question card; no export, memory
  evidence or retrieval-version change is made.
- Focused, broad and browser checks pass and are recorded in the closure
  record with the actual migration number and known limits.

## 13. Stop conditions

Stop for: a retry of a cancelled, paused, retired, budget-paused, no-model,
auth or policy failure; an unbounded retry or backoff; a second open wake for
one bot; a fairness order that lets a bot starve; a question that blocks a
wake or a slot; a second pending set for one bot; a double or expired answer
accepted; a question wake for an inactive bot; an answer or question crossing
bot scope or export; a compaction that overwrites a summary node, exceeds
4 KiB, advances without a drift guard or hides an extraction failure; a
retrieval-version, ranking or M004 change; or tests or browser evidence
claimed without execution.

## 14. Closure and handoff

Closure requires `plans/closure/agents/004-status.md` with the 0052 migration
number actually used, requirements-to-evidence matrix, exact focused, broad
and browser commands and results, retry/fairness/question/compaction test
names, screenshots, known limits (no per-span cold marking; no child question
bridge; in-memory ordinary-chat questions remain) and the handoff to M015.
Update `plans/subsystems/autonomy-roadmap.md` and `plans/registry.md`.
M015 can then replay months of compaction and wake history against the
durable spans, retries and answered questions.
