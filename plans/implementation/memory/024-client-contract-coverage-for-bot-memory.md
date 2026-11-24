# Memory M024 — Client contract coverage for bot memory surfaces (corrective)

Status: **ready**. [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md)
accepted 2026-11-21. Repository baseline `07e4f87`, schema 51. No SQL schema.
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M016](016-bot-wake-episodes-and-retention.md),
[M018](018-memory-harness-profiles.md).
Related: [M025](025-episode-fidelity-and-maintenance-visibility.md).
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: contract correctness.

## 1. Objective

Put every web-consumed bot-memory wire shape into the generated client contract.
The policy, episode and harness routes currently return raw store records or
ad-hoc `json!` bodies, and the web hand-writes the matching interfaces in
`api.ts`. ADR-0029 makes the generated contract authoritative and the web the
reference client; this plan closes that gap without changing route behavior.

## 2. Readiness and dependencies

HARD: ADR-0029 accepted; M016 and M018 implemented (the routes exist).

INTERFACE: `client_api.rs`, `client_api_dtos.rs`, the route inventory
(`schema/client-api-routes.json`), the schema generator
(`cargo run -p eggui-core --bin client-api-schema`), the TS generator
(`npm --prefix web run generate:client-api-types`), and the handlers in
`crates/eggui-server/src/bots/mod.rs` and `bots/memory_harness.rs`.

SOFT: M025 adds `last_maintenance` to the policy response; M024 defines the
base DTO and M025 extends it.

OPERATIONAL: the contract test, schema/TS regeneration and the web check.

## 3. Inspected current-state evidence

- Playbooks are already typed and registered: `PlaybookEvidenceRef`,
  `AgentPlaybook`, `NewAgentPlaybook`, `PlaybookAdmission`, `PlaybookRun` and
  `PlaybookPromotionProposal`
  (`crates/eggui-core/src/client_api_dtos.rs:1898-1960`) are exported in
  `client_api.rs:120-131`. Playbooks do not need this plan.
- `GET/PATCH /api/v1/bots/{id}/memory-policy` returns the store's
  `BotMemoryPolicyRecord` directly (`crates/eggui-server/src/bots/mod.rs:1010-1095`).
- `GET /api/v1/bots/{id}/memory-episodes` returns
  `{episodes, counts, node_counts}` from store records
  (`crates/eggui-server/src/bots/mod.rs:967-1007`).
- The harness routes return `json!` bodies: state with `bot_id`, `enabled`,
  `paused`, `active_profile_id`, `previous_profile_id`, `model_key`,
  `profile_id`, `profile_version`, `config_hash`, `source`,
  `fallback_reason` and `last_evaluation`
  (`crates/eggui-server/src/bots/memory_harness.rs:410-447`); profiles and runs
  return store records; the log returns `{decisions, limit, max_bytes}`
  (`crates/eggui-server/src/bots/memory_harness_development.rs:558-585`).
- `web/src/lib/api.ts:760-850` hand-writes `MemoryHarnessRun`,
  `MemoryHarnessEdit`, `BotMemoryHarnessState`, `ResolvedBotMemoryProfile`,
  `BotMemoryEpisode`, `BotMemoryPolicy`, `BotMemoryEpisodesResponse` and the
  log response.
- The route inventory already lists the policy, harness and playbook routes; the
  episode route was added during the review. The generated schema and TS are
  reproducible from their generators.

## 4. Invariants and non-goals

Invariants:

- Every web-consumed `/api/v1` memory route has a named DTO in the generated
  schema; no hand-written wire interface remains in `api.ts`.
- Field names and nullability match serde exactly; timestamps are numbers;
  enums are literal unions; `Option` maps to `null` or an optional field as the
  generator already does.
- The schema and generated TS are reproducible; a hand edit is a failure.
- Route behavior, status codes and authorization are unchanged.
- No SQL schema, no new route and no new provider call.

Non-goals:

- Redesigning the memory UI or changing the Harness panel behavior.
- Adding a route for a shape the web does not consume.
- Typing the MCP, browser or unrelated bot routes.
- Changing ADR-0029's frozen surface.

## 5. Expected changes

### DTOs

Add to `client_api_dtos.rs` (names may be adjusted to the existing style):

- `BotMemoryPolicy` — `bot_id`, `quota_items`, `quota_episodes`,
  `quota_nodes`, `quota_bytes`, `warm_episode_days`, `cold_episode_days`,
  `updated_at_ms` (numbers are `f64` in the generated schema, matching the
  existing DTO convention).
