# ADR-0038 — Progressive tool exposure

Status: **accepted**, 2026-12-03 (owner direction, "Accept and build M007"). It
authorizes [Tools M007](../implementation/tools/007-progressive-tool-exposure.md) and
nothing else. It **supersedes decision 5 of** [ADR-0024](ADR-0024-owner-tool-catalog.md)
and the roadmap invariant that repeats it; ADR-0024 itself is superseded, never
rewritten ([planning process](../003-planning-process.md) §3).

Annotation, 2026-12-03: implemented as Tools M007 at `960671f`. The implementation
added one clause to decision 2 that decision 7 requires — a surface's own mechanism
is core where that surface cannot afford a discovery round, which is why
`web_search` and `web_fetch` are core on `DEEP`, `SCHEDULED`, `BOT` and `AGENT`
while staying discoverable in an owner-steered chat. The decisions below are
otherwise as accepted, and the divergence is recorded in the
[M007 closure record](../closure/tools/007-status.md).

Related: [ADR-0024](ADR-0024-owner-tool-catalog.md) (the catalog, per-tool control
and the decision this replaces), [ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budgets that caps a discovery round), [ADR-0021](ADR-0021-granular-workspace-tools.md)
(workspace operations), [ADR-0022](ADR-0022-browser-automation-boundary.md) (browser),
[ADR-0023](ADR-0023-general-mcp-client.md) (MCP definition source),
[ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md) (the context-economy
rationale this continues).

Plans: [M005](../implementation/tools/005-tool-surface-budget-and-legible-validation.md)
(the measured budget this advertises inside, closed), [M006](../implementation/tools/006-consolidate-tool-families.md)
(the wire/action split this exposes progressively, closed), [M007](../implementation/tools/007-progressive-tool-exposure.md)
(the implementation this authorizes).
Research: [2026-12-02 tool-surface review](../research/2026-12-02-tool-surface-budget-and-discovery.md)
(option C).

## Context

ADR-0024 decision 5 says: "The tool set is resolved once at run start and stays
fixed for that run, so a schema cannot change mid-conversation." It was written
when the alternative in front of it was a schema that changed underneath a
conversation because the owner toggled a tool or installed an MCP server. Against
that alternative it is right, and this ADR keeps its substance: a run's
**authorized** set is decided once and cannot change while the run runs.

What has changed is the cost side, and it changed measurably:

- Every definition is sent on every provider request in the loop, not once per
  run (`crates/eggui-server/src/main.rs:17079` builds `tools` per round).
- The one rate this repository has measured is about **117 input tokens per
  definition per round** (nine browser definitions cost 1,049 input tokens between
  two otherwise identical conversations). A 20-round run that uses two tools still
  pays for all of them twenty times.
- Tools M005 replaced the 32-definition count guard with a measured budget: the
  maximum default surface is **27 definitions and 30,147 serialized bytes** after
  Tools M006 (50 and 38,020 before it), against a soft goal of 96 KiB and a hard
  array ceiling of 512 KiB (`MAX_CHAT_REQUEST_BYTES / 2`). A run no longer fails
  on size alone — but the budget is a goal, not a saving.
- The growth that matters is not the catalog. It is the install: a plugin may
  advertise 64 definitions (`crates/eggui-server/src/plugins.rs:50`) and up to
  eight plugins may be installed (`:49`), and one MCP server may advertise 64
  (`crates/eggui-server/src/mcp/config.rs:34`). Those are appended after
  resolution and no per-source cap bounds their sum. Consolidation fixed the
  catalog's 51 tools; it cannot fix an owner's sixth MCP server.
- Tools M006 gave each family **one wire definition with an action enum** (30
  entries became 7 wires). The unit of advertisement is now a wire tool, so
  "advertise one more capability" costs one definition rather than nine.

The owner's direction, recorded in the review, is that the long-term answer is
consolidation, tiered exposure or discovery rather than another number.
Consolidation is done (M006). This ADR decides the tiering.

## Decision

1. **The invariant is replaced, positively stated: a run authorizes its tool set
   once at start and advertises it progressively within a budget.**
   Authorization is unchanged — the same `ToolSet` resolution, the same surface
   masks, requirements, grants, MCP approval and per-tool settings, decided once
   per run. Advertisement is per round and may **grow** within the run. The
   provider is given the run's core set plus the discovery tool, and receives any
   other authorized definition only after asking for it. This supersedes
   ADR-0024 decision 5. Two of its clauses survive explicitly: a settings change
   applies to the **next** run, and a run's authorized set cannot change while it
   runs. The roadmap invariant "a run resolves its tool set once at start" is
   replaced by the sentence above.

