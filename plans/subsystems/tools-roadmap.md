# Tools Roadmap

Status: new subsystem, 2026-11-16. [ADR-0024](../adrs/ADR-0024-owner-tool-catalog.md)
is accepted and authorizes [M001](../implementation/tools/001-tool-catalog-and-settings.md),
which is closed with its [closure record](../closure/tools/001-status.md). No schema.
The 2026-12-01 audit
([note](../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md)) adds two
plans, both closed and implemented on 2026-12-02, committed at `242aaba`:
[M002](../implementation/tools/002-tool-result-integrity.md) makes every shortened
tool payload disclose the cut, and
[M003](../implementation/tools/003-concurrent-tool-execution.md) runs independent
read-only calls concurrently behind a fixed bound and extracts dispatch into one
handler table. M003 followed M002. Neither needs a schema or a new ADR. See
[the M002 closure record](../closure/tools/002-status.md) and
[the M003 closure record](../closure/tools/003-status.md).

A 2026-12-02 implementation review of that line found three defects, two of them in
the records rather than in the code, and
[M004](../implementation/tools/004-fetch-payload-disclosure-and-record-truth.md)
(**ready**) plans the corrective work: a `web_fetch` payload cut at
`MAX_TOOL_PAYLOAD_CHARS` (12,000) is silently truncated, so a partial page reaches
the model looking complete, and two closure-record statements are contradicted by the
tree. M004 needs no schema and no new ADR, and it may record the remaining dual cut
styles instead of unifying them.

Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`,
[ADR-0002](../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0009](../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md),
[ADR-0017](../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md) (amended),
[ADR-0020](../adrs/ADR-0020-owner-bot-capability-grants.md),
[ADR-0021](../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../adrs/ADR-0022-browser-automation-boundary.md),
[ADR-0023](../adrs/ADR-0023-general-mcp-client.md),
[ADR-0024](../adrs/ADR-0024-owner-tool-catalog.md).

## Purpose / owner

Own the provider-facing tool surface as a product concern: which tools exist, how
they are described, which surfaces may use them, which are on by default, and how
the owner controls them. The individual tools remain owned by their subsystems —
Attachments owns document tools, Coding owns workspace tools, Integration owns
search, browser and MCP — and register here.

This subsystem does not own execution. It owns the catalog, the resolution from
surface plus settings to an effective tool set, the Settings page, and the MCP
server manager surface. A tool that is not in the catalog is not advertised. It
also owns the catalog's execution and budget class and the ordering strategy built
on them ([M003](../implementation/tools/003-concurrent-tool-execution.md)); a tool's
own handler and its effects stay in the owning subsystem.

Invariants:

- Every provider-facing tool has exactly one catalog entry; a definition without
  an entry is a test failure.
- A hard surface or dependency restriction is never widened by a setting; the
  owner can narrow, not widen.
- A disabled tool is absent from the schema and refused at dispatch
  (`tool_disabled`).
- A run resolves its tool set once at start; a settings change applies to the
  next run. (M007's proposed [ADR-0038](../adrs/ADR-0038-progressive-tool-exposure.md)
  would replace the first clause with "authorizes once, advertises progressively";
  until that is accepted, this is the rule.)
- Bot capability grants (ADR-0020) are evaluated before the catalog; the catalog
  can only subtract.
- MCP tools resolve as "allowlist enables, catalog disables"; the two layers
  never disagree in the enabling direction.

## State and milestones

**M001 — Tool catalog and per-tool settings** (capability; **closed**, no schema).
A code-defined `ToolSpec` catalog for every provider-facing tool; per-tool
enable/disable stored in `app_settings` under `tool.<id>.enabled`; a Settings →
Tools page with categories, descriptions, capability badges, surface badges, an
effective-set summary and a reset action; an MCP servers section mount point
behind `mcp.available`, which is false until Integration M015. Disabled tools are
not advertised and are refused at dispatch with `tool_disabled`; a hard
restriction is refused with `tool_unavailable` and its reason. The catalog is the
only path to a provider definition, and the completeness test fails when a
definition and its entry disagree. See [the M001 plan](../implementation/tools/001-tool-catalog-and-settings.md)
and [the closure record](../closure/tools/001-status.md).

**M002 — Tool result integrity and disclosure** (corrective; **closed**; no schema).
A tool result is never silently shortened. When a payload does not fit its bound,
the model receives the visible part plus one line naming what was omitted and how
to get the rest, cut on a line boundary so a citation or a code fence is not left
half-open. The rule covers `web_search`, `knowledge_brief`, `memory_search` and
`web_fetch`, which is the one handler that already discloses. A complete-looking
result that is not complete is the defect; a disclosed short one is acceptable.
See [the M002 plan](../implementation/tools/002-tool-result-integrity.md)
and [the closure record](../closure/tools/002-status.md).

**M003 — Concurrent read-only tool execution** (performance/maintainability;
**closed**; no schema; hard on M002). Independent read-only calls emitted in one
assistant turn run under a small fixed bound, with results and counter effects
applied in the model's call order; a mutating call stays a barrier. The same pass
replaces the name-matching dispatch with one handler table, so a tool's execution
class and budget class are declared once and a completeness test proves every
catalog entry has a handler. No budget outcome changes. See
[the M003 plan](../implementation/tools/003-concurrent-tool-execution.md)
and [the closure record](../closure/tools/003-status.md).

**M004 — Disclosure on every fetch path, and truth in the Tools closure records**
(corrective; **ready**; no schema). The `web_fetch` handler cuts a multi-URL payload
at `MAX_TOOL_PAYLOAD_CHARS` (12,000) without a disclosure marker, so a model can read
a truncated page as a complete one — the one cut M002 recorded as already disclosing.
The plan routes the fetch path through the same `bounded_tool_payload` helper the
other handlers use, adds the fetch-specific boundary test that the existing registry
test does not reach, and corrects the two closure-record statements the tree
contradicts: the `## Execution classes` section does exist at
`architecture/tools.md:76-87`, and the two cut styles were not unified. See
[the M004 plan](../implementation/tools/004-fetch-payload-disclosure-and-record-truth.md).

