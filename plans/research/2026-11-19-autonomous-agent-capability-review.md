# From chat companion to autonomous operator

Research note, 2026-11-19. Not a plan and not an ADR: it records what exists,
what the live data shows, what the external literature suggests, and which
decisions a plan would have to make. No code was changed for it.

Scope: the four questions the owner asked.

1. Are the search tools working, and do all agents get search and MCP tools by
   default?
2. How can the long-running bot memory system be made more effective —
   embeddings, de-duplication, retrieval shape, compaction shape — for agents
   meant to run for months?
3. How capable is orchestration today?
4. What would it take for a bot to be the user-facing operator that coordinates
   many subagents, including task groups and a project lead?

Method: code inspection of this checkout at `f1b0ffa`, read-only SQL against the
live data directory (`~/.local/share/eggui/eggui.sqlite3`), one live
`provider_status` call to Eggsearch, and external reading on 2026-11-19. The
external sources are search results, not vendored papers; claims attributed to
them are what their abstracts and excerpts report. Nothing here was benchmarked
on this machine, and the live numbers describe one owner's install, not a
population.

---

## 0. Verdict

| Area | State | One-line judgement |
|---|---|---|
| Search wiring | Working | Eggsearch 0.4.4 is up; the catalog exposes search to every surface |
| Search results | Degraded | 79.5% of search calls returned zero kept cards; upstream engines are failing |
| Bots get search by default | Yes | `web_search`/`web_fetch` are all-surface, default on; a per-run probe can silently remove them |
| Bots get MCP by default | No | No MCP server is configured, and a bot needs a per-bot grant plus a per-call owner approval |
| Memory | Lexical, well-guarded | No embeddings, strong de-duplication, single-level compression, owner-gated writes |
| Orchestration | Fixed pipelines only | No delegation primitive, no task entity, no project lead, no task groups |
| Ready for months of autonomy | Not yet | Three structural gaps: truthful search, durable memory hierarchy, delegation |

The short version: the harness has good bones — a real tool catalog, a real
memory store with provenance, a real wake scheduler with leases and budgets — but
it is built as **one assistant with one thread**, not as an **operator with a
staff**. The three gaps are independent and all three matter.

---

## 1. Search: the tools work; the pipeline is starving the model

### 1.1 What the catalog promises

The catalog is code-defined in `crates/eggui-server/src/tools/catalog.rs`. The
search entries are:

| Tool | Surfaces | Default | Requirements |
|---|---|---|---|
| `web_search` | all | on | search ready |
| `web_fetch` | all | on | search ready |
| `research` | chat, scheduled, bot | on | search ready, research subagent |

"All" includes bot runs. A bot run's surface set is chat plus bot
(`ToolAvailability::surfaces`), so a bot is advertised the same search tools as
an ordinary chat. Bot conversations in the live database have
`model_web_search = 1`, so the per-conversation gate is open for the bot.

The global switch `web_search_enabled` is 1. There are no `tool.*` overrides, so
no tool has been disabled by the owner.

**On paper, every agent has search by default.** The exceptions are structural,
not accidental:

- `model_web_search` defaults to **0** on a new conversation. A chat only
  searches when the toggle is on. Bot conversations are created with 1; six of
  the 143 conversations in the live database have it off (test fixtures and a
  few older chats).
- The tools are managed by `web_search_enabled`; turning that off removes them
  everywhere.

### 1.2 What is actually happening

Eggsearch is healthy as a process: `GET /api/v1/integrations/eggsearch` returns
`enabled: true`, server `eggsearch 0.4.4`, protocol `2025-03-26`, and ten tools
including `web_search`, `web_fetch`, `research_search` and `batch_fetch`.

Its **upstream providers** are not healthy. A live `provider_status` call
returned:

| Provider | Status | Evidence |
|---|---|---|
| startpage | healthy | recent latency 64 ms |
| duckduckgo | healthy | but recent failure "returned status 403" |
| yahoo | **degraded** | 32 consecutive failures, HTTP 500, cooldown "transport failures" |
| brave | unknown | no recent call |
| mojeek | disabled | — |
| searxng, brave_api, github_* | not configured | — |

