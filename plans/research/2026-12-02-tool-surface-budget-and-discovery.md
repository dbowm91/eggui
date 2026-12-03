# 2026-12-02 — The provider tool surface: a count that fails, and how to expose tools at scale

Status: research only. This note proposes milestones; it is not a plan, carries no
status and needs no closure record. It changes no code.

## Why this note exists

Eggbot failed every turn with "Check the connection URL and settings." The connection
was not the problem. The bot's resolved surface is 35 provider-facing definitions and
`validate_chat_request` refuses any request carrying more than 32
(`crates/eggui-integrations/src/openai.rs:1037`), so the run ends at sequence 1 before
a socket is opened, and the refusal is reported as `invalid_connection`
(`openai.rs:161`) with the fixed message at `openai.rs:176`.

The owner's direction for this review: the ceiling is a sensible goal but must not be
one specific number; owners who add their own tools can reproduce the failure; and
consolidation, tiered tool calling and tool discovery deserve investigation before
another number is picked.

## Scope and method

Read: the committed tree at `db51f89` (schema 61, newest migration
`0061_memory_episode_fts.sql`), the catalog and resolution in
`crates/eggui-server/src/tools/`, the request builder in `main.rs`, the provider guard
in `openai.rs`, the wake retry policy in `crates/eggui-store/src/bot_wake_retry.rs`,
and the bot failure decoration in `crates/eggui-server/src/bots/mod.rs`.

Measured live on a copy of the owner's data and config directories, using the same
binary and the same connection (`419fe9c2`, `muse-spark-1.3-contributor`). The owner's
instance on 127.0.0.1:4173 was neither restarted nor modified, and the copy, its
database and its copied `providers.toml` were deleted afterwards.

The token measurement used two fresh conversations with the same one-line prompt, the
same connection and model, and only `PATCH /api/v1/tools/{id}` changed between them,
so the difference is the tool array alone. Every number below is either a measurement
with its method or an explicitly labelled estimate; none is inferred from a document.

## What was measured

| # | Measurement | Value | Method |
|---|---|---|---|
| 1 | Ordinary-chat surface | 20 ids, 19 definitions | `resolved tool set` debug line, two runs |
| 2 | Bot surface | 36 ids, 35 definitions | same, same data copy |
| 3 | Nine browser definitions | **1,049 input tokens** (5,323 to 4,274) | two fresh conversations, one-line prompt, only the tool toggles differ |
| 4 | Per-definition cost | **~117 input tokens** | measurement 3 divided by nine |
| 5 | Catalog size | 51 tools + 2 families = 53 entries | `crates/eggui-server/src/tools/catalog.rs:403` |
| 6 | The guard | `tools.len() > 32` | `openai.rs:1037` |
| 7 | Bot runs that ever succeeded | 0 of 10 | `runs` rows with a non-null `agent_id` |
| 8 | Ordinary runs completed | 171 | `runs` rows with a null `agent_id` |

Estimates, not measurements: the bot's 35 definitions cost roughly 4.1k input tokens
per round (measurement 4 applied to measurement 2), and a 20-round agent run re-sends
roughly 82k tokens of schema. The catalog's full 51 tools would be ~6k tokens per round
if every entry were advertised. The per-definition figure comes from nine browser
definitions and will differ for longer or shorter descriptions.

## Findings

| ID | Finding | Evidence | Class |
|---|---|---|---|
| F1 | The cap predates the catalog and was never derived from a provider limit or a measurement. | Introduced in `55ca58e` (2026-11-06, "tool-call streaming loop"), ten days before Tools M001 defined the catalog. | Failure mode |
| F2 | The default bot surface already exceeds it on an install with the search and browser surfaces available, which is this one, so no bot can run here at all. | 35 definitions measured; 10 of 10 agent runs failed. | Failure mode |
| F3 | Owner-added tools bypass the guard's mental model and can push any surface over it. | Plugin and MCP definitions are appended after resolution (`main.rs:17084`, `main.rs:17093`) and never counted. One plugin may advertise 64 tools (`plugins.rs:50`) with up to eight plugins installed (`plugins.rs:49`), and one MCP server may advertise 64 (`mcp/config.rs:34`, refused above that at `mcp/mod.rs:485`); the per-source caps do not bound their sum. | Growth |
| F4 | Every client-side rejection collapses into one code, and that code is classified as a connection fault. | `InvalidProfile` -> `invalid_connection` (`openai.rs:161`) -> "Check the connection URL and settings." (`openai.rs:176`). The wake policy retries it (`bot_wake_retry.rs:12`) and the sidebar's warning query excludes it (`crates/eggui-store/src/lib.rs:7047`, called from `bots/mod.rs:233`), so the failure is retried and invisible at the same time. | Legibility |
| F5 | The tool count is one of three unrelated ceilings on the same request, and the only one that depends on how many tools the install happens to enable. | Body 1 MiB (`openai.rs:14`, checked at `:1059`), description 2,048 bytes (`openai.rs:1047`), count 32 (`:1037`). | Design |
| F6 | Context already uses the pattern this needs: a budget with a preflight and a recovery path, not a count that aborts. | `MAX_CHAT_CONTEXT_BYTES = 900 * 1024` (`main.rs:92`), the preflight at `main.rs:17023`, and the forced compaction behind `context_too_large`. | Precedent |
| F7 | The catalog is already grouped into families that a payload-level design can merge. | 9 `browser_*`, 6 `workspace_*`, 4 `bot_*` and 14 agent/team tools: 33 of the 51 entries belong to one of those four groups. | Cost |
| F8 | Definition cost is paid every round, not once per run. | `main.rs:17079` rebuilds `tools` for each provider request in the loop; measurement 3 is a single round. | Cost |

