# Tools M001 — Tool catalog and per-tool settings

Status: **closed**, 2026-11-16. [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md)
accepted 2026-11-16. No schema. Implementation and evidence:
[closure record](../../closure/tools/001-status.md).

Repository baseline: `52b41af` (schema 36; the Attachments M005 and Coding M009 work is uncommitted in the same tree). Preserve every existing
tool's availability, the search switch, the memory policy, the coding switch, the
plugin host and the bot grants.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md). Applicable
ADRs: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (this line),
[ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(amended), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md) (grants
before the catalog), [ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (MCP
resolution). Process: [planning process](../../003-planning-process.md) §2.

Primary class: product control surface (tool exposure).

## 1. Objective

Every provider-facing tool is governed by one catalog, and the owner can turn
each tool on or off in Settings → Tools.

Today the surface is a hand-written boolean matrix. `ToolAvailability`
(`crates/eggui-server/src/main.rs:5246`) has fourteen flags assembled per run, and
`run_tool_definitions` (`:5289`) turns them into a schema. There is no owner
control beyond three coarse switches (`web_search_enabled`, `memory_enabled`,
`coding_enabled`), and every new tool adds another boolean to a matrix that
already needs a dedicated test helper (`:21793`).

This milestone adds a code-defined catalog, per-tool settings stored in the
existing `app_settings` key-value table, a resolution step that keeps the hard
surface matrix authoritative, and a Tools page that shows both the toggles and the
effective set. It also gives the MCP server manager a home: the Integration M015
component mounts here when it is available.

Why now: four planned milestones add tools — documents, workspace, browser and
MCP. Without a catalog, each would add another flag and another branch, and the
owner would still have no control.

## 2. Readiness and dependencies

HARD: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) accepted.

INTERFACE: `ToolAvailability` and `run_tool_definitions`
(`crates/eggui-server/src/main.rs:5246`, `:5289`), `execute_tool_calls`
(`:9949`), `plugin_tool_definitions` (`:5624`), the `app_settings` accessors and
`set_setting_flag` (`crates/eggui-store/src/lib.rs:7548`), the `/api/v1/settings`
route and handlers (`main.rs:790`, `:2724`, `:2971`), `SettingsPage.svelte`
(`web/src/lib/components/settings/SettingsPage.svelte:270`), `routes.ts` (`:47`).

SOFT: Integration M015 (the MCP server section mounts here when it lands);
Attachments M005, Coding M009 and Integration M014 (their tools register as
catalog entries with defaults).

OPERATIONAL: none. No new dependency, no network, no schema.

## 3. Inspected current-state evidence

- `ToolAvailability` is a struct of booleans (`main.rs:5246`) and
  `run_tool_definitions(availability)` (`:5289`) builds the schema from it. The
  test helper `tool_availability(...)` (`:21793`) exists precisely because the
  matrix is already awkward to construct.
- `execute_tool_calls` (`main.rs:9949`) dispatches by name; an unknown or
  unavailable name has no single refusal path today — each handler checks its own
  flag.
- `app_settings` is an existing key-value table with typed accessors
  (`web_search_enabled` at `crates/eggui-store/src/lib.rs:2184`,
  `set_setting_flag` at `:7548`). Migrations seed defaults by inserting rows
  (`0008_web_search_defaults.sql`, `0009_scoped_memory.sql`).
- `/api/v1/settings` is one GET/PATCH route (`main.rs:790`) whose handler
  assembles a large view from typed accessors (`:2724`). It is already large; a
  catalog with per-tool state should not be added to it.
- `SettingsPage.svelte` is one long page of sections; the existing
  `tools-title` section (`:270`) holds search budgets, not a tool catalog.
  `PluginSettings.svelte` is the precedent for a self-contained settings
  component.
- `routes.ts` parses `#/settings` as a single route (`:47`); there is no
  sub-route and no per-section state.
- `plugin_tool_definitions` (`main.rs:5624`) shows the existing pattern for a
  dynamic tool family (plugins); MCP will follow it.

## 4. Invariants and non-goals

Invariants:

- Every provider-facing tool has exactly one catalog entry. A definition without
  an entry fails the test suite; a catalog entry without a definition is allowed
  only when its requirement is unmet (for example a workspace tool with no
  workspace), and is then reported as unavailable.
- The hard matrix is evaluated first and is not owner-overridable: surface
  (chat, scheduled, bot, deep research), dependency (attachments, workspace,
  runtime, bot identity), and bot grants (ADR-0020). The owner can narrow, never
  widen.
- A disabled tool is absent from the provider schema and refused at dispatch with
  `tool_disabled`; the refusal is a tool result, not a run failure.
- A run resolves its tool set once at start; a settings change applies to the next
  run. The page states this.
- Settings keys are `tool.<id>.enabled` with `id` validated against the catalog;
  an unknown key is refused. Absent means the catalog default.
- The existing coarse switches remain authoritative for the tools they govern
  (`web_search_enabled` for search, `memory_enabled` for `memory_search`,
  `coding_enabled` for `build_software`); the catalog shows those rows as managed
  elsewhere rather than duplicating the control.
