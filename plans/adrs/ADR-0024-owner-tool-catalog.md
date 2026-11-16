# ADR-0024 — Owner tool catalog and per-tool control

Status: **accepted**, 2026-11-16 (owner directive). Authorizes
[Tools M001](../implementation/tools/001-tool-catalog-and-settings.md) and
amends the "one coarse delegation tool" rationale in
[ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md) by moving
context economy from withheld capability to explicit owner control.

Related: [ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(the amendment), [ADR-0021](ADR-0021-granular-workspace-tools.md) (workspace
tools), [ADR-0022](ADR-0022-browser-automation-boundary.md) (browser),
[ADR-0023](ADR-0023-general-mcp-client.md) (MCP), [ADR-0020](ADR-0020-owner-bot-capability-grants.md)
(bot grants), [ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md)
(attachments), [ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(search budgets).

## Context

Every provider-facing tool is currently gated by a hand-written boolean in
`ToolAvailability` (`crates/eggui-server/src/main.rs:5246`), assembled per run
from the run shape: chat, scheduled, bot, deep research, attachments present,
memory policy, coding runtime ready. `run_tool_definitions` (`:5289`) turns those
booleans into a schema.

That works while there are fourteen tools and one owner. It does not survive the
next four milestones. Documents, workspace, browser and MCP each add tools; each
would add another boolean and another branch in a matrix that already has a
dedicated test helper. The owner has no control: a tool is either available on a
surface or it is not, and the only per-feature switches are three coarse
settings (`web_search_enabled`, `memory_enabled`, `coding_enabled`).

The owner's direction is explicit: tool use must be much more flexible. The
harness should expose general file, shell, document and web tools; the owner
should be able to turn each tool on or off individually in a dedicated Settings
page; and the same page should let the owner add their own MCP servers.

There is also a context argument, and it is the same one ADR-0017 was reaching
for. A tool schema is paid on every provider request. Fourteen tools is already a
few thousand tokens; forty would be worse. The right answer is not to withhold
capability but to make the surface explicit and controllable: small by default,
widenable by the owner, and observable.

## Decision

1. **One catalog is the source of truth.** Every provider-facing tool registers a
   `ToolSpec`: a stable id, a category, a capability class, the surfaces where it
   is structurally allowed, a default state, and its requirements (attachments,
   a live workspace, a bot identity, a ready runtime). A tool definition without
   a catalog entry is a startup error in tests.
2. **The owner controls each tool individually.** Settings → Tools lists every
   catalog entry with its description, capability badge, surfaces and a toggle.
   A per-tool setting is stored in `app_settings` under `tool.<id>.enabled`; an
   absent key means the catalog default. There is no schema change.
3. **Hard invariants are not owner-overridable.** A tool that is structurally
   unavailable on a surface (deep research, a scheduled run without attachments,
   a bot without a grant) is shown as unavailable, not as a toggle. The owner can
   narrow the surface; they cannot widen it past a security boundary. Bot grants
   (ADR-0020) are evaluated before the catalog.
4. **Disabled means absent and refused.** A disabled tool is not advertised in
   the provider schema, and a stale or hallucinated call is refused at dispatch
   with `tool_disabled`. The refusal is recorded as a tool result, not a run
   failure.
5. **Settings apply to the next run.** The tool set is resolved once at run start
   and stays fixed for that run, so a schema cannot change mid-conversation. The
   page says so.
6. **MCP servers are managed on the same page.** Adding, editing, enabling and
   approving an MCP server lives in Settings → Tools beside the static toggles.
   The client, the metadata hash, quarantine on change and the per-server
   allowlist are ADR-0023's; the page is the surface.
7. **Defaults preserve current behavior.** Existing tools keep their present
   availability. New local tools (documents) default on when their dependency
   exists; workspace tools default on when a workspace exists, with `exec`
   individually disableable; the browser defaults off under ADR-0022; MCP tools
   default off until a server is approved.
8. **The catalog is code-defined, not user-defined.** The owner can enable or
   disable a known tool; they cannot author a new static tool. MCP is the
   extension path for new capabilities, and it carries its own approval model.
9. **No per-conversation matrix in this milestone.** The existing per-conversation
   web-search toggle and the memory-off switch remain; a general per-conversation
   tool policy is future work.

## Consequences

- Adding a tool becomes a catalog entry plus its definition, not another boolean
  in a matrix. The availability tests become catalog tests.
- The owner gets a real control surface: a smaller default schema for cheap
  turns, and the ability to enable what a particular workflow needs.
- A disabled tool can make an answer worse without an error. That is the owner's
  choice and must be visible: the page shows what is off, and a run's activity
  does not pretend the tool was tried.
- The Settings surface grows: a page, a route, a state module and an MCP section.
- Two layers now gate MCP tools (the server allowlist and the catalog toggle).
  They must not disagree: the catalog can only disable, never enable past the
  allowlist.

## Affected subsystems

Chat (the Settings page and the composer's existing tool registry), Integration
(search, browser, MCP), Attachments (document tools), Coding (workspace tools),
Bots (grants before the catalog), Memory (its own policy stays), and Local Ops
(settings survive backup and restore).

## Alternatives considered

1. **Keep the boolean matrix.** Rejected: it does not scale to forty tools, gives
   the owner no control, and hides the cost of every tool in every request.
2. **Per-surface configuration only** (a global "coding tools on/off"). Rejected:
   the owner asked for individual control, and a surface switch cannot express
   "documents yes, shell no".
3. **User-defined static tools** (a tool builder). Rejected for now: it is a new
   execution surface and a new security model; MCP already covers extension.
4. **Per-conversation matrix now.** Deferred: it multiplies the UI and the
   resolution rules, and the global page is the requirement.
5. **Catalog plus per-tool settings plus MCP on one page (chosen).** The smallest
   design that makes the surface explicit, controllable and cheap.

## Compatibility

No schema. `app_settings` already stores feature switches, so per-tool keys need
no migration. The existing `web_search_enabled`, `memory_enabled` and
`coding_enabled` settings keep working; the catalog reads them as defaults for
the tools they govern, and the page links to them rather than duplicating them.
An older web build ignores `/api/v1/tools`. A run started before a settings
change keeps its schema.

## Residual risks

- An owner who disables a tool the agent needs gets a worse answer, not an error.
  The page must show the effective set, and the run's tool list must be
  inspectable.
- A catalog entry that is wrong (a tool marked read-only that writes) is a policy
  bug, not a UI bug; the capability class is documentation and UI, not
  enforcement. Enforcement stays in the tool handler and the surface matrix.
- Two MCP layers can drift; the resolution must be "catalog disables, allowlist
  enables", tested in both directions.
- A large enabled set costs tokens. The page should show the approximate schema
  cost per category so the trade-off is visible.
