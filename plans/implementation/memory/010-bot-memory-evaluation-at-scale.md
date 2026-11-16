# Memory M010 — Bot memory evaluation at realistic scale

Status: **closed**, 2026-11-16. Evaluation and gate plan from the 2026-11-16
bot-memory research review. No product schema and no migration. Gate decision:
**M004 remains unauthorized**. Closure record:
[010-status](../../closure/memory/010-status.md).

Repository baseline: `32612e3a4f265dcacf8b31542cc20f073a3f990e` (schema 33). This
plan changes only the test/evaluation harness and documentation until a gate
decision is recorded; any product change it recommends needs its own plan.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md). Applicable
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md)
(memory scope and privacy), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
(bot memory and cost). Process: [planning process](../../003-planning-process.md) §5.

Primary class: evaluation and evidence.

## 1. Objective

Replace the synthetic-only retrieval gate with a reproducible evaluation that can
answer three questions with numbers:

1. Does lexical retrieval hold up on long, realistic histories, or is there a
   material gap that would justify semantic retrieval (Memory M004)?
2. Do the bot-specific layers — trigger-aware recall and the recent-outcomes
   section from Bots M012 — put the right memory in front of the model without
   exceeding the context caps?
3. Does the bot's memory work pay for itself in wake outcomes: fewer duplicate
   actions, more productive wakes, fewer owner interventions per 100 wakes?

