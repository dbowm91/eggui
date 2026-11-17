# Tools 001 — Tool catalog and per-tool settings: closure record

Status: **closed**, 2026-11-16. Every provider-facing tool is one code-defined
catalog entry, and the owner can turn each one on or off in Settings → Tools. The
provider schema is built from the resolved set only, a disabled tool is absent and
refused at dispatch with `tool_disabled`, and a hard surface or dependency refusal
is refused with `tool_unavailable` and its specific reason. No schema change:
`SCHEMA_VERSION` stays 36. Defaults preserve the previous tool matrix on every
surface.

Plan: [001-tool-catalog-and-settings](../../implementation/tools/001-tool-catalog-and-settings.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md). Authority:
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (accepted 2026-11-16), with
[ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(amended), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md) and
[ADR-0023](../../adrs/ADR-0023-general-mcp-client.md). Reference:
[tools architecture](../../../architecture/tools.md).

Baseline: `52b41af` with the Attachments M005 and Coding M009 work uncommitted in
the same tree. The M001 diff is additive on top; both milestones' tools, handlers,
tests and defaults are preserved, and the M005/M009 `ToolAvailability` flags are
replaced by catalog entries as this milestone requires.

## What changed

| Area | Change |
|---|---|
| Catalog | `crates/eggui-server/src/tools/catalog.rs` (new): `ToolSpec`, `ToolCategory`, `CapabilityClass`, `SurfaceMask`, `Requirement`, `ToolAvailability`, `BuildState`, the 26-entry `CATALOG` (23 concrete tools plus the `plugin`, `browser` and `mcp` families), lookup by id and family prefix, setting-id validation, and the surface/requirement hard layer. |
| Resolution | `crates/eggui-server/src/tools/mod.rs` (new): `ToolSettings` (a snapshot of `tool.<id>.enabled`), `ToolSet::resolve` (surface → requirements → build state → setting/default), `ToolSet::contains`/`block` for the dispatch guard, `enabled_ids`, and the `ToolRow` API shape. |
| Definitions | `run_tool_definitions_with(&ToolSet)` iterates the catalog and calls `tool_definition_candidates(id)`; a `#[cfg(test)] run_tool_definitions(availability)` keeps the old signature for the default-matrix tests. `plugin_tool_definitions` is appended only when the `plugin` family is in the set. |
| Availability | `ToolAvailability` moved to the catalog and lost `documents_allowed` and `workspace_tools_allowed`; it gained `workspace_present`, `bot_identity`, `scheduled` and `plugins_allowed`, and the five bot flags collapsed into `bot_identity`. `documents_available` and `regular_search_tool_definitions` are gone. |
| Dispatch | One guard at the top of `execute_tool_calls`, before wake pacing and every handler: a catalog tool absent from the run's set returns JSON `{untrusted, tool, error: tool_disabled|tool_unavailable, code, message}`, adds one bounded `error` activity row and never calls the handler. An unknown name keeps `Unsupported tool: <name>`. |
| Run start | `dispatch_run` reads the per-tool settings once, builds the hard facts once, resolves one `ToolSet`, stores it in `ToolRunState.tool_set`, and logs the enabled ids once at debug. A failed read falls back to catalog defaults with one warning. |
| Store | `crates/eggui-store/src/lib.rs`: `tool_settings()`, `tool_setting(id)`, `set_tool_setting(id, enabled)` and `reset_tool_settings()`. One key shape, `tool.<id>.enabled` = `1`/`0`; the store validates `[a-z0-9_]{1,64}` and reset deletes only `tool.%`. |
| Routes | `crates/eggui-server/src/tools/routes.rs` (new): `GET /api/v1/tools`, `PATCH /api/v1/tools/{id}`, `POST /api/v1/tools/reset`. Registered beside `/api/v1/settings`, which is unchanged. |
| Web | `routes.ts` adds `{name: 'settings', section}`; `api.ts` adds the tool types and three calls; `tools-settings.ts` holds grouping/filter/labels/row-state; `tools-state.svelte.ts` owns load, optimistic toggle with rollback, and reset; `ToolsSettings.svelte` is the page; `SettingsPage.svelte` renders it at `#/settings/tools` and links to it. |
| Tests | 18 new server tests (catalog defaults/hard layer/pending/families/snapshot, completeness, schema filter, dispatch `tool_disabled`/`tool_unavailable`/unknown, routes with HOST/ORIGIN, unknown/malformed/pending ids, reset), 2 new store tests, 19 new web tests, 1 browser spec. |
| Docs | `architecture/tools.md` (new), one line in `architecture/chat-flow.md`, **tool catalog** and **tool setting** in `plans/001-terminology-and-domain-model.md`, roadmap, registry, plan status, this record. |
| Unchanged | `SCHEMA_VERSION = 36`, no migration, `/api/v1/settings`, every tool handler and budget, the plugin host, the bot grant model, the three coarse switches' meaning, M005's document behaviour, M009's workspace behaviour. |

