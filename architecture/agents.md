# Agents, groups and work items

A002 introduces a local agent hierarchy and the durable work objects an agent
owns; A003 adds delegation, agent runs, internal messages and non-root wakes.
Schema 40 adds agents, task_groups, task_items and task_events. Schema 41 adds
run attribution, agent_messages, agent_wakes and per-item usage accounting.
Existing bot rows are backfilled as roots. This is an additive projection: the
bot remains the owner-facing root object and keeps its existing conversation,
folder, workspace, wake and budget behavior.

## Hierarchy and lifecycle

An agent is one node in a tree. A main node is a persistent root linked to one
bot; it resolves its conversation and memory folder through that bot. A lead is
persistent and owns a hidden conversation and folder. A subagent has a parent and
may be ephemeral (no folder) or persistent (with a folder). There is no
configured depth limit; the slot budgets bound active descendants.

provisioning, active, paused, blocked, retired, archived and deleted are
persisted states. Only active children consume slots. A child consumes
slot_budget + 1 from its active parent; changes and activation are checked
transactionally against every ancestor. Pausing a non-root agent pauses its
subtree, freeing those slots. Root bot state remains canonical and is projected
into its root agent row.

Every agent has a conversation, but agent conversations are internal: list,
search, Recents and project-picker queries exclude them by the agent/bot link,
not by title. A persistent non-root agent's folder is its memory scope; a group
is not a memory scope. The tree inherits the root bot's coding workspace when
one exists. Agent folders are separate from workspace files, so memory is never
reachable by editing a workspace file.

## Groups and items

A task group belongs to its lead agent and may contain nested groups. It carries
a goal, state, priority, token budget and optional deadline. Work items belong
to groups and carry their goal, acceptance criteria, state, optional assignee,
budget, result and verification status. task_events records state and work
history as append-only events; deleting the owning tree cascades its groups,
items and events. A lead with a live group is not deletable until that group is
archived or reassigned.

## Delegation

Any agent with a free slot may delegate. `delegate_agent` creates the child, its
hidden conversation, an optional folder, the item assignment and the child's
first wake in one transaction, so a retry with the same idempotency key returns
the existing child instead of a duplicate. The child stores its delegation key
and its attenuated tool allowlist.

The harness refuses a cycle, a subtree that would exceed any ancestor's slot
budget, a token budget wider than the parent's remaining allowance, and a tool
set wider than the parent's. A lead or subagent run resolves the AGENT surface;
the root keeps the BOT surface. Every run is attributed through `runs.agent_id`
and `runs.task_item_id`.

## Capabilities and attenuation (A006)

Internet search, fetch and research tools are available to agents by default;
the root's global web-search switch remains authoritative. MCP access is
separate: the owner configures each server and approves each current tool
metadata hash, then grants the root a server or exact tool. A persistent agent
may grant descendants only capabilities within its own effective set. The
harness rechecks that full parent chain, the approved hash, server state, the
global MCP switch and the per-root switch at dispatch; a revocation or metadata
change therefore fails closed without a per-call owner prompt.

`grant_capability`, `revoke_capability` and `request_capability` operate within
that boundary. Requests go to the parent for grant, denial or escalation. Each
grant, denial, expiry, revocation and MCP call is audited without storing MCP
argument values. The MCP server remains responsible for authenticating and
authorizing its account; a tool labelled read-only is not a separate harness
permission.

Agent tool grants are attenuating: they can only remove tools. The memory-write
mode is resolved after the run's final allowlist is applied, so the mode may
name only a write tool that remains available. When the corresponding tool is
absent, the run has no memory-write tool and its instructions must not claim
otherwise. A grant change affects subsequent runs, not a run in flight, and the
handler revalidates scope and lifetime at call time.

## Messages and the question bridge

`agent_messages` carries question, answer, report, request, decision and note
rows between two agents. `ask_parent` inserts a question, parks the child on a
watch channel keyed by the message id and wakes the parent through `bot_wakes`
when the parent is the root and `agent_wakes` otherwise. `answer_agent` resumes
the child exactly once; a second answer is refused, and an unanswered question
expires. A child never calls `ask_question` and never reaches the owner; only
the root uses the owner channel.

`report_parent` validates the structured result, stores `task_items.result_json`,
moves the item to review, appends a completed event and wakes the parent. A
failed run moves the item to failed and wakes the parent with the error.

## Wakes, budgets and deadlines

The root keeps `bot_wakes`. Non-root agents use `agent_wakes`, which allows one
open wake per agent and carries a lease token, heartbeat, attempt count and a
productive flag. The same five-minute pass claims both queues, and a queue never
claims an agent of the other kind.