- MCP resolves as "allowlist enables, catalog disables": a catalog toggle can
  hide an approved MCP tool and can never expose an unapproved one.
- Defaults preserve today's behavior exactly.

Non-goals:

- Per-conversation tool policy (the existing search toggle and memory-off switch
  stay as they are).
- User-defined static tools, a tool builder, or a marketplace.
- Tool-call analytics, per-tool quotas, or per-tool approval prompts.
- Changing any tool's execution, budgets or security boundary.
- Changing the bot grant model.
- Unifying the three coarse switches into the catalog (a future milestone; this
  plan links to them instead).

## 5. Expected changes

### 5.1 Catalog

`crates/eggui-server/src/tools/catalog.rs`:

```rust
pub struct ToolSpec {
    pub id: &'static str,              // "workspace_exec"
    pub name: &'static str,            // "Run a workspace command"
    pub description: &'static str,     // one line, UI only
    pub category: ToolCategory,        // Search|Attachments|Memory|Scheduling|Bots|Coding|Documents|Workspace|Browser|Mcp|Plugins
    pub capability: CapabilityClass,   // Read|Write|Execute|Network|Egress
    pub surfaces: SurfaceMask,         // CHAT|SCHEDULED|BOT|DEEP (hard)
    pub default_enabled: bool,
    pub requirements: &'static [Requirement], // Attachments|Workspace|Runtime|BotIdentity|McpApproved
    pub managed_by: Option<&'static str>,     // an existing coarse setting
}
```

- The catalog is a `const` slice plus a lookup by id. It is code-defined; the
  owner toggles, never authors.
- Initial entries cover the fourteen existing tools, `plugin__*` as a family
  entry, and placeholders for the planned tool families (`write_document`,
  `edit_document`, `workspace_*`, `browser_*`, `mcp__*`) that register when their
  plans land. A family entry expands to its concrete tools at resolution.

### 5.2 Resolution

- `ToolSet::resolve(availability: &ToolAvailability, settings: &ToolSettings) ->
  ToolSet` applies, in order: the hard surface and requirement matrix; bot
  grants; the coarse `managed_by` switch; the per-tool setting; the default.
- `run_tool_definitions` keeps its signature and gains a `&ToolSet` filter, so
  the existing matrix tests continue to assert the hard layer unchanged.
- `execute_tool_calls` gains one guard before dispatch: if the resolved set does
  not contain the name, return `tool_disabled` (or the specific
  `tool_unavailable` reason) without calling the handler.
- The resolved set is logged once per run at debug level (ids only) and is
  returned by the run's context preview if one exists; no new event.

### 5.3 Store

- `tool_settings() -> BTreeMap<String, bool>`, `tool_setting(id) ->
  Option<bool>`, `set_tool_setting(id, enabled)`, `reset_tool_settings()`.
- Keys are `tool.<id>.enabled` with value `"1"` or `"0"`; a reset deletes every
  `tool.%` key.
- The store validates the id shape (`[a-z0-9_]{1,64}`); the server validates it
  against the catalog before writing.

### 5.4 Routes

- `GET /api/v1/tools` → `{ tools: [...], mcp: { available, servers } }`. Each row
  carries `id`, `name`, `description`, `category`, `capability`, `surfaces`,
  `default_enabled`, `enabled`, `available`, `unavailable_reason`, `managed_by`.
- `PATCH /api/v1/tools/{id}` `{enabled: bool}` → the updated row. State-changing
  request rules apply (JSON, HOST/ORIGIN as today).
- `POST /api/v1/tools/reset` → the full list after reset.
- The route is additive; `/api/v1/settings` is unchanged.

### 5.5 Web

- `routes.ts` gains a `settings` section: `#/settings/tools` parses to
  `{ name: 'settings', section: 'tools' }`; `#/settings` keeps the current page.
  The field is additive and defaults to `null`.
- `ToolsSettings.svelte` under `components/settings/`: a search box, category
  groups, and a row per tool with name, one-line description, capability badge,
  surface badges, a toggle (or a "managed by Web search" link), and an
  unavailable reason. A summary line states the effective count and the next-run
  rule. A `Reset to defaults` action.
- `tools-state.svelte.ts` owns loading, toggling with optimistic update and
  rollback, and reset; it is tested without a browser.
- `SettingsPage.svelte` renders the section at `#/settings/tools` and adds a
  "Tools" link in its section list.
- The MCP section mounts `McpServersSection.svelte` from Integration M015 when the
  route reports `mcp.available`; otherwise a short "not available yet" note. No
  MCP logic is duplicated here.

### 5.6 Defaults

