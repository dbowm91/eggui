# 2026-12-01 — Bot memory, delegation and tool-use audit

Status: research only. This note proposes plans; it is not one, carries no status and
needs no closure record. It records what a read-only audit of the committed tree found,
with file evidence, so the plans that follow do not have to re-derive it.

## Scope and method

The owner asked for an audit of (1) the main bot memory system, (2) subagent and
delegation capability, and (3) overall tool-use capability, and then for implementation
plans where the findings justify them. The audit read the implementation, not only the
architecture documents: `memory.rs`, `bots/context.rs`, `agents.rs`, `tools/*`,
`web_search.rs`, the run loop in `main.rs`, and the relevant store functions. It changed
no code. The full gates were not re-run and the memory evaluation and canary fixtures were
not re-executed, so every number below is a code reading, not a measurement.

Baseline: HEAD `e11d6f7`, schema 60, migration `0060_bot_wake_supervision.sql` newest.

## What already holds

The three subsystems are mature and the findings below should be read against that.

- Memory has two scopes, a deterministic bounded renderer with per-segment budgets, a
  per-run snapshot, an evidence-grounded extraction path, a long-horizon evaluation
  harness, model-keyed profiles with a shadow gate and a canary that fails closed.
  `use_count` counts citations rather than injections, so the retrieval weight is earned
  (`crates/eggui-store/src/lib.rs:15081-15094`).
- Bot memory is the richer path: a 12 KiB harness-configurable block, separate owner-context
  and episode channels that cannot displace the conversation tail, per-section caps with
  `truncated` flags (`crates/eggui-server/src/bots/context.rs:475-560`), and maintenance
  that demotes rather than deletes.
- Delegation has attenuating tool sets, idempotency keys, cycle and slot checks against
  every ancestor, item-level budgets, replayable task events, and blackboard entries
  explicitly framed as untrusted evidence.
- Tool exposure is a single code-defined catalog (52 entries,
  `crates/eggui-server/src/tools/catalog.rs`) with a hard surface mask, hard requirements,
  one dispatch guard, and a completeness test. A refusal is a tool result, not a run
  failure.

## Findings

| ID | Subsystem | Finding | Evidence | Class |
|---|---|---|---|---|
| F1 | Delegation | The assembled agent context truncates its **tail**, dropping the child's own instructions and open messages first | `crates/eggui-server/src/agents.rs:2485-2491` | Correctness |
| F2 | Delegation | A child's structured result is readable once, at 2,000 characters, and the report message is closed immediately | `agents.rs:2792-2805`, `:3274-3352`; `crates/eggui-store/src/agents.rs:1498-1528`, `:6219-6272` | Capability |
| F3 | Tool use | `web_search` and `knowledge_brief` cut their payload at 12,000 characters with no marker | `crates/eggui-server/src/main.rs:14056-14059`, `14237-14240` | Correctness |
| F4 | Tool use | Every non-deep run, including bot wakes and agent runs, uses the ordinary-chat Standard search budget | `main.rs:15073`, `15480-15486`; `web_search.rs:186-197` | Capability |
| F5 | Tool use | Tool calls in one assistant turn execute strictly sequentially against a shared deadline | `main.rs:13236-13260` | Latency |
| F6 | Memory | Episodes older than the five-line prompt tail are unreachable to the model; `memory_search` searches `memories` only | `main.rs:13578-13690`; `crates/eggui-store/src/lib.rs:4186-4225`, `:4365`, `:4376` | Capability |
| F7 | Tool use | Dispatch is a 500-line string if-chain beside a 52-entry catalog and a separate definition map | `main.rs:13236`, `:6310-6370` | Maintainability |
| F8 | Memory | Chat and bot memory packing are two renderers with different budgets, headers and disclosure rules | `memory.rs:178-323`; `bots/context.rs:475-560` | Maintainability |
| F9 | Delegation | `build_agent_context` reads the spend and the wake reason twice per composition | `agents.rs:2400-2410`, `:2340-2352` | Trivial |
| F10 | Memory | `memory_embeddings` and `memory_embedding_model` exist but nothing outside tests and migrations reads or writes them | store `agent_memory.rs:875-900`; no production caller | No action |

## Detail