## Options

### A. A definition budget, not a count

Replace `tools.len() > 32` with a byte budget on the serialized tool array, enforced
against the request ceiling that already exists. Keep a number only as a soft target
for the Settings page and for tests.

What it buys: the failure mode disappears for bots and for owner-added tools, because
the guard scales with the definitions rather than their count. What it costs: the
serialized size is not free to compute per round, and a byte budget still needs a
recovery path. What it touches: `validate_chat_request` and the tests that
assert the current cap; surfacing the budget on the Settings page is optional and separate. No ADR needed for the guard itself; ADR-0024 already makes the
catalog the only path to a definition.

### B. Consolidation into action tools

Merge the families that share a transport and a handler shape: `browser_*` (9) into
one `browser` with an action enum, `workspace_*` (6) into `workspace`, `bot_*` (4)
into `bot_admin`, and the 14 agent/team tools into a smaller set of verbs. The 51
entries could land near 25.

What it buys: a permanent reduction of roughly 2,600 to 3,000 input tokens per round
at the measured rate, for every run of every kind. What it costs: the M001 invariant
"every provider-facing tool has exactly one catalog entry" and the ADR-0024 per-tool
setting model both assume one id per definition; action-level settings, the M003
handler table and its completeness test all change shape. What is unmeasured: whether
models select an action enum as reliably as a named tool. That needs a comparison
before adoption, not an argument.

### C. Tiered exposure and tool discovery

Advertise a small core set plus one meta-tool that returns definitions for the next
round from the run's already-authorized set. This is the only option that scales to
unbounded owner tools without ever refusing a run.

What it buys: per-round cost falls toward the tools a task actually uses, and the
count stops existing as a concept. What it costs: the Tools invariant "a run resolves
its tool set once at start" becomes "authorizes once, advertises progressively"; the
run loop's `tools` assembly (`main.rs:17079`) and the finalization path
(`tool_choice: none`) both change; a discovery round adds latency to the first use of
an uncommon tool. This needs its own ADR because it changes the provider-facing
contract, not just a guard.

### D. Fail-soft trimming

When the surface exceeds the budget, drop lowest-priority definitions deterministically
and continue, recording a `tool_activity` event that names what was withheld.

What it buys: a run never dies because of schema size. What it costs: it hides a
misconfiguration unless the event is shown, and the roadmap already records silent
capability loss as this subsystem's main risk. It is a safety net, not a design.

### E. Legible validation (independent of A to D)

Split `InvalidProfile` into distinct codes with the offending tool names and sizes:
`tool_surface_too_large`, `tool_definition_invalid`, `request_too_large`,
`message_invalid`, and so on. An exposure error stops being reported, retried and
hidden as a connection error.

What it costs: a wider error enum, a client-contract change, and updates to the
wake-retry table and the sidebar query. No ADR; it is a correction.

## Recommendation

The order matters, and E should ship with A.

1. **Tools M005 — legible validation and a surface budget that cannot kill a run**
   (corrective; no schema). E plus A: distinct codes, a definition budget tied to the
   request ceiling, a recovery rule, and the missing regression test — "the maximum
   default bot surface starts a run". A bot must not be able to fail because of how
   many tools the catalog shipped.
2. **Tools M006 — consolidate the browser, workspace, bot and team families**
   (capability; no schema). B, measured with the same A/B method used here, with the
   model-compliance question answered by the comparison rather than assumed.
3. **Tools M007 — progressive exposure** (capability; ADR required). C, once M005 has
   made the guard honest and M006 has shown how far consolidation alone gets.

The roadmap's Future section already names a "schema-cost budget per category"; this
note elaborates that line rather than inventing a parallel one, and adds consolidation
and progressive exposure as the two ways to keep the budget small.

## Proposed milestones

