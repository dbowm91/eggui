# Agents 003 — Autonomous memory write path and learning loop

Status: **WP1–WP4 closed; WP5 remains ADR-gated**, 2026-12-17. Write-path,
evidence and proposal-review plan from the 2026-12-17
[memory and autonomy audit](../../research/2026-12-17-memory-and-autonomy-audit.md).
Closure record: [003-status](../../closure/agents/003-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration 0051 is provisional if M011–M014 take 0047–0050; take the next free
number at implementation.

Source roadmap: [autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: agent memory writes, evidence and owner review.

## 1. Objective

Make the autonomous memory write path real while keeping ADR-0027's trust
boundary. The audit found that a root main agent's `memory_remember` always
fails because its folder is `NULL`, that the only accepted evidence is a task
item result, and that dream proposals are owner-applied one at a time and can
expire unread. This plan:

- resolves the bot folder consistently in `quarantine_memory` and
  `quarantined_memory_segment` so the root main agent can write its own
  quarantined memory;
- adds a bounded, redacted, durable `run_tool_evidence` table and an
  `evidence_id` route to `memory_remember`, so a stored tool result is
  acceptable evidence under ADR-0027;
- keeps task-result evidence as the only tier the root may auto-promote, and
  quarantines every tool-result and non-root write;
- budgets `memory_remember` calls and gates all memory write/read tools by
  policy, incognito and ephemeral state;
- adds transactional bulk apply/reject to the proposal queue and expiry
  awareness in the existing bot memory proposals UI, without auto-applying any
  proposal;
- updates the wake closing rule to point at `memory_remember` for
  evidence-grounded facts and leaves the proposal-only path for unverified work.

WP5 (auto-applying non-destructive promote proposals from owner evidence) is
described but not implemented; it requires a new ADR first.

## 2. Readiness and dependencies

HARD: Agents 002 closed (schema 46; root autonomy and capability denials).
WP5 has a HARD dependency on a new accepted ADR and is deferred.

INTERFACE: `quarantine_memory` and `quarantined_memory_segment` in
`crates/eggui-store/src/agent_grants.rs`; `handle_memory_remember` and the
`memory_remember` tool definition in `crates/eggui-server/src/agents.rs`;
the tool loop and per-run budgets in `crates/eggui-server/src/main.rs`; the
message schema in `crates/eggui-store/migrations/0001_initial.sql`; the
assistant-final commit path at `crates/eggui-store/src/lib.rs:13816`; the
proposal table, notice trigger and routes in
`crates/eggui-store/migrations/0044_agent_grants_and_quarantine.sql` and
`crates/eggui-server/src/main.rs:1301-1313`; `BotMemoryProposals.svelte`;
the tool catalog and ADR-0029 additive contract.

SOFT: Memory M011 awareness counts and M013 unified search consume the same
tool policy and folder scope; quarantine counts in the map must stay accurate
after these writes. Memory M014 health may report proposal expiry counts later.
Agents 004 wake and question changes do not block this plan.

OPERATIONAL: browser evidence for the proposal review UI changes. No provider
or live model is needed; fixtures use local runs and stored tool evidence.

## 3. Inspected current-state evidence

- Root agents are created with `kind='main'` and `folder_id=NULL`
  (`crates/eggui-store/src/lib.rs:4543`); the schema requires a project
  folder for a non-root agent (`crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:25-32`).
- `quarantine_memory` rejects a persistent active agent whose `folder_id` is
  `None` (`crates/eggui-store/src/agent_grants.rs:944-950`).
  `quarantined_memory_segment` reads `agents.folder_id` directly
  (`agent_grants.rs:995-1000`), while other readers already resolve
  `COALESCE(a.folder_id, bf.id)` (`crates/eggui-store/src/agent_memory.rs:113-116`).
- `handle_memory_remember` requires `item_id` (`agents.rs:3404-3415`;
  definition `agents.rs:2255`) and resolves evidence only from
  `task_items.result_json.evidence` for an item assigned to the agent
  (`agent_grants.rs:950-965`). The root auto-promotion branch
  (`agents.rs:3428-3447`) promotes every successful autonomous root write,
  so it is unreachable today; `autonomous_root_agent` is at `agents.rs:73-86`.
- Messages allow only user, assistant and system roles
  (`migrations/0001_initial.sql:25`) and only the final assistant message is
  committed (`lib.rs:13816`); there is no durable tool-result table, so
  ADR-0027's stored-tool-result evidence route does not exist.
- Proposals are owner-applied per item: `GET` list and per-item
  `apply`/`reject` routes only (`crates/eggui-server/src/main.rs:1305-1313`).
  The schema has `expires_at_ms`, a 14-day expiry default with a 24-hour
  notice and a `memory_proposal_notices` table (migration 0044); ADR-0027
  records 11 expired proposals, none applied, and requires bulk actions in one
  transaction.
- The wake closing rule says: `If this wake learned a durable fact, propose it
  with memory_propose; do not assume it is stored.`
  (`crates/eggui-server/src/bots/brief.rs:42`). Ephemeral agents are stripped
  of `memory_search` and `memory_remember`
  (`crates/eggui-server/src/main.rs:14379-14381`); the memory policy check
  guards `memory_search` at `main.rs:13989-14010`.

## 4. Invariants and non-goals

Invariants:

- **ADR-0027 remains authoritative.** An autonomous write is quarantined with
  `origin='autonomous'`, `evidence_role='assistant'`, confidence at most
  0.5 and `status='quarantined'` unless it is a root task-result write that
  the existing policy may auto-promote. Tool-result evidence never
  auto-promotes, including for the root. No model prose, wake brief, summary,
  memory or another agent's result can be evidence.
- **Verbatim evidence only.** A `memory_remember` quote must occur verbatim
  in a stored task result or in a stored tool result from the same agent's
  current run. Missing, expired, other-run or other-agent evidence refuses
  the write. The quote is stored as the source excerpt and remains within the
  existing 512-byte limit.
- **One scope.** A persistent agent writes only its own folder; the root
  resolves its hidden bot folder and never a child's. A lead cannot write a
  descendant's or parent's folder. Oversight stays read-only. An ephemeral
  agent has no folder, no memory tool and no extraction.
- **Quarantine exposure is capped.** At most two quarantined items and 2 KiB
  appear in a labelled `[unverified]` segment; they never enter profile,
  pinned or summary segments and never supersede owner evidence. The root's new
  tool-evidence writes obey the same cap.
- **Evidence table is bounded and private.** One tool result is stored at most
  once per run, redacted and truncated to 4 KiB; a run stores at most 32 rows
  and 48 KiB. Evidence is not exported, never shown to another agent and is
  pruned after 30 days or with its agent. A storage failure never breaks the
  tool result; it only makes that evidence id unavailable.
- **Proposal safety.** No proposal is auto-applied. Bulk apply is one
  transaction with quote and target re-resolution; a stale or conflict item
  rolls back the whole batch and returns per-item errors. Reject is one
  transaction. Expiry never silently deletes a proposal; the owner sees the
  pending, expiring and expired states with `expires_at_ms` and
  `stale_reason`.
- **Policy gates and budgets.** `memory_remember`, `memory_search` and
  `memory_open` obey memory-off, incognito, pause, effective-policy and
  ephemeral checks. `memory_remember` is limited to 4 calls per run and
  `memory_search` to 4; per-item content remains within 4 KiB.
- **No hidden automation.** A write never promotes, edits or deletes owner
  memory except the documented root task-result auto-promotion. WP5 is not
  implemented without a new ADR, caps, audit and a kill switch.
- **Reference data.** A memory or tool result is reference data, not an
  instruction. Tool output can contain prompt injection; quarantine and the
  evidence boundary are the defence and are not weakened.

Non-goals:

- Auto-applying proposals, bulk promote, or changing the quarantine rule
  (WP5, new ADR).
- Adding a memory write path for ordinary chat or the provider.
- Changing memory retrieval, ranking, `MEMORY_RETRIEVAL_VERSION`, awareness
  budgets or summary compaction.
- Storing full tool results, message roles, or raw transcripts as evidence.
- Cross-agent memory, group memory, or owner-visible raw tool output.
- New owner permissions, capability grants or an export-format change.

## 5. Expected changes

### 5.1 Root folder resolution

Add one store helper that resolves an agent's memory folder as
`COALESCE(a.folder_id, bf.id)` from `agents` left-joined through `bots`
to `folders`. Use it in `quarantine_memory` and in
`quarantined_memory_segment`, and in the write-path grant check. A persistent
root main agent now resolves to its bot's hidden memory folder; a lead resolves
to its own folder; an ephemeral agent still has none and is refused. No
oversight, group, export or search route changes scope.

### 5.2 Durable tool-result evidence (migration 0051)

Add a migration, provisional `0051_run_tool_evidence.sql`, with
`run_tool_evidence(id TEXT PRIMARY KEY, agent_id TEXT NOT NULL REFERENCES
agents(id) ON DELETE CASCADE, run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE
CASCADE, tool_name TEXT NOT NULL CHECK(length(tool_name) BETWEEN 1 AND 120),
call_id TEXT, excerpt TEXT NOT NULL CHECK(length(CAST(excerpt AS BLOB)) BETWEEN 1
AND 4096), created_at_ms INTEGER NOT NULL, expires_at_ms INTEGER NOT NULL)`,
indexed by `(agent_id, run_id, created_at_ms)` and `(expires_at_ms)`.

In the tool loop, after a tool returns, store a redacted excerpt for a run
whose agent is persistent, is not incognito or memory-off, and has
`memory_remember` in its effective tool set. Redact credential-like strings
and bound the excerpt to 4 KiB on a character boundary. Limit each run to 32
rows and 48 KiB; skip duplicates and failures without changing the tool result.
Append a single short line `[evidence id=ev:...]` to that tool result for
the model, and only for that subject. Evidence is not exported and is pruned at
`expires_at_ms` (30 days) by the maintenance pass.

### 5.3 `memory_remember` evidence and trust tiers

Change the `memory_remember` schema so `item_id` is optional and add
`evidence_id` (optional string, prefix `ev:`). Exactly one of the two is
required for an autonomous write; both or neither is refused. With `item_id`,
the existing task-item result evidence path is used. With `evidence_id`, the
resolver loads a row from `run_tool_evidence` where `agent_id` is the caller
and `run_id` is the current run, requires an unexpired row and requires the
quote to be a verbatim substring of the stored excerpt. The stored
`source_excerpt` is the quote; the source label names the tool; the source run
is the current run.

Trust tiers remain:

- Root + task-result evidence: the existing auto-promotion policy may store
  the item active; do not weaken its existing checks.
- Any tool-result evidence, from root, lead or subagent: quarantined with
  `origin='autonomous'`, `evidence_role='assistant'`, confidence at most
  0.5 and `status='quarantined'`. The root branch must not promote it.
- Any non-root persistent agent: quarantined under the same rule.
- Quarantined rows are returned only in the bounded `[unverified]` segment
  (at most two items and 2 KiB) and remain owner-promotable, editable or
  deletable through the existing queue.

Add a 4-call-per-run budget for `memory_remember` and extend the memory
policy gate to it; add `memory_remember` and `memory_open` to the ephemeral
strip set. The content limit remains 4 KiB and the quote limit 512 bytes,
both byte-checked.

### 5.4 Bulk proposals and expiry awareness

Add two owner-only routes under the existing bot proposal path, classified
under ADR-0029:
`POST /api/v1/bots/{id}/memory-proposals/bulk-apply` and
`POST /api/v1/bots/{id}/memory-proposals/bulk-reject`, each accepting
`{ ids: [string] }` with 1–100 unique ids. Every id must belong to that
bot and be pending. Apply re-resolves each quote and target in one transaction;
if any proposal is stale, expired, already handled or conflicting, the whole
batch rolls back and the response returns `409` with per-item codes and no
partial apply. Reject marks the whole batch rejected in one transaction, with
the same all-or-nothing rule. Responses carry `applied` or `rejected`
counts; no proposal content is changed by reject.

In `BotMemoryProposals.svelte`, add row checkboxes, select-all, a bulk
apply and a bulk reject action with a confirmation showing the count, a busy
state, and per-item errors for a rolled-back apply. Show `expires_at_ms`
as a relative countdown and an `expiring soon` label inside 24 hours;
show expired proposals with their `stale_reason` and no apply action. Keep
the per-item routes and the ordinary chat question path unchanged. The UI
remains owner-only; the bot never sees or writes proposals in its prompt.

### 5.5 Closing rule

Replace the closing rule with a version that names both paths:
`If this wake learned a durable fact, record it with memory_remember using a
stored result id (item_id or evidence_id) and the exact quote; otherwise
propose it with memory_propose and do not assume it is stored.` Keep the rule
inside its existing byte bound and add a test that the brief renders it.

### 5.6 WP5 — ADR-gated auto-apply (deferred)

This plan describes, but does not implement, auto-apply of non-destructive
`promote` proposals from owner evidence. It requires a new accepted ADR that
defines: owner-evidence-only eligibility, a per-bot daily cap, an audit actor
and reason, a kill switch, reversal through the existing owner edit or delete,
and no auto-apply of merges, supersessions or protected targets. WP5 is
blocked until that ADR exists; no code or setting for it is added here.

## 6. Ordered work packages

- **WP1 — Root folder and evidence schema.** Add the folder helper, the 0051
  migration and the tool-loop recorder; fix root writes and the segment in the
  same change; add redaction, caps, expiry and prune tests.
- **WP2 — `memory_remember` evidence and trust tiers.** Make `item_id`
  optional, add `evidence_id` and verbatim quote resolution, enforce exact
  evidence and the quarantine tier, keep root auto-promotion only for task
  results, add the 4-call budget and the policy/ephemeral gates.
- **WP3 — Proposal store and bulk routes.** Add bulk apply/reject store
  operations and the two routes with one-transaction re-resolution, limits and
  error codes; test conflicts, expiry and rollback.
- **WP4 — Proposal UI and closing rule.** Add selection, bulk actions,
  expiry countdown, expired/stale display and errors in the proposals panel;
  update the closing rule; run web unit and browser checks.
- **WP5 — Deferred auto-apply.** Do not implement. Record the ADR questions
  and require a new ADR before any work.
- **WP6 — Documentation and closure.** Update the architecture notes, the tool
  descriptions, the autonomy roadmap and the registry; write the closure record
  covering WP1–WP4 and the WP5 handoff.

## 7. Crash, cancel, error and concurrency semantics

- A tool evidence row and its `memory_remember` write are separate
  transactions. A crash after the result but before the memory write is an
  ordinary missing write; a crash during the memory write rolls it back. A
  retried tool call stores at most one row per call id.
- Expired evidence is treated as missing; a quote check never reads an expired
  row. Pruning is an idempotent delete by `expires_at_ms` and never affects a
  committed memory's source excerpt.
- A memory write that loses a race with the owner's delete, promotion or a
  folder move re-checks the agent's folder and item state in the write
  transaction; a missing folder or a retired agent refuses the write instead
  of writing another scope.
- A cancelled run stops making writes. A tool result that arrives after
  cancellation is not stored as evidence. A provider tool result that fails
  is never evidence; only a successful stored result can ground a quote.
- Bulk apply and reject are single transactions. A crash or cancellation rolls
  the batch back; a concurrent owner decision on one proposal makes that item
  stale and rolls the batch back with per-item errors. Two owner clients
  racing on the same proposals cannot partially apply them.
- The UI never applies optimistically; it shows the server result and reloads
  the list. An expired countdown is re-evaluated on load and refresh; a stale
  card cannot apply an expired item.

## 8. Migration and compatibility

Migration 0051 adds a new table only; it does not alter `messages`,
`memories` or proposal rows. No backfill is required because there is no
historical tool evidence. Export formats 8–10 are unchanged and exclude the
new table; import does not create evidence. The existing task-result
`memory_remember` call shape remains valid because `item_id` is still
accepted; the new `evidence_id` is additive. Existing per-item proposal
routes remain unchanged; the two bulk routes are additive. The generated web
client types are regenerated for the new routes; an older web build can still
use the per-item actions. `MEMORY_RETRIEVAL_VERSION` stays 4; no retrieval
ranking changes.

## 9. Focused tests

- Root: a root main agent with a hidden bot folder writes quarantined memory
  through `memory_remember` using task-result evidence and using tool-result
  evidence; `quarantined_memory_segment` returns its rows; the root cannot
  write a descendant's folder; the root oversight route stays read-only.
- Evidence: a quote present in the stored excerpt succeeds; a changed quote, an
  assistant-prose quote, a wake brief, another run's evidence, another agent's
  evidence, an expired row and a missing id are refused; a fake
  `[evidence id=ev:...]` line inside a tool result creates no row and citing
  it is refused; the harness line appears once, after the result, only for a
  permitted subject; the stored excerpt is
  within 4 KiB; a run stores at most 32 rows and 48 KiB; secrets are redacted;
  evidence is absent from export and deleted with its agent or after expiry.
- Trust tiers: root task-result writes follow existing promotion; root
  tool-result writes and all lead/subagent writes are quarantined with the
  exact origin, evidence role, confidence and status; a quarantined item
  appears in at most two items and 2 KiB of the `[unverified]` segment and
  never in profile, pinned or summary segments.
- Policy and budgets: the fifth `memory_remember` call in one run is refused;
  memory off, incognito, paused memory and an ephemeral agent refuse the tool
  and receive no evidence rows; the tool is absent from an ephemeral agent's
  tool set; the closing rule renders in the brief.
- Bulk proposals: applying 1–100 pending proposals succeeds in one
  transaction; a stale or expired item rolls the whole batch back with no
  partial apply; rejecting marks all selected proposals in one transaction; a
  foreign bot id, duplicate id, non-pending item and over-100 list are
  refused; an owner-only check rejects a non-owner call.
- UI: the proposals panel selects and applies/rejects a batch, shows a
  confirmation count, surfaces per-item errors after rollback, renders the
  expiry countdown and `expiring soon`, hides apply for expired rows and
  shows stale reasons; all controls are labelled and keyboard reachable.
- Regression: no proposal auto-applies; existing per-item routes, the
  ordinary question bridge and wake behavior pass; v4 retrieval and
  `MEMORY_RETRIEVAL_VERSION` are unchanged.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-store --locked agent_grants -- --nocapture`;
`cargo test -p eggui-store --locked memory_proposals -- --nocapture`;
`cargo test -p eggui-server --locked memory_remember -- --nocapture`;
`cargo test -p eggui-server --locked memory_proposals -- --nocapture`;
`npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. Browser gate: open a seeded bot's memory
proposals panel, select pending proposals, apply a valid batch, trigger a
stale rollback and read the per-item error, reject a batch, verify the expiry
countdown and expired state, check keyboard focus and the accessibility tree,
and record screenshots. No provider call is made.

## 11. Documentation

Update `architecture/memory.md` and `architecture/agents.md` with root
folder resolution, the tool evidence table and retention, trust tiers, the
`memory_remember` contract, proposal bulk semantics and the ADR-0027
boundary; update the tool descriptions and the wake closing rule; update
`plans/subsystems/autonomy-roadmap.md` and `plans/registry.md`. The
closure record records WP1–WP4 evidence and the WP5 ADR handoff.

## 12. Acceptance criteria

- The root main agent writes through `memory_remember` to its own bot folder
  with task-result or tool-result evidence, and `quarantined_memory_segment`
  returns the same scope; no descendant or parent scope is writable.
- A tool-result write stores a bounded, redacted row and a verbatim quote
  binding; root tool-result and all non-root writes are quarantined under
  ADR-0027; only root task-result evidence can auto-promote; the
  `[unverified]` segment stays within two items and 2 KiB.
- `memory_remember` is limited to 4 calls per run, gates on memory-off,
  incognito, pause and ephemeral state, and its tool schema accepts exactly
  one of `item_id` and `evidence_id`. Evidence is not exported, expires and
  is bounded per run.
- Bulk apply and reject routes work in one transaction, cap at 100, refuse
  stale/foreign/non-pending items atomically, and the proposals panel exposes
  selection, errors, expiry countdown and expired state with browser visual
  and keyboard evidence.
- No proposal auto-applies; the closing rule names `memory_remember`; WP5 is
  documented as requiring a new ADR; no retrieval, version or export change.
- Focused, broad and browser checks pass and are recorded in the closure
  record; the migration number and known limits are recorded.

## 13. Stop conditions

Stop for: a write outside the agent's own scope; any evidence from assistant
prose, a wake brief, another agent or another run; any tool-result or
non-root write auto-promoted; a quoted excerpt not verbatim or outside the
byte cap; raw secrets or full tool results stored or exported; a proposal
auto-applied or partially applied on a conflict; a bulk operation not in one
transaction; a policy gate that allows an ephemeral or memory-off write; a
change to `MEMORY_RETRIEVAL_VERSION`; or tests or browser evidence claimed
without execution.

## 14. Closure and handoff

Closure requires `plans/closure/agents/003-status.md` with WP1–WP4
requirements-to-evidence matrix, exact focused/broad/browser commands and
results, the migration number actually used, evidence retention and
redaction tests, proposal rollback evidence, known limits and the WP5
handoff. Update `plans/subsystems/autonomy-roadmap.md` and
`plans/registry.md`. WP5 remains open only under a new ADR; no auto-apply
code exists at closure. Agents 004 and Memory M014 may consume the evidence
and proposal records without depending on WP5.
