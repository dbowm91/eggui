# Tools M006 — Consolidate the browser, workspace, bot and agent/team families behind action schemas

Status: **closed** (2026-12-02): implemented and committed at `14bdef5`, with
[Tools M005](005-tool-surface-budget-and-legible-validation.md) on the same commit. No
database schema, no migration, no export change. Repository baseline `db51f89`
(schema 61). Evidence: [closure record](../../closure/tools/006-status.md) — the
delivered counts are 30 entries into 7 wires plus 3 standalone rather than 33 into 7,
and the live A/B token comparison is `NOT MET` with its method stated.

Companion plans: [Tools M005](005-tool-surface-budget-and-legible-validation.md) (hard on this
plan), [Tools M007](007-progressive-tool-exposure.md) (hard on this plan and on an ADR).
Companion research: [2026-12-02 review](../../research/2026-12-02-tool-surface-budget-and-discovery.md)
(option B, finding F7).
Origin: the same review. F7 measured that 33 of the 51 catalog tools belong to four groups that
share a transport and a handler shape, and F8 measured that every definition is paid on every
round — about 117 input tokens each at the one rate this repository has measured.

Primary class: context economy and provider-contract shape; the security model is unchanged.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable ADRs: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog and per-tool
settings — both preserved), [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md) (see §2
for the reading this plan depends on), [ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md)
(the browser boundary), [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (the MCP family,
untouched), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(budgets, unchanged).
Process: [planning process](../../003-planning-process.md) §2, §4, §5.

## 1. Objective

One outcome: the four families that share a transport advertise **one definition each** instead
of one definition per action, without changing which operations exist, which the owner can
disable, which budgets they charge, or which surface may use them.

33 catalog entries become 7 wire definitions:

| Wire tool | Entries | Actions |
|---|---|---|
| `browser` | 9 | navigate, back, snapshot, click, type, press, wait, screenshot, upload |
| `workspace` | 6 | list, read, write, edit, search, exec |
| `bot` | 4 | set_name, schedule_wake, set_continuity, check |
| `agent_lifecycle` | 5 | delegate, manage_agent, manage_subagent, task_verify, read_task_result |
| `agent_messages` | 3 | ask_parent, answer_parent, report_parent |
| `agent_capabilities` | 4 | request, grant, revoke, resolve_request |
| `agent_budget` | 2 | request_budget, request_slots |

The 51 provider-facing tools become 25. The 16 Agent-handled entries are 14 here because
`memory_remember` and `memory_harness_log` stay unmerged: Memory M021 selects one memory-write
path per run by rewriting that tool's description, and a shared wire tool would have to express
that choice per action instead of per tool. `memory_propose` is therefore also untouched.

This is a reduction in the *wire* surface, not in capability. Every one of the 33 entries keeps
its id, its `tool.<id>.enabled` key, its handler, its budget class, its requirements and its
surface mask.

## 2. Readiness and dependencies

- **Hard:** Tools M005 is closed. This plan consumes M005's per-round measurement to state the
  reduction in bytes, and M005's soft budget as the ceiling the merged surface must fit. Without
  M005 the reduction cannot be measured and the ceiling does not exist.
- **ADR reading this plan depends on (recorded, not an implementer work package).**
  [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md) decision 1 authorizes "granular
  workspace tools" and decision 4 caps the surface at "at most six tools". Read at the wire
  level, that forbids this plan. Read as a statement about which *operations* exist and how the
  owner controls them — its own stated context, "keep the per-turn schema small" — it is
  satisfied: no operation is added, removed or widened, six operations still exist, each is
  still individually disableable, and the wire surface is *smaller* than the cap. This plan takes
  the second reading and requires the closure record to state it. If the owner takes the first,
  §13 stops the work and a one-paragraph ADR-0021 amendment precedes it; ADR-0021 is superseded,
  never rewritten ([planning process](../../003-planning-process.md) §3).
- **ADR threshold.** No new ADR: ADR-0024's model survives intact (one catalog entry per
  operation, per-operation settings, per-operation refusal). The provider-facing *shape* changes,
  which is why M007 — which changes what is advertised per round, not merely how it is spelled —
  needs one and this plan does not.