So the metasearch pool is effectively startpage plus a flaky DuckDuckGo. That
matches the run evidence.

### 1.3 The run that said "search is broken"

Run `dad8c82a` (2026-11-19 17:49) is a clean reproduction of the complaint. The
model called `web_search` twice and `web_fetch` once:

- `web_search "GPT-6.2 Astra Sol OpenAI"` → 8 results, **0 kept**, 8 dropped
  (weak 8).
- `web_search "\"introducing-gpt-6-2-astra-sol\""` → 0 results, 0 kept.
- `web_fetch https://openai.com/...` → refused because the URL was not in this
  run's search results.

The model's own reasoning, recorded in the run log: "Both failed. Search is
broken (yahoo 500, providers failing). The fetch was blocked because the URL
isn't in search results. Let me be honest." The final answer told the owner both
paths failed.

The model was not hallucinating a failure. It was accurately describing the
tool's behaviour. The failure is in the pipeline between Eggsearch and the
model.

### 1.4 The filter is the dominant cause

`web_search::filter_evidence` (`crates/eggui-server/src/web_search.rs`) drops a
card as **weak** when Eggsearch labels relevance `weak` **and** confidence
`low` **and** authority below high. Weak cards are never resurrected, even as a
labelled fallback.

Across the live database there are 337 filter events. **268 of them (79.5%)
kept zero cards.** The distribution of the all-dropped labels:

| Label shape | Count |
|---|---|
| 8 results, 0 kept, 8 weak | 45 |
| 0 results, 0 kept | 38 |
| 10 results, 0 kept, 10 weak | 31 |
| 9 results, 0 kept, 9 weak | 17 |
| 12–15 results, 0 kept, all weak | 24 |
| other all-dropped shapes | 113 |

Two distinct failures are visible. The 0-result events are upstream provider
failures. The weak events are Eggsearch returning pages that its own quality
model judges thin — which is what a degraded engine pool produces.

When nothing survives, the tool returns `no_relevant_evidence` with the queries
and the filter reasons (`main.rs:12086`). That is honest, but the model has no
way to tell "the web has nothing strong on this" from "the search stack is
down", and the payload's shape invites the second conclusion.

### 1.5 Three smaller failure modes

**The 2-second probe.** At run start the server probes Eggsearch with a 2-second
timeout (`main.rs:13131`). A timeout yields an empty tool list and
`eggsearch_ready = false`; `web_search`, `web_fetch` and `research` are then
**absent from the provider schema with no error**. A slow local server under
load silently produces a run that cannot search. The model does not see a
failure; it sees no tool.

**Fetch is gated on the run's own results.** `web_fetch` only accepts a URL that
appears in `tools.search_hits` or `tools.resolver_hits`; anything else is "URL is
not in this run's search results" (`main.rs:12166`). This is a good safety
boundary, but it compounds a search miss: when the filter keeps nothing, a fetch
of a URL the model already knows is impossible, so the run has no recovery path.

**No search health is visible to the model or the owner.** The Tools page shows
whether the integration is enabled. It does not show that yahoo has failed 32
times, that 80% of recent searches kept nothing, or that the last run's probe
timed out. The model cannot say "search is degraded"; the owner cannot see it
either.

### 1.6 Findings

| Id | Finding | Severity |
|---|---|---|
| S1 | Search is wired to every surface and on by default; bots are included | — |
| S2 | 79.5% of search calls returned zero kept cards in the live data | High |
| S3 | The weak-card filter discards entire result sets instead of degrading | High |
| S4 | A 2-second probe can silently remove all search tools for a run | High |
| S5 | `web_fetch` cannot reach a known URL when search kept nothing | Medium |
| S6 | Upstream provider health is invisible to the model and the owner | Medium |
| S7 | `model_web_search` defaults to off; only bot conversations are seeded on | Low |

