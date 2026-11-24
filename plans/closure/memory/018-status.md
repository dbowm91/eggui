# Memory M018 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded harness self-improvement`).

Plan: [Memory M018](../../implementation/memory/018-memory-harness-profiles.md).

## What changed

- Migration 0049 seeds the immutable, model-agnostic `default` profile at version 1.
  Its JSON carries the current ranking weights and bounded retrieval/context settings.
- Per-bot settings select a model-keyed overlay or resolve to the default. The resolver
  preserves the active overlay while paused and uses the default when disabled.
- The config parser rejects unknown keys, oversized JSON, unsupported keys and values
  outside bounds. Missing, retired, reverted, inactive, malformed and mismatched
  overlays fall back to the default with a reason.
- Resolved settings are wired into retrieval/context composition; snapshots capture the
  profile id, version, config hash, model key, enabled/paused flags and source.
- Profile changes affect future runs only. The profile/run records are local harness
  state and are not portable memory data.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Immutable default is seeded and resolves for bots without an overlay | `migration_seeds_default_and_profile_run_lifecycle_is_local` (`crates/eggui-store/src/memory_harness.rs:389`) verifies the seeded id/version/status/model key and rejects retiring `default`; `resolver_uses_default_and_records_each_profile_fallback` (`crates/eggui-server/src/bots/memory_harness.rs:1395`) resolves a bot without an overlay to it. |
| 2. Overlay is validated, bounded, reversible; invalid paths use default with a reason | `config_refuses_unknown_oversized_unsupported_and_out_of_range_values` (`crates/eggui-server/src/bots/memory_harness.rs:1315`) checks config limits. `resolver_uses_default_and_records_each_profile_fallback` covers disabled, mismatch, missing, retired, reverted, inactive and malformed overlays with reasons; `resolve_memory_harness` also maps store errors to default. `memory_harness_routes_cover_default_overlay_evaluation_and_rollback` (`crates/eggui-server/src/main.rs:22949`) exercises assignment and rollback. |
| 3. Default is behavior-identical on a fixture and the M017 baseline | **Partial.** `default_weights_match_the_legacy_ranker` (`crates/eggui-server/src/bots/memory_harness.rs:1303`) compares configured weights to `MemoryWeights::default()` and checks config round-trip. This proves weight parity, not end-to-end fixture behavior or an M017 Standard baseline run; `heldout_metrics_are_provider_free_and_default_is_rankable` uses a separate M018 fixture. |
| 4. Run snapshot records profile id, version, hash and source | `active_harness_profile_is_snapshotted_without_changing_memory_rows` (`crates/eggui-server/src/bots/context.rs:2634`) asserts id, version, source, model key, 64-character hash and resolved weight in the composed snapshot. |
| 5. Profile changes do not change memory content or scope | The same context test compares memory rows before/after assignment, including id, scope, folder, title, content and status. M019 canary store tests also assert the stored item is unchanged. |
| 6. Owner controls profiles; bot cannot change harness settings | `memory_harness_routes_cover_default_overlay_evaluation_and_rollback` covers inspect, assign, pause, disable and rollback; `profile_and_run_routes_return_named_dtos` (`crates/eggui-server/src/bots/memory_harness.rs:1131`) covers create/retire. The bot-facing `memory_harness_log` is read-only (`crates/eggui-server/src/agents.rs:2417`); automatic apply is in M019 maintenance. |
| 7. Overlay applies only to its development model key | `resolver_uses_default_and_records_each_profile_fallback` changes the bot model and asserts `model_mismatch`; `resolve_memory_harness` checks the model key before applying the profile (`crates/eggui-server/src/bots/memory_harness.rs:232-337`). |
| 8. Profiles and runs are local-only, not exported | `ExportData` has no harness profile/run fields (`crates/eggui-store/src/lib.rs:2356`); `export_bundle` assembles only its declared portable sections (`crates/eggui-store/src/lib.rs:9592`). |
| 9. Full store/server/web gates pass | **Met.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. |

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

`0049_memory_harness_profiles.sql` seeds the default and adds profile, per-bot
settings and run tables; it sets `PRAGMA user_version=49`. `crates/eggui-store/src/lib.rs:13463-13467` applies it from version 48. The migration is additive, and a bot without stored settings resolves to default. The main checkout now declares `SCHEMA_VERSION = 54` after later migrations; M018 itself advanced the database to 49.

## Known risks and limits

- Acceptance 3 is partial: the verified test proves equality of legacy weight values and
  serialization, but not full ranking/block behavior against the M017 Standard baseline.
- The store, server and web gates now pass; the gate block carries the numbers.
- The resolver's store-read-error fallback is present in code, but that failure path was
  not exercised with an injected storage error.

## Recommendation

**Closed with exceptions.** The profile boundary, fallback behavior, snapshot metadata and
local-only export boundary are implemented. Record the M017 Standard comparison and
complete gates before treating criteria 3 and 9 as fully evidenced; M019 can use the
registry with those limits visible.