2. **Two tiers, classified by why an entry exists.** Every catalog entry is
   `Core` (advertised in round 1) or `Discoverable` (advertised after a
   discovery). An entry is **core on a surface** when any of these holds:
   - **The loop needs it to finish.** The harness itself requires it to report,
     block, hand off or wake: the delegation protocol (`agent_lifecycle`,
     `agent_messages`, `agent_capabilities`, `agent_budget`), a bot's
     scheduling and identity tools (`bot`), and `notify_owner`.
   - **It is the surface's selected path for work the run must do without
     asking.** The memory-write path Memory M021 selects for this run
     (`memory_remember` or `memory_propose` or `memory_harness_log`), and
     `ask_question`, because a run that cannot ask cannot be steered.
   - **It is the discovery tool itself** (`tool_search`), which is always core.

   Everything else is discoverable: search, fetch, browser, workspace,
   attachments, documents, coding, plugin and MCP definitions. The rule is
   structural — it follows the run's own protocol, not popularity, price or
   prompt shape — and that is why it is a contract rather than a tuning knob. A
   tool joins the core set only when the loop would dead-end without it, which is
   a property of the harness, and the harness changes on purpose. A
   popularity- or cost-based split would flip per model and per prompt and could
   not be reviewed.

3. **The discovery tool is `tool_search`, and it can only narrow.**
   - It is `Exclusive` and `ToolBudgetClass::None`; it charges no counter and
     never joins a concurrent-read batch (Tools M003's pinned allowlist is
     unchanged).
   - Input: an optional `query` string (at most 200 bytes) and an optional
     `ids` array of at most 8 exact wire names; `additionalProperties: false`.
     No arguments means "list everything authorized that I have not been given
     yet".
   - It matches on wire name, action names and the entries' descriptions within
     the run's **already-authorized and not-yet-advertised** set, in catalog
     order. It cannot return a definition whose id is not in the run's resolved
     `ToolSet` — not for a child agent's attenuated set, not for a
     surface-refused entry, not for a disabled one.
   - It returns each matched wire's name, description and parameter schema, as
     text, through the disclosure helper Tools M002 and M004 established, so a
     result cut by the payload bound says what it did not return.
   - It adds the returned ids to the run's advertised set, emits one
     `tool_activity` event whose phase names discovery and whose label names the
     ids, and the **next** round advertises the union. No round in flight changes.

4. **A call to an authorized but not-yet-advertised tool is refused legibly.**
   It gets its own code, `tool_not_advertised`, with a message naming
   `tool_search`, and no handler runs. It is a tool result, never a run failure.
   **Authorization is checked first and advertisement second**: a disabled tool
   keeps `tool_disabled` and a structurally unavailable one keeps
   `tool_unavailable`, whether or not it was ever advertised.

5. **The per-run discovery bound is measured, never picked.** The advertised
   surface never exceeds Tools M005's soft budget. The bound is the number of
   definitions whose addition keeps the round under that budget, derived from the
   measured serialized bytes of the definitions the discovery would add — a run
   records the measurement, and the closure record states the derivation. A
   discovery that would exceed the bound returns what fits and names what was
   withheld; it never silently truncates. If the measurement is unavailable at
   implementation time, that is a stop condition, not a licence to guess.

6. **The advertised set resets per run, and is never persisted.** It is run
   state: it dies with the run, no row records it, and there is no migration.
   A conversation's next run starts from the core set again. This is stated
   here because "progressive" invites the opposite reading — that a conversation
   remembers what it discovered. It does not: the same settings must produce the
   same round-1 payload every time.

