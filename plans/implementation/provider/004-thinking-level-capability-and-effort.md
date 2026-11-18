# Provider Milestone 004 — Thinking-level capability and effort control

Status: **conditionally closed** — every gate passes; the working tree is uncommitted.
See [closure record](../../closure/provider/004-status.md). Owner scope decision 2026-11-18:
OpenCode Go catalog metadata plus the `reasoning_effort` wire field only. No static model
fallback, no other provider adapters, no toggle or token-budget controls.

Repository baseline: `2b05c1c` on `main`, `SCHEMA_VERSION = 37`.

Source roadmap: `plans/subsystems/provider-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`,
`plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`,
governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`,
`plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`. No new ADR: this milestone
adds one optional request parameter, one nullable audit column and a composer
control. It adds no dependency, no remote exposure and no transport ownership
change. A later line that adds per-model defaults, other protocol adapters or a
bundled model catalog is a new plan and may need its own ADR.

Primary class: capability

Companion consumer: Chat UX model picker. No separate chat plan; the picker
change is WP-D here.

## 1. Objective

Read the thinking capability that the provider already publishes for each model,
expose it in the model picker, and send the selected level as
`reasoning_effort` on ordinary chat runs. Absent a selection, send nothing and
let the provider use its own default.

## 2. Readiness and dependencies

HARD: Provider M001 is closed — model discovery, the adapter, the SSE decoder,
the error taxonomy and the `[DONE]` completion rule exist. Provider M002 is
conditionally closed; the OpenCode Go discovery URL and the opt-in
`x-opencode-session` header are implemented, and the live smoke is the only open
item. That open item does not block this milestone: the capability metadata is
already reachable and was read from the live endpoint during planning.

INTERFACE: `architecture/generation-event-v1.md` stays version 1. No event kind
is added or changed. `architecture/providers-and-events.md` owns the request
contract.

SOFT: Chat M001/M005 own the picker component and its keyboard behaviour.

## 3. Current implementation evidence

Inspected at the baseline above.

- `ModelDescriptor` (`crates/eggui-integrations/src/openai.rs:20`) carries `id`,
  `owned_by`, `input_modalities` and `capabilities: Option<Vec<String>>`.
- `capabilities_list` (`openai.rs:210`) accepts only a JSON array. The live
  OpenCode Go payload returns an object, so the whole `capabilities` object is
  dropped. `architecture.input_modalities` is likewise absent from that payload
  (it sends top-level `modalities.input`), so the running app reports
  `image_capability: "unknown"` for all 32 discovered models.
- `ChatRequest` (`openai.rs:76`) has `model`, `messages`, `temperature`,
  `tools`, `tool_choice`, `next_sequence`. `WireChatRequest` (`openai.rs:222`)
  serializes the first five plus `stream` and `stream_options`. There is no
  reasoning field anywhere in the workspace.
- `list_models` (`crates/eggui-server/src/main.rs:4431`) builds the JSON payload
  from the descriptor: `id`, `owned_by`, `image_capability`,
  `capability_source`, and optional `input_modalities`.
- The main run builds its request at `main.rs:13345`. Three other construction
  sites exist: `deep_research.rs:790`, `deep_research.rs:1036`,
  `bounded_generation.rs:106`. All use explicit struct literals.
- The composer selection is global, not per conversation: `selectedConnectionId`
  and `selectedModelId` live in `web/src/lib/app-state.svelte.ts:399–400`, are
  restored from a branch run at `:2285` and `:3525`, and are sent with each
  generate call. `ModelPicker.svelte` renders one `role="option"` button per
  model inside a `role="listbox"`.
- Run rows record `model_connection_id` and `model_id`
  (`crates/eggui-store/migrations/0001_initial.sql:33`). `BeginRun`
  (`eggui-store/src/lib.rs:95`) and `RunRecord`
  (`eggui-core/src/lib.rs:659`) carry no reasoning field.

Live evidence gathered during planning, from
`GET https://opencode.ai/inference/go/v1/models` on the existing `ocg`
connection (32 chat models):

- 24 models publish a graded `capabilities.reasoning.effort` array; 8 publish
  `toggle`; 4 of those have no scale (toggle only) and 4 publish no control at
  all.
- One model publishes `reasoning.default` (`kimi-k3.1-pro` → `max`). Four
  publish a `budget` ceiling. Twelve have no `chat-completions` entry in their
  `api` map; the provider documents cross-family translation and five such
  models answered over the configured chat-completions base URL.
- `reasoning_effort` behaviour: `none` produced 0 reasoning tokens on
  `deepseek-v4.1-flash`, `kimi-k3`, `qwen3.8-max` and `gpt-6-luna`; advertised
  `low`/`high`/`max` produced reasoning tokens; an unadvertised value (`"ultra"`)
  returned HTTP 200 and was silently accepted; `none` on a model whose scale
  omits it (`gemini-4-argon`) returned HTTP 403; `reasoning_effort: none` did
  **not** stop `minimax-m3` thinking, and `thinking: {type:"disabled"}` was
  rejected by `claude-haiku-5-5`. Those last two are why this milestone sends
  only `reasoning_effort` and only advertised levels.