**M005 — A measured tool-surface budget and validation that names its cause**
(corrective; **closed** 2026-12-02 at `14bdef5`; no schema). The 32-definition count
guard in `validate_chat_request` is deleted — the guard that ended every Eggbot run at
sequence 1 and reported it as `invalid_connection`. The surface is measured instead: a
soft goal of 96 KiB, derived from the measurement rather than picked, which a run may
exceed while recording one activity, and a hard array ceiling of 512 KiB derived from
the existing request bound, refused before the provider request is built and naming the
three largest definitions. `ProviderError` splits into six request-shape codes beside
the untouched `InvalidProfile`, so an exposure failure is no longer reported, retried
and hidden as a connection failure. See [the M005 plan](../implementation/tools/005-tool-surface-budget-and-legible-validation.md)
and [the closure record](../closure/tools/005-status.md).

**M006 — Consolidate the families behind action schemas** (capability; **closed**
2026-12-02 at `14bdef5`; no schema). Thirty of the 33 entries that share a transport
become seven wire tools — `browser`, `workspace`, `agent_capabilities`, `bot`,
`agent_lifecycle`, `agent_messages`, `agent_budget`; `manage_agent`,
`manage_subagent` and `bot_check` stay their own tools because their own
`action`/`name` parameters collide with the discriminator. Every entry keeps its id,
settings key, handler, execution class, budget class, requirements, surfaces and
default, and the maximum default surface falls from 50 definitions and 38,020 bytes to
27 and 30,147. See [the M006 plan](../implementation/tools/006-consolidate-tool-families.md)
and [the closure record](../closure/tools/006-status.md).

**M007 — Progressive exposure behind a discovery tool** (capability; **blocked**). A run
authorizes once and advertises progressively: a core set plus `tool_search`, with any
other authorized definition arriving after a discovery. It replaces the invariant
ADR-0024 decision 5 records, so it cannot start before a superseding ADR is accepted;
that ADR is written as [ADR-0038](../adrs/ADR-0038-progressive-tool-exposure.md) and is
**proposed**, awaiting the owner's acceptance. See [the M007 plan](../implementation/tools/007-progressive-tool-exposure.md).

**Future (not authorized).** Per-conversation tool policy, per-tool approval
prompts for high-impact tools, tool usage analytics, user-defined static tools,
and a schema-cost budget per category. Each needs its own plan; a per-conversation
policy would extend ADR-0024. The 2026-12-02 review elaborates the schema-cost budget
as a run-level guard and adds consolidation and progressive exposure as the two ways
to keep it small.

## Acceptance / risks

The catalog did not change the default tool matrix: every existing availability
test passes with the catalog in place and every tool is off by default where it
was off before (see the closure record's before/after table). A new tool must fail the build until it registers. The Settings page
must show the effective set, not only the toggles, so an owner can see what a run
will actually receive. The known risk is silent capability loss: a disabled tool
produces a worse answer, not an error, so the page and the run's tool list are the
mitigations. A second risk is catalog drift: a tool's capability class is
documentation and UI, not enforcement, and the surface matrix remains the
security boundary.