### 1.7 Recommendations, ranked

1. **Make readiness sticky and observable.** Cache the last successful probe
   (with its tool list and timestamp) and use it when a fresh probe times out.
   A probe failure should degrade to "search may be stale", not to "no search
   tool". Record the outcome on the run and show it in the activity row.
2. **Never discard a whole result set silently.** When every card is weak,
   return a labelled degraded set — top three cards, marked `weak_evidence` with
   their authority and confidence — and say that the evidence is thin. The model
   can then qualify its answer instead of declaring the stack broken. Keep the
   hard blocklist and the duplicate removal; relax only the weak rule.
3. **Separate "no results" from "provider failure".** A 0-result response from a
   degraded pool should carry a typed `search_degraded` signal with the failing
   providers, not look like a successful empty search. The model should be told
   to retry with a different query shape or to say the evidence is unavailable.
4. **Relax fetch gating for known URLs.** Allow a fetch outside the run's
   results when the URL is public HTTP(S), with the same untrusted-data framing
   and a per-run cap. The current boundary protects against prompt-injected
   URLs; it also blocks recovery from a search miss.
5. **Show search health where decisions are made.** Add provider health and a
   recent kept-rate to the Tools/Settings page and to the run's diagnostics. A
   single line in the tool result — "provider pool degraded: yahoo 500 ×32" —
   would have changed the model's conclusion in run `dad8c82a`.
6. **Seed `model_web_search = 1` for every agent-shaped conversation**, not just
   bot conversations. If a future "worker" or "lead" is a conversation, the
   default must not silently remove search.
7. **Add a search quality gate to CI.** The memory subsystem already has an
   evaluation harness; search has none. A fixture set of 30–50 queries with
   expected kept-card counts would catch a filter change that halves recall.

---

## 2. MCP: in the catalog, absent in practice

### 2.1 The rules as built

The general MCP client is Integration M015. The catalog adds one family entry,
`mcp` (`mcp__<server>__<tool>`), surfaces chat plus bot, default on, requiring
`McpApproved`. `McpApproved` is true only when the host is attached, the global
kill switch is on, and at least one tool is approved.

For an ordinary chat, consent is per conversation and defaults on. For a bot,
the rules are deliberately stricter (architecture/mcp.md §7):

- the bot must hold a per-bot grant bound to the tool's **metadata hash**;
- every invocation becomes a pending **owner proposal**; an unattended wake
  cannot execute it;
- approval is single-use, 15 minutes, bound to the exact bot, tool hash and
  argument hash;
- a separate per-bot limit is 20 actions per local day;
- a metadata change re-quarantines the tool.

### 2.2 The live state

There is **no `mcp.toml`** in `~/.config/eggui`. The live database has zero rows
in `mcp_tool_metadata`, zero in `bot_mcp_tool_grants` and zero in
`bot_mcp_approvals`.

So today **no agent has any MCP tool**, and the question "do all agents have MCP
by default" has a precise answer: no, and not only because of the grant model —
there is nothing configured to grant.

### 2.3 Findings

| Id | Finding | Severity |
|---|---|---|
| M1 | The catalog exposes MCP to bots, but only through a per-bot grant | By design |
| M2 | Every bot MCP call needs a fresh owner approval; an autonomous loop cannot use MCP unattended | High for autonomy |
| M3 | No MCP server is configured, so the capability is untested in practice | Medium |
| M4 | A quarantined tool is invisible to the model; the owner must notice the review card | Low |

The security model is sound and should not be removed. The problem is
**operational**: an agent that runs for months cannot ask its owner to approve
every read of an issue tracker. The current model makes MCP a supervised tool,
not an ambient capability.

### 2.4 Recommendations

1. **Add a server-level trust mode.** A server the owner marks `trusted` may
   advertise its approved tools to bots without a per-call proposal. Keep the
   metadata-hash quarantine: a changed description still re-quarantines the
   tool.