- **Interface:** `ToolSpec` and `family_for` (`crates/eggui-server/src/tools/catalog.rs:346`,
  `:1185`), `ToolSet` (`crates/eggui-server/src/tools/mod.rs:124`, `:156`, `:165`, `:192`), the
  definition builder and the handler registry (`crates/eggui-server/src/main.rs:6434`, `:13807`,
  `:13858`), both execution paths (`:13870`, `:13940`), `ToolRow` and the Tools payload
  (`tools/mod.rs:282`, `tools/routes.rs`).
- **Operational:** the tree is committed before the closure record is written
  ([planning process](../../003-planning-process.md) §5).

## 3. Inspected current-state evidence

- The catalog is 53 entries: 51 tools plus two family entries whose tools are discovered at run
  time (`plugin`, `family_prefix: Some("plugin__")`, `catalog.rs:1010`; `mcp`,
  `Some("mcp__")`, `:1173`).
- The 33 mergeable entries, by prefix: `browser_*` 9, `workspace_*` 6, `set_bot_name` and
  `bot_*` 4, and 14 of the 16 `ToolHandler::Agent` entries (`main.rs:13834-13849`).
- `ToolSpec` (`catalog.rs:346-363`) already carries everything a merge needs and nothing that
  would have to be re-invented: `id`, `name`, `description`, `category`, `capability`,
  `surfaces`, `default_enabled`, `requirements`, `managed_by`, `family_prefix`, `execution`,
  `budget`. It has no field that says what a definition is called on the wire, which is the one
  missing piece.
- A definition is selected by catalog id, one at a time:
  `run_tool_definitions_with` (`main.rs:6434`) walks `CATALOG`, skips families and disabled
  entries, and extends with `tool_definition_candidates(spec.id)` — which builds a group and
  filters it to `definition.function.name == id`. The nine browser definitions come from
  `browser::tools::definitions()` (`crates/eggui-server/src/browser/tools.rs:44`), the six
  workspace definitions from `workspace_tool_definitions()` (`main.rs:6719`).
- Dispatch is keyed by catalog id: `tool_handler_for(name)` (`main.rs:13858`) resolves
  `family_for(name)?.id` and looks it up in `TOOL_HANDLER_REGISTRY` (`:13807`).
  `execute_tool_calls` classifies a call's concurrency by `family_for(&call.name)`
  (`:13870-13875`), and `execute_tool_calls_sequential` refuses through
  `tools.tool_set.block(name)` (`:13940` onward) before any handler runs.
- `ToolSet::block` (`tools/mod.rs:165`) resolves the name through `family_for` and returns
  `tool_disabled` for an owner choice or the hard code for a surface or requirement refusal.
  `family_for` (`catalog.rs:1185`) resolves an exact id first, then a family prefix — so a wire
  name that is not also a catalog id resolves to nothing today.
- Exactly four entries are `ConcurrentRead`: `web_search`, `knowledge_brief`, `memory_search`
  and `list_attachments` — pinned by `concurrent_read_allowlist_is_closed_and_budgeted`
  (`catalog.rs:1224`). Every one of the 33 mergeable entries is `Exclusive`, so merging them
  cannot change M003's batch composition.
- The two completeness tests assert one definition per entry
  (`every_provider_facing_definition_has_exactly_one_catalog_entry`, `main.rs:39289`, an exact
  ordered name list) and one handler per entry
  (`tool_handler_registry_covers_catalog_and_concurrent_reads`, `:30457`).

### Why the current tests do not measure this

Both completeness tests assert *shape*: one entry, one definition, one handler, and a frozen
name list. None asserts the size of the surface, so none can fail when the surface grows. The
support tests (`browser_tools_need_the_master_switch…`, `tools/mod.rs`) assert that a name is in
or out of a set — they never exercise a call, so a dispatch path that keys a merged call to the
wrong action would pass every one of them. There is no test that a catalog entry's provider
schema is reachable from a wire tool, because until this plan there is no wire/content split.

## 4. Invariants and non-goals

**Invariants.**

- **One catalog entry per action, unchanged.** Ids, `tool.<id>.enabled` keys, `ToolRow` rows and
  per-entry refusals survive. A merge never renames a settings key and never needs a migration.
- **No operation changes.** For all 33 entries the handler, budget class, `requirements`,
  `surfaces`, `capability` and `default_enabled` are byte-identical before and after.
