# Tools and the owner catalog

Every function the model can be offered is one catalog entry with one owner
switch. The catalog is code-defined in
`crates/eggui-server/src/tools/catalog.rs`; it is not user-editable and it is not
stored in SQLite.

Every model-facing tool result is bounded by its existing limit. If a payload is cut, the result carries one marker stating how many characters are shown out of the total and a tool-specific next step. Cuts prefer line boundaries and do not split `[source:ID]` citations or `URL:` lines. This changes no tool budgets or result behavior when the result fits.

The per-tool on/off choice is a row in the existing
`app_settings` key-value table under `tool.<id>.enabled`. The catalog owns no
migration and no schema of its own.

Authority: [ADR-0024](../plans/adrs/ADR-0024-owner-tool-catalog.md) — whose
decision 5 is superseded by
[ADR-0038](../plans/adrs/ADR-0038-progressive-tool-exposure.md), a run
**authorizes once and advertises progressively** — with
[ADR-0017](../plans/adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(amended), [ADR-0020](../plans/adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0021](../plans/adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../plans/adrs/ADR-0022-browser-automation-boundary.md) and
[ADR-0023](../plans/adrs/ADR-0023-general-mcp-client.md). Milestone: Tools M001.

## The catalog

A `ToolSpec` carries a stable id (the provider function name), a display name and
one-line description, a category, a capability class, the surfaces where the tool
is structurally allowed, its default state, the hard requirements it needs, an
optional existing coarse switch that owns its control, and — for a tool family —
the prefix that dynamically discovered tools share.

| Id | Category | Capability | Surfaces | Default | Requirements | Managed by |
|---|---|---|---|---|---|---|
| `web_search` | Search | Network | all | on | search ready | `web_search_enabled` |
| `fetch` | Search | Network | all | on | search ready | `web_search_enabled` |
| `knowledge_brief` | Search | Network | chat, scheduled, bot, agent | on | search ready, knowledge brief ready | `web_search_enabled` |
| `research` | Search | Network | chat, scheduled, bot | on | search ready, subagent | `web_search_enabled` |
| `memory_search` | Memory | Read | chat, scheduled, bot | on | memory policy | `memory_enabled` |
| `memory_manage` | Memory | Write | chat | on | memory policy, direct owner chat | — |
| `schedule_task` | Scheduling | Write | chat, bot, deep research | on | task creation allowed | — |
| `ask_question` | Questions | Execute | chat, bot | on | — | — |
| `notify_owner` | Scheduling | Write | scheduled, bot | on | notifications on | — |
| `list_attachments` | Attachments | Read | chat | on | listable attachment | `attachment_tools_enabled` |
| `search_attachments` | Attachments | Read | chat | on | ready extraction | `attachment_tools_enabled` |
| `read_attachment` | Attachments | Read | chat | on | ready extraction | `attachment_tools_enabled` |
| `generate_image` | Attachments | Egress | chat | on | direct owner chat, image generation ready | — |
| `write_document` | Documents | Write | chat, scheduled, bot | on | `documents` feature | — |
| `edit_document` | Documents | Write | chat, scheduled, bot | on | `documents` feature | — |
| `page_search` | Documents | Read | chat | on | — | — |
| `page_read` | Documents | Read | chat | on | — | — |
| `page_create` | Documents | Write | chat | on | — | — |
| `page_append` | Documents | Write | chat | on | — | — |
| `page_replace_section` | Documents | Write | chat | on | — | — |
| `page_attach` | Documents | Write | chat | on | — | — |
| `build_software` | Coding | Execute | chat, scheduled, bot | on | coding runtime ready | `coding_enabled` |
| `workspace_list` | Workspace | Read | chat, scheduled, bot | on | a live workspace | — |
| `workspace_read` | Workspace | Read | chat, scheduled, bot | on | a live workspace | — |
| `workspace_write` | Workspace | Write | chat, scheduled, bot | on | a live workspace | — |
| `workspace_edit` | Workspace | Write | chat, scheduled, bot | on | a live workspace | — |
| `workspace_search` | Workspace | Read | chat, scheduled, bot | on | a live workspace | — |
| `workspace_exec` | Workspace | Execute | chat, scheduled, bot | on | a live workspace | — |
| `set_bot_name` | Bots | Write | bot | on | bot identity | — |
| `bot_schedule_wake` | Bots | Write | bot | on | bot identity | — |
| `set_bot_continuity` | Bots | Write | bot | on | bot identity | — |
| `bot_check` | Bots | Execute | bot | on | bot identity | — |
| `memory_propose` | Bots | Write | bot | on | bot identity | — |
| `plugin` (`plugin__*`) | Plugins | Egress | all | on | plugin consent | — |
| `browser` (`browser__*`) | Browser | Egress | all | off | Integration M014 | — |
| `mcp` (`mcp__*`) | MCP | Egress | chat | on | an approved MCP tool | — |

"Surfaces" is the hard matrix: `chat` is an ordinary chat, `scheduled` a task run,
`bot` a bot-run conversation, and `deep research` replaces `chat` when the run is
deep. A bot run in an ordinary chat is `chat` plus `bot`. `all` means every
surface. A tool is advertised only when the run's surface set intersects its
mask.

The capability class is documentation and the Settings badge. It is **not**
enforcement: enforcement stays in the tool handler, the surface mask and the
requirements.

A family entry covers dynamically discovered tools by name prefix
(`plugin__<plugin>__<tool>`, `mcp__<server>__<tool>`, `browser__<action>`). One
family toggle governs every tool in the family. A family entry never has a static
definition, so the completeness test skips it but still asserts its prefix.

## Image generation (Attachments M007)

`generate_image` is a Phase 1 direct-owner-chat tool in the Attachments category
with the Egress capability, the `CHAT` surface, default on, exclusive execution,
a calls budget and the discoverable tier. It requires both the direct-owner-chat
condition and `ImageGenerationReady`: the `image_generation_enabled` setting is
on, a connection id and model are saved, and the connection resolves for the
account. Bots, delegated agents, scheduled runs and deep research never see it.
The input schema accepts `{prompt: string 1..2000, size?: "1024x1024" |
"1536x1024" | "1024x1536"}` and rejects other keys. On success the tool returns
bounded JSON with the attachment and Library ids plus MIME, byte size and
name/title — never base64 or a provider URL. The provider call and durable
delivery are described in [attachments](attachments.md) and
[providers-and-events](providers-and-events.md); direct model image output,
additional provider adapters, editing, multiple images and streaming remain
deferred to later plans.

## Wire tools

The provider-facing shape is a **wire tool**, not a catalog entry. Every entry
carries `wire` (the name the provider sees) and `action` (its name inside that
wire, empty when the entry is its own tool, in which case `wire` equals its id).
A wire with two or more actions is advertised once: one definition whose parameters
are `action` — a string enum of that run's enabled actions — plus the union of the
actions' parameters, with `required: ["action"]` and
`additionalProperties: false`.

Eight wires carry the families that share a transport: `browser` (9 actions),
`workspace` (6), `agent_capabilities` (4), `bot` (3), `agent_lifecycle` (3),
`agent_messages` (3), `agent_budget` (2) and `page` (6: `page_search`,
`page_read`, `page_create`, `page_append`, `page_replace_section` and
`page_attach`). `manage_agent`, `manage_subagent` and `bot_check` stay their own
tools: the first two already declare an `action` parameter of their own, and the
third's `name` means a check name with its own bound.

The M002 page actions are `CHAT`-only, not `SCHEDULED`. Per-call limits are 8
search hits with 200-character excerpts, 32 KiB read, 8 KiB each for create,
append and section replacement, and one attachment. Per run they allow 12 calls,
96 KiB read, 32 KiB written and 6 attachments. M003 additionally uses
`page_search` and `page_read` on `SCHEDULED`; the four write/reference actions
remain chat-only, and `page_propose_revision` is a separate scheduled-only tool.
The M002 catalog has 36 entries; subtracting its 8 merged wire definitions
leaves 28 merged entries beyond the wires (previously 30 and 23 respectively).

The merge is a change of spelling, never of capability. Every entry keeps its id,
its `tool.<id>.enabled` key, its handler, execution class, budget class,
requirements, surface mask and default. The merged schema is a **superset** of each
action's parameters — type and enum unions, the loosest bound wins, a bound only
one side declares is dropped — because the handler stays authoritative for that
action's required fields and bounds. A missing or mistyped action field is
therefore a tool result in the handler's vocabulary, not a run failure.

Dispatch resolves `(wire, action)` back to one catalog id before the guard and
before any handler, and strips `action` from the arguments. Two refusals follow:
a disabled action keeps `tool_disabled` and names the action and the ones still
available, and an action the wire does not declare — including a missing one — is
`tool_action_unknown`, lists the valid actions, and reaches no handler. The
invariant is the mapping, not the spelling: every catalog entry maps to exactly one
`(wire, action)` pair, and every wire's enum is exactly its run's enabled actions.

## Execution classes

Every catalog entry carries an execution class (`Exclusive` by default or
`ConcurrentRead`) and a budget class. A call qualifies as `ConcurrentRead` only
when it mutates no agent, bot, conversation, tool-set or schedule state, writes
only an independent row keyed by that call’s own id, and holds no external
session. The dispatcher runs maximal consecutive `ConcurrentRead` runs in
batches bounded at four, reserves each call’s budget before dispatch, and merges
messages, counters and activities in call order; a batched run is byte-equivalent
to sequential execution. An `Exclusive` call is a barrier: it never overlaps a
batch, and later calls observe its effect. This classification is closed and is
asserted by `concurrent_read_allowlist_is_closed_and_budgeted` beside the catalog.

## Resolution order

One `ToolSet::resolve(&ToolAvailability, &ToolSettings)` call, once at run start,
evaluates in this order:

1. **Surface mask.** The run's surface set must intersect the entry's mask.
2. **Requirements.** Every hard requirement must hold: search readiness, the
   research subagent, the memory policy, task creation, notifications, a listable
   or readable attachment, the `documents` feature, the coding runtime, a live
   workspace, bot identity or plugin consent, or an approved MCP tool. The
   browser tool is hard `false` until Integration M014 lands.
3. **Build state.** A tool whose milestone has not landed cannot be enabled; the
   page shows the milestone as its reason.
4. **Owner setting.** `tool.<id>.enabled` when present, otherwise the catalog
   default.

The first three layers are computed by the server from the run shape. They are
not owner-overridable and no key can widen them. Bot grants (ADR-0020) are the
identity/consent layer computed before the catalog; this milestone adds no new
grant model.

The coarse switches remain authoritative for the tools they govern. Their values
are baked into the hard facts when a run starts (`eggsearch_ready` already
includes `web_search_enabled`, `memory_allowed` the memory policy and
`coding_enabled` the coding runtime check), so the catalog never re-derives them.
The page links to the coarse control instead of duplicating it.

The resolved set is stored in the run's `ToolRunState` and is logged once at
`debug` (ids only). No event is added. A settings change during a run cannot
alter that run's schema; the next run resolves a new set.

## Authorized and advertised

Two different things, and the whole of Tools M007 is keeping them apart.

- **One authorization, decided once.** The resolved `ToolSet` above is the run's
  authority for its whole life: its enabled entries, its surfaces, requirements,
  grants and per-tool settings. Nothing in a run can widen it.
- **Many advertisements, one per round.** What the provider is *given* may grow.
  Round 1 carries the run's **core** set plus `tool_search`; any other authorized
  definition reaches the provider only after the model asks for it. The advertised
  set is run state: it dies with the run, no row stores it, and a conversation's
  next run starts from the core set again.

**The core rule is structural, not a ranking.** An entry is `Core` when the run's
own loop would dead-end without it, and each core entry names the clause it meets
in `core_reason`, which the catalog test enforces as a biconditional:

- `RunProtocol` — the harness itself calls it to report, block, hand off, wake or
  govern: the delegation wires (`agent_lifecycle`, `agent_messages`,
  `agent_capabilities`, `agent_budget`), a bot's own `bot` wire, and
  `notify_owner`.
- `TalkToOwner` — `ask_question`, because a run that cannot ask cannot be steered.
- `MemoryWritePath` — the path Memory M021 selects. `memory_remember` and
  `memory_propose` never share a surface, so a run resolves at most one;
  `apply_memory_write_filter` narrows the set to the selected one before the
  advertised set is computed.
- `Discovery` — `tool_search` itself, on every surface.
- `SurfaceMechanism` — a surface with **no owner in the loop** keeps its own
  retrieval. `web_search` and `fetch` are core on `deep_research`,
  `scheduled`, `bot` and `agent` (`AUTONOMOUS`) and discoverable in an
  owner-steered chat, because a discovery round is the most expensive round those
  surfaces have (ADR-0038 decision 7).

Everything else is discoverable: search, fetch, knowledge brief, the research
worker, browser, workspace, attachments, documents, coding, memory search and
manage, plugin and MCP definitions. A family entry (`plugin__*`, `mcp__*`) can
never be core: it has no single name to advertise.

`ToolRow.tier` reports the tier on an owner-steered chat — what a new chat starts
with — and is what the page shows.

## The discovery tool

`tool_search` is a catalog entry like any other (category Search, capability Read,
every surface, `Exclusive`, `ToolBudgetClass::None`, core via `Discovery`), so it
keeps exactly one definition, one handler and one row. Its input is an optional
`query` (at most 200 bytes) and an optional `ids` array of at most 8 exact wire
names, with `additionalProperties: false`; no arguments means "everything
authorized that I have not been given yet".

- **It reads the round's own resolution and can only narrow.** The candidates are
  this round's already-built, already-authorized definition list, minus what the
  run has advertised. A disabled, surface-refused or ungranted tool is not in that
  list, so discovery cannot return it — including for a child agent, whose
  attenuated set is the whole of its surface.
- **The match is a keyword match** over the definition's name and description.
  That covers action names: a merged wire's description is built from its actions'
  (`tools/wire.rs`), and an unmerged entry's action is its own name.
- **Two bounds, both measured.** A result carries at most
  `MAX_DISCOVERED_PER_CALL` (10) definitions and never takes the advertised
  surface past `TOOL_SURFACE_SOFT_BUDGET_BYTES`, measured on the same array with
  the same serializer the round uses. What did not fit is **named** in
  `withheld`; nothing is dropped silently. The established tool-result bound
  applies last, so a result of unusually large MCP definitions is cut with the
  standard disclosure marker.
- **It answers four things:** `loaded` (with each wire's name, description and
  parameter schema), `withheld`, `unknown` (not available to this run) and
  `already_loaded`. A silent empty result would invite the same call again.
- **The next round advertises the union.** A discovery cannot change the round in
  flight, and the set only grows. Each loading emits one `tool_activity` whose
  phase is `discovery` and whose label names the ids.

## The surface budget

A definition is paid on every provider request, not once per run: the round rebuilds
its tool array per round, so a twenty-round run pays for its whole surface twenty
times. The surface is therefore measured, and a count is not a gate.

- **Soft goal — `TOOL_SURFACE_SOFT_BUDGET_BYTES`, 96 KiB.** Derived from the
  measurement, never picked: on 2026-12-02 the maximum default surface — every hard
  fact true, no owner override, no plugin and no MCP definition — measured 27
  definitions and 30,147 serialized bytes after the wire merge (50 and 38,020 before
  it); the discovery tool makes it 28 and 30,846. That is the **authorized**
  surface, and it is no longer what a round pays. Over the goal a run **still runs**
  and records one `tool_activity` for the run, naming the count, the bytes and the
  budget. Nothing is trimmed, because a trim is silent capability loss.
- **Hard ceiling — `MAX_TOOL_SURFACE_BYTES`, 512 KiB**, derived as
  `MAX_CHAT_REQUEST_BYTES / 2`. It is the only size stop, and it is applied before
  the provider request is built, so an over-ceiling surface produces no partial
  stream and no orphan wake. Its message names the measured bytes, the ceiling and
  the three largest definitions.
- **Exposure is never a connection failure.** `validate_chat_request` returns
  `tool_surface_too_large`, `request_too_large`, `invalid_tool_definition` (with
  the offending tool's name), `invalid_model`, `invalid_messages` or
  `invalid_request_options`; `invalid_connection` is reserved for a connection
  profile that cannot be used. The five exposure codes M005 added are terminal in
  the wake retry table, and `tool_surface_too_large` is reported by the sidebar's
  newest-wake query, so a misbinding cannot be retried into silence.
- **Round 1 is the core set, and it is measured per run shape.** Tools M007
  measured the five shapes on 2026-12-03: a chat round is 2 definitions and 1,687
  bytes (against a 17-definition, 19,172-byte authorized surface), deep research 3
  and 2,280 (4 / 4,459), a scheduled run 4 and 3,211 (11 / 11,484), a bot wake 8 and
  8,508 (21 / 24,385) and an agent 9 and 8,015 (22 / 22,209). Every one is under a
  fifth of the goal, which is why the goal has not moved.
- **The page reports the round-1 number.** Settings → Tools shows the measured core
  surface against the goal for a new chat (`Tool definitions: <measured> of a
  <goal> goal`; this install's default new chat reads 2 KiB of a 96 KiB goal) —
  with an over-goal state that says the run still proceeds.

## Disabled and unavailable

- A disabled tool is absent from the provider schema and refused at dispatch
  with one JSON tool result:
  `{untrusted, tool, error: "tool_disabled", code: "tool_disabled", message}`.
  The handler never runs.
- A tool that fails a hard requirement is also absent from the schema. A stale
  call returns `error: "tool_unavailable"` with the specific `code`
  (`workspace_unavailable`, `coding_unavailable`, `file_tools_unavailable`,
  `documents_unavailable`, `mcp_unavailable`, …) and a plain message.
- An **authorized but not yet advertised** tool is refused
  `{untrusted, tool, error: "tool_not_advertised", code: "tool_not_advertised",
  message}` and no handler runs. The message names the tool and says to call
  `tool_search` with `{"ids":["<name>"]}`. Authorization is decided first: a
  disabled tool keeps `tool_disabled` and an unavailable one keeps its hard code
  whether or not it was ever advertised, so the model is told the truth about its
  permission before its payload.
- A name the catalog does not know keeps the existing `Unsupported tool: <name>`
  path. The guard never invents a policy for a tool it has no entry for.
- A refusal is a tool result, not a run failure, and it does not mark a bot wake
  productive.

## Settings keys and reset

- One key shape: `tool.<id>.enabled` with value `"1"` or `"0"`. An absent row
  means the catalog default. No other key shape is read.
- The store validates the id shape (`[a-z0-9_]{1,64}`); the server validates the
  id against the catalog before writing, so a well-shaped unknown id is refused
  rather than stored.
- `POST /api/v1/tools/reset` deletes exactly the `tool.%` rows. The coarse
  switches are untouched.
- A write is one upsert; a crash leaves the previous value. Two tabs are
  last-write-wins and the page refetches on focus.
- A failed settings read at run start falls back to the catalog defaults and logs
  one bounded warning; the run proceeds.

## Routes

`GET /api/v1/tools` returns:

```json
{
  "tools": [
    {
      "id": "write_document",
      "name": "Write a document",
      "description": "Create a DOCX, XLSX, PPTX or Markdown document as an attachment.",
      "category": "documents",
      "capability": "write",
      "surfaces": ["chat", "scheduled", "bot"],
      "default_enabled": true,
      "enabled": true,
      "available": true,
      "effective": true,
      "unavailable_reason": null,
      "managed_by": null
    }
  ],
  "effective": 12,
  "overrides": 0,
  "mcp": { "available": true, "enabled": true, "servers": [] }
}
```

`enabled` is the owner's choice (stored value or catalog default), `available` is
whether the tool exists in this build, and `effective` is whether the choice
reaches a new ordinary chat. `effective` is a preview: an ordinary chat with a
configured search integration, no attachments, no workspace and no bot. It never
widens a hard rule. The preview reads only cheap settings; it does not probe
Eggsearch or start a VM.

`PATCH /api/v1/tools/{id}` with `{"enabled": bool}` returns the updated row.
`POST /api/v1/tools/reset` returns the full list after the reset. State-changing
requests follow the existing admission rules (HOST and ORIGIN). Errors are `400
tool_id_invalid`, `404 tool_unknown`, `409 tool_unavailable` (enabling a tool whose
milestone has not landed) and `500 store_error`. `/api/v1/settings` is unchanged.

## The question flow

`ask_question` is the one tool that parks a run. The agent calls it with one
to five questions; the run waits until the owner answers, the run is stopped, or
thirty minutes pass.

The server owns the ids. A question gets `q1`, `q2`, … and its options get
`q1o1`, `q1o2`, …, so an answer can never name a question that was not asked
and an option id stays stable for the life of the set. A question always
accepts a typed answer and is always skippable: the owner is never boxed into
the agent's list, and a question that cannot be skipped is a question that can
block a run forever.

The pending set lives in a process-local registry, not in the database. The run
that waits and the code that holds the answer are the same process, and a
restart already reaps a running run as interrupted. Three routes read and write
it:

- `GET /api/v1/questions/{id}` returns one pending set. A client that
  reconnected after missing the live event reads the card from here.
- `POST /api/v1/questions/{id}/answer` takes `{"answers": [...]}`, validates
  each answer against the question that was asked, and wakes the run. The
  answers travel back to the model as the tool result, so the transcript never
  grows a question message.
- `GET /api/v1/conversations/{id}/questions` returns the pending sets of one
  conversation. The sidebar reads the bot row instead, but the route is what a
  reconnecting client uses.

The card reaches a live client through the run's own event stream as a
non-terminal `question_ready` event, so a client that is watching sees it
without a second request.

A scheduled task run cannot ask: nobody is watching it, so the question would
only park the run until it timed out. A bot wake can ask, and the bot row in
the sidebar marks the bot while it waits.

## Settings → Tools page

`#/settings/tools` renders the catalog. The page has a search filter, one group
per category, and a row per entry with its name, id, description, capability
badge, surface badges and a toggle. Every row leads with its **tier** — `core`
  with the success badge, or `on request` — and the summary says what a new chat
  starts with and that everything else is loaded on request through `tool_search`.
The tier is what a new chat gets; a scheduled run, a bot wake, a deep run and an
agent add their own retrieval (`AUTONOMOUS`), and the page reports an ordinary
chat's answer. A row managed by a coarse switch shows a
"Managed by …" link to Settings instead of a toggle. A row that is not in this
build shows its milestone and disables the toggle. A row that is on but excluded
by a hard rule from a new chat says why. The summary states the effective count
and the next-run rule, and "Reset to defaults" is enabled only when an override
exists.

`ToolsSettings.svelte` is the component; `tools-state.svelte.ts` owns loading,
the optimistic toggle with rollback and the reset, and is tested without a
browser. `routes.ts` parses `#/settings/tools` to
`{name: 'settings', section: 'tools'}`; an unknown section renders the ordinary
Settings page. `#/settings` is unchanged.

## The agent surface

A run that belongs to a lead or subagent resolves the `agent` surface instead of
`chat`/`bot`; the root agent keeps the bot surface. Eight entries are structural
to agent work: seven write-capability tools and one read-capability tool, all requiring
agent identity:

| Id | Requirements |
|---|---|
| `delegate_agent` | a free slot and `delegation_allowed` |
| `ask_parent` | agent identity |
| `answer_agent` | agent identity |
| `report_parent` | agent identity |
| `read_task_result` | agent identity; assignee or ancestor only |
| `request_capability` | agent identity |
| `request_budget` | agent identity |
| `request_slots` | agent identity |

A child's tool set is attenuated subtractively from its parent's allowlist, so it
never holds a tool the parent does not hold. `ask_question` stays on the chat and
bot surfaces; a child asks its parent instead, and the owner never receives a
child's question directly. `read_task_result` is the read-only exception: it exposes
only a bounded stored result in the caller's subtree and does not change verification.
Delegation and the question bridge are described in [agents.md](agents.md).

## MCP relationship

`GET /api/v1/tools` carries `mcp.available`, `mcp.enabled` and `mcp.servers`.
Integration M015 owns the client, the metadata hash, quarantine on change, the
per-server allowlist, the per-conversation consent and the approval model; see
[mcp.md](mcp.md). `available` is true when the MCP host is attached, and the
Tools page mounts `McpServersSection.svelte` in that case. The catalog adds
exactly one rule: **the allowlist enables, the catalog disables**. A
`tool.mcp.enabled` toggle can hide an approved server's tools and can never
expose an unapproved one; the family is effective only when the kill switch is on
and at least one tool is approved. This milestone builds no MCP client or
approval path of its own; it hosts the section.

## Adding a tool

1. Add a `ToolSpec` to `CATALOG` with its surfaces, requirements and default, and
   declare `tier`/`core_on`/`core_reason`. Discoverable is the default shape; a
   core entry has to name the clause it meets, and the catalog test fails until it
   does.
2. Add the id to `tool_definition_candidates` in `main.rs`.
3. Run the tests: the completeness test asserts one entry per definition with the
   same name and a stable snapshot of the names, and an unused definition builder
   is dead code under `-D warnings`.

A definition without an entry cannot reach a provider because the definition
loop iterates the catalog. An entry without a definition fails the completeness
test.

## Non-goals and risks

- No per-conversation tool policy: the existing per-chat web-search toggle and
  memory-off state remain the only conversation-level controls.
- No user-defined static tools, tool builder, marketplace, per-tool quota,
  approval prompt or analytics.
- No change to any tool's execution, budgets or security boundary. The catalog
  can only subtract from the hard matrix.
- **Silent degradation.** An owner who disables a tool the model needs gets a
  worse answer, not an error. The effective count, the per-row state and the
  refusal result are the only visibility.
- **Catalog drift.** The capability class is documentation; a wrong class is a
  policy-label bug, not a security control.
- **Coarse switches stay separate.** Unifying `web_search_enabled`,
  `memory_enabled` and `coding_enabled` into per-tool keys is future work.
- **Two MCP layers.** The allowlist and the catalog toggle must not disagree in
  the enabling direction; M015 owns the test for both directions, and the
  catalog toggle never widens the allowlist.