2. **Auto-approve read-only tools for bots.** A tool whose schema declares no
   side effects (or which the owner marks read-only) can run unattended under a
   per-run budget; writes still need approval. This matches how the rest of the
   tool catalog already classifies capability (Read / Write / Execute / Network
   / Egress).
3. **Make grants bundles, not one-tool-one-grant.** A bot that may read an issue
   tracker should be granted the server's read tools together, with the hash
   pinning each one.
4. **Preflight and report.** At wake start, tell the bot which MCP servers are
   reachable, which tools are approved, and which are quarantined. A bot that
   knows a tool exists but is unapproved can ask the owner once, instead of
   silently working around it.
5. **Ship one example server in the docs** and a first-run prompt in Settings.
   An unconfigured capability is an unverified capability.

---

## 3. Memory: good bones, a lexical ceiling, one level of compression

### 3.1 The layers that exist

| Layer | What it is | Bound |
|---|---|---|
| Transcript | Durable messages, branches, FTS | unbounded, never rewritten |
| Conversation summary | Rolling digest per branch | 4 KiB |
| Project summary | Rolling digest per project | 6 KiB |
| Bot continuity note | Versioned self-model | 8 KiB |
| Memory items | Facts, preferences, goals, decisions, constraints, profiles | 4 KiB content each |
| Memory block | Retrieved items injected into the prompt | 8 KiB chat, 12 KiB bot |
| Extraction job | Model pass over recent turns | 24 messages / 64 KiB |
| Consolidation job | Retrospective de-duplication | 500 rows, 25 supersessions, 60 s |

Retrieval is lexical: FTS5 with the Porter stemmer, BM25 column weights, and a
fixed weighted score (relevance 3.0, importance 2.0, recency 0.5, confidence
1.0, use 0.5, pinned 2.0, profile 1.0, owner evidence 0.75, project scope 5.0).
The recency half-life is 30 days. There is **no embedding model, no vector
index, and no semantic retrieval** anywhere in the workspace. Memory M004
semantic retrieval is explicitly unauthorized.

### 3.2 What the evaluation says

The built-in corpus (`memory_eval`) is the only measured quality signal:

| Metric | Standard (612 items) | Large (4,436 items) |
|---|---|---|
| recall@5 | 0.905 | 0.947 |
| recall@10 | 0.906 | 0.952 |
| MRR@10 | 0.828 | 0.869 |
| paraphrase recall@5 | 0.955 | **0.864** |
| paraphrase miss rate | 0.045 | **0.091** |
| p95 retrieval | 4.3 ms | 10.5 ms |
| max block | 4,042 B | 4,237 B |

The gate is paraphrase recall below 0.80 or miss rate at or above 0.15. At
4,436 items the system is at 0.864 and 0.091 — inside the gate, but the margin
has narrowed from 0.155 to **0.064**. The docs themselves say a further order of
magnitude is the condition that would make the gate worth re-measuring. An agent
running for months will cross that order of magnitude.

### 3.3 De-duplication: the strongest part

De-duplication exists at three levels and is conservative in the right way:

1. **Exact content hash** on write.
2. **Token-set Jaccard** during extraction: at least 0.95 is a no-op; 0.70–0.95
   with the same kind and a shared entity supersedes the best match instead of
   adding a row.
3. **Consolidation** over active items: Jaccard at least 0.85, same kind, shared
   entity; connected components; a member is retired only if it is similar to
   the canonical member, so a chain A–B–C cannot retire C when A and C differ.
   The canonical member is chosen by confidence, then update time, then
   importance, then id. No row is ever deleted; a retired row gets a validity
   end, a superseded-by link and `duplicate` as the reason.

This is better than most production systems. The weakness is not correctness;
it is that the thresholds are **lexical**, so "the deploy pipeline moved to
GitHub Actions" and "CI now runs on GH Actions" are not recognised as the same
fact unless they share enough tokens.

### 3.4 Compaction: deterministic, safe, and thin