- **Authorization is unchanged.** The run's `ToolSet` still decides which actions exist, and a
  merged definition's `action` enum contains exactly that run's enabled actions for that wire.
- **A disabled action is absent and refused** (ADR-0024 decision 4), with `tool_disabled` and a
  message that names the action and lists the ones available.
- **An action the wire does not declare is refused, not executed**, with a code that lists the
  valid actions. No merged call can reach a handler for an action that is not in the enum.
- **Per-action validation stays exact.** The merged schema is a *superset* of each action's
  parameters; the server enforces each action's required fields and bounds, which it already does
  for every callback. A missing or mistyped action field is a tool result, never a panic.
- **The four concurrent tools keep their class and their batching**, and the pinned allowlist
  test still passes unchanged.
- **The security model is untouched:** surfaces, hard requirements, grants, MCP approval and
  per-tool settings.
- **The M001 snapshot test is replaced by a stronger invariant,** not weakened or deleted.

**Non-goals.** Progressive exposure or a discovery tool (M007). Trimming, hiding or rearranging
which tools a run gets. Touching `plugin`/`mcp` or the memory tools. Changing M003's bound or
classes. Changing the settings storage model or the settings route. Changing any action's
description of what it does, beyond the merged tool's own description naming its actions.

## 5. Expected changes

### Code

- `crates/eggui-server/src/tools/catalog.rs`
  - `ToolSpec` gains `wire: &'static str` (the provider-facing name) and
    `action: Option<&'static str>` (the action name inside that wire tool; `None` when the entry
    is its own tool, in which case `wire == id`). All 53 entries set both.
  - A new invariant test: every entry has a wire, every `(wire, action)` pair is unique, a wire
    with actions has at least two of them, and every wire's entries agree on
    `surfaces`/`capability` unless the disagreement is listed explicitly.
- `crates/eggui-server/src/tools/wire.rs` (new, or a clearly named module beside `catalog`)
  - `wire_definition(wire, &[&'static ToolSpec]) -> ToolDefinition`: the merged schema is
    `{ "action": {"type":"string","enum":[…]}, …union of the actions' properties… }` with
    `required: ["action"]` and `additionalProperties: false`, and a description that names the
    actions and says to pick one. A single-entry wire returns today's definition unchanged.
  - Two actions on one wire must not declare the same property with an incompatible schema; a
    conflict is a build failure, not a silent preference.
- `crates/eggui-server/src/main.rs`
  - `run_tool_definitions_with` groups the run's enabled entries by `wire` and emits one
    definition per wire, in catalog order. `tool_definition_candidates` stays as the
    per-action schema source; it is no longer the definition list.
  - `tool_handler_for(name)` becomes `resolve_tool_call(wire, arguments) -> Option<ToolCallTarget>`
    returning the resolved `ToolSpec` and `ToolHandler`. Both call sites use it:
    `execute_tool_calls` for the concurrency class and `execute_tool_calls_sequential` for the
    guard and the dispatch.
  - The guard becomes `tool_set.block_call(wire, action)`; the existing codes are reused
    (`tool_disabled` for an owner-disabled action, the hard code for a surface or requirement
    refusal) and one new code, `tool_action_unknown`, covers an action the wire does not
    declare.
  - The plugin and MCP appends (`:17084`, `:17093`) and the finalization path (`:17099`) are
    untouched.
- `crates/eggui-server/src/tools/mod.rs`
  - `ToolSet::block` gains the action-aware sibling, and `contains` keeps its meaning for an
    exact id.
  - `ToolRow` gains `wire` and `action` so the page can group one row per action under one wire
    tool.
- `web/src/lib/components/settings/ToolsSettings.svelte`
  - Rows group under their wire tool, with the action name on each row. The toggle, the summary
    line and the reset action are unchanged; the store key stays the catalog id.

### Storage, protocol, security

- **Storage:** none. No migration, no new key, no new route.
- **Protocol:** `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts` change,
  because `ToolRow` gains two fields. Regenerate with
  `cargo run -p eggui-core --bin client-api-schema` and
  `npm --prefix web run generate:client-api-types`; `npm --prefix web run check` fails until the
  checked-in types match. The change is additive for a client.
- **Security:** none. No bind, grant, approval or surface change.

## 6. Ordered work packages

