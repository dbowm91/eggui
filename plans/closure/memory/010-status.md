# Memory M010 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. **No schema change** — the harness and the documentation only.

Plan: [Memory M010](../../implementation/memory/010-bot-memory-evaluation-at-scale.md).

## Gate decision

**M004 remains unauthorized.**

| Rule | Threshold | Measured (large corpus) | Result |
|---|---|---|---|
| realistic paraphrase recall@5 | `< 0.80` | `0.864` | not met |
| realistic paraphrase miss rate | `>= 0.15` | `0.091` | not met |
| long-range recall@5 | `< 0.60` with a `0.20` gap | `n/a` — no dataset supplied | unmeasured |

The decision rests on the first two rows: both are above and below their
thresholds respectively. The long-range clause could not be evaluated because no
LongMemEval/LoCoMo file was present, and an unmeasured clause cannot authorize a
change. Lexical retrieval does degrade with scale — paraphrase recall falls from
`0.955` to `0.864` and the miss rate doubles to `0.091` — so the margin shrank
from `0.155` to `0.064` of recall. A further order of magnitude in history size is
the condition that would justify re-measuring.

## Implementation scope

- `CorpusScale { Standard, Large }`. `Standard` is the CI gate; `Large` is
  `#[ignore]`d and opt-in.
- `Standard`: 163 scenarios / 612 stored items, 216 distractors per focus scope.
  It gains a four-probe **bot** slice over the previous 159/606 corpus.
- `Large`: 317 scenarios / 4,436 stored items, 2,000 distractors per focus scope.
  `cycle_probes` repeats the four ability slices and ranking three times, marking
  each copy in the title, content and query so titles stay unique; the gate slices
  (paraphrase, adversarial, abstention) are never repeated, so their numbers stay
  comparable across scales.
- The bot slice queries with the composition's `<trigger>: <reason>` hint
  (`"timer: disk full on /var"`, `"task: check failed: deploy"`,
  `"standing: review the changelog"`) and seeds one target plus one unrelated
  item per probe. A fourth probe queries the planted `ZQX-BRIEF-TOKEN` and must
  retrieve no ordinary memory.
- `metric_block` and `diagnostics` report `bot=` and a `slice bot:` line beside
  the existing per-ability numbers.
- `memory_eval_longmemeval_local` is an ignored test that reads
  `EGGUI_MEMORY_BENCH_DIR`, parses `longmemeval_s.json` and/or `locomo.json` with a
  tolerant key-based parser, stores each turn as one memory item, queries through
  `retrieve_memories_with_policy`, and reports recall@5/10 and MRR@10 per ability
  with `n`. A missing file prints `memory_eval: no dataset at <path>, skipped`; a
  malformed file panics with the path in the message; nothing is downloaded and
  nothing is vendored.
- `the_wake_replay_bounds_outcomes_and_proves_the_hint_changes_recall` composes
  the wake profile over a fixture and measures prompts and retrieval, not model
  quality.
- The live qualification protocol is written in this record (§Live protocol) but
  **was not run**: it needs a live provider and twenty wakes, which this
  environment does not have. It is never reported as CI.

## Standard corpus numbers

```text
scenarios=163 answerable=139 paraphrase=22 adversarial=12 stored_items=612
recall@5=0.905 recall@10=0.906 mrr@10=0.828
paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
adversarial_recall@5=0.000
ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000 bot=1.000
scope_leaks=0 stale_current_hits=0 max_block_bytes=4042
retrieval_p50_us=3531 retrieval_p95_us=4258
slice bot: probes=4 recall@5=1.000 recall@10=1.000 misses=0 leaks=0
```

The three answerable bot probes retrieve their item in the top 5; the absence
probe retrieves no ordinary memory and no result title contains the planted token.

## Large corpus numbers

```text
corpus=large scenarios=317 answerable=293 paraphrase=22 adversarial=12 stored_items=4436
recall@5=0.947 recall@10=0.952 mrr@10=0.869
paraphrase_recall@5=0.864 paraphrase_recall@10=0.909 paraphrase_miss_rate=0.091
adversarial_recall@5=0.000
ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000 bot=1.000
scope_leaks=0 stale_current_hits=0 max_block_bytes=4237
retrieval_p50_us=5686 retrieval_p95_us=10493
```

Slice sizes at the large scale: regression 33, ie 60, mr 45, ku 45, tr 36,
ranking 45, paraphrase 22, adversarial 12, abstention 15, bot 4.

## Realistic loader result

**Recorded skip.** No dataset was supplied, so the ignored test printed
`memory_eval: no dataset at /tmp/bench_empty, skipped` and returned. The parser
and scorer are covered by `the_realistic_parser_maps_a_two_session_fixture`, which
writes a two-session LongMemEval-shaped file into a temporary directory, asserts
the parse (one instance, two turns, ability `multi-session`, one target), runs the
scorer (`n=1`, recall@10 > 0), and asserts that a malformed file panics and a
missing file returns `None`.

## Wake replay

```text
replay productive_rate=0.500 duplicate_tool_labels=1 tokens_per_productive_wake=n/a
```

