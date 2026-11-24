# Memory M026 — closure record

Status: **closed.** Implementation commit: `d66786f` (shared config and store-boundary validation). No browser evidence was recorded. No schema change.

Plan: [Memory M026](../../implementation/memory/026-store-boundary-validation-for-harness-and-policy.md).

## Implementation scope

- `MemoryHarnessConfig`, its limits, parser and weight conversion now live in `crates/eggui-store/src/memory_harness_config.rs`; server routes use the shared validator.
- Profile, automated-profile and candidate writes validate config at the store boundary. Policy writes use the shared bounds and reject before modifying stored values.
- The resolver still falls back on an invalid pre-existing overlay; no migration rewrites existing rows. `architecture/memory.md` records both validation boundaries.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. Every config write rejects invalid config at the store | `harness_config_writes_validate_shared_cases_and_round_trip` exercises profile, automated-profile and candidate creation against shared fixtures (`crates/eggui-store/src/memory_harness_development.rs`) |
| 2. Policy store values match route bounds | `bot_memory_policy_store_validation_preserves_previous_row` and `memory_policy_route_preserves_invalid_response` (store and server harness tests) |
| 3. One source defines limits and parser behavior | `config_cases` and `MemoryHarnessConfig` in `crates/eggui-store/src/memory_harness_config.rs`; `server_parser_matches_shared_store_config_fixtures` (`crates/eggui-server/src/bots/memory_harness.rs`) |
| 4. Rejected writes preserve prior state | `harness_config_writes_validate_shared_cases_and_round_trip` checks unchanged profiles/candidate; `bot_memory_policy_store_validation_preserves_previous_row` compares every rejected policy with the saved row |
| 5. No schema change and valid defaults remain compatible | `default_weights_match_the_legacy_ranker` (`crates/eggui-server/src/bots/memory_harness.rs`); commit `d66786f` adds no migration |
| 6. Store/server and Clippy gates pass | Store: 295 passed, 0 failed; server bin: 928 passed, 0 failed, 5 ignored; core: 23 passed; `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` clean; `cargo fmt --all -- --check` clean |

## Acceptance and limits

No new invalid row is accepted. A pre-existing invalid stored row remains unchanged and the resolver falls back; this behavior is covered by `resolver_uses_default_and_records_each_profile_fallback` (`crates/eggui-server/src/bots/memory_harness.rs`). No browser evidence was required or recorded.

## Handoff

M026 closes the store-boundary gap; M022's resolver fallback remains the compatibility path for legacy invalid rows.