**WP1 — Describe the wire.** Add `wire`/`action` to all 53 entries, resolve every property-name
conflict inside a wire, and land the uniqueness/agreement test. No behavior change; the tree
still advertises today's names. Deliverable: the fields, the test, and a recorded list of any
wire that had to split into two tools.

**WP2 — Build the merged definitions.** `wire_definition`, its schema tests, and the
superset/conflict rules. Still no behavior change: the builder is public but unused by the
server, so clippy sees no dead code, and the tree keeps advertising today's per-action names.
Deliverable: merged definitions that a schema test can inspect.

**WP3 — Resolve dispatch by (wire, action).** `resolve_tool_call`, `block_call`,
`tool_action_unknown`, both execution paths, and `run_tool_definitions_with` switched to wires.
Deliverable: every action reachable through its wire, every refusal still exact.

**WP4 — The page groups by wire.** `ToolRow` fields, regeneration, and the grouped rendering at
1280 and 390 with keyboard reachability. Deliverable: the page, its captures, the contract check
green.

**WP5 — Replace the two completeness tests.** The M001 name list becomes "every catalog entry
maps to exactly one (wire, action), and every wire's enum is exactly its enabled actions"; the
handler test becomes per `(wire, action)`. Deliverable: tests that fail if a future entry skips
the wire model.

**WP6 — Measure and record.** With M005's instrumentation, record for a maximum bot surface and a
maximum ordinary-chat surface: definitions before and after, serialized bytes before and after,
and the share of the soft budget. Run the live A/B where the owner's credentials allow it and
record it as operational evidence with its method. Deliverable: the numbers in the closure
record and in the research note's measurement table.

Each package lands in order and is independently revertable per family; the families may ship
one at a time (browser, workspace, bot, agent/team) if a later one regresses.

## 7. Crash, cancel, error and concurrency semantics

- A malformed merged call — missing `action`, an action not in the enum, a missing or mistyped
  action field — is a tool result carrying a code and a message. The run continues. No path
  panics on a missing field.
- An unknown action never reaches a handler: `resolve_tool_call` fails before the guard's result
  is computed, and the refusal is produced from the catalog, not from the arguments.
- Concurrency is classified per resolved action. The four `ConcurrentRead` entries are not in the
  33, so the batch composition of every existing conversation is identical; the pinned allowlist
  test proves it in the same suite.
- A wire tool is advertised when at least one of its actions is enabled for the run. When every
  action is disabled the wire is absent from the schema and each call is refused
  `tool_disabled`.
- Cancel, the research deadline check and the tool-call guard order in
  `execute_tool_calls_sequential` are unchanged.
- The finalization path keeps advertising the same wire set with `tool_choice: none`
  (`main.rs:17099`).

## 8. Migration and compatibility

- **No schema, no data migration.** Existing `tool.<id>.enabled` rows keep exactly their current
  meaning; a row for `browser_click` still governs the `click` action.
- **Provider-facing:** 33 tool names stop being advertised and 7 appear. A stored conversation is
  data, not a schema: replaying it never re-dispatches, so no history rewriting is needed. A live
  run in flight keeps the surface it started with, as today.
- **Client:** two additive `ToolRow` fields. A client that does not read them renders one row per
  catalog entry exactly as it does now, which is why the page change is additive and the
  generated types are the only build-enforced part.
- **Documentation debt:** `architecture/tools.md` and any record naming the 51 names as the
  provider surface must be corrected in the same change, or the closure record names each one
  that is not.

## 9. Focused tests

- Every catalog entry maps to exactly one `(wire, action)`; the mapping is a bijection; a wire
  with actions has at least two.
- Each wire's `action` enum equals exactly the run's enabled actions for that wire; disabling one
  action removes exactly one enum member.
- A call to a disabled action is refused `tool_disabled`, and the message names the action and
  lists the available ones.
- A call whose action is not in the enum is refused `tool_action_unknown` with the valid actions
  listed, and no handler runs.
- A call that satisfies the merged schema but omits an action-required field returns a tool
  result naming the field; a call with a mistyped field does the same.
- Two actions on one wire that declare the same property incompatibly fail the build test.
- The merged schema's properties are a superset of every member action's properties, and the
  single-entry wire's definition is byte-identical to today's.
- `concurrent_read_allowlist_is_closed_and_budgeted` (`catalog.rs:1224`) passes unchanged, and
  the amended handler test still maps every `(wire, action)` to one handler.