- The composed wake prompt contains no `ZQX-BRIEF-TOKEN`, even though the brief is
  stored as a user message in the same branch.
- With the `timer: disk full on /var` hint the memory section carries the disk
  item and not the release-train item; with no hint the bot name alone retrieves
  neither; with a release-train reason it carries that item instead.
- Section order is `summary, continuity, outcomes, tail, memory`; the outcomes
  section is within its 2 KiB cap and the whole prompt within 68 KiB.
- Two adjacent fixture wakes with the same tool label produce
  `duplicate_tool_labels = 1`; one of two wakes is productive, so
  `productive_rate = 0.500`. The fixture has no ledger rows, so
  `tokens_per_productive_wake` reports `n/a` rather than zero.

## Live protocol (written, not run)

Twenty wakes on a throwaway bot with one fixed model: ten with the memory block
enabled and ten with it removed, same wake set. Record per arm: productive rate,
duplicate tool labels across adjacent wakes, owner interventions, tokens per
productive wake, and one qualitative sentence. Cancel on the first failed run and
record it as cancelled, never as a result. Delete the bot afterwards. No secrets,
no owner data and no dataset content in the record. This was not executed: it
requires live provider calls, and the milestone's deterministic gates do not.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Standard stays deterministic and provider-free | `metrics_block_is_stable_across_runs` (two runs, normalized latency line) |
| Standard keeps the gate slices and counts | `memory_evaluation_corpus_reports_m007_metrics` |
| Large meets its minimums | `memory_evaluation_large_corpus_meets_its_minimums` (ignored) |
| The bot slice retrieves the reason item | `the_bot_slice_retrieves_the_reason_item_and_never_the_brief_token` |
| A brief token is never retrieved as a memory | same test, plus the replay's prompt assertion |
| The loader skips cleanly when absent | recorded skip above; `parse_bench_file` returns `None` |
| The parser maps a two-session fixture and reports `n=1` | `the_realistic_parser_maps_a_two_session_fixture` |
| A malformed dataset fails with the path | same test |
| The replay bounds outcomes and proves the hint changes recall | `the_wake_replay_bounds_outcomes_and_proves_the_hint_changes_recall` |
| The decision is written with its numbers | this record and `architecture/memory.md` |

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets -- -D warnings           -> clean
cargo test --workspace --all-targets -- --test-threads=1
  -> 923 passed, 0 failed, 2 ignored (14 core, 27 integrations,
     687 server + 2 ignored, 195 store)
cargo test -p eggui-server --bin eggui -- --nocapture --test-threads=1 \
  memory_evaluation_corpus_reports_m007_metrics                 -> standard block above
cargo test -p eggui-server --bin eggui memory_evaluation_large_corpus_meets_its_minimums \
  -- --ignored --nocapture --test-threads=1                     -> large block above (32.2 s)
EGGUI_MEMORY_BENCH_DIR=/tmp/bench_empty cargo test -p eggui-server --bin eggui \
  memory_eval_longmemeval_local -- --ignored --nocapture         -> skipped
npm --prefix web run check                                      -> 0 errors, 0 warnings
npm --prefix web run test                                       -> 69 files, 844 tests passed
npm --prefix web run build                                      -> success (pre-existing chunk warning)
```

No browser gate: the plan states the harness is server-side.

## Divergences from the plan

- `Standard` is 163/612 rather than 159/606 because the bot slice is part of the
  CI corpus, not a separate opt-in. The four extra probes are cheap (about 0.2 s)
  and the slice is the Bots M012 contract; keeping it out of CI would mean the
  contract is only measured on request.
- `Large` repeats the ability slices three times rather than inventing new probe
  families. The value of the large corpus is the distractor population (2,000 per
  scope), not more hand-written scenarios; repeating the existing ones with a
  cycle marker keeps the per-probe structure and the determinism.
- The plan's long-range clause is unmeasured (no dataset). The record says so
  rather than substituting a proxy.
- The plan asked for check names in the bot slice. The slice uses wake reasons and
  a trigger; check names are covered by the Bots M011 check fixture, not by
  retrieval probes, because a check name is not a retrieval query the composition
  builds.
- The live qualification was written, not run.

## Known risks

- The realistic loader has never been executed against a real LongMemEval or
  LoCoMo file in this environment. The parser is tolerant by design, which means a
  dataset whose schema differs enough will parse to zero instances and print
  `had no scorable instance` rather than failing loudly.
- The loader's target selection is a lexical heuristic: a turn is a target when it
  shares at least two content keys with the answer. An answer phrased differently
  from the turn that states it is skipped, so the reported `n` is smaller than the
  dataset's size and the metric is optimistic.
- Storing one memory per turn is not extraction. The measurement answers "can
  lexical retrieval find the turn that states the answer", not "would the product
  have extracted it".
- The bot slice is small (four probes). It proves the contract on the probes it
  has; it is not a statistical claim.
- The paraphrase gate is synthetic and 22 probes. At 4,436 items it reads `0.864`;
  a real long history could be worse, and the `0.064` margin is thin.
- The replay measures prompts and retrieval only. Outcome claims — fewer duplicate
  actions, more productive wakes — need the live protocol, which was not run.