### F1 — the agent context cap is applied to the wrong end

`build_agent_context` pushes sections in this order: agent identity, parent, current item,
group, blackboard (3,650 bytes), candidate notes, agent memory (up to 8 KiB,
`agents.rs:2202-2210`), playbooks, the child's `Instructions:`, the tool policy, the
budget line, the memory-write instruction, and up to 20 open internal messages. It then
joins them and, above 16 KiB, keeps the first 15,900 characters and appends `[truncated]`
(`:2485-2491`).

The delegated goal alone may be 8,000 characters (`delegate_agent` schema), the blackboard
is 3,650, and the memory block 8 KiB, so the cap is reachable before the instructions are
pushed. When it is, the child loses the sentence that says what to do and the messages
that say who is asking, and the marker does not say what went missing. Bots M017 asserted
that "handoff caps stay" and tested reports and wake reasons; it never asserted that a
maximal optional context leaves the required sections intact.

### F2 — the parent's memory of delegated work is one wake line

`report_agent_item` stores up to 32 KiB of structured result on the item and inserts a
report whose body is only the `summary` field, cut to 16,000 characters
(`crates/eggui-store/src/agents.rs:1521-1525`). `handle_report_parent` wakes the parent
with `wake_reason`, which is that body cut to 2,000 characters
(`crates/eggui-server/src/agents.rs:2792-2805`), then closes the message immediately in the
same handler. `build_agent_context` renders only `status = "open"` messages, so the report
never appears in the parent's context again.

The full result is returned only as the response to `task_verify`
(`crates/eggui-store/src/agents.rs:6219-6272`), that is, after the decision. A parent is
therefore asked to verify 32 KiB of evidence from a 2,000-character summary, and cannot
re-read a result it saw once. The owner console and the task-group export can read
`result_json` (`crates/eggui-server/src/agents.rs:1268`); the model has no such path.

### F3 — two tool payloads are cut without disclosure

`web_search` and `knowledge_brief` end with `.chars().take(MAX_TOOL_PAYLOAD_CHARS)`
(12,000) and no marker (`main.rs:94`, `:14056-14059`, `:14237-14240`). A search payload
carries up to eight cards with a snippet and two excerpts, so it can exceed the cap; the
last cards vanish and the model reads a complete-looking list. `web_fetch` is the
exception: each per-URL body goes through `truncate_payload`, which appends `…`
(`:8126-8133`), so its final cut is only a backstop. `memory_search` cuts at 8 KiB after
breaking on a byte threshold, so it can end mid-item.

Commit `b8660a4` fixed exactly this defect class one layer up, for the upstream brief's
`budget_exhausted` and `truncated` flags. The final transport cut was not covered.

### F4 — autonomy inherits a chat-shaped execution budget

`dispatch_run` selects `ResearchBudget::deep_exhaustive` only for explicit deep research
and `ResearchBudget::standard` for everything else (`main.rs:15073`, `:15480-15486`). Bot
wakes (`bots/wakes.rs:706`) and agent runs (`agents.rs:1637`) enter through the same
`spawn_dispatch_run`, so a wake gets 16 provider requests, 14 tool calls, 6 searches and
8 fetches (`web_search.rs:186-197`, `:234-237`) and a wall clock taken from
`web_search_standard_deadline_seconds`, default 180 s, clamped 60–600 (`main.rs:15422-15429`).

ADR-0009 says its scope is "regular web search in ordinary chat". Applying the Standard
profile to autonomous surfaces was never decided; it is a default that leaked. The Daily
token budget bounds spend, but the per-run envelope bounds what one wake can finish, and
it is not configurable on any surface.

### F5 — tool calls are serial

`execute_tool_calls` takes `Vec<ToolCallReady>` and awaits each handler in a `for` loop
(`main.rs:13236`). Independent read-only calls — several fetches, workspace reads,
attachment reads — are serialised against a shared deadline. `web_fetch` softens this by
accepting a URL array, but providers frequently emit several separate calls in one turn.
The handlers also mutate a shared `ToolRunState`, so concurrency is a state-partitioning
problem, not a wrapper.

### F6 — episodes are stored but not searchable

