# A005 — Memory for persistent agents: closure record

Status: **implemented; the lexical half is closed, the dense channel is deferred by the M004 gate** (2026-11-20).
Plan: [A005 — Memory for persistent agents](../../implementation/autonomy/005-memory-hierarchy-and-hybrid-retrieval.md).
Architecture: [Memory](../../../architecture/memory.md), [Agents](../../../architecture/agents.md).
Decision: [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).

Implementation commit: **none**. No commit or push was made; the designated checkout is `main` at `f1b0ffa` and every implementation change remains uncommitted.

## Delivered scope

- **Schema 43** adds the episodic layer, the summary tree and the derived-vector table, plus cleanup triggers so a derived vector can never outlive its source row (`crates/eggui-store/migrations/0043_agent_memory.sql`, registered at `crates/eggui-store/src/lib.rs:13026`, `SCHEMA_VERSION` is now 44 after A006 (`crates/eggui-store/src/lib.rs:51`)).
- **Three episode writers**, each inside the transaction of the state change it describes:
  - task settle — `crates/eggui-store/src/agents.rs:3527` (verification) and `:3552` (owner waiver);
  - wake settle — `crates/eggui-store/src/agents.rs:1298`;
  - chat settle, at the 96 KiB text threshold — `crates/eggui-store/src/lib.rs:13169`.
  The writer itself is `crates/eggui-store/src/agent_memory.rs:182` (`insert_task_episode`), `:225` (`insert_wake_episode`) and `:408` (`insert_chat_episode`).
- **The summary tree** is written with the installed summary in the same transaction: a level-1 node for the compacted span and a level-2 project node (`crates/eggui-store/src/lib.rs:7637`, `:7759`). The writer upserts and increments `version` on every change (`crates/eggui-store/src/agent_memory.rs:350`), so the drift guard and the 4 KiB cap still apply.
- **Memory scope is the agent folder, not the group.** A persistent agent's folder is created with the agent and is `project_only` (`crates/eggui-store/src/agents.rs:640`, `:759`). An ephemeral agent has no folder, no extraction job and no memory block.
- **Oversight is read-only and scoped.** `can_view_agent_memory` and `agent_memory_bundle` live in `crates/eggui-store/src/agent_memory.rs:86` and `:108`; the owner route is `GET /api/v1/agents/{id}/memory` (`crates/eggui-server/src/main.rs:1114` → `crates/eggui-server/src/agents.rs:108`). The server test `memory_oversight_route_allows_root_and_refuses_sibling` (`crates/eggui-server/src/agents.rs:3368`) proves a root may read a descendant's memory and a sibling may not.
- **Settings for the deferred channel** — `memory_hybrid_enabled = 0`, `memory_embedding_model = ''`, `memory_second_pass_enabled = 1` — are typed and readable/writable through the store (`crates/eggui-store/src/agent_memory.rs:359`–`:391`).
- **The owner surface** is a read-only panel: `web/src/lib/api.ts:1390` (`getAgentMemory`), `web/src/lib/components/agents/AgentMemoryPanel.svelte`, wired into `web/src/lib/components/agents/AgentsPage.svelte:170` with a page test at `web/src/lib/components/agents/AgentsPage.test.ts:68`.
- **Documentation**: `architecture/memory.md:499` and `:526` record the agent scopes, the episode and summary model and the lexical-only decision; `architecture/agents.md:140` records the memory-per-kind rule.

## Deliberate deferrals (decisions, not gaps)

- **The dense channel is off.** No embedding provider is configured on this machine and the M004 retrieval gate has not been re-measured, so `MEMORY_RETRIEVAL_VERSION` stays **4** and hybrid retrieval is not wired. The `crates/eggui-integrations/src/embeddings.rs` adapter the plan names is therefore not written; the plan makes it conditional on a configured provider. Retrieval behaves exactly as version 4 with no provider, which is acceptance criterion 5.
- **The second pass is not implemented.** `memory_second_pass_enabled` is stored and defaults to 1, but no second-pass expansion runs. It is recorded as unimplemented in `architecture/memory.md:526` rather than left implied.
- **Export format 9 is A008's work, not A005's.** A005's plan names format 9 for episodes and nodes; [ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md) and [A008](../../implementation/autonomy/008-portable-export-and-archive.md) put the agent sections in format 8 and reserve 9 and 10 for the A005 and A006 extensions. The exporter was left untouched by this pass so the ladder is implemented once, in order, by A008: **8** = bots/agents/groups/items/events/messages/notes/blackboard, **9** = plus A005's episodes and summary nodes, **10** = plus A006's `origin`/`status`. Import accepts 1..=10.

## Acceptance evidence

