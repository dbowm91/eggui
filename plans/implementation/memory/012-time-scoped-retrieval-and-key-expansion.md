# Memory M012 — Time-scoped retrieval and retrieval-key expansion

Status: **closed** at implementation commit `56834cf`. No schema. Repository baseline `fd9f245`, schema 46. Closure: [012-status](../../closure/memory/012-status.md).
Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable decisions: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Related: [Memory M005](005-retrieval-ranking-and-budget.md), [Memory M006](006-evidence-grounded-writes.md), [Memory M010](010-bot-memory-evaluation-at-scale.md), [M011](011-ranked-agent-memory-reads.md).
Primary class: quality.

## 1. Objective

Improve lexical retrieval for a months-long store without embeddings. Resolve a time phrase against the run clock and restrict candidates before ranking. Expand retrieval keys with entities and timestamps that are already in the grounded quote, so a paraphrase that shares a name or a date can find the row. Do not replace the stored content with a fact summary.

## 2. Readiness and dependencies

HARD: Memory M005, M006 and M010 closed. `valid_from_ms`, `valid_to_ms`, `retrieval_keys` and the Porter FTS index already exist.

INTERFACE: `retrieve_memories_with_policy_parts` and the extraction quote resolver. M011 calls this function as it exists. Any new time argument must be optional and default to today's behaviour, so M011 does not have to land first.

SOFT: M011. The two plans must not edit the weighted score in the same change.

OPERATIONAL: none. The realistic LongMemEval loader stays opt-in and is not a gate for this plan.

## 3. Inspected current-state evidence

- Temporal wording (`last week`, `last month`, `last year`, a four-digit year, and a small past-marker set) only decides whether superseded rows are eligible. It does not restrict `valid_from_ms` / `valid_to_ms`. A question about last March can still rank a fact from another year if the tokens overlap.
- `retrieval_keys` is an FTS column. Extraction does not systematically write the quote's entities and timestamps into it. Ranking therefore depends on title and content overlap.
- LongMemEval's published indexing results, not a local measurement, are the external reason to try this before a vector index: fact-augmented keys raised recall@k by 9.4% and downstream accuracy by 5.4% in that paper, and time-aware query expansion raised temporal recall by about 6.8–11.3% when a strong model expanded the query. Replacing the stored value with facts alone hurt overall question answering. This plan copies the indexing lesson, not a model query-expander, and it does not replace content. Source: <https://arxiv.org/html/2410.10813>.
- The local long-range clause is unmeasured. This plan must not treat that paper as a passed gate.
- M010's large corpus: paraphrase recall@5 `0.864`, miss rate `0.091`, still inside the M004 thresholds. A retrieval change that pushes the Standard paraphrase slice under `0.80` stops this milestone. It does not authorize M004.

## 4. Invariants and non-goals

Invariants:

- Scope isolation, evidence roles, the brief exclusion, and fail-open behaviour are unchanged.
- Superseded rows stay out of ordinary queries. A time window does not by itself resurrect history; the existing temporal-wording rule still does that.
- Content is not rewritten into a fact. Keys are additional index terms.
- No model call is added to retrieval or extraction. Key terms are taken from the already-resolved quote and the row's validity interval.
- Retrieval version stays 4 unless a weight changes. This plan must not change weights. If a version bump becomes necessary, stop.

Non-goals:

- A learned query expander, an embedding, or a graph store.
- Changing the 8 KiB or 12 KiB block caps.
- Deleting or hiding unused rows. That is M013.
- Vendoring LongMemEval or LoCoMo.
- Using an unmeasured external gain as acceptance. Acceptance is the local corpus.

## 5. Expected changes

Retrieval:

- When the query contains a resolvable range (`last week`, `last month`, `last year`, or a four-digit year) relative to the run clock, the candidate SQL adds a validity overlap with that range before ranking. An unresolvable phrase does not drop the lexical query.
- The existing temporal-history flag is unchanged. A range filter and a history flag are independent.

Extraction and owner writes:

- On insert, `retrieval_keys` gains normalized entity tokens and a `YYYY-MM` token from `valid_from_ms` when those strings occur in the grounded quote or the owner-supplied text. Keys stay bounded (the existing column; do not exceed its current practical length, and truncate with a recorded skip rather than failing the write).
- A backfill is a bounded maintenance job, one scope at a time, idempotent, and it does not rewrite `content`, `title`, or evidence. It updates keys only. It is not required for the read path to be correct.

No new table. FTS triggers already follow `retrieval_keys`.

## 6. Ordered work packages

1. Optional time-window argument, default off, with tests for overlap, open-ended validity, and an unresolvable phrase.
2. Key expansion at write time from the quote and the validity timestamp.
3. Bounded key backfill, coalesced like the existing maintenance job, refusing to run while memory is paused.
4. Standard `memory_eval` remeasure, including the temporal slice. Record the numbers in the closure record.
5. Docs.

## 7. Crash, cancel, error and concurrency semantics

A retrieval clock that cannot be resolved runs the unfiltered lexical query. A key backfill commits per row and is safe to rerun. A crash leaves the previous keys. Two backfills for one scope coalesce. Extraction failure still does not block chat. A key that fails the length bound is skipped for that token and the memory row is still stored.

## 8. Migration and compatibility

No migration. Existing keys remain valid. Import does not require the new tokens. Export format is unchanged because `retrieval_keys` is already portable.

## 9. Focused tests

- `last March` against a fixed clock does not return a July row with the same noun, and does return the March row.
- A query with no time phrase is unchanged from a fixture snapshot of the current SQL candidate set, aside from key-match rows the fixture explicitly adds.
- A wake brief token is still never written as a key or a memory.
- Key expansion does not copy a credential-like token. The existing credential refusal still runs first.
- A paused memory setting refuses the backfill.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server memory_eval -- --test-threads=1
cargo test --offline -p eggui-server -- --test-threads=1
```

Record Standard paraphrase recall@5, miss rate, and the temporal slice. If paraphrase recall@5 falls below `0.80` or the miss rate reaches `0.15`, the milestone stops. That result is evidence for a later gate review. It is not permission to implement M014.

## 11. Documentation

`architecture/memory.md` gains the time-window rule and the key-expansion rule, and says both are lexical. The M004 gate paragraph stays unauthorized.

## 12. Acceptance criteria

1. A resolvable time phrase restricts candidates by validity overlap, and an unresolvable phrase does not empty the query.
2. New writes carry entity and month keys taken from grounded text, and content is unchanged.
3. Standard `memory_eval` still meets the M004 thresholds. The measured numbers are in the closure record.
4. No embedding crate, no network fetch, and no retrieval-version bump.

## 13. Stop conditions

Stop if the time filter requires a model to interpret the phrase, if key expansion needs to rewrite content, or if the only way to pass the temporal tests is to change ranking weights. Stop rather than lower the M004 thresholds.

## 14. Closure and handoff

Closure record: `plans/closure/memory/012-status.md`. Handoff: M013 may exclude unused rows only after this filter is measurable on its own. M014 remains blocked regardless of this plan's numbers.