Schema delta: **none**.

## Settings keys

Exactly one shape: `tool.<id>.enabled`, value `"1"` or `"0"`, id validated
against the catalog (`[a-z0-9_]{1,64}`). An absent row means the catalog default.
The 26 valid ids are the catalog ids: `web_search`, `web_fetch`, `research`,
`memory_search`, `schedule_task`, `notify_owner`, `list_attachments`,
`search_attachments`, `read_attachment`, `write_document`, `edit_document`,
`build_software`, the six `workspace_*`, the five bot tools, `plugin`, `browser`
and `mcp`. `POST /api/v1/tools/reset` deletes only `tool.%` rows; the coarse
switches (`web_search_enabled`, `memory_enabled`, `coding_enabled`,
`attachment_tools_enabled`) are untouched.

## Removing the two temporary flags

M005 added `ToolAvailability.documents_allowed` and M009 added
`workspace_tools_allowed`. Both are gone:

- `documents_allowed = cfg!(feature = "documents") && !deep_requested` is now the
  `write_document`/`edit_document` catalog entries: surfaces
  `chat|scheduled|bot` (which excludes deep research) plus `Requirement::DocumentsCompiled`
  (which reads `cfg!(feature = "documents")`). The handler's second-layer
  `DocumentToolState.allowed` is set from the resolved set, so a per-tool toggle
  also disables a stale handler call.
- `workspace_tools_allowed` is now the hard fact `workspace_present` feeding
  `Requirement::Workspace` on the six `workspace_*` entries, whose surface mask
  excludes deep research. The production computation is unchanged
  (`live_coding_workspace_for_conversation` with kind `coding`, not `deleting`,
  not deep, coding not disabled).

No parallel flag mechanism remains. The catalog is the single source of truth for
per-tool exposure; `ToolAvailability` now carries only hard facts.

## Requirements-to-evidence matrix

### Plan §4 invariants

| Invariant | Evidence |
|---|---|
| Every provider-facing tool has exactly one entry; a definition without an entry fails; an entry without a definition fails | `every_provider_facing_definition_has_exactly_one_catalog_entry` asserts one definition per non-family entry with the same name, a stable 23-name snapshot, no static definition for a family, and no definition for an unknown id. `tool_definition_candidates` is keyed by catalog id and is the only definition path, so an orphaned builder is dead code under `-D warnings`. |
| The hard matrix is evaluated first and cannot be widened | `ToolSet::resolve` checks surface, then requirements, then build state, then the setting. `a_setting_narrows_but_never_widens_the_hard_layer` (bot tool in chat, workspace tool with no workspace, coding off with `tool.build_software=true`), `a_pending_tool_cannot_be_enabled_by_a_setting`, `a_surface_refusal_wins_before_a_requirement`. |
| Disabled means absent and refused; the refusal is a tool result | `a_disabled_tool_is_absent_and_refused_at_dispatch`: the schema lacks `write_document`, still has `edit_document`, dispatch returns `error=tool_disabled`, `code=tool_disabled`, `untrusted=true`, and `documents.calls == 0`. `a_hard_unavailable_tool_is_refused_with_its_reason`: `workspace_exec` returns `tool_unavailable`/`workspace_unavailable`; an unknown name still returns `Unsupported tool`. |
| A run resolves once; a change applies to the next run | `a_settings_snapshot_does_not_change_mid_run`: resolving again with the run's snapshot is identical after a second, different snapshot exists. Dispatch builds the set once before the provider loop (`ToolRunState.tool_set`) and never re-reads settings. |
| Keys are `tool.<id>.enabled`; unknown refused; absent means default | `setting_ids_are_a_closed_shape`, `a_stale_or_removed_setting_row_is_ignored`, `tool_setting_ids_are_shape_checked_and_bad_rows_are_ignored` (malformed ids error, well-shaped-but-unknown ids are refused by the route with 404, non-shape rows are ignored), `tools_routes_list_patch_and_reset...` (400/404/409). |
| Coarse switches remain authoritative; the page links, not duplicates | The facts are built from the same reads as before (`eggsearch_ready` already includes `web_search_enabled`, `memory_allowed` the memory policy, `coding_allowed` the coding switch + runtime). Rows carry `managed_by` and render a link; there is no second toggle. `web_search_enabled` off still removes the search trio (`research_tool_is_available_only_for_enabled_regular_web_search`). |
| MCP: allowlist enables, catalog disables; no approval logic here | No MCP client or approval path was added. `Requirement::McpApproved` is hard `false`, the family default is off, `PATCH tool.mcp {enabled:true}` is refused 409, and `GET /api/v1/tools` reports `mcp.available=false`. `the_family_toggle_governs_dynamic_tools` and `a_pending_tool_cannot_be_enabled_by_a_setting`. |
| Defaults preserve today's behavior exactly | The before/after table below, the existing definition tests, and `defaults_match_the_current_matrix_on_every_surface` (chat, deep, scheduled, bot). |

