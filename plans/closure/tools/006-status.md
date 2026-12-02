# Tools M006 — Consolidate the browser, workspace, bot and agent/team families behind action schemas: closure record

Status: **closed**, with the delivered counts recorded as **30 entries into 7 wire
tools plus 3 entries kept standalone** rather than the plan's "33 into 7"; the
live A/B token comparison is **NOT MET** and its method is stated. Implemented
2026-12-02 and committed at `14bdef5`, together with Tools M005 — the two
milestones overlap in every file that carries the wire through the round's payload
(`main.rs`, `tools/mod.rs`, the client contract and the Tools page), so a
file-level split would have committed a tree that does not build. Each milestone
carries its own plan, matrix and record. Additive client contract change; no
database schema, no migration, no export change.

Plan: [006-consolidate-tool-families](../../implementation/tools/006-consolidate-tool-families.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Decisions: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog model,
preserved — its decision 5 is untouched by this milestone and is the one Tools
M007's proposed [ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md)
supersedes), [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md) (the
reading recorded under `## Deviations`), [ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md)
and [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (the families, unchanged
in every respect except their wire spelling), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(budgets, unchanged).

Baseline: the plan records `db51f89`, schema 61. This milestone adds no migration
and no schema; the branch is `feat/reconcile-agent-web-memory-20261122`.

## Implementation scope

- **The classification lives with the catalog.** `ToolSpec`
  (`crates/eggui-server/src/tools/catalog.rs:346`) gains `wire` (`:350`, the
  provider-facing name) and `action` (`:353`, the name inside that wire;
  `None` when the entry is its own tool, in which case `wire == id`). All 53
  entries set both. `wire_entries` (`:1309`) iterates a wire's entries and
  `is_merged` distinguishes the two cases.
- **The invariant test.** `every_entry_maps_to_exactly_one_wire_and_action`
  (`catalog.rs:1363`) asserts a unique `(wire, action)` pair per entry, that an
  unmerged entry is its own wire, that a merged wire has at least two actions, and
  that every entry of a wire agrees on `surfaces` with two recorded exceptions.
  It deliberately does **not** assert capability equality (see `## Deviations`).
- **The merged definition.** `crates/eggui-server/src/tools/wire.rs`:
  `wire_definition` (`:30`) builds `{ action: enum, union of properties }`
  with `required: ["action"]`, `additionalProperties: false`, and a description
  that lists each action; `MAX_DESCRIPTION_BYTES` (`:22`) is 2,048 with a debug
  assert, because a merged description is the one field that grows with the merge.
  `widen` (`:149`) is the compatibility rule: same `type` unions the type sets,
  `enum` unions, `minimum`/`minLength`/`minItems` take the minimum and their
  maxima take the maximum, a bound only one side declares is dropped, and anything
  else must match. A single unmerged entry returns today's definition
  byte-identically, and a single enabled action of a merged wire still carries the
  `action` field (both pinned by tests at `:277` and `:339`).
- **Advertising.** `run_tool_definitions_with` (`main.rs:6440`) groups the run's
  enabled entries by wire in catalog order and emits one definition per wire
  (`:6460`); `tool_definition_candidates` (`:6383`) stays the per-action schema
  source and is no longer the definition list.
- **Dispatch.** `ResolvedToolCall` / `ToolCallRefusal` (`main.rs:13930`,
  `:13936`) and `resolve_tool_call` (`:13946`) rewrite a merged call to the
  catalog id of its action and strip `action` from the arguments, so every
  handler, budget class and guard below still sees one entry per action.
  `concurrent_read_call` (`:14005`) derives the execution class from the
  resolved entry, so M003's batching is unchanged. An undeclared or missing action
  becomes a `tool_action_unknown` tool result before any handler is reached
  (`:14111`, with the guard following at `:14137`).
- **The refusals.** `ToolBlock.message` is now `String` (`tools/mod.rs:88`,
  the one shape change in the refusal type) so `block_call` (`:200`) can name
  the action and the actions still available; `available_actions` (`:221`)
  is the list. The codes are unchanged — `tool_disabled` for an owner choice, the
  hard code for a surface or requirement refusal — plus `tool_action_unknown`.
- **The page.** `ToolRow` gains `wire` and `action`
  (`crates/eggui-core/src/client_api_dtos.rs:979`, `:982`);
  `groupByWire` (`web/src/lib/tools-settings.ts:86`) groups rows in row order
  and `ToolsSettings.svelte:162-181` renders one heading per wire, only when it
  has more than one action, with an `action: <name>` badge per row. The toggle,
  its `tool.<id>.enabled` key, the summary and the reset action are unchanged.

## The delivered wire table

Thirty of the plan's 33 mergeable entries are merged; three are standalone, which
is §13's sanctioned split.

| Wire tool | Entries | Actions |
|---|---|---|
| `browser` | 9 | navigate, back, snapshot, click, type, press, wait, screenshot, upload |
| `workspace` | 6 | list, read, write, edit, search, exec |
| `agent_capabilities` | 4 | request, grant, revoke, resolve_request |
| `bot` | 3 | set_name, schedule_wake, set_continuity |
| `agent_lifecycle` | 3 | delegate, task_verify, read_task_result |
| `agent_messages` | 3 | ask_parent, answer_agent, report_parent |
| `agent_budget` | 2 | request_budget, request_slots |

Kept standalone, with the reason:

| Entry | Reason |
|---|---|
| `manage_agent` | It already declares its own `action` parameter (`create`, `update`, `pause`, …), which cannot coexist with a discriminator of the same name; merging would need `oneOf`. |
| `manage_subagent` | Same conflict: its own `action` parameter. |
| `bot_check` | Its `name` means a check name with its own bound, not a bot name — the same property name with a different meaning, which `widen` must not paper over. |

Counted over the whole catalog: 53 entries are 30 wire tools — 21 non-family tool
entries that are their own wire, the 7 merged wires above, and the two family
entries (`plugin`, `mcp`). The 51 provider-facing tools are therefore 28 wire
tools.

### Nothing else changed on any entry

The `catalog.rs` diff adds only `wire`, `action` and the new test's own lines:
23 x `action: None`, and the wire/action pairs above. No `id`, `name`,
`description`, `category`, `capability`, `surfaces`, `default_enabled`,
`requirements`, `managed_by`, `family_prefix`, `execution` or `budget` line
was touched, so every entry keeps its settings key, handler, budget class,
requirements, surfaces, capability and default. That is the plan's acceptance 5,
proven by the shape of the diff rather than by a before/after copy.

## Measurement (plan §12.7)

The maximum default surface — every hard fact true, no owner override, no plugin
and no MCP definition — measured with M005's instrumentation
(`maximum_default_surface_fits_the_soft_budget`, `main.rs:39759`):

| | Definitions | Serialized bytes | Share of the 96 KiB goal |
|---|---|---|---|
| Before M006 (at `5b0e5a4`) | 50 | 38,020 | 38.7% |
| After M006 (at `14bdef5`) | 27 | 30,147 | 30.7% |
| Saved | 23 | 7,873 (-20.7%) | 7.9 points |

Both fit M005's soft goal, with 3.26x headroom after the merge (2.59x before).
The nine-family reduction is 23 definitions, exactly the difference between the 30
merged entries and the 7 wires they became. The union fixture bounds both the
maximum bot surface and the maximum ordinary-chat surface, so "both fit" follows
from the union fitting; the two surfaces were not measured separately.

This table is the maximum fixture, not what the Settings page previews. The page
measures a new chat's default surface with the same builder and serializer, and its
1280 capture renders that as "11 KiB of a 96 KiB goal" — 10 active tools — which is a
subset of the 30,147-byte fixture above. The two numbers are different measurements of
different sets, not a contradiction.

## Requirements to evidence

Plan §12, nine items.

| # | Acceptance | Status | Evidence |
|---|---|---|---|
| 1 | The 33 entries map to 7 wire definitions, and every catalog entry maps to exactly one `(wire, action)` pair, proven by a test. | PARTIAL | The bijection is proven by `every_entry_maps_to_exactly_one_wire_and_action` (`catalog.rs:1363`) over all 53 entries. The counts differ from the plan: **30** entries became the 7 wires and `manage_agent`, `manage_subagent` and `bot_check` stayed standalone (§13's split, reasons above). |
| 2 | Each wire's enum is exactly the run's enabled actions; a disabled action is absent and refused `tool_disabled` with its name in the message. | PASS | `a_wire_advertises_exactly_its_enabled_actions` (`main.rs:39582`), `disabling_one_action_removes_exactly_one_enum_member` (`:39639`, which disables `browser_click` and asserts an 8-member enum that still contains `navigate`), and `a_disabled_action_is_refused_with_its_name_and_the_available_ones` (`:39690`, asserting `tool_disabled`, the action's name and an available action's name). |
| 3 | An undeclared action is refused `tool_action_unknown` listing the valid actions, and never reaches a handler. | PASS | `an_undeclared_action_is_refused_and_names_the_valid_ones` (`:39706`) asserts both an unknown action and a missing one, and that the missing case lists all nine browser actions. In the loop the refusal is produced and the call continues before `tool_handler_for` is consulted (`main.rs:14095-14125`, guard at `:14137`). |
| 4 | Per-action required fields and bounds are still enforced, as tool results rather than run failures. | PARTIAL | The handlers are unchanged and remain the authority, and `resolve_tool_call_rewrites_a_merged_call_to_its_action` (`:39656`) proves the `action` field is stripped and the remaining arguments pass through unchanged. But the tests that prove a missing or mistyped action field becomes a tool result (`set_bot_name_refuses_outside_a_bot_run_and_bad_arguments`, `:36295`; `bot_schedule_wake_refuses_outside_a_bot_run_and_validates_its_arguments`, `:36531`) call the handler directly, not through a merged wire call. No test drives `{"action":"schedule_wake"}` with a missing field end to end. |
| 5 | All 33 entries keep their id, settings key, handler, budget class, requirements, surfaces and default, proven by a before/after table. | PASS | The wire table above plus the diff shape: the catalog diff adds only `wire`/`action`. `every_catalog_entry_maps_to_exactly_one_provider_definition` (`:39544`) asserts every non-family entry still has exactly one definition named as its own id and is reachable from its wire; `tool_handler_registry_covers_catalog_and_concurrent_reads` still asserts one handler per entry. |
| 6 | `concurrent_read_allowlist_is_closed_and_budgeted` passes unchanged, so M003's batching is untouched. | PASS | The test passes unchanged in the 1,037-test server run. The four `ConcurrentRead` entries (`web_search`, `knowledge_brief`, `memory_search`, `list_attachments`) are not among the merged 30, and `concurrent_read_call` (`main.rs:14005`) derives the class from the resolved entry, so batch composition is identical. |
| 7 | The maximum bot surface and maximum ordinary-chat surface are measured before and after in definitions and bytes, and both fit M005's soft budget. | PASS | The measurement table above: 50/38,020 to 27/30,147 against a 98,304-byte goal. The fixture is the union of the bot and chat facts, so it bounds both surfaces; a separate per-surface number was not recorded (stated in the table's note). |
| 8 | The Tools page groups rows by wire tool, toggles an individual action, and renders correctly at 1280 and 390 with keyboard reachability; the generated-client contract check is green. | PARTIAL | Grouping, the action badge and both widths are asserted by `web/e2e/tools-m006.spec.ts` and captured as `plans/closure/tools/006/m006-tools-1280.png` (1280x900) and `m006-tools-390.png` (390x844), which were read back. The group control is a native `<button>` and the toggles are native inputs, so they are focusable and Enter/Space-activatable, and `tools-m016.spec.ts` exercises that pattern on the same page family — but no spec drives the wire group from the keyboard, so the claim rests on the element type, not on an assertion. `check:client-api-types` is green. |
| 9 | The full Rust and web gates pass. | PASS | See `## Gates`. |

## Gates

Run in `/Users/davidbowman/projects/eggui` on the working tree that was then
committed unchanged as `14bdef5`.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,037 passed, 0 failed, 6 ignored (290.79 s). |
| `cargo test -p eggui-core -- --test-threads=1` | 23 passed, 0 failed. |
| `cargo run -p eggui-core --bin client-api-schema` | rewrote the file identically; `git diff` on the schema is empty after the run. |
| `npm --prefix web run check` | 0 errors, 0 warnings; `check:client-api-types` green. |
| `npm --prefix web run test` | 1,083 tests across 109 files passed, including the new `groupByWire` test and the updated fixtures. |
| `npm --prefix web run build` | succeeded. |
| Browser gate, isolated port 4,180 | `tools-m006.spec.ts`, `settings-mobile.spec.ts` and `tools-m001.spec.ts` pass. The owner's instance on 4,173 was never used or restarted. |

## Deviations recorded

1. **The counts are 30 into 7 plus 3 standalone, not 33 into 7.** Three entries
   could not be merged without a `oneOf` schema or a property-name collision:
   `manage_agent` and `manage_subagent` already declare their own `action`
   parameter, and `bot_check`'s `name` is a check name with a different bound.
   §13 permits exactly this split ("split the wire, record the extra tool"), and
   the closure records it rather than describing the plan's table as met.
2. **`widen` replaced strict schema equality.** The plan said two actions
   declaring the same property incompatibly is a build failure. Strict equality
   caused cascading, unjustified splits (`bot_check.name`, and
   `task_verify.item_id` declared `["string","null"]` against `"string"`), so
   the rule is now a **superset**: the wire may advertise the loosest bound and the
   handler stays authoritative. A property named `action` inside an action is
   still a definition-level conflict, which is why the two `manage_*` entries are
   standalone. Description differences are ignored for compatibility.
3. **Capability equality is deliberately not asserted.** `capability` is
   documentation and UI, read only through `ToolRow`; the security boundary is
   `surfaces`, which is asserted. A wire may therefore honestly mix a `Read` and
   a `Network` action, and the test says so instead of pretending otherwise.
4. **The ADR-0021 reading is the operations-and-control reading.** Decision 1
   authorizes granular workspace tools and decision 4 caps the surface at "at most
   six tools". Read at the wire level that would forbid this plan; read as a
   statement about which operations exist and how the owner controls them — its own
   stated context — it is satisfied: no operation was added, removed or widened,
   six workspace operations still exist, each is still individually disableable
   under `tool.<id>.enabled`, and the workspace wire is a *smaller* surface than
   the cap. The plan took the second reading and this record states it. ADR-0021
   was not rewritten and no superseding ADR was needed, which is the plan's own
   threshold: the catalog model survived intact.
5. **The page keeps one row per catalog entry, grouped under a wire heading.** It
   is not one toggle per wire: the owner's key is `tool.<id>.enabled`, and the
   heading appears only for a wire with more than one action.
6. **`ToolBlock.message` became `String`** (from `&'static str`, dropping
   `Copy`) so a merged refusal can name the action and the available actions.
7. **The M001 name-list snapshot was replaced, not deleted.** It became
   `every_catalog_entry_maps_to_exactly_one_provider_definition`, which asserts
   the mapping and the wire reachability instead of a frozen list of 51 names.
8. **M005 and M006 landed in one commit** (`14bdef5`), a process divergence forced
   by overlapping files.
9. **The memory tools are untouched**, as the plan required: `memory_remember`,
   `memory_propose` and `memory_harness_log` stay their own tools because Memory
   M021 selects one memory-write path per run by rewriting that tool's description.

## Known limits

- **The live A/B token comparison is NOT MET.** It needs the owner's credentials
  and a live model. The method, unchanged from the plan: two fresh conversations
  on the same connection and model with the same one-line prompt, one on the
  pre-merge binary at `5b0e5a4` and one on `14bdef5`, reading `input_tokens`
  from the provider's usage. The measured saving in this record is in **bytes**,
  not tokens; the 117-tokens-per-definition rate would suggest roughly 2,700
  tokens per round for the 23 removed definitions, and that is an estimate, not a
  measurement.
- **Model compliance with action enums is unmeasured.** The research note left it
  open and the A/B would have answered it. What is proven is that a declared action
  resolves, a disabled one is refused and an undeclared one never reaches a
  handler.
- **The merged description is capped at 2,048 bytes with a debug assert.** A
  future wire with many long action descriptions must shorten them rather than
  exceed the provider's own description bound.
- **An action's argument error is the handler's message**, not the wire's: the
  merged schema is a superset, so per-action required fields are enforced below
  the schema and reported in the handler's vocabulary.
- **The M001 Tools-page captures now predate the grouped page.** They were
  re-rendered by this session's browser runs and restored rather than committed;
  M006's own captures are the current evidence.

## Handoff

Tools M005 is closed on the same commit. Tools M007 remains blocked on the ADR its
plan requires; it is written as
[ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md), **proposed** and
awaiting the owner's acceptance, and M007 cannot start before that acceptance.
When M007 runs, its core set is expressed in the seven wire names above, and its
comparison must account for the three standalone entries this record kept out of
the merge.