The current corpus is 159 scenarios and 606 items with `recall@5 = 0.903`,
`paraphrase_recall@5 = 0.955` and `paraphrase_miss_rate = 0.045`
(`architecture/memory.md`). Those numbers are real but small; the adversarial
slice misses by construction, so the corpus cannot settle the long-range
question. LongMemEval uses 500 questions over ~115k-token histories (S) and ~500
sessions / ~1.5M tokens (M), with five abilities: information extraction,
multi-session reasoning, temporal reasoning, knowledge updates and abstention
(<https://arxiv.org/abs/2410.10813>). MemoryAgentBench adds test-time learning and
conflict resolution as first-class competencies
(<https://arxiv.org/abs/2507.05257>). A 2026 comparison reports that on long-range
LoCoMo recall, summary/window/graph strategies collapse to `<= 0.005` recall@5
while external vector memory reaches `0.573`; that is one benchmark, not a
verdict, and is exactly the kind of claim this plan must test locally rather than
assume.

## 2. Readiness and dependencies

HARD: Memory M009 (the server-authored exclusion and the authoritative bot
snapshot are preconditions for the adversarial probe and the snapshot metrics).

INTERFACE: the `memory_eval` test module and its `Corpus` builder
(`crates/eggui-server/src/memory_eval.rs`); the bot composition
(`bots/context.rs`); Bots M012's frozen section contract (`summary`, `continuity`,
`recent outcomes`, `tail`, `memory`); the existing `memory_eval` command
(`cargo test -p eggui-server --locked memory_eval -- --nocapture`).

SOFT: Bots M013's proposal metrics (pending proposals, apply/reject latency) can
be added after M013 closes; they are not required for this plan's gates.

OPERATIONAL: an owner-supplied directory containing LongMemEval-format and/or
LoCoMo-format JSON; a fixed model connection for the bounded live qualification;
no network access from the test itself. The operator is responsible for the
dataset's terms; nothing is vendored.

## 3. Inspected current-state evidence

- `memory_eval` is a test-only module (`crates/eggui-server/src/main.rs:59`) with a
  deterministic `build_corpus()` (`memory_eval.rs:2745`) and fixed slice counts
  (`TR_NARROW_PROBES`, `CONSOLIDATION_*`). It has no scale parameter and no bot
  slice.
- The command builds the corpus from a fixed seed, no provider access, 159
  scenarios / 606 items, and reports recall@5/10, MRR@10, paraphrase recall/miss,
  scope leaks and stale-current hits (`architecture/memory.md`).
- The adversarial slice shares no content token of five or more characters with
  its target, so a lexical system fails it by construction; it is reported and
  excluded from the gate.
- The bot composition has no evaluation slice: wake reasons, check names and
  continuity notes are not retrieval queries in the corpus.
- There is no outcome metric for a wake: `bot_wakes.productive` exists
  (`migrations/0032_bot_wake_pacing.sql`), but nothing aggregates it against
  memory on/off.
- The M004 gate is `paraphrase_recall@5 < 0.80` or `paraphrase_miss_rate >= 0.15`;
  it is currently not met, so semantic retrieval is unauthorized.

## 4. Invariants and non-goals

Invariants:

- The CI gate stays deterministic, provider-free and seeded; a new slice may not
  make the suite flaky or network-dependent.
- No dataset is vendored in the repository. The realistic loader reads an
  explicit owner-supplied path and **skips** with a clear message when absent;
  the ignored test never fails CI for a missing dataset.
- A live qualification is manual, bounded, recorded and never reported as a CI
  gate. It uses a fixed model and a fixed wake set.
- The gate decision is written down with the measured numbers; a number that
  misses the gate does not authorize the change.
- Scope isolation, fail-open and the existing ranking weights are unchanged by
  the harness.
- The bot replay measures prompts and retrieval, not model quality; outcome
  claims require the live qualification.

Non-goals:

- Implementing semantic retrieval, embeddings, a vector store or a graph store.
  This plan produces the evidence for or against a future M004 plan.
- Vendoring LongMemEval/LoCoMo or adding a network dependency.
- A model-as-judge in CI.
- Changing the memory block, the summary or the continuity caps.
- A UI for the evaluation.

## 5. Expected changes

### 5.1 Corpus scale and bot slice

- Add `CorpusScale { Standard, Large }`; `Standard` keeps the current 159/606
  corpus; `Large` targets at least 300 scenarios and 2,000 stored items with at
  least 400 distractors per focus scope, still from a fixed seed.
- Add a `bot` slice: items in a bot folder, a continuity note, wake reasons as
  queries ("disk full on /var", "check failed: deploy"), check names and excerpts,
  and owner turns interleaved with wake briefs. The slice measures whether the
  right item is retrieved and whether a brief token is ever retrieved as a
  memory (it must be zero).
- Report per-ability slices shaped like LongMemEval: information extraction,
  multi-session, temporal, knowledge update, abstention; plus the bot slice.

### 5.2 Realistic loader (ignored test)

- `#[test] #[ignore] fn memory_eval_longmemeval_local()` reads
  `EGGUI_MEMORY_BENCH_DIR`; expected files are `longmemeval_s.json` and/or
  `locomo.json`. A small parser maps each instance to a scenario: history
  sessions, question, answer, question type, timestamps. It reports the same
  metrics per ability and a `n` per slice.
- A malformed file fails with a clear message; a missing file prints
  `memory_eval: no dataset at <path>, skipped` and returns. No network, no
  fallback download.
- The harness runs against the same store retrieval path as production
  (`retrieve_memories_with_policy_parts`), not a reimplementation.

### 5.3 Bot replay

- Build fixture wakes from recorded `bot_wakes` (or a deterministic fixture set)
  and compose the wake profile with and without Bots M012's recent-outcomes
  section and trigger hint. Assert: the section is bounded (8 lines / 2 KiB), the
  total stays under 68 KiB, the trigger hint changes the top-5 in the expected
  direction for the probe set, and no brief text appears in the memory section.
- Record `duplicate_tool_labels` across consecutive wakes (same label in two
  adjacent wakes with no owner turn between), `productive` rate, and
  `tokens_per_productive_wake` from the ledger. These are deterministic given a
  fixture set; they do not require a model.

### 5.4 Bounded live qualification

- A manual protocol: 20 wakes, one fixed model, memory on for 10 and off for 10
  (or the same fixture set replayed with the memory block removed), recorded in
  the closure record. Metrics: productive rate, duplicate tool labels, owner
  interventions, tokens per productive wake, and a short qualitative note.
- The protocol is cancellable, uses a throwaway bot, and deletes it afterwards.
  No secrets in the record.

### 5.5 Gate decision

- Write `plans/closure/memory/010-status.md` with the numbers and one of:
  `M004 remains unauthorized`, `M004 authorized for a new plan`, or `M004
  requires a different retrieval experiment`. The decision names the exact
  metric and threshold that produced it.
- The proposed reopening rule for M004: a material long-range gap, defined as
  `recall@5 < 0.80` on the realistic paraphrase slice, or `recall@5 < 0.60` on
  the long-range slice with a gap of at least `0.20` against the lexical
  baseline. Both are measured, not assumed.

## 6. Ordered work packages

- WP1 — `CorpusScale`, the `bot` slice, per-ability reporting; keep the standard
  numbers stable.
- WP2 — The realistic loader and parser as an ignored test; skip behavior;
  documentation of the expected file shapes.
- WP3 — The bot replay harness and fixtures; the deterministic metrics.
- WP4 — The live qualification protocol and the recording template.
- WP5 — The gate decision, docs and closure.

## 7. Crash, cancel, error and concurrency semantics

- A missing dataset skips; a malformed dataset fails the ignored test only.
- The replay is read-only over the store; it creates no run, message or job.
- A live qualification uses a throwaway bot and deletes it; a cancelled run is
  recorded as cancelled, never as a result.
- Concurrent test runs use separate temp data directories; the harness never
  writes the owner's data directory.
- A metric that cannot be computed (no ledger rows, no wakes) reports `n/a`
  rather than zero.

## 8. Migration and compatibility

No schema change. The standard `memory_eval` command and its numbers remain the
CI gate; the large corpus and the realistic loader are opt-in. An older web build
is unaffected. The harness uses the existing store APIs; no product route
changes.

## 9. Focused tests

- `CorpusScale::Standard` reproduces the current slice counts and metrics within
  a fixed tolerance; `Large` meets the minimum scenario/item/distractor counts.
- The bot slice retrieves the planted item for a wake reason; a brief token is
  never retrieved; the continuity note is present but does not dominate.
- The realistic parser maps a two-session fixture correctly and reports `n=1` per
  ability; a missing path skips; a malformed path fails with a message.
- The replay asserts the outcomes section is bounded and the total stays under
  the wake cap; duplicate-tool counting is deterministic.
- The gate decision is a written string, not inferred from a passing test.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-server --locked memory_eval -- --nocapture`;
`EGGUI_MEMORY_BENCH_DIR=<path> cargo test -p eggui-server --locked memory_eval_longmemeval_local -- --ignored --nocapture`
(when a dataset is present); `npm --prefix web run check`; `npm --prefix web run
test`; `npm --prefix web run build`. No browser gate is required; the harness is
server-side.

## 11. Documentation

`architecture/memory.md`'s Evaluation section gains the two scales, the bot
slice, the realistic loader's skip behavior and the gate decision. The memory
roadmap and registry are updated. The closure record holds the numbers, the
dataset description (not the data) and the live protocol result.

## 12. Acceptance criteria

- The standard corpus still runs provider-free and deterministic; the large
  corpus meets its minimum counts.
- The realistic loader runs against an owner-supplied dataset without network or
  vendored data, and skips cleanly when absent.
- The bot slice proves the right memory is retrieved for a wake reason and that a
  brief token is never retrieved.
- The replay bounds the outcomes section and reports deterministic duplicate,
  productive and token metrics.
- A written gate decision exists with the measured numbers.
- All gates pass.

## 13. Stop conditions

Stop for: a network fetch or a vendored dataset without a recorded licence; a
flaky or provider-dependent CI gate; a metric that is reported without its `n`; a
gate decision without numbers; a live qualification reported as CI; a harness
that writes the owner's data directory.

## 14. Closure and handoff

Closure requires `plans/closure/memory/010-status.md` with the standard and large
corpus numbers, the realistic-loader result (or a recorded skip), the bot replay
metrics, the live qualification record, and the M004 decision. Then update the
memory roadmap and registry, and promote the next retrieval plan only if the
decision authorizes it.