### Plan §5 surface

| Requirement | Evidence |
|---|---|
| `ToolSpec` fields, code-defined `const` slice, id lookup | `catalog.rs`; `catalog_ids_are_unique_and_valid_setting_ids`. |
| Initial entries cover the existing tools plus families | 23 concrete entries plus `plugin`, `browser`, `mcp`; the completeness snapshot. |
| `ToolSet::resolve` order | `resolve` and the hard-layer tests above. |
| `run_tool_definitions` filter | `run_tool_definitions_with`, plus the `#[cfg(test)]` default entry; the pre-catalog definition tests still assert their surfaces. |
| One dispatch guard | The guard in `execute_tool_calls`; three dispatch tests. |
| Store accessors, shape validation, reset | `tool_settings_round_trip_and_reset_leave_the_coarse_switches_alone`, `tool_setting_ids_are_shape_checked_and_bad_rows_are_ignored`. |
| Routes and error rules | `tools_routes_list_patch_and_reset_without_touching_the_settings_route`: GET shape, PATCH row, effective-count change, `/api/v1/settings` unchanged, 400/404/409, a PATCH without ORIGIN is 403 and writes nothing, reset restores defaults and leaves `web_search_enabled` false. |
| Web page, route, state, MCP note | `tools-settings.test.ts`, `tools-state.test.ts`, `tools-settings.svelte` component tests (grouping, badges, managed link, unavailable reason, search filter, optimistic toggle, reset, MCP note), `router.test.ts`, the browser spec and four captures. |
| Defaults table | The before/after table below. |

### Plan §12 acceptance

| Criterion | Status |
|---|---|
| One catalog governs every provider-facing tool; a missing entry fails | **met** (completeness test, catalog-driven definition loop) |
| The owner can enable or disable each tool; the page shows the effective set and the next-run rule | **met** (routes, page, browser spec) |
| A disabled tool is absent and refused; a hard restriction cannot be overridden | **met** (definition + dispatch tests, browser spec) |
| Defaults are byte-for-byte the current behavior | **met** for the provider schema on every existing surface (table below); one cosmetic finalization difference is recorded under deviations |
| MCP servers have a home without duplicated logic | **met**: the section is a mount point plus a note, `mcp.available` false |
| All gates pass | **met** (below) |

## Default-matrix equivalence

Provider definitions before (the old boolean matrix) and after (the catalog) for
each surface. `plugin__*` is appended separately in both and is not listed;
browser and MCP tools did not exist before and do not exist now.