Per-item usage is recorded in `agent_usage_calls` by (run_id, call_index), so a
replayed run event cannot charge twice. A run that exceeds its item budget fails
the item. A deadline that passes before the run starts fails it with
`deadline_exceeded`; a run that stops heartbeating or exceeds its maximum
runtime is failed by the watchdog. Cancelling or archiving a parent cancels
every queued, claimed and running wake in its subtree and closes open messages;
cancellation is terminal.

## A004 budgets, lifecycle and verification

Schema 42 adds the agent usage ledger, lifecycle events, notes, blackboard
entries, owner-queue projection and verification timestamps. Before a provider
request, the server checks a non-root agent's active item against its item and
agent budget, and checks the root's daily allowance against the combined bot
ledger plus descendant usage from root_agent_usage_rollup. A spent allowance
ends the run with budget_exhausted and sends an internal report to the parent.
Usage events are charged idempotently by run and event sequence.

The root can pause, activate, archive, delete, repurpose, supersede and move
agents across its team. A lead manages only its descendants: pause, activate,
retire (archival lifecycle), reassign an active item, or move under a new parent.
Lifecycle storage methods append the corresponding event with the state change.
Slot allocation and activation are checked transactionally; a move refuses a
cycle or a full destination. Repurpose archives the prior group while retaining
the agent's folder; supersede reassigns the live group and pauses the prior lead.

Leads author notes about candidate agents; the subject cannot read its own
notes, while the author and ancestors can. Delegation context includes the
bounded candidate notes. Blackboard entries are group-scoped and the view is
capped at 4 KiB; every entry is explicitly framed as untrusted agent-authored
evidence, never instructions. Work verification is a separate action: the
assignee cannot verify its own item; acceptance marks it done, and rejection
returns it to queued once before moving it to review. Owner waiver is exposed
only on the owner HTTP surface.

## Cut protocol and owner queue

The root can send an internal request message asking a lead to reduce its live
team. The lead submits a plan; the root approves it or forces selected child
agents through the archive-with-runs lifecycle path, which cancels their runs.
The owner queue at GET /api/v1/owner-queue?root_agent_id= combines root
questions, review and blocked items, pending MCP reviews and pending memory
proposals. It deliberately selects questions sent by the root only; a child's
question stays in agent_messages for its parent. The root Team context section
is bounded to 4 KiB and eight agents, showing state, active group, spend, unread
messages and one owner-queue reason per agent.

## Harness engineer lead (M019)

A bot with memory-harness development enabled owns one standing `Memory
harness` task group, one persistent `Harness engineer` lead and one work item
per experiment. The lead receives a bounded, read-only decision log and cannot
change the root's profile directly; the runtime applies only a passing,
revalidated M018 configuration candidate automatically. The log tool is granted
only to this direct-child lead and the bot's root. The current evaluation uses
a synthetic provider-free held-out ranking fixture, not production failure-log
evidence or a full M017 replay. The group follows the development pause state
and resumes only on a compatible model key. No new scheduler, queue or shared
memory is added.

## Retention

An ephemeral agent is archived after it reports. Its transcript and messages are
pruned after seven days by default (configurable); the result, evidence and
events stay with the item. A persistent agent keeps its transcript until it is
archived or deleted.

## Scope and next milestones

A003 ships delegation, agent runs, messages, wakes, budgets, deadlines,
cancellation and retention. A004 adds notes, the group blackboard, moves and
transplant, the full lifecycle surface and verification. A005 adds memory
content and retrieval for persistent agents. A006 adds attenuated capability
grants and MCP trust. A007 adds the owner console.

## Memory per agent (A005)

The root's existing bot folder remains its memory scope. A persistent lead or
persistent subagent owns a separate folder in project_only mode; a task group
never becomes a memory scope. Ephemeral agents have no folder, memory block or
extraction job. Moving an agent changes only its parent link, so memory travels
with it. Archived, retired and superseded agents keep their memory read-only and
stop receiving new episodes.

Memory stays on the host and outside the shared workspace VM. An agent context
may include only its own persistent folder, in the bounded 8 KiB reference
block, ranked against the current work item, the wake reason and the agent name
rather than read from the most recently updated rows. The block reserves room
for one relevant episode and the highest installed summary node, so a long
specialist store cannot crowd the deterministic tail out. The owner oversight
route is read-only and permits the subject or the root to inspect descendants;
its recency list is not the prompt, and it does not inject descendant memory
into the root's own prompt.

Memory M013 makes that context query-conditioned: `agent_memory_context`
selects the agent's own facts, episodes and summary nodes from the task goal,
acceptance and recent terms instead of the fixed newest-100 bundle, still
within 8 KiB with the awareness slice. The root bot gets its own folder's
summary nodes and a populated `project_summary_version` within 12 KiB and never a
descendant's memory. A persistent child inherits `memory_search` and
`memory_open` automatically only when its parent holds them; an ephemeral child
is stripped; memory-off, incognito and paused gates deny both.
## Agents 003 — Autonomous memory writes (merged migration 0076)