| Category | Tools | Default |
|---|---|---|
| Search | `web_search`, `web_fetch`, `research` | as today, managed by `web_search_enabled` |
| Attachments | `list_attachments`, `search_attachments`, `read_attachment` | as today |
| Memory | `memory_search` | as today, managed by `memory_enabled` |
| Scheduling | `schedule_task`, `notify_owner` | as today |
| Bots | `set_bot_name`, `bot_schedule_wake`, `bot_check`, `set_bot_continuity`, `memory_propose` | as today, bot surfaces only |
| Coding | `build_software` | as today, managed by `coding_enabled` |
| Documents | `write_document`, `edit_document` | on when the feature is built |
| Workspace | `workspace_*` | on when a workspace exists; `workspace_exec` individually disableable |
| Browser | `browser_*` | off (ADR-0022) |
| MCP | `mcp__*` | off until a server is approved (ADR-0023) |
| Plugins | `plugin__*` | as today, consent-gated |

## 6. Ordered work packages

- WP1 — Catalog types, the initial entry set, lookup, and the completeness test
  (every definition has an entry).
- WP2 — `ToolSet::resolve`, the `run_tool_definitions` filter, the dispatch guard
  and `tool_disabled`, with the existing matrix tests unchanged.
- WP3 — Store accessors, key validation, reset, and tests.
- WP4 — `/api/v1/tools` routes and tests, including HOST/ORIGIN and unknown id.
- WP5 — Router section, `tools-state.svelte.ts`, `ToolsSettings.svelte`,
  `SettingsPage.svelte` link, web tests.
- WP6 — MCP section mount behind `mcp.available`; no MCP logic here.
- WP7 — Docs, roadmap, registry, closure.

## 7. Crash, cancel, error and concurrency semantics

- A settings read failure at run start falls back to catalog defaults and records
  a bounded diagnostic; the run proceeds.
- A toggle write is a single `app_settings` upsert; a crash leaves the old value.
- Two browser tabs toggling the same tool last-write-wins; the page refetches on
  focus.
- A run started before a change keeps its resolved set; the next run sees the new
  one. No schema is re-sent mid-run.
- A stale model call to a disabled tool returns `tool_disabled`; a call to a tool
  that is unavailable for a hard reason returns `tool_unavailable` with the
  reason.
- A reset deletes only `tool.%` keys; the coarse switches are untouched.

## 8. Migration and compatibility

No schema. Per-tool settings are new `app_settings` rows; absent means default, so
an upgraded install behaves exactly as before. `/api/v1/tools` is additive and an
older web build ignores it. `#/settings/tools` falls back to the settings page for
an older router. The three coarse switches keep their current meaning and
precedence; the catalog links to them instead of duplicating them. The bot grant
model is unchanged and is evaluated before the catalog.

## 9. Focused tests

- Completeness: every tool definition has a catalog entry; a definition added
  without one fails; a family entry expands to its tools.
- Defaults: the resolved set for each existing surface equals today's matrix
  (chat, scheduled, bot, deep research, attachments present/absent, memory on/off,
  coding ready/not).
- Hard layer: a per-tool setting cannot enable a tool on a surface the matrix
  forbids; a bot without a grant cannot enable a capability tool.
- Toggle: disabling removes the tool from the schema and dispatch returns
  `tool_disabled`; enabling restores it; an unknown id is 404; a malformed id is
  400.
- Reset: deletes only `tool.%` keys; the coarse switches survive.
- MCP: a catalog toggle can hide an approved MCP tool; it cannot expose an
  unapproved one.
- Run timing: a change during a run does not alter that run's schema.
- Web: category grouping, search filter, badge rendering, optimistic toggle and
  rollback, reset, the managed-elsewhere link, the unavailable reason, the
  `#/settings/tools` route.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate: open `#/settings/tools`, disable `write_document`, confirm
the row and the effective count; ask the agent for a document and confirm the tool
is absent from the run; re-enable it and confirm the next run has it. Restart
evidence: a disabled tool stays disabled after a restart; a reset restores the
defaults.

## 11. Documentation

`architecture/tools.md` is new: the catalog, the resolution order, the settings
keys, the route, the page and the MCP relationship. `architecture/chat-flow.md`
gains one line that the tool set is resolved at run start.
`plans/001-terminology-and-domain-model.md` gains **tool catalog** and **tool
setting**. The tools roadmap and registry are updated.

## 12. Acceptance criteria

- One catalog governs every provider-facing tool; a missing entry fails the build.
- The owner can enable or disable each tool; the page shows the effective set and
  the next-run rule.
- A disabled tool is absent and refused; a hard restriction cannot be overridden.
- Defaults are byte-for-byte the current behavior.
- MCP servers have a home on the page without duplicated logic.
- All gates pass.

## 13. Stop conditions

Stop for: a tool definition without a catalog entry; a setting that widens a hard
surface or a bot grant; a disabled tool still advertised; a settings key outside
`tool.<id>.enabled`; a mid-run schema change; a duplicated MCP approval path; a
change to the coarse switches' meaning.

## 14. Closure and handoff

Closure requires `plans/closure/tools/001-status.md` with a
requirements-to-evidence matrix, exact commands and results, the default-matrix
equivalence evidence, a browser capture of the page and of a disabled tool being
absent from a run, and known risks (the capability class is documentation, not
enforcement; the coarse switches remain separate; a disabled tool degrades an
answer silently). Then update the tools roadmap and registry, and inspect
Attachments M005, Coding M009 and Integration M014/M015 for registration.