Episodes are written for bot wakes, agent wakes and long agent chats
(`insert_bot_wake_episode`, `insert_wake_episode`, `insert_chat_episode`) and retained by
retention class with a 20,000-episode default quota. Only the newest five enter the prompt
(`bots/context.rs:46-49`, `:505`), filtered to `hot` and `warm`
(`crates/eggui-store/src/agent_memory.rs:316-340`). `memory_search` resolves to
`retrieve_memories_with_harness`, whose candidate queries read `memories` only
(`crates/eggui-store/src/lib.rs:4365`, `:4376`). There is no FTS index over
`memory_episodes`.

The result is an asymmetry in a system built for long-running continuity: the bot stores
what it did, the owner can inspect it, and the bot cannot recall it once it falls out of a
five-line tail.

### F7, F8, F9

F7: adding a tool edits the catalog, `tool_definition_candidates` and the dispatch chain;
the completeness test covers the first two only. F8: `memory.rs::render_block` and
`bots/context.rs` implement packing, ordering, sanitising and disclosure twice with
different rules, which is why a disclosure fix has to be written twice. F9: the budget
sentence calls `agent_spent_today` twice and the retrieval block calls
`active_agent_wake_reason` twice.

### F10 — the embedding channel is scaffolding, and already gated

`memory_embeddings` and `memory_embedding_model` exist, with delete triggers, but no
production path writes or reads a vector. `plans/research/2026-11-22-harness-local-embeddings.md`
already refuses to enable the channel before the M004 gate and names six concrete
prerequisites (the store merge seam, a defaulted dense score component, a maintenance job
kind, update invalidation at every write site, a scope column, and a definition of the
embedded text). This audit adds nothing and authorises nothing.

## Proposed plans

| Plan | Finding | Scope |
|---|---|---|
| [Tools M002](../implementation/tools/002-tool-result-integrity.md) | F3 | One bounded-payload helper; every cut names the omission and how to get more |
| [Tools M003](../implementation/tools/003-concurrent-tool-execution.md) | F5, F7 | Extract read-only branches into effect-returning handlers, then execute consecutive read-only calls concurrently, order preserved |
| [Autonomy A012](../implementation/autonomy/012-delegated-handoff-legibility.md) | F1, F2, F9 | Per-section context caps with required sections first; a bounded `read_task_result` path for ancestors |
| [Bots M024](../implementation/bots/024-surface-run-budgets.md) | F4 | Bot and agent runs use the existing Thorough profile; chat and deep research unchanged |
| [Memory M028](../implementation/memory/028-episode-retrieval.md) | F6 | An episode FTS index and an episode source in `memory_search`, same scope gate |

## Deliberately not proposed

- **Dense retrieval.** M014 remains blocked by the M004 gate. Nothing here authorises a
  model, a dependency or a download.
- **A synchronous join for delegation.** "Delegate five, then collect" has no bounded wait
  primitive. Adding one changes the wake model rather than repairing it, so it needs an ADR
  before a plan.
- **Prompt-schema cost.** Every provider round re-sends every enabled definition
  (`main.rs:6362-6370`). Whether that is material depends on provider caching and on
  measurement the tree does not have; measure before planning.
- **Tool analytics, per-tool quotas, per-conversation policy.** Out of scope for all three
  subsystems today.
- **Unifying the two memory renderers.** Recorded as a handoff in Memory M028. It is a
  refactor with no user-visible change and should follow the retrieval work, not lead it.

## Documentation drift recorded, not fixed

`architecture/tools.md` describes the agent surface as seven tools; the catalog has
seventeen agent-surface entries (`delegate_agent` through `task_verify`, plus
`memory_harness_log` and `memory_remember`). `architecture/agents-console.md` still
describes route gaps dated 2026-11-20. Both are documentation defects; they are not
milestones and no plan here depends on them. A future docs pass should reconcile them with
the route table and the catalog.

## Limits

- No gate was executed for this note; the plans carry their own verification commands.
- The audit did not re-run `memory_eval`, the canary fixtures or the browser suite.
- The extraction guard ("assistant text from a tool-bearing run is rejected") was taken
  from `architecture/chat-flow.md`, not re-derived from `memory_worker.rs`.
- Line numbers are HEAD `e11d6f7` and will drift; the plans cite function names beside the
  line numbers for that reason.