`run_tool_evidence` stores bounded, redacted tool-result evidence on the host only for successful handler results; failures, refusals, disabled calls and cancellations never store evidence. `memory_remember` accepts exactly one of a task `item_id` or an `evidence_id` and is limited to four calls per run. The root task-result evidence path is the only auto-promote tier; tool-result evidence and every non-root write remain quarantined. Memory writes/search/open retain memory-policy, incognito and ephemeral-agent gates.

The wake closing instruction says: when a wake learned a durable fact, call `memory_remember` with a stored result id (`item_id` or `evidence_id`) and the exact quote; otherwise use the proposal-only path. Owner proposal review adds `POST /api/v1/bots/{id}/memory-proposals/bulk-apply` and `.../bulk-reject`, each transactional and capped at 100. The bulk request accepts optional `confirm_protected`; a protected proposal requires an explicit count-bearing owner confirmation, and a stale apply rolls back the whole batch. Reject changes no memory. `BotMemoryProposals.svelte` exposes selection, the protected count and confirmation, errors and expiry state. Proposals never auto-apply; WP5 needs a new ADR.

## Agents 004 — Wake continuity and durable questions (merged migration 0077)

`bot_wakes` supports bounded transient retries (at most four attempts, with 60 s, 5 min, 30 min and 2 h backoff) and retry linkage; the scheduler uses deterministic least-recently-served fairness and a configurable concurrency of 1–8 (default 2), while retaining one open wake per bot. Shared `provider_failure` codes classify provider timeout, rate-limit, unreachable and HTTP 5xx failures as transient; auth, policy, malformed, response-too-large and missing-connection failures remain settled. Retry insertion checks the owner's daily wake cap, so a cap-exhausted bot keeps the failed wake and adds no retry.

Bot-wake questions are durable in `bot_questions`: asking returns without holding a wake slot, one pending set per bot can be answered once, and expired/double answers are refused. An answer queues at most one notification wake for an active bot; the existing `QuestionCard` and sidebar marker show/clear the pending question and accessible errors. When an answer schedules no wake (`wake_scheduled = false`), the card keeps the saved answer and shows an accessible notice that the bot is paused, retired or unavailable.

Compaction ensures extraction covers the replaced span or records an `unextractable` marker and continues fail-open. Each span gets a deterministic, unique level-1 summary node; retries are idempotent and another span is never overwritten. The linked span moves to `done` or `failed` with its extraction job in the same transaction and a bounded sweep retries only failed/unextractable spans. The rolling summary remains bounded and the project summary remains one level-2 node. There is no per-span cold marking or child-agent question bridge; ordinary-chat question behavior remains unchanged.

M020 adds text-only, versioned playbooks to the same per-agent ownership model.
Only an agent's own active playbooks can enter its bounded Procedures context;
there is no sibling or team retrieval. Drafts require a deterministic check
against stored, verified outcomes before retrieval. The current check measures
step coverage in stored task evidence; it does not execute steps or run a
candidate-versus-baseline replay. Superseded and retired versions remain
readable, and promotion creates an explicit proposal rather than copying data.

## Agent run envelope (Bots M024)

A lead or subagent run uses the existing Thorough profile by default: up to 60
provider requests, 50 tool calls, 20 searches and 30 fetches, with the existing
web_search_thorough_deadline_seconds setting. web_search_max_tier = standard
keeps agent runs on Standard. Per-item and root daily token budgets remain the
cost authority and can stop a run before its profile is exhausted; the profile
only bounds work attempted in one run. The root retains the bot-wake envelope.
See [Bots M024](../plans/implementation/bots/024-surface-run-budgets.md).

## Delegated context and result handoff (A012)

A lead or subagent context is assembled by named sections: required identity (512 B),
parent and parent instructions (1 KiB), current item (24 KiB), child instructions (4 KiB),
effective tools/removals/daily budget/memory-write mode (2 KiB), and newest-first open
messages (6 KiB). Required sections total at most 24 KiB. Optional agent memory (4 KiB),
group blackboard (2 KiB), candidate notes (1 KiB) and playbooks (1 KiB) use the remaining
budget in that order. The complete context is at most 32 KiB. Optional cuts name the
section and omitted bytes; an over-cap required section is refused as
`agent_context_too_large`, never silently cut. The refusal happens before a provider call.

`read_task_result` returns only the structured result projection (summary, claims,
artifacts, evidence, open questions, item state and verification state) within 12 KiB.
It is available to agent identities, including the bot-surface root, and permits only the
assignee or an ancestor reading an item in `review`, `done` or `failed` with a stored
result. It does not read a transcript, change verification or mark anything read. A
non-minimal report wake keeps its bounded summary, adds the result counts and item-specific
`read_task_result` direction within 2,000 characters, and then closes the report message as
before.