## 4. Invariants that must not regress

- No probing. A level is sent only when the provider's own catalog advertised it.
- Only the canonical names `none`, `minimal`, `low`, `medium`, `high`, `xhigh`,
  `max` cross the API boundary. No arbitrary string reaches the provider.
- No `reasoning_effort` key when the selection is Default or unknown.
- Every other `ChatRequest` construction site keeps sending no reasoning field.
- Discovery, the session header, `include_usage`, `[DONE]` completion and the
  error taxonomy are unchanged.
- The provider catalog is untrusted input: bounded counts and lengths, no panic
  on malformed shapes, unknown fields ignored.
- Image capability behaviour is unchanged. `modalities.input` is an observed
  defect recorded in §16, not fixed here.
- No provider hostname branching; no key, header or model id is logged.

## 5. Scope

IN: parse `capabilities.reasoning` from the OpenAI-compatible model list;
normalize to one bounded capability; expose it on the models route; add a
Thinking control and a non-interactive badge to the picker; send
`reasoning_effort` on ordinary chat runs; record the effective level on the run.

OUT: `thinking` objects, `enable_thinking`, `output_config.effort`, Gemini
`thinkingLevel`, token budgets, toggle-only models, always-on models, a bundled
models.dev snapshot, Anthropic/OpenAI/Ollama native adapters, reasoning-token
accounting, per-model defaults, scheduled-task and bot model bindings, and the
`modalities.input` image fix.

## 6. Required production changes

**Capability type.** Add to `eggui-integrations`:

```rust
pub struct ThinkingCapability {
    pub levels: Vec<String>,      // canonical order, provider-advertised only
    pub default: Option<String>,  // only when the catalog declares one
    pub source: String,           // "provider" in this milestone
}
```

`ModelDescriptor` gains `thinking: Option<ThinkingCapability>`. Parse the
`capabilities` value as an object first: read `reasoning.supported`,
`reasoning.effort` (array of strings), `reasoning.default` when it is
`{type: "effort", value: "..."}`. Keep the existing array-shaped
`capabilities` path so no current provider regresses. Accept at most 16 levels,
each matching `^[a-z][a-z0-9_-]{0,31}$`; drop duplicates; keep canonical order
`none < minimal < low < medium < high < xhigh < max`. Names outside that set are
dropped in this milestone so every level the control offers is sendable. `supported: false`, an empty effort array, or a toggle-only
object yields `None`.

**Route.** `list_models` adds:

```json
"thinking": { "levels": ["low", "high", "max"], "default": null, "source": "provider" }
```

Omit the key entirely when the capability is `None`.

**Request.** `ChatRequest` gains `reasoning_effort: Option<String>`;
`WireChatRequest` serializes it only when set. The three non-run construction
sites pass `None`.

**API.** The generate and regenerate request bodies accept an optional
`thinking_level`. Validate it against the seven canonical names before the run
row is created; reject anything else with HTTP 400 `invalid_thinking_level`.
Store it on the run and return it in the run payload.

**Storage.** Migration `0038_run_thinking_level.sql`:
`ALTER TABLE runs ADD COLUMN thinking_level TEXT;` plus `PRAGMA user_version=38;`.
`BeginRun` and `RunRecord` gain `thinking_level: Option<String>` with serde
defaults. The portable export keeps format 7; the field is optional and omitted
when NULL.

**Web.** `Model` gains `thinking?: { levels: string[]; default: string | null;
source: string }`. `app-state` stores the chosen level per
`connection:model` in local storage, clamps it to the current descriptor on
model change and before send, and restores it from a branch run. `ModelPicker`
rows gain a non-interactive `thinking` badge with a title listing the levels. A
separate Thinking control sits beside `ModelPicker` in `Composer.svelte`: a
native `select` labelled "Thinking level", with `Default` plus the advertised
levels (`none` displayed as "Off"). A native select was chosen over a bits-ui
menu because it carries the browser's keyboard and screen-reader behaviour
without a new primitive. It is hidden when the selected model has no levels, and
disabled while generating.

## 7. Ordered work packages

### Work package A — capability parsing

Required changes: the type, the object-shaped parser, bounds, canonical order,
and the legacy array path.

Acceptance evidence: a trimmed fixture of the live Go response yields the
expected levels for a graded model, `None` for a toggle-only model and `None`
for an always-on model; an OpenAI-shaped response with no `capabilities` yields
`None`; a 100-level array, a 4 KiB level name and a non-string entry are
dropped without panic.

### Work package B — API exposure

Required changes: route payload, web `Model` type, cached-catalog compatibility.

Acceptance evidence: a route test asserts the `thinking` object and its absence
for a model without metadata; an old cached catalog without the key still loads
and the control stays hidden.

### Work package C — request and run

Required changes: `ChatRequest`/`WireChatRequest`, the four construction sites,
generate/regenerate validation, migration `0038`, `BeginRun`/`RunRecord`, run
payload.

Acceptance evidence: a loopback fixture records the exact body with
`reasoning_effort: "high"` and records no key when Default; an invalid level is
400 and creates no run; a run row round-trips the level and an old row reads
back `None`.

