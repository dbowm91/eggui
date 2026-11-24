# Memory M018 — Memory harness profiles and evaluation harness

Status: **blocked on M017**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
is accepted (2026-11-23). Repository baseline `264a15c`, schema 46.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [M015](015-owner-context-and-bot-memory-primacy.md),
[M016](016-bot-wake-episodes-and-retention.md),
[M017](017-long-horizon-bot-memory-evaluation.md), ADR-0008, ADR-0027.
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: capability.

## 1. Objective

Turn the memory harness into a versioned, model-keyed configuration with an
immutable model-agnostic default and an optional per-bot overlay. The overlay is
a bounded, validated diff over retrieval weights, budgets, caps and cadence. It
applies only to the connection and model it was developed under. The bot has an
`enabled` control (default 1) and a `paused` control (default 0). The resolver
falls back to the default when development is disabled, the model key does not
match, or the overlay is invalid. Every run records the resolved profile,
version, model key and source. This milestone does **not** tune anything; it
makes autonomous tuning possible and safe.

## 2. Readiness and dependencies

HARD: M017 records a long-horizon baseline. A profile without a benchmark is
not evaluable.

INTERFACE: `MEMORY_RETRIEVAL_VERSION = 4`, `MEMORY_CANDIDATE_LIMIT`, the
memory block bytes, the bot context budgets, the rank weights, the owner-context
cap (M015), the retention policy (M016) and the run snapshot. A config key whose
milestone is not implemented is absent from the default profile and rejected by
validation until that milestone lands; it is not a hidden no-op.

SOFT: M019 consumes the profile registry and the evaluation runner.

OPERATIONAL: the store/server/web gates and the M017 Standard run.

## 3. Inspected current-state evidence

- Retrieval weights are code constants in `crates/eggui-server/src/memory.rs`
  (relevance 3.0, importance 2.0, recency 0.5, confidence 1.0, use 0.5, pinned
  2.0, profile 1.0, owner evidence 0.75, project scope 5.0).
- The bot block is 12 KiB and the candidate limit is 32
  (`crates/eggui-server/src/bots/context.rs`).
- `MEMORY_RETRIEVAL_VERSION = 4`; `memory_hybrid_enabled` defaults to 0;
  `memory_second_pass_enabled` defaults to 1 but is unimplemented.
- The 180-day eligibility interval is a named constant, not a setting
  (Memory M013).
- Consolidation thresholds (Jaccard 0.85, 25 supersessions, 500 rows) are
  constants in the store.
- There is no profile table, no version, no per-bot configuration and no
  evaluation record. A change to any constant is a code change and a release.

## 4. Invariants and non-goals

Invariants:

- The default profile is immutable and model-agnostic (`model_key = '*'`). A
  bot cannot edit it; a route cannot delete it. A release may ship a new default
  version, but the old version remains readable for audit.
- Every overlay carries a `model_key` (the connection and model it was developed
  under). It applies only when the bot's active model key matches. A model change
  falls back to the default and starts a new development line; a cross-model
  transfer is a separate evaluated experiment, never an automatic apply.
- An overlay is a bounded JSON object with known keys, validated ranges and a
  size cap. Unknown keys are refused. No code, SQL, prompt text or model output
  is a value.
- The resolver order is: if development is disabled, the default; else the
  active overlay when its `model_key` matches; else the default. A paused bot
  keeps its active overlay. A missing, invalid, retired, reverted or failed
  overlay falls back to the default and records why.
- Disabling development reverts the bot to the default memory system; the
  developed profile is retained but inactive. Pausing stops new experiments and
  keeps the active harness. Re-enabling restores the last active profile only
  after a model-key and evaluation compatibility check; otherwise it starts from
  the default.
- The overlay never changes memory content, scope, status, provenance or
  retention class. It changes retrieval and budgeting only.
- The overlay never enables hybrid retrieval, a provider embedder or a
  retrieval-version change.
- Every run snapshot records `profile_id`, `profile_version`, `config_hash`,
  `model_key`, `enabled`, `paused` and the resolved source (`bot` or `default`).
- A profile change affects future runs only. It never rewrites a past snapshot.
- A profile is local configuration. It is not exported as memory and does not
  travel in the portable bundle.

Non-goals:

- Automatic tuning in M018. M019 owns the autonomous loop.
- Code-level self-modification.
- A new retrieval algorithm or an embedding.
- A per-run model choice.
- Exporting profiles or evaluation runs.
- Changing the default weights to fit a benchmark.

## 5. Expected changes

### Storage (schema 49, additive)