Bot compaction (`bots/compaction.rs`) triggers when more than 200 messages or
more than 96 KiB sit after the installed summary. It does **not** call a model.
It carries the previous summary's first 2 KiB verbatim and appends one 160-char
line per recent turn, capped at 4 KiB. The store's drift guard rejects a
replacement that drops two or more distinctive tokens that appear in both the
previous summary and an active memory; a rejection increments
`rejected_updates`.

That is robust against summarisation drift — the known pathology of
context-resident memory — but it means the long-term record of a months-long
agent is a **4 KiB digest plus an 8 KiB continuity note plus 12 KiB of retrieved
items**. Everything else is either the last 40–80 messages or a lexical search
away.

The live bot shows the shape:

- conversation `a2634c05` ("Eggbot"): 36 messages, 165,951 bytes, **no
  conversation summary**;
- continuity note: 473 bytes, version 5;
- 20 memory items (19 active), 16 in the bot's folder, 0 project summaries;
- 11 memory proposals, **all expired, none applied**;
- 5 wakes: one dream, two timer, two notification.

The bot is young, so this is not yet a failure. It is a preview: the compressed
self is small, and the learning path is producing proposals that expire before
the owner applies them.

### 3.5 Findings

| Id | Finding | Severity |
|---|---|---|
| Mem1 | No embeddings or vector index; retrieval is lexical only | High at scale |
| Mem2 | Paraphrase recall falls from 0.955 to 0.864 as the store grows; the gate margin is now 0.064 | High |
| Mem3 | De-duplication is strong and conservative | — |
| Mem4 | Long-term memory is single-level: one 4 KiB digest, one 8 KiB note, 12 KiB retrieved | High |
| Mem5 | Bot learning is owner-gated: 11 proposals, 0 applied, all expired | High |
| Mem6 | Compaction is deterministic and drift-safe, but cannot abstract | Medium |
| Mem7 | Retrieval is single-shot; there is no query rewrite, expansion or iterative read | Medium |
| Mem8 | No decay, expiry or pruning; superseded rows accumulate and are only visible behind a filter | Medium |
| Mem9 | No cross-agent or cross-project sharing beyond global memory | Medium |
| Mem10 | No episodic layer: what happened when is only in the transcript and the wake outcomes | Medium |

### 3.6 Recommendations

**Retrieval**

1. **Add a hybrid retriever behind the existing gate.** Keep BM25 as the exact
   channel and add a dense channel over memory items and conversation segments.
   The external literature is consistent: hybrid beats either channel alone,
   and the Agent Zero Memory ablation reports embeddings-only costing 1.2 points
   and lexical-only 1.8 points against hybrid
   (arxiv.org/html/2608.29606v1). Re-run the existing `memory_eval` gate with a
   candidate embedder before authorising it; do not change the gate to fit the
   result.
2. **Make retrieval iterative for hard queries.** One FTS query per run is
   cheap but brittle. A bounded second pass — rewrite the query from the first
   pass's top titles, then retrieve again — is the smallest change that helps
   paraphrase misses without a model in the hot path.
3. **Add query expansion from entities.** `memory_entities` already exists but
   only feeds the index. Using the current prompt's entities to expand the FTS
   query is nearly free and targets the same weakness.

**Structure**

4. **Introduce a three-tier memory hierarchy**: episodic (what happened, when),
   semantic (durable facts, the current memory table), and procedural (how to do
   a recurring task). The literature converges on this shape — MemoryOS, MemOS
   and Zep are the named examples in arxiv.org/html/2604.01707v3, and the
   Weighted Memory Tree organises task/subtask/action memories with retention
   scores and folding (aclanthology.org/2026.realm-1.35.pdf).
5. **Replace the single digest with a summary tree.** A conversation summary
   should have children per episode, and a project summary should aggregate
   them. The current drift guard can stay at every level. The owner-facing
   benefit is that "what did this bot do in October" stops being a transcript
   search.
