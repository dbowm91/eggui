# Bots M013 — Dream memory proposals

Status: **closed**, 2026-11-16, at schema 36. Capability with a security
boundary, from the 2026-11-16 bot-memory research review. Owns migration `0036`,
which landed after Memory M009's `0034` and Bots M012's `0035`, so all three
numbers stand. Closure record: [013-status](../../closure/bots/013-status.md).

Repository baseline: `32612e3a4f265dcacf8b31542cc20f073a3f990e` (schema 33). At
implementation time the tree must include Memory M009 (server-authored exclusion)
and Bots M012 (schema 35); if either is not closed, this plan stays blocked.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(owner-controlled memory; memory is reference data, never an instruction channel),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots
and dreaming), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md) (the
capability boundary). Process: [planning process](../../003-planning-process.md) §5.

Primary class: capability with a security boundary.

## 1. Objective

Make the dream's memory instruction true without making memory model-writable.

The dream brief tells the model to consolidate duplicate facts and record a
contradiction as a supersession with evidence (`crates/eggui-server/src/bots/brief.rs:27-32`),
but the advertised tool set has no memory write (`crates/eggui-server/src/main.rs:5295-5301`).
Deterministic consolidation only merges near-duplicates at Jaccard `>= 0.85` with
a shared entity, and extraction is asynchronous with assistant-only candidates
from tainted turns rejected. A dream therefore cannot do what it is told.

This plan adds an owner-applied **memory proposal** queue: the dream (or a wake)
can propose a supersession, a merge or a promotion with a verbatim quote, and the
owner applies or rejects it. The model never writes memory; the owner remains the
writer. Applying a proposal inserts a new row and supersedes the target — it never
deletes, edits in place, or changes instructions.

Why the existing tests missed it: dream tests assert the brief text and the
deterministic consolidation, not a memory operation; tool-availability tests
enumerate the bot tools and never expected a memory writer; there was no proposal
concept to test.

## 2. Readiness and dependencies