| Surface and facts | Before | After |
|---|---|---|
| Ordinary chat; search, memory, coding ready; subagent on; no attachments or workspace | `web_search`, `web_fetch`, `research`, `memory_search`, `schedule_task`, `write_document`, `edit_document`, `build_software` | identical |
| Ordinary chat with one listable and ready document | the above plus `list_attachments`, `search_attachments`, `read_attachment` | identical |
| Ordinary chat with a live workspace | the chat set plus `workspace_list`, `workspace_read`, `workspace_write`, `workspace_edit`, `workspace_search`, `workspace_exec` | identical |
| Bot run (ordinary chat in a bot conversation), notifications on | chat set plus `notify_owner`, `set_bot_name`, `bot_schedule_wake`, `set_bot_continuity`, `bot_check`, `memory_propose` | identical |
| Scheduled task run with a workspace | `web_search`, `web_fetch`, `research`, `memory_search`, `notify_owner`, `write_document`, `edit_document`, `build_software`, the six `workspace_*`; no `schedule_task`, no attachment tools, no plugin tools | identical |
| Deep research (ordinary chat) | `web_search`, `web_fetch`, and `schedule_task` when task creation is allowed; no memory, attachment, document, coding or workspace tools | identical |
| Deep research in a bot conversation | the deep pair plus `schedule_task` and the five bot tools when granted | identical |
| `--no-default-features` chat | no document tools (`documents_available` was false) | identical (`DocumentsCompiled` unmet) |
| Global web search off | no search tools | identical |
| Coding off or runtime not ready | no `build_software` | identical |
| No workspace | no workspace tools | identical |

Existing matrix tests that still pass and assert the same surfaces:
`research_tool_is_available_only_for_enabled_regular_web_search`,
`file_tools_are_advertised_only_for_branch_documents_and_ready_state`,
`workspace_tools_are_advertised_only_with_a_workspace`,
`coding_is_never_available_in_deep_research_or_without_a_pin`,
`scheduled_task_tool_creates_one_task_per_run_in_three_attempts`,
`set_bot_name_is_advertised_only_when_the_run_belongs_to_a_bot` (the four sibling
bot tests too), `m005_definitions_are_two_strict_functions`,
`m005_documents_are_unavailable_in_deep_research`, and the settings/route tests.

One mechanical test change was needed and is not a behavior change: the OLD
`ToolAvailability` literals in the pre-M005 definition tests constructed an
artificial non-deep run with `documents_allowed: false`, a state production never
produced (`documents_available(false)` is true when the feature is compiled in).
The catalog correctly makes the two document tools default-on there, so those
tests filter them out with a documented `without_documents` helper before
asserting their own surface. `m005_definitions_are_two_strict_functions` now
asserts the catalog default directly.

## Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | **1001 passed, 0 failed, 4 ignored** (four binaries: 14 + 27 + 763 + 197) |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 74 files, **877 tests passed** |
| `npm --prefix web run build` | built (pre-existing >500 kB chunk warning) |
| `EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 npx playwright test tools-m001.spec.ts` (from `web/`) | **1 passed** |

The baseline before this milestone was 981 Rust tests (14 + 27 + 745 + 195); the
new tests account for the difference (18 server, 2 store). The web suite grew
from 71 files / 858 tests to 74 / 877.

## Browser evidence

`web/e2e/tools-m001.spec.ts` runs the real app and the mock provider, resets the
tool settings first and last, and walks the plan's browser gate:

| Capture | What it shows |
|---|---|
| [`m001-tools-page-enabled.png`](001/m001-tools-page-enabled.png) | `#/settings/tools`: the catalog grouped by category, `7 of 26 active for a new chat`, the next-run rule, `write_document` on, and the managed links for the coarse switches. |
| [`m001-tools-page-disabled.png`](001/m001-tools-page-disabled.png) | The same page after disabling `write_document`: the row reads Off and the effective count drops by one. |
| [`m001-disabled-run-without-tool.png`](001/m001-disabled-run-without-tool.png) | A chat with the document model after the toggle: the model answers "Document tools are not available for this run." because `write_document` was not in the provider request. |
| [`m001-enabled-run-with-tool.png`](001/m001-enabled-run-with-tool.png) | After re-enabling: the next run advertises `write_document` and produces a DOCX card. |

The spec also asserts the setting survives a reload, and reads the mock provider's
`/__test/last-request` to assert the actual provider schema: `write_document`
absent and `edit_document` present in the disabled run, `write_document` present
after re-enabling. That is the "absent from the run" evidence, not only the UI.

### Restart evidence

The store test reopens the database and still sees the two overrides, then resets
them; a reset restores the defaults. The browser spec reloads the page and the
disabled row stays off, which reads the same server value. No server restart is
performed in the spec because the value is one SQLite row and the store test
already covers reopen.

## Not run

- **A live-provider run.** No provider credential is available in this
  environment. The same schema and refusal are covered by the definition and
  dispatch tests, the mock-provider browser spec and the captured provider
  request above.