6. **Promote completed work into a task record.** A task that finished should
   leave a compact record — goal, outcome, evidence, cost — that is retrievable
   and that the next similar task can reuse. This is the "folding" idea and the
   missing piece between the wake outcomes (8 lines) and the transcript.

**Writes**

7. **Give autonomous runs a bounded, quarantined write path.** Today a wake can
   only propose, and the owner must apply. That is the right default for
   *owner-attributed* facts, but it makes the agent unable to learn from its own
   work. A middle path: a wake may write *assistant-attributed* memories with
   low confidence directly into a quarantine scope that retrieval can use but
   that the owner can audit and that never supersedes owner evidence. The
   proposal path stays for anything that replaces a fact.
8. **Fix the proposal expiry loop.** Eleven proposals expired because their
   target disappeared or was superseded before review. Either resolve the
   proposal against the live target at apply time (the quote is already
   re-resolved), or surface expiring proposals to the owner before they expire.
   A learning path that silently produces nothing is worse than no path.

**Hygiene**

9. **Add importance decay and a cold tier.** Not deletion: an item that has not
   been retrieved in N months moves to a cold scope that is searchable but not
   injected by default. The current store has no way to say "this used to
   matter".
10. **Add cross-agent sharing deliberately.** A bot's hidden folder plus global
    memory is the only sharing today. A "shared project memory" that two agents
    can read and one can write is the natural unit for a team of agents; it
    needs an owner-visible scope, not a new hidden folder per bot.
11. **Budget memory per agent.** `memory_work_tokens_today` already exists. A
    long-running agent should also see its memory size, proposal backlog and
    retrieval hit rate, so the owner can tell whether the memory is working.

---

## 4. Orchestration: one agent, one thread, no delegation

### 4.1 What exists

| Primitive | What it does | Limit |
|---|---|---|
| Bot | One conversation, one hidden folder, optional workspace | 3 non-retired bots |
| Wake | One autonomous run with a trigger and reason | One open wake per bot |
| Wake concurrency | Claimed by the scheduler | 2 globally |
| Wake pacing | Tokens first, count as a rail | 288/day, 5-minute floor, backoff to 6 h |
| Wake lease | Heartbeat and fencing | 5-minute TTL, 2-hour hard max |
| `schedule_task` | Creates a scheduled task (own runs, own surface) | Available to bots |
| `research` | 2–4 bounded retrieval workers in parallel | 3 per run, 10 global |
| Deep research | Planner, 4–6 perspectives, verifier, synthesizer | one pass per run |
| `bot_check` | Deterministic script in a no-network VM; wakes on match | one workspace per bot |
| `build_software` / workspace tools | Coding in a VM | 2 running workspaces |
| `notify_owner` | Local notification | — |
| `ask_question` | Parks the run for an answer | up to 30 minutes |

### 4.2 What is missing

There is **no task entity**. The durable units are conversations, runs, wakes,
scheduled tasks and checks. Nothing represents "a piece of work with a goal, an
owner, a status and a result".

There is **no delegation primitive**. A bot cannot spawn another reasoning
process. `research` is a fixed retrieval pipeline that "never spawns another
worker" (`search_worker.rs`); deep research is a fixed fan-out; a scheduled task
is a timer, not a subordinate. The only way to get a second agent is for the
owner to create another bot, and there is no parent-child link between bots.

There is **no project lead**. The bot's own context is the only place where a
plan can live, and it is capped at 96 KiB with an 8 KiB continuity note.

There is **no status rollup**. The wake outcomes section is 8 lines and 2 KiB.
The owner sees a sidebar dot and a notification, not a board of work in flight.

There is **no verification gate**. A wake is marked `productive` by its first
tool call, not by whether the work was correct. The only correctness signal is
the owner reading the answer.

There is **no per-task budget or cancellation tree**. A wake has a budget and a
lease; a piece of work that spans several wakes has neither.

### 4.3 Findings

