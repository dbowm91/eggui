# Provider M004 Closure — Thinking-level capability and effort control

Status: **conditionally closed** — implementation and every gate pass; the working
tree is not committed because the owner has not requested a commit.

Plan: [Provider M004](../../implementation/provider/004-thinking-level-capability-and-effort.md)

Baseline: `2b05c1c`, schema 37. Implementation is uncommitted at schema 38.

## Implementation summary

- `crates/eggui-integrations/src/openai.rs`
  - `ThinkingCapability { levels, default, source }` and
    `ModelDescriptor.thinking`.
  - Object-shaped `capabilities.reasoning` parsing: `supported`, `effort`,
    `default: {type: "effort", value}`. Only the seven canonical names are
    retained, deduplicated and ordered low to high; unknown names are dropped so
    every advertised level is sendable. A non-object payload, `supported: false`,
    a toggle-only entry or an empty scale yields `None`.
  - `ChatRequest.reasoning_effort`, serialized as `reasoning_effort` only when
    set; the seven canonical names are enforced in `validate_chat_request`.
- `crates/eggui-server/src/main.rs`
  - Models route adds `thinking: { levels, default, source }` only when present.
  - `StartRunRequest` and `GenerateMessageRequest` accept an optional
    `thinking_level`; anything outside the canonical set is HTTP 400
    `invalid_thinking_level` before a run row exists.
  - The run request passes `run.thinking_level` as `reasoning_effort`.
- `crates/eggui-store`
  - Migration `0038_run_thinking_level.sql`: nullable `runs.thinking_level`,
    `user_version = 38`.
  - `begin_run_with_thinking_level` records the level for the ordinary chat path;
    `begin_run` keeps NULL for tasks, bots and workers.
  - `retry_run`, `regenerate_message` and `generate_for_user_message` carry the
    level; portable import reads it when the bundle has it; export format 7 is
    unchanged and omits the field when NULL.
- `web/`
  - `Model.thinking` and `Run.thinking_level` types; generation calls send
    `thinking_level`.
  - One remembered level per `connection:model` in local storage, clamped to the
    current model's advertised list at read time, restored from the latest or
    branch run.
  - Model picker badge (`thinking ×N`, non-interactive) and a native
    `select` labelled "Thinking level" beside the picker, hidden when the model
    publishes no levels and disabled while generating.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Capability comes from the provider catalog, not a probe | `thinking_capability_reads_only_published_canonical_levels`; live `ocg` payload read during planning (32 models, 24 with a scale) |
| Only advertised levels are offered | Parser filters to the canonical subset; `app-state.thinking.test.ts`; route payload assertion in `model-thinking.spec.ts` |
| Default omits the wire field | `wire_request_omits_reasoning_effort_unless_selected`; `app-state` clears the stored value |
| Non-canonical values cannot reach the provider | `chat_request_carries_only_canonical_reasoning_effort`; handler validation returns 400 |
| The effective level is auditable | `thinking_level_is_recorded_on_the_run_and_in_the_export`; `model-thinking.spec.ts` reads `latest-run.thinking_level` |
| A model change cannot send a stale level | `app-state.thinking.test.ts` clamp case; read-time clamp in `selectedThinkingLevel` |
| Picker exposes the capability | Browser gate: badge `thinking ×3`, select visible, value persists after reload |
| No other provider adapter or toggle/budget control | Scope; only `reasoning_effort` is serialized |

## Verification

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test          # equivalent: vitest run src
npm --prefix web run build
npx playwright test model-thinking.spec.ts
```

Results from this working tree:

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace --all-targets -- --test-threads=1`: **1089 passed,
  0 failed, 4 ignored** (14 + 30 + 842 + 203).
- `npm --prefix web run check`: 0 errors, 0 warnings.
- Web unit suite: **78 files, 904 tests passed** (900 before this milestone; four
  new thinking-level cases).
- `npm --prefix web run build`: success; the existing large-chunk warning is
  unchanged.
- Browser gate `model-thinking.spec.ts`: **2 passed**. The first covers the API
  payload, the badge, the labelled control, sending with `high`, the recorded
  run and restore after reload; the second covers a model without levels.
- Live instance restarted on the new build (`2b05c1c` plus this working tree,
  PID 27406, `127.0.0.1:4275`): `/api/v1/connections/<ocg>/models` returns
  **24 of 32** models with `thinking`, `PRAGMA user_version` reads **38**, the
  tools endpoint still reports **34** tools, and `/api/v1/healthz` is ok. No
  model turn was sent.

Environment note: the system `node` (26.10.0, x64) is currently broken — its
`libsimdjson.33.dylib` is missing — and the installed `web/node_modules` had been
created under that x64 Node. The untracked dependencies were reinstalled for
arm64 with Homebrew `node@20`; vitest and Playwright need Node 22+, so they ran
under `npx node@24`. Cargo tests that spawn `node` (the sandbox helper tests)
were run with `/opt/homebrew/bin` first on `PATH`. This is an environment repair,
not a code change; no tracked dependency file changed.

## Migration and compatibility

- Schema 38 adds one nullable column; opening a schema-36 or 37 database applies
  migrations 37 and 38. Existing runs read `None` (Default).
- The generation event contract stays version 1.
- Portable export stays format 7; the run field is optional and skipped when
  absent, and import stores it when a newer bundle carries it.
- Old browser catalogs without `thinking` keep working; the control stays hidden
  until the next discovery.

## Known limits

- **No live model turn.** Discovery, migration and the tool catalog were checked
  on the live instance, but no chat message was sent through the new build to
  `opencode.ai`. During planning, 29 short direct probes on the `ocg` connection
  measured `none → 0` and `max → 64` reasoning tokens on `deepseek-v4.1-flash`,
  but those are provider-behavior evidence, not a gate on this milestone. The
  live smoke remains owner-run; it spends a small amount of Go quota.
- Toggle-only models (4 in the live catalog) and always-on models (4) get no
  control. `thinking: {type: "disabled"}` was verified to work for some and to
  400 on `claude-haiku-5-5`, so a per-family mapping is a follow-up.
- Token budgets (`reasoning.budget.max`) are parsed but not exposed.
- `modalities.input` is still unread, so image capability remains `unknown` for
  this provider; the same object-shaped payload is the fix.
- Reasoning tokens are still folded into completion tokens; the level is not
  independently observable in-product yet.
- A stale cached catalog can offer a level the provider has since removed. The
  API still accepts only canonical names, and the next discovery corrects the
  control.
- The Thinking control is a native `select`; the browser gate asserts its label,
  focusability and value change rather than synthesising arrow-key selection.

## Recommendation

**Conditionally closed.** Every implementation and verification gate passes. The
only open condition is the commit: once the working tree is committed, this
record and the registry move to `closed`.