- **A real server restart mid-spec.** Covered by the store reopen test and the
  page reload; see above.
- **Integration M015's MCP section.** It does not exist yet, so the page renders
  its note. `mcp.available` is a constant `false` in `tools/mod.rs`.

## Known risks

- **Silent capability loss.** A disabled tool makes an answer worse without an
  error. The effective count, the row state and the `tool_disabled` result are the
  only visibility; there is no warning inside the run.
- **Capability class is documentation.** `Read`/`Write`/`Execute`/`Network`/`Egress`
  drives a badge only. Enforcement stays in each handler and the surface mask.
- **The coarse switches stay separate.** `web_search_enabled`, `memory_enabled`
  and `coding_enabled` (and, for attachments, `attachment_tools_enabled`) remain
  the control for their tools; the page links to them. Unifying them is future
  work, so a per-tool toggle cannot re-enable a tool whose coarse switch is off.
- **Two MCP layers.** The catalog can only disable; the allowlist enables.
  Enabling an unapproved MCP tool is impossible because `Requirement::McpApproved`
  is hard `false` and the route refuses the family with 409, but the positive
  direction (allowlist enables) is M015's test, not this milestone's.
- **A per-tool toggle can outlive a tool.** A stale `tool.<id>.enabled` row for a
  removed tool is ignored by `ToolSettings::from_pairs` and by reset, but it stays
  in `app_settings` until a reset. It has no effect.
- **The page's effective count is a preview.** It models an ordinary chat with a
  configured search integration, no attachments, no workspace and no bot. A real
  run can differ (and `unavailable_reason` says why per row).
- **Bot grants are coarse.** The ADR-0020 grant model is not implemented; this
  milestone reads bot identity/consent as one hard fact and adds no grant, so a
  future grant layer must be inserted before the catalog, as the plan requires.

## Deviations and assumptions

1. **`run_tool_definitions` is test-only.** The plan says it "keeps its signature
   and gains a `&ToolSet` filter". A run must use its once-resolved set, so the
   production path is `run_tool_definitions_with(&ToolSet)` and the old signature
   remains for the default-matrix tests under `#[cfg(test)]`. The semantics and
   every existing definition test are unchanged.
2. **The coarse switches are applied when the facts are built, not inside
   `resolve`.** Re-applying `managed_by` would double-gate and could change a
   memory or coding edge case. `managed_by` is UI metadata; the switch's effect is
   already inside the hard fact. `attachment_tools_enabled` is included as a
   fourth managed-by link because it is an existing switch that governs those
   tools.
3. **Finalization no longer narrows the tool facts.** The old matrix ANDed most
   flags with `!finalizing`. The catalog drops that: the first finalizing round
   still sends `tool_choice: "none"` with the definitions, and a retry sends no
   tools. A none-choice request cannot invoke a tool, so there is no capability
   change; it removes the last hand matrix. This is the one cosmetic schema
   difference.
4. **The five bot flags collapsed into `bot_identity`.** In production they were
   always set from `bot.is_some()`; the five definition tests now set the one
   fact.
5. **`ToolRow.available` means "exists in this build".** The per-run hard reason
   is `unavailable_reason`, so a built tool that is merely inactive in a new chat
   (for example `notify_owner`, or a workspace tool with no workspace) can still
   be toggled. The page distinguishes `pending`, `inactive` and `off`.
6. **Routes add `effective`, `overrides` and a top-level `effective`** beyond the
   plan's row list. The page needs them for the summary; they are additive.
7. **Enabling a pending tool is refused with 409 `tool_unavailable`**, while
   disabling it is accepted so an owner can pin the default. The plan only
   requires that an unavailable tool is not enabled.
8. **The bot context-preview route was not extended.** It previews bot context,
   not tools, and changing it would touch Bots M008's contract. The resolved set
   is logged once at debug (ids only) instead, and the effective set is visible on
   the page.
9. **Baseline is `52b41af`, not the plan's `e13c093`.** The plan's line predates
   the M005/M009 closure work; the status line records the real baseline.

## Acceptance status

**Closed.** One catalog governs all 23 static tools and three families; the
completeness test fails when a definition and its entry disagree; the owner can
toggle each tool and reset; a disabled tool is absent and refused, a hard
restriction is refused with its reason and cannot be widened; defaults match the
previous matrix on every surface; the MCP section is a mount point behind a false
availability flag; and every required gate is green.