| Id | Finding | Severity |
|---|---|---|
| O1 | No delegation primitive; the agent cannot hand work to a subordinate | High |
| O2 | No task entity; work in flight is not representable or queryable | High |
| O3 | One open wake per bot serialises the agent's own work | High |
| O4 | 2 concurrent wakes globally caps the whole install's autonomy | Medium |
| O5 | No project lead or task group; a plan cannot outlive one context | High |
| O6 | No verification gate; "productive" means "called a tool" | High |
| O7 | No status rollup or task board for the owner | Medium |
| O8 | No per-task budget, deadline or cancellation | Medium |
| O9 | The owner is the bottleneck for MCP, memory proposals and questions | High |

### 4.4 What a task-group layer needs

The owner's proposal — a "task group" with a project lead the bot talks to
instead of coordinating every worker — is the right instinct. Concretely it
needs six pieces:

1. **A work item.** `id, parent_id, bot_id, title, goal, state, priority,
   created/updated, budget, deadline, result_summary, evidence_refs,
   assignee`. States: `proposed, ready, running, blocked, review, done,
   cancelled, failed`. This is the object the owner sees and the agent
   manipulates.
2. **A delegation tool.** `delegate_task { title, goal, context, acceptance,
   budget, deadline, parent_id }` returns a work-item id and a run id. The
   worker gets its own composed context — goal, acceptance criteria, relevant
   memory, no transcript — and its own tool surface and budget.
3. **A worker run contract.** A worker is an ordinary run with: a scoped
   conversation or an ephemeral context, a tool allowlist, a token budget, a
   wall-clock deadline, and a required structured result (summary, evidence,
   artifacts, open questions). It reports to its parent, not to the owner.
4. **A project lead.** A work item of kind `group` with child items. The lead is
   the agent that decomposes, assigns, monitors, verifies and reports. It has a
   larger budget and a status view of its children, but no direct owner channel
   unless it is the top-level operator.
5. **Verification.** A child result is not `done` until the parent checks it
   against the acceptance criteria — a model pass, a tool check, or both. The
   existing `research` bundle's coverage/gaps fields are a good template: a
   result should carry what it claims, what it verified, and what it could not.
6. **Rollup and UI.** The owner needs a board: groups, items, states, costs,
   blockers, and one "needs you" queue (approvals, questions, failed items).
   The sidebar dot is not enough.

### 4.5 Three architecture options

**A. One operator with delegation.** The bot stays the user-facing agent; it
gains `delegate_task` and a work-item table. Workers are short-lived runs with
isolated context. No new agent identity, no new conversation per worker.

- Pros: smallest change, preserves the current product, one memory scope, one
  budget.
- Cons: the operator's context still holds the plan; deep hierarchies are
  awkward; a worker cannot itself delegate.

**B. Front agent plus project leads.** Two roles: a *front* agent that owns the
owner relationship and the "needs you" queue, and *lead* agents that own groups
and delegate to workers. The front agent talks to leads, not to every worker.

- Pros: matches the owner's description; scales to many concurrent topics; each
  lead has its own context and memory scope; the front agent stays small.
- Cons: two identities to build, a handoff protocol, more tokens, and a new
  failure mode (a lead that goes quiet).

**C. Full hierarchy.** Arbitrary nesting: front agent → leads → sub-leads →
workers, with a shared task ledger and per-level budgets.

- Pros: maximum scale.
- Cons: coordination overhead and compounding error; the external literature is
  explicit that naive aggregation amplifies errors and that most production
  systems mix deterministic and model-driven coordination
  (builder.aws.com/.../orchestration-patterns, arxiv.org/html/2605.13850v1).
  This is premature for one owner's install.

**Recommendation: A now, B as the target.** Build the work item and the
delegation primitive first. They are useful even with one agent. Add the lead
role when a single operator's context is the measured bottleneck — not before.
Keep C out of scope until there is evidence that two levels are insufficient.

### 4.6 Sequencing

