# Memory M026 — Store-boundary validation for harness and policy (hardening)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `07e4f87`, schema 51. No schema.
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M016](016-bot-wake-episodes-and-retention.md),
[M018](018-memory-harness-profiles.md).
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: hardening.

## 1. Objective

Enforce the bounded harness configuration and the memory-policy ranges at the
store boundary, not only in the HTTP route. A direct store call must not persist
a value the route would reject, and the server and store must use one validator
rather than two copies of the limits.

## 2. Readiness and dependencies

HARD: M016 and M018 implemented (the policy and harness stores exist).

INTERFACE: `MemoryHarnessConfig` and `ConfigError`
(`crates/eggui-server/src/bots/memory_harness.rs`), the store writes
`create_memory_harness_profile`, `create_automated_memory_harness_profile`,
`create_memory_harness_candidate` and `set_bot_memory_policy`, and
`BotMemoryPolicyRecord`.

SOFT: none.

OPERATIONAL: the store and server suites.

## 3. Inspected current-state evidence

- The server parser rejects oversized JSON, unknown keys, wrong types and
  out-of-range values, with named limits
  (`crates/eggui-server/src/bots/memory_harness.rs:93-220`).
- The store checks only length and emptiness on profile creation
  (`crates/eggui-store/src/memory_harness.rs:129-141`), automated profile
  creation (`crates/eggui-store/src/memory_harness_development.rs:211`) and
  candidate creation (`:119-124`).
- `set_bot_memory_policy` relies on the schema CHECKs for positive quotas and
  `cold >= warm`, but has no upper bounds
  (`crates/eggui-store/src/lib.rs:4688-4725`); the route enforces
  1..1_000_000 items, 1..10_000_000 episodes, 1..1_000_000 nodes,
  1..1_073_741_824 bytes and 1..3650 days
  (`crates/eggui-server/src/bots/mod.rs:1071-1088`).
- The resolver already falls back on an invalid stored profile
  (`crates/eggui-server/src/bots/memory_harness.rs:350-378`), so an invalid row
  is not fatal, but it silently loses the overlay.
- `egggui-store` depends on `egggui-core`; the server depends on both. The
  config's `weights()` maps to `eggui_store::MemoryWeights`, so the store is the
  natural owner of the bounded space.

## 4. Invariants and non-goals

Invariants:

- One validator defines the allowed keys, types and ranges; the server and store
  call it.
- Every store write that accepts `config_json` rejects an invalid value before
  the transaction commits.
- `set_bot_memory_policy` rejects non-positive, over-bound or misordered values.
- A rejected write leaves the previous row unchanged.
- The HTTP error codes and messages remain compatible.
- No schema change; the schema CHECKs stay as the last line of defense.

Non-goals:

- Changing the M018 config space, defaults or weights.
- Adding a new config key or a new policy field.
- Making the store own HTTP status codes.
- Migrating existing rows; the resolver already tolerates them.

## 5. Expected changes

- Move `MemoryHarnessConfig`, its key list, limits, `parse_json`, `validate` and
  `weights` into `egggui-store` (a `memory_harness_config` module), or into a
  shared module the store owns. The server imports the type and deletes its
  duplicate constants; the public behavior and error text stay the same.
- Add a store-level `validate` call in every write that accepts a config:
  profile create, automated profile create and candidate create. Reject with
  the existing `StoreError` message ("Invalid memory harness profile/candidate.").
- Add `BotMemoryPolicyRecord::validate()` with the same bounds as the route and
  call it in `set_bot_memory_policy`; the route calls the same method before the
  store (or maps the store error to the same 400).
- Keep the schema CHECKs; no migration.
- Add a unit test that the server parser and the store validator accept and
  reject the same fixtures (a shared table of cases).

## 6. Ordered work packages

1. **Move.** Relocate the config type and limits; keep the server re-export.
2. **Store calls.** Validate at the three config writes and the policy write.
3. **Parity test.** One fixture table exercised through both boundaries.
4. **Route.** Use the shared policy validator; keep the error body.
5. **Docs.** State the two-layer rule in `architecture/memory.md`.

## 7. Crash, cancel, error and concurrency semantics

Validation is pure and runs before the transaction. A rejected write changes
nothing. A concurrent valid write is unchanged. No new lock, no new read and no
provider call.

## 8. Migration and compatibility

No schema. Existing rows stay; the resolver already falls back on an invalid
overlay. A profile created through the old store path with an invalid value is
not rewritten; a later assignment or evaluation still falls back. The route's
accepted values are unchanged.

## 9. Focused tests

- Unknown key, oversized JSON, wrong type and each out-of-range weight are
  rejected by the store.
- A valid config round-trips through profile, automated profile and candidate
  creation.
- Policy zero, negative, over-bound, `cold < warm` and `days > 3650` are
  rejected by the store.
- The route still returns `invalid_memory_policy` with the same message.
- A rejected write leaves the previous row unchanged.
- The resolver still falls back on a pre-existing invalid row.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_harness -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
```

## 11. Documentation

`architecture/memory.md` states that the bounded config and policy are
validated at the store boundary and again at the route.

## 12. Acceptance criteria

1. Every config write rejects an invalid value at the store.
2. The policy write rejects the same values the route rejects.
3. One validator defines the limits; no duplicate constant table.
4. A rejected write leaves state unchanged.
5. No schema, no behavior change for valid values, gates pass.

## 13. Stop conditions

Stop if moving the config creates a dependency cycle or duplicates the weights
mapping. Stop if a valid existing profile would be rejected by the new
validator; add a compatibility test instead of loosening the bounds silently.

## 14. Closure and handoff

Closure record: `plans/closure/memory/026-status.md` with the fixture table,
the direct-store rejections, the route parity and the no-schema evidence.
Handoff: M022's resolver fallback remains the last resort; this plan prevents
new invalid rows.
