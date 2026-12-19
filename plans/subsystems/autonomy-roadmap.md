# Autonomy Roadmap

Status: **accepted direction**, 2026-11-19, revision 3.
[ADR-0025](../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
through [ADR-0028](../adrs/ADR-0028-portable-export-format-8.md) are accepted.
A001–A008 are implemented and carry their own closure records under `plans/closure/autonomy/`; the autonomy line is implemented end to end. Each closure record states plainly what is proven and what is not — A004 now proves the full model-driven verification cycle in a browser and still leaves the cut flow unproven, A005 defers the dense channel behind the M004 gate, A006/A007 note the live and browser gates they did not run, and A008 descopes three acceptance items because schema 44 cannot persist an ownerless subtree or a conversation-level group link; an imported tree is faithful or refused. The 2026-12-17 [memory and autonomy audit](../research/2026-12-17-memory-and-autonomy-audit.md) adds Agents 003 (autonomous memory write path and learning loop; WP1–WP4 closed, WP5 auto-apply remains ADR-gated) and Agents 004 (long-horizon continuity and wake resilience; closed). The 2026-12-18 corrective pass Agents 005 is closed at [005-status](../closure/agents/005-status.md): real provider failures classify and retry within the daily cap, only successful tool results receive evidence, protected bulk proposals require count-bearing confirmation, span markers follow extraction jobs, and a no-wake answer shows the owner an accessible notice. Agents 003 WP5 remains ADR-gated and deferred. The companion Memory M015 months-scale evaluation is closed at [015-status](../closure/memory/015-status.md); M004 remains unauthorized and v5 is not a default flip.

## Final line gates

The whole A001–A008 line was gated together once every milestone had landed, so
the numbers below describe the line as a whole rather than any one milestone. A
closure record's own verification table stays the point-in-time measurement for
that milestone.

| Gate | Result |
|---|---|
| `cargo test -p eggui-store` | **249 passed, 0 failed.** |
| `cargo test -p eggui-server` | **880 passed, 0 failed, 4 ignored.** |
| Web unit suite (Node 22 vitest) | **1,022 passed** across 100 files. |
| `svelte-check` | **0 errors, 0 warnings.** |
| `npm run build` | Passed. |
| `cargo fmt --all -- --check` | Clean apart from `crates/eggui-integrations/src/openai.rs`, which this line does not own. |
| Playwright browser suite | **154 passed, 1 failed** from a cold data dir (155 tests). `web/e2e/navigation.spec.ts:140` — the last failure belonging to this line — is fixed: the spec looked for `.project-chat`, a class no version of the sidebar has ever carried, because a project's inline chats reuse the shared `.conversation-row`; it therefore failed at pristine `f1b0ffa` for its own reasons rather than because the feature was broken, and it now passes alone (6/6) and in three consecutive cold runs. The one remaining red is scheduler-bound rather than deterministic: the verification-cycle spec crosses six agent-wake hops paced by a 15 s tick, so it fails when the host is saturated. It passed 3/3 back-to-back and in two full runs at load ~13, and failed repeatedly during a later pass at load 68–80, which is also when unrelated specs (`pets.spec.ts`, `foundation.spec.ts`, `bots.spec.ts`, `projects.spec.ts`) began failing en masse and passing in isolation. Treat that row as measured at moderate load, not as a claim of a deterministic green. The cold-start widget failure is fixed: the widget sandbox now lets the app origin frame its error pages, so a dead session renders a readable error instead of a blocked frame. |
| Strict workspace Clippy | Red on pre-existing lints in `crates/eggui-integrations/src/openai.rs` and `crates/eggui-store/src/bot_mcp.rs`. This line touches neither file, so that gate stays red. |

Seven defects surfaced during the final gate and were fixed on this line. A
terminal run committed its assistant message and its cards in two transactions,
so a client that read the transcript the moment the run ended could see a
message without its card; the card de-duplication signature could collapse two
distinct coding results into one card; two server tests pinned wall-clock
values and failed on a loaded machine; the widget sandbox answered a dead
session with `frame-ancestors 'none'`, so the browser refused the frame and
the cold-start browser gate failed; and the owner console filtered out the
`agent_request` queue kind, so the capability grant and deny actions could
never fire in the UI (see
[A003's closure record](../closure/autonomy/003-status.md)). A first rejection
returned a work item to the queue without writing the wake that is the only
trigger for an agent run, so the plan's "retries once" step could never happen,
and the report wake brief did not name the item the parent had to verify (see
[A004's closure record](../closure/autonomy/004-status.md)). The browser gate
is now green from a cold data dir.

A later audit asked a different question — whether agent behaviour lives in
Rust or in TypeScript — and found four more defects in the same area, all fixed
on this line. The owner's budget control sent a child's raise to the PATCH
route, which deliberately refuses to raise a non-root agent, so the button
always failed; the owner route gained allocation-only `budget` and `slots`
actions and the console now uses them. That refusal also reused a message about
the parent's budget for a rule that is about PATCH, and now names its own. The
owner console's queue allow-list was hiding `memory_proposal_expiring` rows
outright, so it was replaced by a deny-list for the one kind the page renders
itself. And the sidebar's attention badge excluded work in review, disagreeing
with both the page it links to and the root's team brief. Two further defects
came out of making the browser proof of the verification cycle reliable. A
message that arrived while an agent was already running was appended to that
run's wake and never acted on, because a run is handed its brief before the
message exists and nothing re-reads the reason afterwards — which is why a
reported work item could sit in review forever; such a wake now goes back in the
queue. And agent wakes were claimed one per scheduler tick, so independent
agents' work serialized behind each other and behind the bot maintenance pass
sharing that tick; the claim is now two, the ceiling the store already enforces.
See [A004](../closure/autonomy/004-status.md) and
[A007](../closure/autonomy/007-status.md).

This subsystem composes existing ones; it does not replace them. Bots M001–M013
remain the identity, budget, wake and memory substrate for the **root agent**.
Memory M001–M010 remain the store, retrieval and evidence substrate. Integration
M001–M015 remain the search, MCP and browser substrate.

Refs: [capability review](../research/2026-11-19-autonomous-agent-capability-review.md),
[ADR-0019](../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0020](../adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0023](../adrs/ADR-0023-general-mcp-client.md),
[ADR-0025](../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md),
[ADR-0026](../adrs/ADR-0026-permissive-access-and-mcp-trust.md),
[ADR-0027](../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0028](../adrs/ADR-0028-portable-export-format-8.md),
[memory architecture](../../architecture/memory.md),
[bots architecture](../../architecture/bots.md),
[search architecture](../../architecture/search-integration.md).
Canonical refs: [spec](../000-long-term-specification.md),
[terms](../001-terminology-and-domain-model.md),
[roadmap](../002-long-term-roadmap.md).

## 1. The roles

| Role | Lifetime | Memory | Talks to the owner | Reports to |
|---|---|---|---|---|
| Owner | — | — | — | — |
| Root agent (the main bot) | persistent | yes | **yes, only** | owner |
| Lead agent | persistent | yes | no | its parent |
| Subagent | ephemeral or persistent | only if persistent | no | its parent |
| Verifier | ephemeral role | no | no | the agent that asked |

The owner talks to exactly one agent: the root. Every other agent reports to its
parent and may ask its parent questions. A question the root cannot answer is the
only kind that reaches the owner.

Leads are first-class agents, not runs: their own conversation, memory folder,
slot budget, token budget and notes. That is what lets a lead supervise a
weeklong task without the root carrying the detail.

## 2. Depth and slots

There is **no fixed depth**. A lead may create sub-leads, and those may create
more, as long as the slot budget holds.

- `slot_budget` is the maximum number of **active descendants** an agent may
  have (the agent itself is not counted in its own budget).
- A child consumes `child.slot_budget + 1` from its parent: one slot for the
  child, the rest for the child's descendants.
- Example: a lead with 20 slots creates two sub-leads and gives each 10. Each
  sub-lead counts itself in that 10, so it has 9 slots for its own children. The
  two sub-leads and their subtrees fill the primary's 20 exactly.
- **Paused agents do not count.** A lead may keep many more agents than its slot
  budget, as long as only the allowed number are active. The harness refuses to
  activate an agent when any ancestor's budget is full; the lead must pause
  another first.
- Paused agents keep their memory, notes and expertise. That is the point: a
  lead accumulates specialists and activates the right one for the task.
- The harness enforces the limit at creation, activation and transplant. It also
  prevents cycles and caps the total tree at a safety limit (for example 500
  agents per root).

Token budgets are separate: `daily_token_budget` is spend, `slot_budget` is
headcount. Both are allocated hierarchically and both attenuate.

## 3. Authority and access

The chain is owner → root → lead → subagent. The model is deliberately
**permissive**:

- Agents have internet access by default (the root's global search setting
  applies). Withholding a tool does not stop a capable agent from building a
  workaround; it only makes the work unauditable.
- The root designates which MCP servers and tools its tree may use. A lead may
  sub-delegate a subset to its subagents. The **MCP server** owns authentication
  and authorization for sensitive accounts (email, calendar, issue trackers);
  the harness owns audit, budgets, metadata pinning and a kill switch.
- There is no per-call owner approval for an agent's MCP read or write. The
  owner approves the server and the tool once; the server's policy governs each
  call, and every call is audited.
- Capability grants attenuate: a child never holds a tool, server or slot its
  parent does not hold. The root may grant any subset of what the owner
  configured; it cannot grant a server the owner never added.
- The owner can revoke a server, a tool, a grant or a whole agent at any time.
  The kill switch stops the tree immediately.

## 4. The workspace

All agents under one root share the root's coding workspace VM. They can read
and write the same files, which is what makes collaboration and a blackboard
cheap.

**Memory is not in the VM.** Memory lives in the host database and is reached
only through the harness API, scoped to the agent. An agent cannot edit a
superior's memory by editing a file. A subagent sees only its own memory unless
its parent grants an explicit read; the root can read descendants for oversight.

## 5. The objects

### Agent

```
agents(id, bot_id, kind, parent_agent_id, depth, lifetime, state, name,
       instructions, conversation_id, folder_id, workspace_id,
       model_connection_id, model_id, slot_budget, daily_token_budget,
       created_at_ms, updated_at_ms, retired_at_ms, archived_at_ms,
       superseded_by)
```

- `kind`: `main | lead | subagent`. `depth` is display only; there is no cap.
- `lifetime`: `ephemeral | persistent`. A lead is persistent.
- `state`: `provisioning | active | paused | blocked | retired | archived | deleted`.
- `folder_id`: present for persistent agents only; that folder is the memory
  scope. An ephemeral agent has none.
- `workspace_id`: the root's shared workspace, inherited by descendants.
- `parent_agent_id` is mutable: a lead can move a specialist to another
  sub-group, and the root can move a subtree.
- The existing bot remains the root's owner-facing record; `agents.bot_id` links
  it. Leads and subagents have no bot row.

### Group

A task container owned by an agent (usually a lead). A group is not a memory
scope; the agent's memory outlives it.

```
task_groups(id, lead_agent_id, parent_group_id, title, goal, state, priority,
            budget_tokens, spent_tokens, deadline_ms,
            repurposed_from_group_id, created_at_ms, updated_at_ms)
```

### Work item

```
task_items(id, group_id, parent_item_id, title, goal, acceptance, state,
           assignee_agent_id, budget_tokens, spent_tokens, deadline_ms,
           result_json, verification, verified_by_agent_id, blocked_reason,
           attempts, created_at_ms, updated_at_ms)
```

### Agent message

```
agent_messages(id, from_agent_id, to_agent_id, group_id, item_id, kind, body,
               status, created_at_ms, read_at_ms, answered_at_ms)
```

Kinds: `question, answer, report, request, decision, note`. A question parks the
sender until the recipient answers.

### Agent note

A lead's private delegation aid: skills, reliability, preferences, history. It
is visible to the author and its ancestors, not to the subject.

```
agent_notes(id, author_agent_id, subject_agent_id, body, tags,
            created_at_ms, updated_at_ms)
```

### Blackboard entry

The shared coordination surface for a group. Agents post findings, claims,
decisions, open questions and artifacts; the lead reads a bounded view.

```
blackboard_entries(id, group_id, author_agent_id, kind, title, body, tags,
                   status, created_at_ms, updated_at_ms)
```

### Capability grant

```
agent_grants(id, agent_id, capability, scope_json, granted_by_agent_id,
             granted_at_ms, expires_at_ms, revoked_at_ms)
```

## 6. The contracts

### Delegation

`delegate_agent { kind, lifetime, title, goal, acceptance, tools, slot_budget,
budget_tokens, deadline_ms, group_id, item_id, idempotency_key }` returns
`{ agent_id, item_id, state }`. Any agent with a free slot may delegate; the
harness refuses a cycle, an over-budget subtree or a tool set wider than the
parent's.

### Question and report

`ask_parent { question, options?, context }` parks the child and creates a
message; the parent answers with `answer_agent`. A child never reaches the owner
directly. `report_parent` returns the structured result and wakes the parent.

### Request

`request_capability`, `request_budget` and `request_slots` create a `request`
message. The parent may grant within its own holdings, deny, or escalate.

### Move and transplant

`move_agent { agent_id, new_parent_agent_id, new_group_id? }` validates a cycle,
the destination's slot room and the new parent's grants. Memory and notes travel
with the agent. The old parent re-routes its items.

### Lifecycle

The root can create, pause, resume, activate, archive, delete, repurpose and
supersede. A lead can do the same for its descendants within its slots, and can
re-route their items. The root can always override a lead, reassign its group and
read its state.

- **Pause** frees the slot; the agent keeps memory and notes.
- **Activate** requires a free slot on every ancestor.
- **Archive** is read-only and stops runs; data stays.
- **Delete** removes the subtree after explicit confirmation.
- **Repurpose** creates a new group, archives the old one and keeps the agent's
  memory.
- **Supersede** pauses a lead, reassigns its group and keeps its memory for audit.

### Retention

An ephemeral agent's transcript is retained for **7 days** after it settles
(configurable), then pruned. The result, evidence and events stay with the item.
A persistent agent keeps its transcript until archived or deleted.

### Budget

The owner sets the root's token budget and slot budget. The root allocates to
leads; a lead allocates to its children. The sum of live child token budgets never
exceeds the parent's remaining allowance, and the active subtree never exceeds a
slot budget. Every call is charged to the agent and rolled up.

### Verification

A parent verifies a child's result against the acceptance criteria; an agent
cannot verify its own item. The root audits any result; the owner can waive one.
A rejection retries once, then reaches the parent's review queue.

### Visibility

The owner sees every agent, message, note, blackboard entry, run, result and
memory item. The root sees its whole tree. A lead sees its subtree. A subagent
sees itself and the blackboard of its group.

## 7. The needed pieces

| Piece | Where it lands | New schema | Depends on |
|---|---|---|---|
| A001 Search truthfulness | Integration, `web_search.rs`, Tools page | none | — |
| A002 Agents, groups and work items | store `agents.rs`, server routes, web tree | 40 | A001 (soft) |
| A003 Delegation, subagents and the question bridge | agent runs, messages, wakes, retention | 41 | A002 |
| A004 Lead autonomy, slots, notes, blackboard and lifecycle | slots, notes, board, move, ledger, verification | 42 | A003 |
| A005 Memory for persistent agents | agent-scoped memory, episodes, retrieval | 43 | A002, A004 |
| A006 Permissive access and MCP trust | grants, server auth, audit, kill switch | 44 | A004 |
| A007 Agent tree and owner console | web `#/agents`, messages, notes, board | none | A004 |
| Agents 001 Un-retire a retired bot or agent, scrollable tab pages | store `restore_agent`, owner lifecycle `restore`, web retired section | 45 | A007 |
| Agents 002 A main agent that decides for itself | store autonomy and capability denials, server self-resolution, web tabbed console | 46 | A007 |
| Agents 003 Autonomous memory write path and learning loop | store root folder/evidence/budgets, proposal bulk routes, proposals UI | 51 (delivered) | Agents 002; new ADR for WP5 |
| Agents 004 Long-horizon continuity and wake resilience | wake retry/fairness, durable questions, compaction spans, owner question routes | 52 (delivered) | Memory M013 |
| Agents 005 Agents 003/004 audit corrective pass | retry classification/cap, success-only evidence, protected bulk confirmation, span sync, no-wake notice | none | Agents 003/004; no new ADR |
| A008 Portable export format 8 | agents, groups, messages, memory | none (formats 8–10) | A006 |

## 8. Dependency graph

```
A001 ──▶ A002 ──▶ A003 ──▶ A004 ──▶ A006
           │                    ▲
           ├──▶ A005 ───────────┘
           ├──▶ A007
           └──▶ A008
```

## 9. Decisions settled by the ADRs

The four records settle these; a plan may not reopen one without a superseding
ADR.

| Decision | ADR |
|---|---|
| 1–3, 7: canonical agents, arbitrary depth, slots, owner channel | ADR-0025 |
| 4: permissive access and server-side MCP auth | ADR-0026 |
| 5–6: shared VM, host-side memory, agent memory and quarantine | ADR-0027 |
| 8: export scope and paused restore | ADR-0028 |

1. **`agents` is canonical for the hierarchy; the root keeps its bot record.**
   `agents.bot_id` links the root to the existing owner-facing bot, so the bot
   routes, budget, wakes and MCP tables are untouched. The alternative — a full
   bot→agent rebuild — is cleaner long-term and much riskier now.
2. **No fixed depth.** Slots and cycles are the limit, not a depth constant.
3. **Slots count active agents only.** Paused specialists are kept, with memory,
   and activated when needed.
4. **Permissive access, server-side auth.** Internet is default; MCP tools are
   designated by the root and governed by the server; the harness audits and can
   kill.
5. **Shared VM, host-side memory.** Agents share the root's workspace; memory is
   never mounted there.
6. **Agent memory is the transferable asset.** Move an agent and its memory and
   notes travel with it.
7. **The owner only talks to the root.** Child questions are internal.
8. **Export scope is explicit.** Agents, groups, messages, notes, blackboard and
   memory travel; grants, usage, approvals and audit stay local.

## 10. Non-goals

- Peer-to-peer agents, A2A, remote agents, agent marketplaces.
- A subagent that invents a harness tool; it may write code in the shared VM.
- The owner talking directly to a lead or subagent.
- Cross-machine sync or multi-user scopes.
- Replacing the root chat with a console.

## 11. Milestones

**A001 — Search truthfulness** (implemented; reliability; no schema). [Closure](../closure/autonomy/001-status.md).

**A002 — Agents, groups and work items** (implemented; capability; schema 40). [Closure](../closure/autonomy/002-status.md). The hierarchy,
the root backfill, slots, the shared workspace link, groups, items, events,
hidden conversations and folders, and a first tree.

**A003 — Delegation, subagents and the question bridge** (implemented;
capability; schema 41). [Closure](../closure/autonomy/003-status.md).
`delegate_agent` at any depth, ephemeral and persistent children, agent runs,
`ask_parent`/messages, results, wakes, budgets, deadlines and 7-day retention.

**A004 — Lead autonomy, slots, notes, blackboard and lifecycle** (implemented;
capability; schema 42). [Closure](../closure/autonomy/004-status.md). Slot accounting and paused specialists, token budgets, notes, the
group blackboard, move/transplant, pause/archive/delete/repurpose/supersede,
verification, the cut protocol and the root rollup. The browser now proves the
full verification cycle — root delegates a lead, the lead delegates a producer,
the producer asks and reports, the lead rejects twice independently, the owner
waives the review row — and a server test proves the team section names the one
thing needing the owner. The cut protocol remains unproven.

**A005 — Memory for persistent agents** (implemented; quality;
schema 43). [Closure](../closure/autonomy/005-status.md). Agent-scoped
memory, episodes and a summary tree, hybrid retrieval behind the gate, and
memory that travels with a moved agent. Ephemeral agents have none.

**A006 — Permissive access and MCP trust** (implemented; capability;
schema 44). [Closure](../closure/autonomy/006-status.md). Attenuated
grants, root designation, server-side auth, audit, kill switch, and quarantined
memory writes. The browser now proves the agent MCP path against a real MCP
server process: register, approve, grant, call, audit, no per-call owner prompt.

**A007 — Agent tree and owner console** (implemented; UI; no
schema). [Closure](../closure/autonomy/007-status.md). The tree, slots,
paused specialists, messages, notes, blackboard, budgets, lifecycle controls,
group board and owner queue.

**Agents 001 — Un-retire and scrollable tabs** (implemented; UI and
capability; schema 45). [Closure](../closure/agents/001-status.md). A retired bot
or an archived agent can be brought back from the agents tab: the store
restores the agent and the agents archived with it, and a retired bot is
re-enlisted through the bot path. The tab pages (agents, owner queue, library,
scheduled, group board) own their scrolling instead of running past the
bottom of the window.

**Agents 002 — A main agent that decides for itself** (implemented; capability
and UI; schema 46). [Closure](../closure/agents/002-status.md). A bot is autonomous
by default: its main agent answers its own capability requests and its own
escalations instead of putting them in the owner queue, holds the MCP servers
the owner installed, and decides what the agents under it may use. A new main
bot gets twenty slots for agents and a billion tokens a day. The owner keeps
the last word by withdrawing one tool or plugin per bot. The agents tab is
tabbed into Teams, Agents, Memory and Activity, and a group leader hangs under
the main bot it works for.

**Agents 003 — Autonomous memory write path and learning loop** (WP1–WP4 closed; WP5 remains ADR-gated). [Plan](../implementation/agents/003-autonomous-memory-write-path-and-learning-loop.md); [closure record](../closure/agents/003-status.md); corrective evidence [Agents 005](../closure/agents/005-status.md). Resolves the root bot's memory folder, adds bounded durable tool-result evidence and verbatim `memory_remember` writes, keeps ADR-0027 quarantine tiers with root auto-promotion only for task-result evidence, and adds one-transaction bulk proposal apply/reject with expiry awareness. No proposal auto-applies; WP5 auto-apply needs a new ADR. The corrective pass makes tool evidence success-only, requires count-bearing owner confirmation for protected bulk proposals and keeps span markers synchronized with extraction jobs.

**Agents 004 — Long-horizon continuity and wake resilience** (closed). [Plan](../implementation/agents/004-long-horizon-continuity-and-wake-resilience.md); [closure record](../closure/agents/004-status.md); corrective evidence [Agents 005](../closure/agents/005-status.md). Bounded retry with backoff for transient wake failures, fair scheduling and configurable concurrency (default 2), durable non-blocking bot questions with owner answers and a notification wake, extraction-before-compaction markers and no-overwrite per-span level-1 summary nodes. The corrective pass classifies real provider failure codes, enforces the daily wake cap before retry insertion, synchronizes span done/failed markers with extraction jobs and shows an accessible notice when an answer scheduled no wake.

**Agents 005 — Agents 003/004 audit corrective pass** (closed). [Plan](../implementation/agents/005-agents-003-004-audit-corrective.md); [closure record](../closure/agents/005-status.md). Corrects the 2026-12-18 audit defects without a migration or schema change; WP5 auto-apply remains deferred and no new ADR is introduced.

**A008 — Portable export format 8** (implemented; portability; no SQL
schema). [Closure](../closure/autonomy/008-status.md). Agents at any
depth, groups, items, events, messages, notes, blackboard and memory travel;
imported agents restore paused; grants and usage stay local.

## 12. Invariants for the whole line

- A child never holds a tool, server, slot or token budget its parent does not
  hold.
- No active subtree exceeds any ancestor's slot budget; the harness refuses
  activation, not the model.
- Paused agents keep memory, notes and expertise; activating one needs a slot.
- Moving an agent keeps its memory and notes; the new parent must have room and
  the grants must attenuate.
- The owner talks to the root; every other agent talks to its parent.
- A persistent agent's memory outlives its group; an ephemeral agent has none
  and is pruned after 7 days.
- Every unit of work has one owner, one budget and one deadline.
- A result is not done until verified or waived.
- Cancellation cascades down the tree and is terminal.
- The root and the owner have full visibility; a lead sees its subtree.
- Portability is a design requirement: every new object states whether it
  travels in the portable bundle, the backup, both or neither.