| Phase | Work | Why first |
|---|---|---|
| 0 | Truthful search: sticky readiness, degraded evidence, provider health, fetch recovery | The agent cannot reason if its main external sense lies to it |
| 1 | Work item + delegation primitive + worker run contract | The smallest thing that makes "coordinate work" possible |
| 2 | Memory hierarchy: episodic layer, summary tree, hybrid retrieval behind the gate | A worker that cannot remember its own results is not worth delegating to |
| 3 | Project lead + task groups + status rollup | Only after delegation and memory are proven |
| 4 | Front-agent split, if needed | Only after the operator's context is measured as the bottleneck |
| 5 | Autonomous write path with quarantine, MCP trust mode | Removes the owner as the per-call bottleneck |

---

## 5. Risks and open questions

- **Search truthfulness is a product risk, not a bug.** An agent that says
  "search is broken" when the filter is strict loses the owner's trust in every
  other answer. Fix this before adding capability.
- **Memory quality is measured on a synthetic corpus.** The gate numbers are
  real but the corpus is generated. A realistic loader exists but was never run
  with an owner-supplied dataset. The first order of business for memory is a
  real long-horizon trace, not a new index.
- **Delegation multiplies cost and error.** Two agents can be wrong twice as
  fast. Verification has to land with the primitive, not after it.
- **The owner-approval model is a feature.** Removing it wholesale would make
  the agent unsafe. The recommendations keep approval for writes and replace it
  with budgets and audit for reads.
- **The three-bot cap and the two-wake cap are product decisions**, not
  accidents. A task-group layer needs a different concurrency model (workers
  are not bots), and that decision should be explicit.
- **Open question for the owner:** is the target one bot per topic, or one
  operator that spans topics? The answer changes whether memory is per-bot or
  shared, and whether the front agent is a new object or the existing bot.

---

## Appendix: evidence

Code references:

- `crates/eggui-server/src/tools/catalog.rs` — the catalog and surface masks.
- `crates/eggui-server/src/main.rs` — probe at 13131, availability at 13395,
  no-evidence payload at 12086, fetch gate at 12166.
- `crates/eggui-server/src/web_search.rs` — `is_weak` and `filter_evidence`.
- `crates/eggui-server/src/bots/context.rs` — composition caps.
- `crates/eggui-server/src/bots/compaction.rs` — 200 messages / 96 KiB,
  deterministic digest.
- `crates/eggui-server/src/bots/brief.rs` — the wake rule and the dream
  instructions.
- `crates/eggui-server/src/bots/wakes.rs` — `MAX_CONCURRENT_WAKES = 2`.
- `crates/eggui-server/src/search_worker.rs` — "never spawns another worker".
- `architecture/memory.md`, `architecture/mcp.md`, `architecture/bots.md`.

Live queries (read-only):

- `select count(*) from run_events where ... phase='filter'` — 337 filter
  events, 268 all-dropped.
- `select ... from bot_wakes` — 5 wakes, all completed.
- `select ... from memories / memory_proposals` — 20 items, 11 proposals, all
  expired.
- `provider_status` over the Eggsearch MCP endpoint — yahoo degraded, 32
  consecutive failures.

External sources consulted (search results, not vendored):

- arxiv.org/html/2602.06052v4 — memory substrate taxonomy.
- arxiv.org/html/2603.07670v1 — write–manage–read loop; summarisation drift.
- arxiv.org/html/2608.29606v1 — episodic + entity graph + hierarchical
  documentary memory; hybrid retrieval ablation.
- arxiv.org/html/2604.01707v3 — four-stage memory framework; H-MEM, MemoryOS,
  MemOS, Zep.
- aclanthology.org/2026.realm-1.35.pdf — Weighted Memory Tree.
- builder.aws.com/content/3AtvWf5Z0DfZLINb0E4iVFHWzeG — orchestration patterns;
  sub-agent versus tool.
- cloud.ibm.com/docs/pattern-multiagent-orchestration-architecture — coordinator,
  hierarchical, magentic patterns.
- arxiv.org/html/2605.13850v1 — two-dimensional agent design framework.
- preprints.org/manuscript/202604.2147 — multi-agent orchestration survey.