- `BotMemoryEpisode` — `id`, `title`, `summary`, `source`,
  `retention_class`, `started_at_ms`, `ended_at_ms`.
- `BotMemoryEpisodesResponse` — `episodes`, `counts`, `node_counts`.
- `MemoryHarnessProfile` — the store fields.
- `MemoryHarnessRun` — the store fields, `kind` as a literal union.
- `MemoryHarnessEdit` — the store fields, `decision` and `canary_result` as
  literal unions where bounded.
- `BotMemoryHarnessState` — the state body above, with `last_evaluation` as
  `Option<MemoryHarnessRun>`.
- `MemoryHarnessLog` — `decisions`, `limit`, `max_bytes`.
- `ResolvedBotMemoryProfile` — the `/memory-profile` body, including the
  resolved config object.
- `NewMemoryHarnessProfile` and `NewMemoryHarnessRun` — the request bodies.

Register each type in `client_api.rs` beside the playbook types.

### Handlers

Return `Json<Dto>` (or map the store record into the DTO) instead of raw store
records or `json!` bodies. Keep the existing status codes and error bodies.
The DTO conversion is the only behavior-adjacent change; a contract test
compares a serialized fixture to the golden.

### Generation and web

Run the schema generator and the TS generator; commit both outputs. Replace the
hand-written interfaces in `api.ts` with imports from
`client-api.generated.ts` and use them in the return types. Keep `api.ts` as
the thin request layer; it must not redeclare a wire shape.

### Tests

- A golden per new DTO: serialize a fixture and compare the JSON shape.
- The contract test lists every new route and response.
- The generated schema contains each DTO and the generated TS exports it.
- A grep-style test asserts no hand-written interface with a memory wire name
  remains in `api.ts`.
- Web check/build/tests pass with the generated types.

### Documentation

`architecture/memory.md` notes that the bot-memory surfaces are part of the
generated client contract. `architecture/bots.md` links the Harness panel to the
typed surface.

## 6. Ordered work packages

1. **DTOs.** Add and register the policy, episode, profile, run, edit, state,
   log and resolved-profile types.
2. **Handlers.** Map each route to its DTO; add serde goldens.
3. **Generate.** Run both generators; verify a clean reproduction.
4. **Web.** Replace the hand-written interfaces and fix any type fallout.
5. **Tests and docs.** Contract, schema, web and architecture notes.

## 7. Crash, cancel, error and concurrency semantics

No behavior change. The DTO mapping is pure. A missing optional field maps to
`null`/absent exactly as before. A store error still returns the existing error
body. No new state, no new write and no concurrency surface.

## 8. Migration and compatibility

No SQL migration. The wire shapes keep their field names, so an older client
keeps working. The generated schema grows; an older server would not serve the
new DTOs, which is the normal contract version boundary. The episode route stays
read-only.

## 9. Focused tests

- Policy GET/PATCH round-trip through the DTO.
- Episodes with each retention class, empty counts and the limit clamp.
- Harness state with a default profile, an active overlay, a fallback reason and
  a null last evaluation.
- Profile list/create/retire, run create/get and the log body.
- The resolved profile includes the parsed config.
- The schema and TS regenerate without a diff.
- No hand-written memory wire interface remains in `api.ts`.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui client_api_contract -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_harness -- --test-threads=1
cargo run --offline -q -p eggui-core --bin client-api-schema -- schema/client-api.schema.json
npm --prefix web run generate:client-api-types
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
```

## 11. Documentation

The memory and bots architecture notes state that the policy, episode and harness
surfaces are generated-contract types. The registry records the corrective.

## 12. Acceptance criteria

1. Every web-consumed memory route has a named generated DTO.
2. `api.ts` has no hand-written wire interface for those shapes.
3. The schema and TS are reproducible from the generators.
4. Route behavior, authorization and status codes are unchanged.
5. No SQL schema, no new route and no provider call.
6. The contract, web and Clippy gates pass.

## 13. Stop conditions

Stop if a handler's response cannot be typed without changing behavior or
exposing a field the route does not return. Stop if the generator needs a
hand-edited output; fix the source instead. Do not widen ADR-0029's surface.

## 14. Closure and handoff

Closure record: `plans/closure/memory/024-status.md` with the DTO list, the
schema/TS reproduction, the contract test and the web gate. Handoff: M025
extends `BotMemoryPolicy` with the last maintenance outcome; M022's canary row
uses the typed state.
