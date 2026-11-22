# Memory M011 — Ranked reads for persistent agents

Status: **closed** at implementation commit `0c823fb`. No schema. Repository baseline `fd9f245`, schema 46. Closure: [011-status](../../closure/memory/011-status.md).
Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable decisions: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Related closed work: [A005](../autonomy/005-memory-hierarchy-and-hybrid-retrieval.md), [Memory M005](005-retrieval-ranking-and-budget.md), [Memory M010](010-bot-memory-evaluation-at-scale.md).
Primary class: quality.

## 1. Objective

Make a persistent lead or subagent read its own memory the way a bot already does: a task-ranked, bounded block, not the most recently updated rows. Enrich the deterministic episode a settled task leaves behind so the parent can learn the outcome, not only the title. Do not add a provider call, an embedding, or a shared team memory.

## 2. Readiness and dependencies

HARD: Memory M005 and Autonomy A005 closed. The retrieval function and the agent folder policy exist.

INTERFACE: `retrieve_memories_with_policy_parts`, `MEMORY_BLOCK_BYTES` (8 KiB), `agent_memory_bundle`, `render_agent_memory_block`, `insert_task_episode`. M012 may add an optional time window later; this plan calls the function as it exists and must not edit the scorer.

SOFT: M012 and M013. This plan does not wait for them.

OPERATIONAL: none. No provider, no dataset, no network.

## 3. Inspected current-state evidence

- A bot wake retrieves. `bots/context.rs` calls `retrieve_memories_with_policy_parts` and packs a ranked block. A lead does not. `build_agent_context` (`crates/eggui-server/src/agents.rs`) loads `agent_memory_bundle` and renders it when `lifetime == "persistent"`, `state == "active"` and `superseded_by` is null.
- `agent_memory_bundle` selects memories with `ORDER BY updated_at_ms DESC, id LIMIT 100`, then episodes by end time, then summary nodes by level. `render_agent_memory_block` packs memories, then episodes, then nodes into `MEMORY_BLOCK_BYTES` (8 KiB, `crates/eggui-server/src/memory.rs`). A long specialist store shows whatever was touched last. The summary tree can be crowded out.
- An ephemeral agent has no folder. The same builder emits no `AGENT MEMORY` block. `delegate_agent` refuses `memory_search` for an ephemeral child.
- `insert_task_episode` (`crates/eggui-store/src/agent_memory.rs`) writes `Task verified: {title}` plus a result summary when `result_json.summary` exists. It does not record a failure, an error code, or the stored evidence excerpt. ADR-0027 forbids a model call on this path.
- Quarantine stays a separate labelled segment, capped at two items and 2 KiB. Notes and blackboard entries are not memories.
- Retrieval version is 4. Hybrid is off. This plan does not change that.

## 4. Invariants and non-goals

Invariants:

- A persistent agent reads and is injected only from its own folder. A sibling, a parent, and global memory stay out unless that folder's own `memory_mode` is already `inherit_global`. Leads are created `project_only`; this plan does not change that default.
- The root's bot composition is unchanged. Descendant memory is still not injected into the root prompt.
- The block remains reference data, not instructions, and stays within 8 KiB including the unverified segment.
- Episodes stay deterministic, idempotent on `(agent_id, source, source_id)`, and capped at 4 KiB. No provider call is added to the write or the retrieval hot path.
- Fail-open: a retrieval error omits the block and does not fail the agent run.
- Incognito, deep research, and a folder whose mode is `off` still inject nothing.

Non-goals:

- Embeddings, a vector index, or `MEMORY_RETRIEVAL_VERSION` 5. That is M014, and it is blocked.
- Time-range filters and retrieval-key expansion. That is M012.
- Hiding unused items. That is M013.
- A shared team memory, or copying a child's folder into the parent.
- Model-written episodes. A thin deterministic episode is a defect of content, not a reason to call a model.
- Changing quarantine caps, proposal apply rules, or the owner oversight route.