### Work package D — picker and composer

Required changes: badge, Thinking control, per-model memory, clamp, branch
restore, generating-disabled state.

Acceptance evidence: a unit test covers a model with levels, a model with none,
a stale level clamped to Default and clearing back to Default; a Playwright gate
asserts the control's accessible name and focusability, chooses a level, sends,
checks the recorded run, and reloads to find the level restored. Native select
key handling is the browser's own; the gate does not synthesise arrow keys.

### Work package E — documentation and closure

Required changes: `architecture/providers-and-events.md` (capability source,
request field, advertised-only rule), the provider roadmap, the registry and the
closure record.

Acceptance evidence: the closure record's requirements-to-evidence matrix, the
exact commands and their results, and one live smoke on `ocg` with the reasoning
token counts and the cost noted.

## 8. Failure, cancellation, restart and contention semantics

An invalid level fails before run creation and consumes no provider request. A
provider 400/403 stays `provider_error` with its status; the run settles
`failed` as today and no retry is added. Default omits the field, so a provider
that rejects reasoning parameters is unaffected. Cancellation, the one bounded
retry for transient failures, restart recovery (`no terminal event means
interrupted`) and the run clock are unchanged. No new lock is taken; the level
is read once when the run row is created.

## 9. Compatibility and migration

Schema 38 adds one nullable column; existing rows read `None`, which means
Default. No backfill. The generation event version stays 1. The portable export
format stays 7 and remains readable by older binaries because the new field is
optional and skipped when absent. A cached browser catalog without `thinking`
keeps working. The seven canonical names are the only accepted API values, so a
stale client cannot inject a provider-specific string.

## 10. Required tests

Parser: object shape, legacy array shape, absent shape, toggle-only, always-on,
declared default, oversized list, oversized name, non-string entry, duplicate
levels. Route: payload with and without capability. Wire: body with a level and
body with Default; the session header and `include_usage` unchanged; other
construction sites emit no field. Store: migration from 37, round-trip, export
format 7 import with a missing column. API: invalid level 400, valid level
stored. Web: component tests and the Playwright keyboard flow. No test contacts
`opencode.ai`.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate, from `web/` (ports 4283–4286 because an SSH tunnel holds 4173):

```bash
cd web
EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test model-thinking.spec.ts
```

Live smoke, owner-run and cost noted, key never printed:

```bash
# On the ocg connection, one run with Default and one with max.
# Expect reasoning_tokens 0 for none and > 0 for max.
```

## 12. Documentation updates

`architecture/providers-and-events.md` gains a short section: capability source,
the normalized shape, advertised-only levels, the `reasoning_effort` mapping,
and the explicit exclusion of toggle and budget controls. `plans/subsystems/provider-roadmap.md`
gains M004. `plans/registry.md` gains the plan and the subsystem row. The
closure record is `plans/closure/provider/004-status.md`.

## 13. Acceptance criteria

On the live `ocg` connection the picker shows a Thinking control for the 24
models with a scale and hides it for the other 8. Choosing `high` and sending
produces a request body containing `"reasoning_effort":"high"` and a run row
carrying `high`; choosing Default produces neither key nor column value. The
control is fully keyboard operable and survives reload via the run. A model
whose catalog entry disappears loses the control without an error.

## 14. Stop conditions

Stop if the capability cannot be read without an extra network request per run,
if a correct control needs a value outside the seven canonical names, if the
wire change would alter the `[DONE]` or terminal-event contract, if the picker
cannot meet the keyboard requirements without a new primitive or ADR, or if the
change requires touching the toggle/budget/other-protocol behaviour deferred in
§5. Do not add a provider-specific hostname branch to make a level work.

## 15. Closure evidence required

`plans/closure/provider/004-status.md` with the fixture transcript assertions,
the exact commands and results, the migration evidence, the browser keyboard
evidence, the live smoke numbers (Default, `none`, `high`) and the recorded
cost. A live smoke that cannot run stays recorded as not run; it does not block
`closed` if every fixture gate passes, and it must be named in the known limits.

## 16. Handoff notes

Deferred deliberately, each a candidate follow-up rather than a silent gap:

- `modalities.input` is not read, so image capability stays `unknown` for this
  provider. The same object-shaped payload is the fix.
- Toggle-only models (4) and always-on models (4) get no control. The verified
  toggle field is `thinking: {type:"disabled"}`, which `claude-haiku-5-5`
  rejects; a follow-up needs a per-family mapping and an owner override.
- Token budgets (`budget.max`) are parsed but not exposed.
- Reasoning tokens are not captured; `completion_tokens_details.reasoning_tokens`
  would make the level observable in-product as an optional usage field.
- A bundled models.dev snapshot (MIT) is the fallback for providers with no
  capability metadata; it is out of scope here.
- Anthropic `capabilities.effort`, OpenRouter `supported_efforts` and Ollama
  `/api/show` adapters are separate provider work.

When code lands, update the roadmap, this status and `plans/registry.md` in the
same edit, then write the closure record.