```sql
CREATE TABLE memory_harness_profiles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 80),
  version INTEGER NOT NULL CHECK(version > 0),
  status TEXT NOT NULL CHECK(status IN
    ('default','draft','candidate','active','previous','reverted','retired')),
  model_key TEXT NOT NULL DEFAULT '*',
  parent_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  config_json TEXT NOT NULL CHECK(length(config_json) <= 8192),
  created_by TEXT NOT NULL CHECK(created_by IN ('system','owner')),
  created_at_ms INTEGER NOT NULL,
  applied_at_ms INTEGER,
  canary_until_ms INTEGER,
  retired_at_ms INTEGER,
  UNIQUE(name, version, model_key)
);
CREATE INDEX memory_harness_profiles_model
  ON memory_harness_profiles(model_key, status, version DESC);

CREATE TABLE bot_memory_profiles (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
  paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
  active_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE RESTRICT,
  previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  model_key TEXT NOT NULL DEFAULT '',
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE memory_harness_runs (
  id TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL REFERENCES memory_harness_profiles(id) ON DELETE CASCADE,
  bot_id TEXT REFERENCES bots(id) ON DELETE CASCADE,
  model_key TEXT NOT NULL DEFAULT '',
  kind TEXT NOT NULL CHECK(kind IN ('shadow','canary')),
  window_start_ms INTEGER NOT NULL,
  window_end_ms INTEGER NOT NULL,
  metrics_json TEXT NOT NULL CHECK(length(metrics_json) <= 65536),
  cost_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cost_tokens >= 0),
  status TEXT NOT NULL CHECK(status IN ('queued','running','completed','failed','reverted')),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_harness_runs_profile ON memory_harness_runs(profile_id, created_at_ms DESC);
```

Seed one row `id='default', name='default', version=1, status='default',
model_key='*'` with the current constants serialized as the config. The seed is
written by the migration, not by a route.

### Config space

The first version is deliberately small:

| Key | Type / range | Current default |
|---|---|---|
| `relevance_weight` | 0.0–5.0 | 3.0 |
| `importance_weight` | 0.0–5.0 | 2.0 |
| `recency_weight` | 0.0–2.0 | 0.5 |
| `confidence_weight` | 0.0–2.0 | 1.0 |
| `use_weight` | 0.0–2.0 | 0.5 |
| `pinned_weight` | 0.0–5.0 | 2.0 |
| `profile_weight` | 0.0–5.0 | 1.0 |
| `owner_evidence_weight` | 0.0–2.0 | 0.75 |
| `project_scope_weight` | 0.0–10.0 | 5.0 |
| `candidate_limit` | 8–64 | 32 |
| `block_bytes` | 4096–16384 | 12288 |
| `owner_context_bytes` | 0–4096 | 2048 (M015) |
| `owner_context_items` | 0–12 | 6 (M015) |
| `unused_retention_days` | 30–730 | 180 |
| `consolidation_jaccard` | 0.70–0.99 | 0.85 |
| `episode_rollup_threshold` | 1–96 | 24 (M016) |
| `warm_episode_days` | 7–365 | 90 (M016) |
| `extraction_debounce_seconds` | 30–600 | 90 |
| `query_expansion_enabled` | bool | true |
| `second_pass_enabled` | bool | false until implemented |

The exact set is fixed by the plan review; a key that cannot be measured by
M017 is not included. No key may enable hybrid retrieval or change
`MEMORY_RETRIEVAL_VERSION`.

### Server

- `MemoryHarnessConfig` parses, validates and normalizes the JSON; a failure
  returns a typed `invalid_harness_profile` and never partially applies.
- `resolve_memory_harness(store, bot_id, model_key)` returns `(config,
  profile_id, version, model_key, enabled, paused, source)`. If `enabled = 0`,
  it returns the default. If the active overlay's `model_key` does not match the
  run's model key, it returns the default and records `model_mismatch`. A paused
  bot still resolves its active overlay; pausing only stops new development.
- The retrieval and composition paths take the resolved config instead of
  reading constants directly. The default config is byte-identical to the
  current constants; a test asserts the resolved default produces the same
  block as the pre-change code on a fixture.
- The run snapshot gains the profile fields; older snapshots remain readable.
- Routes:
  - `GET /api/v1/memory/harness/profiles` — list profiles (default first).
  - `GET /api/v1/bots/{id}/memory-harness` — enabled, paused, active and
    previous profile, model key, last evaluation and decision summary.
  - `PATCH /api/v1/bots/{id}/memory-harness` — set `enabled` and/or `paused`;
    owner only. Disabling resolves to the default; pausing keeps the active
    overlay.
  - `POST /api/v1/bots/{id}/memory-harness/rollback` — restore the previous
    profile or the default after a compatibility check; owner only.
  - `GET /api/v1/bots/{id}/memory-profile` — resolved profile and source.
  - `PATCH /api/v1/bots/{id}/memory-profile` — set `default` or an active
    profile id; owner only. This is the manual assignment path; M019 applies
    automatically.
  - `POST /api/v1/memory/harness/profiles` — create a draft from a validated
    config (owner only).
  - `POST /api/v1/memory/harness/profiles/{id}/retire` — retire an overlay
    (owner only); a bot using it falls back to default.
  - `POST /api/v1/memory/harness/runs` — enqueue an M017 evaluation for a
    profile and a bot (owner only).
  - `GET /api/v1/memory/harness/runs/{id}` — status and metrics.

### Web