| # | Criterion | Evidence / classification |
|---|---|---|
| 1 | A lead and a persistent subagent each have their own memory; an ephemeral subagent has none. | **Store pass.** Agent folders are created `project_only` (`crates/eggui-store/src/agents.rs:640`, `:759`); the store suite passed the agent-scope and cascade tests. |
| 2 | A task and a wake produce one bounded episode per persistent agent. | **Store pass for the writers; the chat threshold path is not separately asserted.** `insert_task_episode` and `insert_wake_episode` are called inside the settling transactions (`agents.rs:3527`, `:3552`, `:1298`), and the writers are idempotent per `(agent_id, source, source_id)` (`agent_memory.rs:174`). |
| 3 | A repurposed lead keeps its memory; a superseded lead keeps it read-only; a moved specialist keeps it and the destination parent can read it. | **Partly proven.** `move_agent` preserves `folder_id` so the memory travels, and A004's E2E asserted the folder id is unchanged across a move (`plans/closure/autonomy/004-status.md`, criterion 5). Repurpose/supersede memory behaviour and the destination parent's read scope are **not separately asserted**. |
| 4 | The root can read a descendant's memory through the API but never injects it silently. | **Store + server pass.** `memory_oversight_route_allows_root_and_refuses_sibling` (`crates/eggui-server/src/agents.rs:3368`). The root's own context builder is unchanged. |
| 5 | With no embedding provider, retrieval behaves exactly as version 4. | **Pass by construction.** Hybrid is off, `MEMORY_RETRIEVAL_VERSION` is 4, no new provider call is added to the hot path. |
| 6 | With a provider, the hybrid matrix is measured and the gate decision is recorded. | **Deferred.** No provider is configured; the gate decision recorded is "not measurable here, dense channel stays off". |
| 7 | Memory is host-side and never mounted in the shared VM. | **Pass by construction.** The schema adds no VM surface; the memory database, folders and FTS index stay on the host and are reached only through the harness API. |
| 8 | Notes are delegation aids, not memory. | **Pass.** `agent_notes` is a separate table from `memories` and no note enters retrieval. |
| 9 | Moving an agent carries its memory; the destination parent gains oversight scope. | **Partly proven.** The folder travels (A004 E2E); the destination-parent oversight scope is **not separately asserted**. |
| 10 | All gates pass. | **Partial at the time of this record; the web gap is now closed.** Store and server Rust gates passed; the web unit suite had **one** failure — the A005 memory-panel assertion in `web/src/lib/components/agents/AgentsPage.test.ts:69` — which A007 owned and fixed. The whole line is green now; see the roadmap's final line gates. |

## Verification

| Command / check | Result |
|---|---|
| `EGGUI_DATA_DIR=target/… EGGUI_CONFIG_DIR=target/… cargo test -p eggui-store` | **233 passed, 0 failed.** A later run over the combined A004+A005 tree passed **239**. |
| `EGGUI_DATA_DIR=target/… EGGUI_CONFIG_DIR=target/… cargo test -p eggui-server` | **872 passed, 1 failed, 4 ignored.** The single failure is the pre-existing, load-sensitive `tests::build_software_returns_the_compact_result_and_persists_the_session` (it asserts `Elapsed: 0s` and saw `1s` under load); its **isolated rerun passed 1/1**. It is not an A005 test. |
| `npm run check` (`svelte-check`) | **Pass: 0 errors, 0 warnings.** |
| Vitest (Node 22) | **998 passed, 1 failed (999).** The failure is A005's own memory-panel assertion; the host Node is v20 and cannot even collect the suite, so the Node 22 invocation is required: `PATH=/opt/homebrew/bin:$PATH npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2`. |
| Scoped `rustfmt --edition 2024` on the A005-owned files, `git diff --check` | **Pass.** The four files with pre-existing formatting drift (`crates/eggui-integrations/src/openai.rs`, `crates/eggui-server/src/bots/mod.rs`, `crates/eggui-server/src/pets.rs`, `crates/eggui-server/src/questions.rs`) were not touched. |

## Known gaps

1. The A005 memory-panel vitest assertion failed at the time and A007 owned the fix; it now passes (`web/src/lib/components/agents/AgentsPage.test.ts`, 3 tests).
2. **Closed.** The wake and chat episode hooks now have row-level assertions: `completed_agent_wake_writes_wake_episode` (crates/eggui-store/src/agents.rs) and `completed_agent_chat_run_writes_chat_episode` (crates/eggui-store/src/agent_memory.rs) read the episodes back and check the agent, the source and the item key. The store suite is 247 tests.
3. Repurpose/supersede memory behaviour and the destination-parent oversight scope are implemented but not separately asserted by a test.
4. The dense channel, the embedding adapter and the second pass are deferred behind the M004 gate and a configured provider.
5. Export of episodes and summary nodes (format 9) is A008's work and is **not** in this record.

## Owner decision on the dense channel

On 2026-11-20 the owner confirmed that the dense retrieval channel **stays
deferred** behind the M004 gate. The lexical half of this milestone is the
delivered scope; no embedding adapter is added on this line and M004 is not
authorised here. The dense channel therefore stays a deliberate deferral, not
an open defect.

## Handoff

- A006 owns the write path: `memory_remember`, the quarantine label and the `origin`/`status` widening of the `memories` table (schema 44).
- A007 owns the owner-facing memory panel and the console.
- A008 owns the export ladder, including format 9 for episodes and nodes.

## Final line gates

The whole A001–A008 line was gated together after this milestone landed. The
current numbers are in the roadmap's
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates); the
table above is this milestone's own point-in-time measurement.