- A disabled wire (every action off) is absent from `run_tool_definitions_with`, and its calls
  are refused.
- The Tools payload carries `wire` and `action` for every row and the page groups them; the
  contract check passes.

**What the new tests must not do.** They must not assert a frozen list of wire names the way the
M001 test asserted a frozen list of tool names — that is the pattern that let the count guard
survive a catalog it never measured. The invariant is the mapping, not the spelling.

## 10. Broad tests and verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-core -- --test-threads=1
cargo run -p eggui-core --bin client-api-schema
npm --prefix web run generate:client-api-types
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate: the Settings → Tools page at 1280 and 390, showing one group per wire tool, at
least one group expanded, a per-action toggle exercised, and the summary line still correct. The
existing settings mobile spec stays green.

Live comparison (operational, not an acceptance gate): two fresh conversations on the same
connection and model with the same prompt, one on the pre-merge binary and one on the post-merge
binary, reading `input_tokens` from the provider's usage. If the owner's credentials are not
available to the implementer, the closure record marks it `NOT MET` and states the method.

## 11. Docs

- `architecture/tools.md`: the wire/action model — one catalog entry per action, one definition
  per wire, the enum built from the run's enabled actions, the superset rule and the server-side
  per-action validation, and the two refusal codes.
- `plans/research/2026-12-02-tool-surface-budget-and-discovery.md`: the measurement table gains
  the post-merge numbers in WP6, and the estimate in option B is replaced by the measurement.
- `plans/subsystems/tools-roadmap.md` and `plans/registry.md`: M006's status, and M007 promoted
  only when M006 closes and its ADR is accepted.
- `plans/adrs/ADR-0021-…`: untouched. If the owner takes the wire-level reading, a superseding
  ADR is written first and this plan is amended to cite it.

## 12. Acceptance

1. The 33 entries map to 7 wire definitions, and every catalog entry maps to exactly one
   `(wire, action)` pair, proven by a test.
2. Each wire's enum is exactly the run's enabled actions; a disabled action is absent and is
   refused `tool_disabled` with its name in the message.
3. An undeclared action is refused `tool_action_unknown` listing the valid actions, and never
   reaches a handler.
4. Per-action required fields and bounds are still enforced, as tool results rather than run
   failures.
5. All 33 entries keep their id, settings key, handler, budget class, requirements, surfaces and
   default, proven by a before/after table in the closure record.
6. `concurrent_read_allowlist_is_closed_and_budgeted` passes unchanged, so M003 batching is
   untouched.
7. The maximum bot surface and maximum ordinary-chat surface are measured before and after in
   definitions and bytes, and both fit M005's soft budget.
8. The Tools page groups rows by wire tool, toggles an individual action, and renders correctly at
   1280 and 390 with keyboard reachability; the generated-client contract check is green.
9. The full Rust and web gates pass.

## 13. Stop conditions

- Stop if ADR-0021 decision 1 or 4 is read by the owner as a wire-level requirement. Obtain the
  superseding ADR first; do not implement against an ambiguous authorization.
- Stop if a merge would change a catalog id, a settings key, a handler, a budget class, a
  requirement or a surface mask. That is a capability change wearing a schema change's clothes.
- Stop if two actions on one wire declare the same property incompatibly and the wire cannot be
  expressed without `oneOf`/`anyOf`. Split the wire, record the extra tool, and continue; do not
  ship a schema whose meaning depends on provider-specific `oneOf` support.
- Stop if the measured action-selection comparison shows a material regression for a family.
  Record it, keep that family unmerged, and ship the rest.
- Stop if the work would touch M003's bound, its classes, the security model, or the dispatch
  order of results.
- Stop if a requirement can only be met by hiding an operation from the run rather than
  re-spelling it. That is M007's decision, not this plan's.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the exact commands
and their results, the before/after table for all 33 entries, the measured definition and byte
counts for both maximum surfaces, the browser captures, the contract regeneration, the ADR-0021
reading, and the live comparison's result or its `NOT MET` with its method. Update the Tools
roadmap and the registry.

Handoff: M007 becomes ready when this plan closes **and** its ADR is accepted; M007's core set is
expressed in the wire names this plan introduces, so it cannot start earlier. If a family was
left unmerged because of a selection regression, M007 must account for it in its own comparison.