7. **Every run shape resolves and advertises its own set.** Subagents, scheduled
   runs and bot wakes are not exceptions: each authorizes from its own
   attenuated `ToolSet` and each starts from its core subset. Two consequences
   are part of the decision. A child agent's discovery can only return entries in
   its own attenuated set, so progressive exposure can never widen a delegation.
   And the surfaces with the tightest round budgets — a scheduled run and a bot
   wake, under [ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
   and the Thorough profile — must have a core set sufficient to finish their
   work without a discovery round, because a discovery spends a round those
   surfaces can least afford; the closure record states round-1 cost per surface.

## Consequences

- **Round 1 gets cheaper and the ceiling stops mattering.** Round 1 carries the
  core set whatever the install has grown to. An owner with six MCP servers pays
  for the definitions they use, not for all of them, on every round of every run.
- **A discovery costs one round.** The first use of an uncommon tool is one round
  slower and one round's tokens larger. That is the trade, and M007's operational
  comparison is what decides whether it is worth it for a given surface. If the
  round-1 saving is smaller than the added round, the mechanism has failed its own
  best case and M007's stop condition says so.
- **A model that never discovers loses the discoverable tools.** That is a real
  new failure mode and it is why the core set is defined by the run's protocol
  rather than by taste, why `tool_search`'s description says it can be called
  with no arguments, and why the discovery is recorded as activity. The mitigation
  is observability, not a bigger core set.
- **The Settings page gains a tier column and must say what a new chat starts
  with.** The owner's toggle keeps its meaning: it governs authorization, and
  discovery never overrides it. A tool the owner disabled is never discoverable.
- **ADR-0024's other decisions are untouched**: one catalog entry per operation,
  per-tool settings under `tool.<id>.enabled`, disabled means absent and refused,
  hard invariants not owner-overridable, MCP managed on the same page, the catalog
  code-defined. M006 already showed the catalog model survives a wire-level
  re-spelling; this shows it survives a tier.
- **The budget stays a goal.** Progressive exposure makes the surface smaller; it
  does not repeal M005's soft budget or its hard ceiling. A run can still be
  refused for a surface that cannot fit the request, and the closure record must
  say so if M007 leaves one.

## Affected subsystems

Tools (tier on the catalog, the discovery tool, the page), Chat (the run loop's
per-round assembly, finalization with `tool_choice: none`, activity), Bots (wakes
resolve their own sets), Autonomy (delegated children attenuate before they
advertise), Integration (browser, search, MCP and plugin definitions become
discoverable), Memory (its selected write path stays core), Local Ops (nothing to
back up — the advertised set is not stored).

## Alternatives considered

1. **Keep today's behaviour and rely on M005's budget.** Rejected as the
   long-term answer: it makes the surface survivable, not proportional. Cost still
   grows with the install and is paid on every round.
2. **Consolidate further instead (more action enums).** Rejected: M006 took the
   families that share a transport. A wire with thirty actions is a worse schema
   than one discovery round, and it re-spells capability rather than hiding it.
3. **Priority trimming when over budget (the review's option D).** Rejected: it
   trades silent capability loss for cost, which is this subsystem's recorded
   main risk, and the model cannot ask for what it does not know exists.
4. **Persist a conversation's discovered set across runs.** Rejected: it makes a
   run's payload depend on its history rather than on its settings, and it turns
   a per-run measurement into a stored one. Reset is the cheaper, reviewable rule.
5. **Keep every tool advertised but shorten descriptions.** Rejected: it is a
   constant-factor saving on a growing surface, and it spends the one thing that
   makes a tool selectable — its description.
6. **Semantic or embedding search over tool descriptions.** Rejected for this
   milestone: a keyword and id match over a catalog of tens of entries is enough,
   and it needs no new model dependency.
7. **A per-conversation tool policy.** A different decision (owner control, which
   ADR-0024 decision 9 defers). It composes with this one and is not required by
   it.

## Compatibility

No database schema, no migration, no export change: the advertised set is run
state and nothing stores it. Provider-facing, round 1 carries fewer definitions
and one more (the discovery tool); a model that never sees the rest is told they
exist. One additive `ToolRow` field (the tier) changes the checked-in client
contract, so the schema and the generated types are regenerated together. New
error codes are free strings (`ApiError.code: String`) and are not enumerated in
the schema. No new route, bind, provider request field or event kind. A
conversation in flight keeps its run's advertised state; a new run starts from
the core set, and the page says so where it already says a settings change
applies to the next run.

## What this ADR does not authorize

Implementation beyond Tools M007. User-authored static
tools. Changing M005's budget numbers or its hard ceiling. Changing M003's
concurrency bound or execution classes. Any widening of authorization by
discovery, in any path, including a child agent's. Semantic search over tool
descriptions. A persisted or per-conversation tool policy. Persisting the
advertised set.
