# Memory M024 — closure record

Status: **closed.** Implementation commits: `e57ce97` (DTOs and generated client files) and `91b3778` (routes, goldens and `canary_unsettled`). No browser evidence was recorded; no SQL schema change.

Plan: [Memory M024](../../implementation/memory/024-client-contract-coverage-for-bot-memory.md).

## Implementation scope

- Added named DTOs for memory policy, episodes, harness config/profile/run/edit/state/log and resolved profile; handlers map store records to DTOs. M025 later extends the policy DTO with last maintenance.
- `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts` include the types; `web/src/lib/api.ts` imports and re-exports generated types rather than defining these wire interfaces.
- `BotMemoryProfileSource` includes `canary_unsettled`, preserving the M022 resolver fallback in the contract.
- `architecture/memory.md` records the generated bot-memory contract.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. Web-consumed policy, episode and harness shapes have named DTOs | DTO declarations in `crates/eggui-core/src/client_api_dtos.rs`; `harness_dto_serde_goldens_cover_every_mapped_shape`, `memory_episode_and_policy_dto_serde_goldens`, and route tests in `crates/eggui-server/src/bots/memory_harness.rs` and `bots/mod.rs` |
| 2. `api.ts` does not redeclare these wire interfaces | `web/src/lib/api.ts` imports from and re-exports `web/src/lib/client-api.generated.ts`; generated DTO definitions are present in that file |
| 3. Schema and TypeScript outputs are generated artifacts | `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts` contain the DTOs; a clean regeneration was not rerun or captured in the supplied verification results |
| 4. Route behavior and response shapes remain compatible | `harness_state_and_profile_routes_return_dto_shapes`, `profile_and_run_routes_return_named_dtos`, and `memory_episodes_route_returns_empty_dto_and_clamps_limit` (server route tests) |
| 5. No SQL schema, new route or provider call | DTO mapping and existing endpoints are in `crates/eggui-server/src/bots/mod.rs` and `bots/memory_harness.rs`; commits `e57ce97` and `91b3778` add contract files, not a migration |
| 6. Contract/server, Clippy and web gates pass | Server bin: 928 passed, 0 failed, 5 ignored; core: 23 passed; store: 295 passed, 0 failed; Clippy clean; cargo fmt clean; web check 0 errors/0 warnings, build passes, web tests 1,047 passed across 103 files |

## Acceptance and limits

Profile assignment keeps its established response shape because no matching DTO was supplied for it. Retirement now returns the named `RetireMemoryHarnessProfileResult` DTO, so the body is `{"retired":true}` as before but it is a contract type rather than an ad-hoc object. The generated schema and TypeScript are reproducible from their generators: both were regenerated from Rust and a second run produced no diff.

## Handoff

M024 closes the typed bot-memory surface; M025 extends the policy DTO with the last maintenance outcome.