- The bot Memory tab gains a **Harness** section: enabled and paused toggles,
  current and previous profile, model key, source (default/overlay), version,
  last evaluation, canary status, a rollback action and a link to the evaluation
  report. There is no per-change approval control.
- Creating or editing an overlay is an owner action with a form over the bounded
  keys, a diff from the default and a validation message. No free-form JSON
  editor in the first pass.
- A bot with a disabled development switch, a model mismatch, or a failed or
  retired overlay shows "Default in use" and the reason. Paused shows "Paused —
  current harness stays active."

## 6. Ordered work packages

1. **Schema and seed.** Tables, indexes, default row, model key, enabled/paused
   fields, store read/write. Tests: default exists, seed config matches the
   constants, enabled defaults to 1.
2. **Config type and validation.** Parse/normalize/range-check; unknown key
   refused; size cap. Tests for every boundary.
3. **Resolver.** Enabled -> model-key match -> active overlay; else default.
   Typed fallback reasons for disabled, model mismatch, missing, retired,
   reverted and invalid. Tests for each.
4. **Wire the retrieval path.** Pass the config into ranking and composition;
   assert the default is behavior-identical on a fixture.
5. **Snapshot.** Profile fields; older snapshot compatibility. Tests.
6. **Routes and web.** Profiles, bot harness state, enabled/paused, rollback,
   create/retire, evaluation enqueue/read; the Harness section, the controls and
   the diff form.
7. **Docs.** `architecture/memory.md` gains the profile model, the config table,
   the resolver and the local-only boundary; the roadmap records the default
   version.

## 7. Crash, cancel, error and concurrency semantics

The resolver is a read. A profile write is a single immediate transaction; a
crash leaves the old or the new row. An evaluation run is a durable row with a
status; a crash during the run leaves it `running` and the startup recovery
marks it `failed` (or requeues once). A retired profile is not deleted while a
bot references it; the foreign key is `RESTRICT` and the route refuses. A
concurrent profile change affects the next run, not the one in flight. No
profile change can alter a row of memory.

## 8. Migration and compatibility

Schema 49 is additive. The default row is seeded with the current constants. A
bot with no `bot_memory_profiles` row resolves to default. Existing runs have no
profile fields; the client treats them as absent. A rollback ignores the tables
and returns to the constants; memory is untouched. Profiles and runs are
local-only and are not in the portable bundle.

## 9. Focused tests

- The default profile exists, is immutable through the routes and resolves for a
  bot with no overlay.
- A valid overlay changes a weight and the resolved config; the snapshot records
  the id, version and hash.
- An unknown key, an out-of-range value and an oversized JSON are refused with
  `invalid_harness_profile`.
- A disabled bot resolves to default; a paused bot keeps its active overlay; a
  model mismatch resolves to default with `model_mismatch`; a retired or missing
  profile falls back to default with a typed reason.
- Re-enabling restores the last active profile only after a model-key and
  evaluation check; otherwise it starts from default.
- The default config produces the same memory block and scores as the current
  constants on a fixture.
- A profile change does not change any `memories`, `memory_episodes` or
  `memory_summary_nodes` row.
- A bot cannot set another bot's profile; the owner route is required.
- Export does not contain profiles or runs.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_eval -- --test-threads=1 --nocapture
npm --prefix web run check
npm --prefix web run build
npm --prefix web test
```

The M017 Standard baseline must be reproducible with the default profile. A
difference means the wiring changed behavior; stop and fix the default parity
before recording any overlay result.

## 11. Documentation

`architecture/memory.md` gains the profile model, the config table, the resolver
order, the default immutability, the snapshot fields and the local-only rule.
`plans/001-terminology-and-domain-model.md` adds **memory harness profile** (a
versioned, bounded configuration of retrieval and budgeting, not memory
content) and **memory harness run** (one evaluation of a profile against a
window).

## 12. Acceptance criteria

1. An immutable default profile is seeded and resolves for every bot without an
   overlay.
2. A per-bot overlay is validated, bounded and reversible; every invalid path
   falls back to default with a reason.
3. The default config is behavior-identical to the current constants on a
   fixture and on the M017 baseline.
4. The run snapshot records the profile id, version, hash and source.
5. A profile change never modifies memory content or scope.
6. The owner can enable, pause, inspect, assign, retire and roll back a
   profile; a bot cannot change the settings, but M019 may apply a profile
   automatically.
7. An overlay applies only to the model key it was developed under; a model
   change falls back to default.
8. Profiles and runs are local-only and not exported.
9. The full store/server/web gates pass.

## 13. Stop conditions

Stop if the default config cannot be made behavior-identical to the current
constants. Stop if a profile can change a memory row, a scope, a status or a
retention class. Stop if the config space includes a key that M017 cannot
measure. Stop if a profile can enable hybrid retrieval or change the retrieval
version. Do not add a free-form code or prompt field.

## 14. Closure and handoff

Closure record: `plans/closure/memory/018-status.md` with the default-parity
fixture, the fallback matrix, the route and web evidence and the M017 baseline.
Handoff: M019 reads the registry and the evaluation runner; M020 may add a
playbook-retrieval profile key only after its own plan.