## 5. Expected changes

Server, no migration:

- `build_agent_context` builds the trusted block from `retrieve_memories_with_policy_parts` for the agent's folder, with the query taken from the active item title and goal, the wake reason when one is present, and the agent's name. It does not scan the 100 most recently updated rows for injection.
- Episodes and summary nodes are candidates in that same retrieval only when their text is in the FTS index or they are explicitly pinned into a reserved segment. If they are not FTS-indexed today, the builder reserves at most 1,536 bytes for the newest relevant episode and the highest installed summary node after the ranked memories, still inside the 8 KiB cap. Do not dump the LIMIT 100 lists.
- The unverified quarantine segment stays last, labelled, and inside the existing 2 KiB reserve.
- `memory_search`, when granted, remains scoped to the same folder. An ephemeral child still cannot receive it.
- `insert_task_episode` and `insert_wake_episode` include the terminal state and, when already stored, the error code and the evidence excerpt. They still do not call a provider. A missing field is omitted, not invented.

No HTTP change. The oversight route may keep returning the recent bundle for the owner; that view is not the prompt.

## 6. Ordered work packages

1. Ranked injection for a persistent agent, with a test that a newer unrelated row does not outrank an older query match.
2. Reserved episode and summary tail inside the same 8 KiB cap, without a LIMIT 100 dump.
3. Deterministic episode enrichment from stored fields only.
4. Docs: `architecture/memory.md` and `architecture/agents.md` describe the ranked read. Closure record.

## 7. Crash, cancel, error and concurrency semantics

Retrieval failure omits the block and records nothing new. Episode enrichment stays in the existing settle transaction: both the state change and the episode commit, or neither does. A replay of the same source id does not insert a second episode. Two agent runs do not share a folder write. Cancelling a run does not write an episode for a task that did not settle.

## 8. Migration and compatibility

No migration. Existing rows, folders, and retrieval version 4 are unchanged. An older export still imports. Agents created before this plan gain the new read on their next run; nothing is backfilled.

## 9. Focused tests

- A lead with an old matching item and a newer distractor sees the match in the block.
- A sibling's item and a global item are absent when the folder is `project_only`.
- An ephemeral agent still has no block and cannot be given `memory_search`.
- The rendered block is at most 8 KiB and still carries the reference-data header and the unverified label when a quarantined row exists.
- A failed item's episode names the stored error and does not invent a quote.
- A bot wake snapshot is byte-identical to the pre-change composition for a fixture that does not use the agent builder.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server -- --test-threads=1
cargo test --offline -p eggui-server memory_eval -- --test-threads=1
```

The Standard `memory_eval` numbers must not move, because this plan does not change the scorer. A move stops the milestone.

## 11. Documentation

Update `architecture/memory.md` (agent memory) and `architecture/agents.md` (memory per agent). State that the owner bundle is an oversight list and the prompt is a ranked read. Do not describe hybrid retrieval as enabled.

## 12. Acceptance criteria

1. A persistent agent's prompt block is ranked against its current item or wake reason, and a recency-only distractor does not displace a matching older item inside the 8 KiB cap.
2. Scope isolation, the ephemeral exclusion, the quarantine label, and the bot composition are unchanged.
3. A settled task episode carries stored outcome fields and no model-authored text.
4. Standard `memory_eval` is unchanged. Retrieval version remains 4.

## 13. Stop conditions

Stop if the change requires a schema rebuild, a provider call on the hot path, injection of another agent's folder, or a retrieval-version bump. Stop if making episodes useful seems to require a model call; that contradicts ADR-0027 and is out of scope.

## 14. Closure and handoff

Closure record: `plans/closure/memory/011-status.md`. Handoff: M012 may add a time window to the same retrieval call without replacing this ranking. M013 must not land in the same change, because eligibility and injection shape have to be measured separately.
