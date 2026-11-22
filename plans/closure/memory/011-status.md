# Memory M011 — closure record

Status: **closed.**

Implementation commit: `0c823fb` (`feat(memory): rank persistent-agent reads and
reserve the episode tail`). No schema change; schema stays 46.

Plan: [Memory M011](../../implementation/memory/011-ranked-agent-memory-reads.md).

## What changed

- `Store::agent_memory_prompt_read` is the prompt-facing read. It keeps the
  owner oversight view in `agent_memory_bundle` (recency, LIMIT 100) and ranks
  the agent's own folder with `retrieve_memories_with_policy_parts` against the
  current work item, the active wake reason and the agent name.
- A folder in `off` mode injects nothing; `project_only` reads only its own
  rows; `inherit_global` also reads global memory. Autonomous-origin rows stay
  out of the trusted block and remain in the labelled quarantine segment.
- The bundle carries at most one episode and the highest installed summary node.
  `render_agent_memory_block` reserves at most 1,536 bytes for that tail before
  packing ranked memories, so a long specialist store cannot crowd it out.
- `insert_task_episode` records the terminal state and, only when already
  stored, the blocked reason, result summary, error code and evidence excerpt.
  A missing field is omitted; no provider call was added.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. A persistent agent's block is ranked; a newer recency-only distractor does not displace an older match | `agent_memory::tests::prompt_read_ranks_an_older_match_over_a_newer_distractor` asserts the oversight bundle is distractor-first while the prompt read is match-first and the distractor is absent |
| 2. Scope isolation, ephemeral exclusion, quarantine label, bot composition unchanged | `prompt_read_keeps_siblings_global_and_ephemeral_out`; `agents::tests::persistent_agent_context_includes_own_memory_and_ephemeral_gets_none`; `agent_memory_block_reserves_the_episode_tail_under_the_cap` checks the reference-data header, the unverified label and the 8 KiB cap |
| 3. A settled task episode carries stored outcome fields and no model text | The episode builder reads only `task_items.state`, `verification`, `blocked_reason` and `result_json` keys; no model call exists on the path |
| 4. Standard `memory_eval` unchanged; retrieval version stays 4 | `MEMORY_RETRIEVAL_VERSION` is untouched; the metric block below matches the pre-change numbers |

## Commands and results

```sh
cargo test --offline -p eggui-store -- --test-threads=1
# 255 passed; 0 failed

cargo test --offline -p eggui-server -- --test-threads=1
# 888 passed; 0 failed; 4 ignored

cargo test --offline -p eggui-server memory_evaluation_corpus_reports_m007_metrics -- --test-threads=1 --nocapture
# scenarios=163 answerable=139 paraphrase=22 adversarial=12 stored_items=612
# recall@5=0.905 recall@10=0.906 mrr@10=0.828
# paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
# scope_leaks=0 stale_current_hits=0 max_block_bytes=4042

cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean
```

## Migration and compatibility

No migration. Existing rows, folders and retrieval version 4 are unchanged. An
agent created before this change gains the ranked read on its next run; nothing
is backfilled. The owner oversight route still returns the recent bundle.

## Known risks and limits

- Relevance depends on the current item title and goal. An agent with no item
  and no wake queries by name only, so unrelated rows can be absent from the
  block. That is the intended trade: the block is a ranked read, not a dump.
- The episode/node tail is capped by bytes, not by count of relevance; an
  unrelated prompt falls back to the newest episode rather than omitting it.
- The large corpus was not re-run for this milestone because the scorer and
  retrieval version did not change; the Standard numbers are the gate.

## Recommendation

**Closed.** The ranked read, the bounded tail and the deterministic episode
enrichment meet every acceptance criterion with no schema or scorer change.
Handoff: M012 may add a time window to the same retrieval call without replacing
this ranking; M013 still requires M012 to close.
