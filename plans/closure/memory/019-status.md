# Memory M019 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M019](../../implementation/memory/019-self-improving-memory-harness.md).

## What changed

- Existing bots are initialized enabled and unpaused. The existing bot maintenance pass
  creates a bounded config candidate, evaluates it, auto-applies a passing profile and
  settles a canary against the previous profile, without owner approval.
- The candidate writer currently changes only `relevance_weight`, inside the M018
  validator. It records rationale, prediction and evaluation; failure restores the
  previous profile or default.
- The shadow and synthetic canary ranking reports use deterministic feature vectors
  scored by M018 profile weights. They do not replay held-out real stored memory; a
  separate canary health sample reads operational run-snapshot signals.
- A standing task group and persistent lead manage the work. The bot gets a bounded
  decision section and read-only tool; the owner has a decision-log endpoint.
- The inherited `default_weights_match_the_legacy_ranker` test compares
  `MemoryHarnessConfig::default().weights()` with `MemoryWeights::default()` and
  checks config round-trip. This proves weight parity, not end-to-end ranking or M017
  Standard baseline parity.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Development defaults on; owner can pause, disable and roll back without approving each edit | Migration 0050 initializes existing bots with `enabled=1, paused=0`; `memory_harness_routes_cover_default_overlay_evaluation_and_rollback` (`crates/eggui-server/src/main.rs:22949`) checks default-on, pause, disable-to-default and rollback. `run_experiment` auto-applies a passing candidate (`crates/eggui-server/src/bots/memory_harness_development.rs:749-920`). |
| 2. Candidate passes shadow, auto-applies, enters canary and reverts on regression | **Partial.** `memory_harness_hard_gate_accepts_a_better_ranking_and_rejects_a_non_improvement` and `independent_canary_fixture_can_fail_a_shadow_passing_candidate` (`crates/eggui-server/src/bots/memory_harness_development.rs:1524, 1564`) verify the deterministic gate; `run_experiment` applies a pass and store tests verify settlement. The hard gate is synthetic feature-ranking data, not held-out real memory, so real retrieval quality is unmeasured. |
| 3. Previous profile is retained; rollback restores it/default; no memory row changes | `canary_settlement_retries_count_and_clear_idempotently`, `memory_harness_canary_keeps_a_passing_overlay_and_leaves_memory_untouched` and `memory_harness_canary_reverts_a_regression_to_the_previous_overlay` (`crates/eggui-store/src/memory_harness_development.rs:1050, 1136, 1235`) verify previous-pointer settlement, idempotence and unchanged memory. |
| 4. Disable returns to default; pause keeps active overlay; model change returns to default | `resolver_uses_default_and_records_each_profile_fallback` (`crates/eggui-server/src/bots/memory_harness.rs:1395`) checks disabled, paused and model-mismatch resolution; `canary_reverts_immediately_after_model_change_or_global_disable` (`crates/eggui-server/src/bots/memory_harness_development.rs:1775`) covers an open canary. |
| 5. Standing group, persistent lead and work items are idempotent; no new scheduler/queue | `memory_harness_group_and_work_item_are_idempotent` (`crates/eggui-server/src/bots/memory_harness_development.rs:1930`) retries setup and sees the same group and one item; `ensure_group` creates/reuses the persistent lead. `maintain` is called from the existing bot maintenance pass (`crates/eggui-server/src/bots/mod.rs:64`). |
| 6. Bot sees bounded section/read-only log; owner sees full record | `harness_development_section_is_bounded_and_read_only` (`crates/eggui-server/src/bots/context.rs:2104`) checks five decisions, byte cap and placement. `memory_harness_log` is read-only/identity-gated (`crates/eggui-server/src/agents.rs:2417, 2687`); GET is registered at `main.rs:1345-1347` and `owner_log_returns_the_named_dto_shape` checks its DTO. **Partial:** the owner response is capped at 8 KiB/20 decisions and compacts per-sample arrays when needed; durable rows retain them, but the endpoint may omit raw samples (`a_canary_decision_too_large_for_the_log_is_rendered_compacted`, `crates/eggui-server/src/bots/memory_harness_development.rs:1394`). |
| 7. Auto-apply stays inside M018 config; never applies code, schema, tools, permissions, scope or memory content | `run_experiment` writes a validated M018 config/profile and candidate only; `MemoryHarnessConfig` denies unknown keys and validates ranges (`crates/eggui-store/src/memory_harness_config.rs:9-29, 85-170`). The canary store tests assert memory rows remain unchanged. |
| 8. Budgeted, off hot path and inactive when disabled/paused | `maintain` runs from maintenance, checks global memory, model key, enabled/paused and remaining bot budget, and claims at most one pass per local day (`crates/eggui-server/src/bots/memory_harness_development.rs:921-969`; `claim_memory_harness_development` at `crates/eggui-store/src/memory_harness_development.rs:536`). **Partial:** `process_canaries` runs before the disabled/paused early return so an open canary can settle or revert; no new experiment starts while disabled or paused. |
| 9. Full store/server/web and browser gates pass | **Met.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. The Harness panel's canary row, the decision log and the rollback are covered by the browser gate. |

## Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

## Migration and compatibility

`0050_memory_harness_development.sql` adds candidate/edit state and seeds existing bots
to enabled/not-paused; it sets `PRAGMA user_version=50`. `crates/eggui-store/src/lib.rs:13469-13473` applies it from version 49. It is additive; profiles, candidates, edits and runs are omitted from portable `ExportData`. Current `SCHEMA_VERSION` is 53 after later migrations; M019 itself advanced the database to 50.

## Known risks and limits

- Acceptance 2 is partial: the 64-case seeded hard-negative split scores the nine config
  weights (recall@5, MRR@10, leakage). It measures synthetic ranking, not retrieval on
  held-out real memory rows, user queries or answer correctness. Canary health signals
  do not supply real-memory ranking labels.
- Acceptance 6 is partial: owner-log compaction can omit raw per-sample arrays to meet its
  8 KiB bound, although the durable decision retains them.
- Acceptance 8 is partial: disabled/paused stops new experiments but still allows
  settlement/rollback of an already-applied canary.
- The store, server and web gates now pass, and the browser gate covers the canary row; the gate block carries the numbers.

## Recommendation

**Closed with exceptions.** Profile changes stay inside M018 config, previous profiles
are retained and tested canary paths do not change memory rows. Treat synthetic shadow
evidence, owner-log compaction, canary settlement while paused/disabled and pending gates
as the limits of this closure.