HARD: Memory M009 (server-authored text is never evidence; the quote path must not
resolve to a brief), Bots M012 (migration 0035, the dream/continuity wording and
the composition order this plan's brief edits follow).

INTERFACE: `apply_memory_candidates`, `create_memory`, `NewMemory` and the
`memories` scope columns (`crates/eggui-store/src/lib.rs`); `quote_is_verbatim`
and `resolve_quote` (`crates/eggui-server/src/memory_worker.rs`); the dream brief
(`bots/brief.rs`); `ToolAvailability` and `run_tool_definitions`
(`crates/eggui-server/src/main.rs`); the memory manager routes and
`BotMemoryPanel.svelte`.

OPERATIONAL: a bot with memory enabled and a model binding; a fixture provider
that emits a `memory_propose` call; a browser gate.

## 3. Inspected current-state evidence

- The dream instructions require consolidation and supersession
  (`crates/eggui-server/src/bots/brief.rs:27-32`). The tool list contains
  `set_bot_continuity` and `bot_check` but no memory write
  (`crates/eggui-server/src/main.rs:5295-5301`).
- `set_bot_continuity` is the only model-writable durable state besides checks; it
  replaces the continuity note only (`crates/eggui-store/src/lib.rs:5009`).
- Deterministic consolidation is retrospective deduplication by token-set
  similarity with a connected-component guard; it never merges by meaning and
  never deletes (`architecture/memory.md`, M008).
- Extraction rejects assistant-only candidates from tainted turns and stores
  clean assistant candidates at `confidence <= 0.6`; they can never supersede a
  non-assistant item (`architecture/memory.md`, M006).
- `memories` already carries `user_edited`, `pinned`, `sensitivity`,
  `evidence_role`, `superseded_by`, `superseded_reason`, validity intervals and
  provenance (`crates/eggui-store/migrations/0009`, `0016`, `0017`).
- The memory manager has owner add/edit/delete/clear routes and a superseded
  filter (`architecture/memory.md` API); there is no pending-review queue.
- `memory_jobs` and `memory_maintenance_jobs` are background-work queues, not
  owner-review queues; reusing them would mix retry semantics with approval
  semantics.

## 4. Invariants and non-goals

Invariants:

- **No model write.** A proposal is never applied by the model, a wake, a dream or
  a background job. Only an owner-authenticated request applies or rejects it.
  There is no auto-apply path in this milestone.
- A proposal must carry a `quote` that is a whitespace-normalized verbatim
  substring of the run's eligible transcript, at least 12 bytes and four tokens,
  and must resolve to a real message. A quote that resolves only to a
  server-authored brief is rejected (Memory M009).
- The target must exist, be `active`, and belong to the bot's hidden folder. A
  proposal can never target another bot, another project, or global memory.
- A protected target — `user_edited`, `pinned`, `sensitivity != 'normal'`, or
  `evidence_role='owner'` — is allowed to be proposed but is flagged
  `requires_owner=1`; applying it requires `confirm_protected=true`.
- Applying inserts a new memory row and supersedes the target with a validity
  end, `superseded_by` and `superseded_reason='contradicted'`. The target row is
  never deleted or rewritten.
- `promote` inserts a new row with no target; the new row's `evidence_role` comes
  from the resolved quote (`owner` or `assistant`), and an assistant-origin
  promotion is stored with `confidence <= 0.6`.
- At most 4 proposals per run, at most 50 pending per bot. A duplicate pending
  proposal (same normalized candidate hash, target and action) coalesces.
- A proposal does not enter the memory block, the continuity note, the summary or
  the brief until the owner applies it. A pending proposal is not evidence.
- A proposal does not wake the owner. The pending count is visible in Settings.
- Scope isolation and fail-open are unchanged. A proposal failure never fails a
  dream or a wake.

Non-goals:

- Auto-apply, a confidence-based auto-merge, or a model "memory admin" role.
- Deleting, editing in place, or merging text without a new row.
- Cross-bot, cross-project or global proposals.
- Changing extraction rules, consolidation thresholds or the memory block.
- A general memory API for ordinary chat (the owner already has the memory
  manager).
- Notifying the owner with a wake per proposal.

## 5. Expected changes

### 5.1 Migration 0036

```sql
CREATE TABLE memory_proposals (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  action TEXT NOT NULL CHECK(action IN ('supersede','merge','promote')),
  target_memory_id TEXT REFERENCES memories(id) ON DELETE SET NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
  content TEXT NOT NULL CHECK(length(content) BETWEEN 1 AND 4096),
  kind TEXT NOT NULL,
  retrieval_keys TEXT NOT NULL DEFAULT '',
  entities_json TEXT NOT NULL DEFAULT '[]',
  importance INTEGER NOT NULL DEFAULT 3 CHECK(importance BETWEEN 1 AND 5),
  confidence REAL NOT NULL DEFAULT 0.6 CHECK(confidence BETWEEN 0 AND 1),
  evidence_quote TEXT NOT NULL,
  evidence_message_id TEXT,
  rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 1000),
  requires_owner INTEGER NOT NULL DEFAULT 0 CHECK(requires_owner IN (0,1)),
  status TEXT NOT NULL DEFAULT 'pending'
    CHECK(status IN ('pending','applied','rejected','expired')),
  content_hash TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  resolved_at_ms INTEGER,
  resolved_by TEXT,
  resolution_note TEXT
);
CREATE INDEX memory_proposals_bot_status ON memory_proposals(bot_id, status, created_at_ms);
CREATE UNIQUE INDEX memory_proposals_pending_dedupe
  ON memory_proposals(bot_id, action, coalesce(target_memory_id,''), content_hash)
  WHERE status='pending';
```

`ON DELETE SET NULL` on the target keeps the proposal auditable when a memory is
removed by the owner; applying such a proposal fails with `target_missing` and the
owner can reject it. The folder FK cascades with the bot's hidden folder.

### 5.2 Store

- `create_memory_proposal(input)` validates scope and dedupe, inserts `pending`,
  and returns the row.
- `list_memory_proposals(bot_id, status, limit)` returns newest first, bounded to
  50.
- `apply_memory_proposal(id, confirm_protected, now)` runs one immediate
  transaction: load the proposal `FOR`-style check (`status='pending'`), verify
  the target is still active and in scope, insert the new memory (origin
  `inferred`, evidence role from the stored quote resolution, confidence bounded),
  mark the target superseded with `superseded_reason='contradicted'`, and set the
  proposal `applied`. It returns the new memory id.
- `reject_memory_proposal(id, note)` sets `rejected`; the memory is unchanged.
- `expire_memory_proposals(bot_id)` marks pending proposals whose target is gone
  or already superseded as `expired`; called from the bot's five-minute pass and
  on demand.
- Cascade: deleting the bot or its folder removes its proposals.

### 5.3 Server and tool

- Extract `quote_is_verbatim` and `resolve_quote` into
  `crates/eggui-server/src/memory_quote.rs` (or make them `pub(crate)` in a shared
  module) with their tests, so the handler and the extraction worker share one
  rule.
- `bots/proposals.rs`: create/list/apply/reject, target validation, protected
  detection, rate limits, dedupe.
- `memory_propose` tool, advertised only in bot runs (`ToolAvailability`,
  `run_tool_definitions`), with `action: supersede|merge|promote`, `target_id`
  (required for supersede/merge), `title`, `content`, `kind`, `quote`,
  `rationale`, optional `retrieval_keys`, `entities`, `importance`. The handler
  loads the run's branch, resolves the quote, validates the target scope, and
  creates the proposal. The result carries the proposal id and status; it never
  claims the memory changed.
- The dream brief replaces "record the contradiction as a supersession" with
  "propose a supersession with `memory_propose` and the exact quote; the owner
  applies it. Do not claim you changed memory." Deterministic consolidation still
  runs after the dream.
- The wake closing rule gains one bounded sentence: "If this wake learned a
  durable fact, propose it with `memory_propose`; do not assume it is stored."
- Routes: `GET /api/v1/bots/{id}/memory-proposals?status=pending|applied|rejected|expired`,
  `POST /api/v1/bots/{id}/memory-proposals/{proposal_id}/apply` with optional
  `{confirm_protected:true}`, `POST .../reject` with optional `{note}`. The
  apply/reject routes require the same owner authentication as the memory
  manager.

### 5.4 Web

- A `BotMemoryProposals.svelte` section inside `BotMemoryPanel` (or a sibling
  panel): pending count, the candidate title/content, the target's title/content,
  the evidence quote with its message prefix, the rationale, a protected badge,
  and Apply/Reject. Apply on a protected target asks for confirmation; a rejected
  or applied proposal remains visible under its filter.
- API client methods in `web/src/lib/api.ts` and state in
  `web/src/lib/bots-state.svelte.ts`; a workspace notification refreshes the list
  after an apply/reject.
- Tests: empty state, pending list, protected confirmation, apply refresh, reject,
  error sentence.

## 6. Ordered work packages

- WP1 — Migration 0036, store types and methods, scope/dedupe/cascade tests.
- WP2 — Shared quote module; the `memory_propose` tool; handler validation, rate
  limits, protected detection; tool-gating tests.
- WP3 — Dream and wake brief wording; a fixture-provider dream test that proposes
  a supersession and asserts the memory is unchanged until apply.
- WP4 — Owner routes and apply/reject semantics; protected confirmation; expiry
  on the maintenance pass.
- WP5 — Web panel and tests.
- WP6 — Docs, roadmap, registry, closure.

## 7. Crash, cancel, error and concurrency semantics

- Apply is one immediate transaction; a concurrent apply/reject resolves once and
  the second call returns `proposal_resolved`.
- A crash before commit leaves the proposal pending and the memory unchanged; a
  crash after commit leaves both the new row and the supersession.
- A target deleted or superseded after the proposal was created makes apply fail
  with `target_missing` or `target_superseded`; the owner can reject or re-propose.
- A proposal whose quote no longer resolves (the branch was edited or the message
  deleted) fails at apply with `quote_unresolved`; the proposal stays pending for
  review.
- Deleting the bot or folder cascades proposals; deleting a single memory sets the
  target null and the proposal expires on the next pass.
- A duplicate proposal coalesces on the partial unique index; the handler returns
  the existing pending id.
- A proposal failure in a dream or wake is a tool error message, not a run
  failure.

## 8. Migration and compatibility

Migration `0036` is additive; the table is empty on upgrade. No existing route or
tool changes shape. The new tool is bot-only, so ordinary chat and older web
builds see nothing new. A bot with no proposals renders no panel section. The
memory manager's existing filters are unchanged; a superseded row from an applied
proposal appears under Superseded with the existing reason label. Export/import:
proposals are local-only derived state and are not added to the portable format in
this milestone; an export/import loses pending proposals, which is recorded as a
known limit.

## 9. Focused tests

- Store: create/list/apply/reject; dedupe coalesces; 50-pending cap; 4-per-run
  cap; cascade on bot and folder delete; target delete sets null and expires;
  apply inserts one row and supersedes the target with a validity end and
  `superseded_by`; reject changes no memory.
- Security: a quote absent from the transcript is refused; a quote from a
  `[bot-wake-brief]` is refused; a target in another bot's folder is refused; a
  protected target is flagged and apply without confirmation is refused; apply
  with confirmation succeeds; a proposal cannot target global memory.
- Tool: advertised only in bot runs; the dream and a wake can call it; ordinary
  chat cannot; the result never claims a memory change; the proposal is not in
  the memory block before apply.
- Brief: the dream brief names `memory_propose` and no longer says to supersede
  directly; the wake rule is bounded.
- Web: pending count, candidate vs target, quote, protected badge, apply/reject,
  empty and error states.
- Export/import: a proposal is not in the portable export; the known limit is
  documented.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate with a fixture provider: a dream proposes a supersession, the
panel shows it, the memory block is unchanged, Apply supersedes the target, the
Superseded filter shows the old row and the new one, Reject leaves both unchanged.
Restart evidence: a pending proposal survives a restart; an applied proposal is
not re-applied.

## 11. Documentation

`architecture/memory.md` gains the proposal queue, the no-auto-apply rule, the
quote/scope/protected rules and the local-only export note. `architecture/bots.md`
gains the dream's proposal path and the wake's promotion path.
`plans/001-terminology-and-domain-model.md` gains **memory proposal**. The bots
roadmap and registry are updated; the closure record records the browser capture,
the apply/reject matrix and the security tests.

## 12. Acceptance criteria

- A dream can propose a supersession, merge or promotion with a verbatim quote;
  the owner sees it and applies or rejects it.
- No model, wake or background job can apply a proposal; there is no auto-apply
  path.
- Applying inserts a new row and supersedes the target; rejecting changes
  nothing; nothing is deleted.
- A brief quote, a cross-scope target or an unprotected confirmation bypass is
  refused; a protected target requires explicit confirmation.
- A pending proposal never enters the memory block or the brief as evidence.
- All gates pass.

## 13. Stop conditions

Stop for: an auto-apply path; a proposal without a resolvable verbatim quote; a
cross-bot, cross-project or global target; a deletion or in-place edit; a
proposal entering the prompt before approval; the tool advertised outside a bot
run; a proposal that changes project instructions; a migration that loses a
memory row.

## 14. Closure and handoff

Closure requires `plans/closure/bots/013-status.md` with a
requirements-to-evidence matrix, exact commands and results, a browser capture of
the proposal panel and the applied supersession, an apply/reject/protected
matrix, a security test for the brief quote and the cross-scope target, migration
evidence, and known risks (proposals are local-only and lost on export; the owner
must review them; the dream can still be wrong about what is worth proposing).
Then update the bots roadmap, the registry and the terminology, and inspect the
memory evaluation plan for the proposal metrics.