| Milestone | Scope | Depends on | ADR |
|---|---|---|---|
| Tools M005 | Distinct validation codes; definition budget instead of the 32 count; recovery rule; the maximum-bot-surface run test | none | none |
| Tools M006 | Consolidate `browser_*`, `workspace_*`, `bot_*` and the agent/team tools behind action schemas, with the catalog invariant amended | M005 | none if the catalog model survives; otherwise an amendment |
| Tools M007 | Core set plus a discovery meta-tool; "authorizes once, advertises progressively" | M005, M006 | yes |

All three are now written as plans in `plans/implementation/tools/`:
[M005](../implementation/tools/005-tool-surface-budget-and-legible-validation.md) is **ready**,
[M006](../implementation/tools/006-consolidate-tool-families.md) is **blocked** on M005, and
[M007](../implementation/tools/007-progressive-tool-exposure.md) is **blocked** on M006 and on
an ADR that is not written. Writing a plan authorizes nothing: this note and those plans change
no code.

## Delivered (2026-12-02, extended 2026-12-03)

The milestones this note proposed are planned, and all three are implemented (schema
unchanged, no migration): M005 and M006 committed at `14bdef5`, M007 at `960671f`.

| Milestone | Status | What landed |
|---|---|---|
| Tools M005 | closed | The `tools.len() > 32` guard is deleted. The serialized array is measured instead: a soft goal of 96 KiB that a run may exceed while recording one activity, and a hard ceiling of 512 KiB (`MAX_CHAT_REQUEST_BYTES / 2`) refused before the request is built. `ProviderError` splits into six request-shape codes beside `InvalidProfile`, so `invalid_connection` means a connection again. |
| Tools M006 | closed | 30 of the 33 mergeable entries became 7 wire tools — `browser`, `workspace`, `agent_capabilities`, `bot`, `agent_lifecycle`, `agent_messages`, `agent_budget` — and `manage_agent`, `manage_subagent` and `bot_check` stayed standalone. |
| Tools M007 | closed | [ADR-0038](../adrs/ADR-0038-progressive-tool-exposure.md) is accepted and implemented: every catalog entry is `Core` or `Discoverable` by a stated rule, a run's round 1 is its core wires plus `tool_search`, a discovery returns only definitions from the run's own resolved set and is bounded at 10 by two measured ceilings, and an authorized call that was not advertised is refused `tool_not_advertised` without reaching a handler. Round 1 of a chat is 1,687 bytes of a 19,172-byte surface; the widest round 1 in the product is a bot wake at 8,508 of 24,385. |

The measured maximum default surface (every hard fact true, no owner override, no
plugin or MCP definition), with M005's instrumentation:

| | Definitions | Serialized bytes |
|---|---|---|
| Before M006 | 50 | 38,020 |
| After M006 | 27 | 30,147 |

Option C is what makes the number stop mattering, and its own measurement is now
recorded: round 1 per surface is 2 wire tools and 1,687 bytes in a chat, 3 and 2,280 in
deep research, 4 and 3,211 in a scheduled run, 8 and 8,508 in a bot wake and 9 and
8,015 for an agent, against surfaces of 17 / 4 / 11 / 21 / 22 definitions. The
per-run discovery bound is 10 definitions, the smaller of the surface ceiling (36) and
the one-tool-result ceiling (10), and a discovery costs 4.6 ms locally. Nothing here is
a token measurement: the comparison option C asks for is **NOT MET** for M007 exactly as
it was for M006, because it needs the owner's credentials and a live model.

Option B's estimate ("could land near 25") was close for the catalog and wrong about
the install: the merge removed 23 definitions from the catalog's surface, while
owner-added plugin and MCP definitions remain unbounded in sum. That is why option C
is still the only shape that scales to them.

Two claims above are now historical and describe the tree before this work:
measurement 6's guard (`openai.rs:1037`) no longer exists, and F4's single
`InvalidProfile` code is now six. The token A/B that option B asked for was **not**
run — it needs the owner's credentials — so model compliance with action enums
remains unmeasured, and [M006's closure record](../closure/tools/006-status.md) says
so.

## What this does not change

The security model. Surface masks, hard requirements, capability grants, MCP approval
and per-tool settings stay exactly as they are; every option above changes which
definitions are advertised, never which tools a run is allowed to execute.

## Not established

- Provider-side tool limits were not tested. The 32 was never derived from one, and
  this note does not claim any provider enforces a count.
- Model compliance with action enums is unmeasured; option B assumes a comparison will
  be run, not that it will pass.
- The per-definition cost is from nine browser definitions. A catalog-wide figure needs
  the same measurement over a representative sample.
- The aggregate surface from several plugins and MCP servers is bounded only per source (64 each) and was not measured on a real install.
- Whether a definition budget should be measured in JSON bytes or provider tokens: the
  two differ, and only one is available before the request is sent.
