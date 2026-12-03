# Tools M007 — Progressive tool exposure behind a discovery tool: closure record

Status: **closed**, with the operational comparison recorded as **NOT MET** and its
method stated, and one material divergence from
[ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md) decision 2 recorded
under `## Deviations`: the core rule needed a clause the decision did not
enumerate, because decision 7 requires the surfaces with no owner in the loop to
reach their retrieval mechanism without spending a discovery round. Implemented
2026-12-03 and committed at `960671f`. Additive client contract change;
no database schema, no migration, no export change.

Plan: [007-progressive-tool-exposure](../../implementation/tools/007-progressive-tool-exposure.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Decisions: [ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md) (accepted
2026-12-03, "Accept and build M007", committed at `e9e8d39`), which supersedes
decision 5 of [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) — ADR-0024 is
untouched and its other decisions still hold. Unchanged in this milestone:
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budgets a discovery round is spent from),
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md) and
[ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (the families that become
discoverable), and [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(grants are evaluated before the catalog and still can only subtract).
Companion records: [M005](005-status.md) (the budget a round is measured against)
and [M006](006-status.md) (the wire names discovery returns).

Baseline: the plan records `db51f89`, schema 61; implementation baseline
`e9e8d39`. This milestone adds no migration and no schema; the branch is
`feat/reconcile-agent-web-memory-20261122`.

## The invariant, as of this commit

A run **authorizes its tool set once at start and advertises it progressively
within a budget.** Authorization is exactly what it was: one `ToolSet::resolve`
against the surface mask, the hard requirements, the capability grants, MCP
approval and `tool.<id>.enabled`. Advertisement is per round and may grow inside
the run. Two clauses of ADR-0024 decision 5 survive: a settings change applies to
the **next** run, and a run's authorized set cannot change while it runs.

## Implementation scope

- **The classification is catalog data.** `ToolSpec` gains `tier` (`ToolTier::Core`
  | `Discoverable`, `catalog.rs:352`, field `:406`), `core_on` (`SurfaceMask`,
  `:410`) and `core_reason` (`Option<CoreReason>`, `:419`). `CoreReason`
  (`:363`) has five variants — `RunProtocol`, `TalkToOwner`, `MemoryWritePath`,
  `Discovery`, `SurfaceMechanism` — and `AUTONOMOUS` (`DEEP|SCHEDULED|BOT|AGENT`)
  is the mask `web_search` and `web_fetch` are core on. `is_core` (`:436`) and
  `is_core_on` (`:443`, `is_core() || core_on.intersects(surfaces)`) are the
  predicates the runtime uses, so the rule is one expression rather than a match
  arm scattered across the builder. All 54 entries declare a tier; 24 of them are
  core somewhere, 30 are discoverable.
- **The round's core set is a `ToolSet` method.** `core_wires` (`mod.rs:230`)
  filters `is_core_on(self.surfaces) && !spec.is_family() && self.enabled.contains(spec.id)`
  and maps to wire names, so it is a `BTreeSet<String>` — membership, and a
  deterministic one. The order a round *sends* is not the set's:
  `round_advertised_definitions` filters the surface array, which is in catalog
  order, so round 1 is a subsequence of the catalog, which is decision 3's "in
  catalog order". `ToolSet` carries the surfaces it was resolved for (`mod.rs:107`,
  set from `availability.surfaces()` in `resolve`, `ALL` in `open()`), which is
  what makes "core" a property of the run rather than of the catalog.
- **One filter builds every round.** `round_advertised_definitions`
  (`main.rs:6502`) is the only place a round's `tools` array is narrowed, and the
  run loop calls it once per round (`main.rs:17458`). `None` means "advertise the
  whole authorized surface" and is documented as the test-harness precedent of
  `ToolSet::default()`; only `dispatch_run` passes `Some(core_wires())`
  (`main.rs:16894`), **after** `resolve_agent_memory_write_tools`, so the
  memory-write path Memory M021 selects is the one that survives into round 1.
- **The refusal.** `advertisement_refusal` (`main.rs:6518`) returns
  `not_advertised_message` (`discovery.rs:70`) for an authorized, enabled tool the
  round did not carry. It emits a tool result with `code: "tool_not_advertised"`
  (`main.rs:14321-14340`) and continues the loop. It sits **after** `block_call`
  (`main.rs:14297`), so a disabled tool keeps `tool_disabled` and a structurally
  unavailable one keeps `tool_unavailable` whether or not it was advertised.
- **The discovery tool.** `crates/eggui-server/src/tools/discovery.rs`:
  `tool_search_definition` (`:40`, an optional `query` of at most
  `MAX_QUERY_BYTES = 200` and an optional `ids` of at most `MAX_IDS = 8`,
  `additionalProperties: false`), `DiscoveryRequest::parse` (`:78`), `matches`
  (`:145`, a word-wise case-insensitive match over the wire name and the
  definition's description — for a merged wire M006 built that description from
  its action names), `select` (`:175`) and `render` (`:228`). `select` walks the
  candidates in catalog order, pushes each onto a working copy of the advertised
  array and measures `serialized_definition_bytes` of that array — the round's own
  serializer — so a discovery cannot pass its check and then be refused at the
  provider boundary. It stops at `MAX_DISCOVERED_PER_CALL` and names everything
  else in `withheld`.
- **The handler.** `handle_tool_search` (`main.rs:12134`) reads the run's own
  `surface` (the full authorized definitions) and `advertised` set, answers in
  four sections — `loaded`, `withheld`, `unknown` (an id this run cannot have) and
  `already_loaded` — bounds the result with `bounded_tool_payload`
  (`MAX_TOOL_PAYLOAD_CHARS`, so a cut says what it cut), inserts the returned ids
  into `advertised` and emits one `tool_activity` whose phase is `discovery` and
  whose label names the ids. `ToolRunState` gained `advertised`
  (`Option<BTreeSet<String>>`, `main.rs:428`) and `surface`
  (`Vec<ToolDefinition>`, `:433`).
- **`tool_search` is in the catalog like everything else** (`catalog.rs`, the
  `ToolHandler::ToolSearch` arm at `main.rs:13995` and the `tool_definition_candidates`
  arm at `main.rs:6398`): `Exclusive`, `ToolBudgetClass::None`, core on every
  surface, and never part of a concurrent-read batch, so Tools M003's pinned
  allowlist is untouched.
- **The page.** `ToolRow` gains `tier` (`client_api_dtos.rs:993`, the additive
  field; `ToolTierName` at `:975`); the schema and `client-api.generated.ts` were
  regenerated and the regeneration is additive only. `tierLabel` and `coreCount`
  (`tools-settings.ts:121`, `:131`) derive the badge and the sentence from the
  rows, and `ToolsSettings.svelte:185` renders the tier badge first
  (`badge--success` for core, `data-tier` for both). The page's byte figure now
  measures round 1 rather than the whole surface (`routes.rs:104`,
  `preview_surface`), because that is what a new chat sends.
- **The rule is data whose reader is a test.** `core_reason` is read only by
  `every_entry_declares_a_tier_and_the_core_rule_clause_it_meets`, so it carries
  `#[allow(dead_code)]` with that comment on it. That is deliberate: the runtime
  needs `is_core_on`, and the *reason* exists so a new entry has to state its
  clause, which is the property the test enforces.

## The classification rule as implemented

An entry is core on a surface when any of these holds. The first three are the
ADR's decision 2; the fourth is the divergence recorded below.

| Clause | `CoreReason` | Entries |
|---|---|---|
| The loop needs it to finish | `RunProtocol` | every entry of `agent_lifecycle`, `agent_messages`, `agent_capabilities`, `agent_budget`, `bot` |
| A run that cannot ask cannot be steered | `TalkToOwner` | `ask_question`, `notify_owner` |
| The memory-write path this run selected | `MemoryWritePath` | `memory_remember`, `memory_propose`, `memory_harness_log` |
| The discovery tool itself | `Discovery` | `tool_search` (core on every surface) |
| The surface cannot afford a discovery round | `SurfaceMechanism` | `web_search`, `web_fetch` — core on `DEEP|SCHEDULED|BOT|AGENT`, discoverable in a chat |

Everything else — browser, workspace, attachments, documents, coding, plugin and
MCP definitions, `research`, `knowledge_brief`, `schedule_task`, the memory read
tools — is discoverable.

Round 1 per surface, computed from that rule and confirmed against the measured
counts below:

| Surface | Core wires | Why each one is there |
|---|---|---|
| chat | `ask_question`, `tool_search` | steering and discovery |
| deep research | `web_search`, `web_fetch`, `tool_search` | the run's whole job is retrieval, and a deep run's rounds are the most expensive in the product |
| scheduled | `web_search`, `web_fetch`, `notify_owner`, `tool_search` | a scheduled run must finish and report inside its own budget |
| bot wake | `web_search`, `web_fetch`, `ask_question`, `notify_owner`, `bot`, `agent_lifecycle`, `memory_propose`, `tool_search` | chat plus the bot's identity, wake, notification and delegation protocol. `agent_messages` is core on this surface as well, but its entries need `AgentIdentity`, so a bot wake does not carry it |
| agent | `web_search`, `web_fetch`, `memory_remember`, `memory_harness_log`, `agent_lifecycle`, `agent_messages`, `agent_capabilities`, `agent_budget`, `tool_search` | a delegated child reports, blocks and asks through the protocol wires |

The lists above were read back off the round each surface produces at this commit
(`M007PROBE` in the measurement test's output), not inferred from the rule; they are
what the rule means today, not the invariant, and the tests derive their expectation
from `is_core_on` rather than asserting a frozen list.
The agent row names both memory-write wires because the measurement resolves the
set without `apply_memory_write_filter` (`main.rs:6571`, which drops
`memory_remember` and `memory_propose` unless one is selected); a real agent run
sends one of them, so its round 1 is 8 or 9 wires depending on
`MemoryWriteMode`.

## Measurement (WP4)

From `m007_round_one_cost_per_surface_and_the_discovery_bound`
(`main.rs:40315`, `--nocapture`, run on this tree):

| Surface | Authorized entries | Round 1 wires | Round 1 bytes | Whole surface | Discoverable | Largest definition |
|---|---|---|---|---|---|---|
| chat | 32 | 2 | 1,687 | 17 defs / 19,172 | 15 | 2,435 |
| deep research | 5 | 3 | 2,280 | 4 / 4,459 | 1 | 2,178 |
| scheduled | 17 | 4 | 3,211 | 11 / 11,484 | 7 | 2,435 |
| bot wake | 38 | 8 | 8,508 | 21 / 24,385 | 13 | 2,435 |
| agent | 45 | 9 | 8,015 | 22 / 22,209 | 13 | 2,435 |

Round 1 is 1,687 bytes in a chat against 19,172 for the surface — 91% of the
definitions, and 8.8 points of M005's 96 KiB goal, are no longer paid on every
round. The widest round 1 in the product is a bot wake at 8,508 bytes.

Two more numbers WP4 asks for:

- **One discovery's added cost.** The round that carries the answer is bounded by
  the tool payload bound, not by the surface budget: at most 12,000 characters of
  tool result (the `MAX_TOOL_PAYLOAD_CHARS` the handler cuts with) and at most
  `MAX_DISCOVERED_PER_CALL` definitions. The round after it re-sends the same core
  set, so the added cost is the result, once.
- **One discovery's latency.** 4.6 ms per discovery over the 15 offered
  definitions of the widest gap, averaged over 1,000 iterations of `select` in a
  debug build. A discovery is a local search and a serialization: no I/O, no model
  call, no new dependency.

### The derived bound

`MAX_DISCOVERED_PER_CALL` (`discovery.rs:37`) is the smaller of two ceilings, both
computed from the measurement above:

| Ceiling | Arithmetic | Result |
|---|---|---|
| Keeps the round inside M005's soft budget | `(98,304 - 8,508) / 2,435` | 36 |
| Keeps one tool result inside the payload bound | `12,000 / 1,161` | 10 |

`MAX_DISCOVERED_PER_CALL = 10`. 8,508 is the widest round 1, 2,435 the largest
definition on any surface and 1,161 the largest per-surface average definition
(24,385 / 21). The payload ceiling is the tighter one, so the surface ceiling is
recorded rather than used: the ADR asks for the number that keeps a round inside
the budget, and 10 also keeps the *result* inside one tool message. The test
recomputes both ceilings and asserts equality with the constant, so a catalog that
grows past either one fails the gate instead of silently re-picking a number, and
it asserts `10 <= 15` — a bound no surface can reach is not a bound.

## Requirements to evidence

Plan §12, ten items.

| # | Acceptance | Status | Evidence |
|---|---|---|---|
| 1 | Round 1 of a maximum-surface run advertises only the core set plus the discovery tool, proven on the round's payload. | PASS | `a_run_advertises_its_core_set_and_nothing_else` (`main.rs:40099`) asserts one definition per core wire, every sent name core, `tool_search` present, something withheld, and the round inside the soft budget. On the real provider boundary, `a_plugin_run_advertises_namespaced_tools_only_when_opted_in` (`main.rs:24785`) inspects the request bodies of a completed run: round 1 contains `tool_search` and **not** `plugin__fixture__get_weather`, and the next round contains both. |
| 2 | Every surface's required tools are core, proven from the classification rule rather than a list. | PASS | `the_core_set_covers_every_surface_and_stays_smaller_than_the_whole_set` (`catalog.rs:1682`) resolves all eight deep/bot/agent combinations from one availability and asserts, from `is_core_on`, that `tool_search` is on every surface, that the core set is strictly smaller than the authorized set, and that a chat discovers search and fetch while every other surface has them core. `every_entry_declares_a_tier_and_the_core_rule_clause_it_meets` (`:1623`) makes the rule total: a new entry must name its clause, may only declare a surface it can reach, and cannot be a core family. |
| 3 | A discovery returns exactly the authorized, unadvertised ids it matches and can return nothing else. | PASS | `a_discovery_returns_only_the_runs_authorized_surface` (`main.rs:40182`) narrows the set with `restrict_to` and asks for `web_search`, `browser`, `workspace` and `mcp__anything`: exactly `web_search` comes back. `a_request_parses_its_query_and_ids_and_refuses_the_rest` and `a_discovery_returns_ids_in_the_order_it_was_asked_and_names_what_it_withheld` (`discovery.rs:290`, `:331`) cover the request bound and the order. |
| 4 | An authorized but unadvertised call is refused `tool_not_advertised` naming `tool_search`, and no handler runs; a disabled call keeps `tool_disabled`. | PASS | `a_call_before_its_discovery_is_refused_and_runs_no_handler` (`main.rs:25070`) runs a real provider and a real plugin host: the model calls the plugin tool without discovering it, the run completes (a refused call is a tool result, not a failure), the second request body carries `tool_not_advertised` and `tool_search`, and `fixture.calls == 0` — the handler was never reached. `an_authorized_call_that_was_not_advertised_is_refused_and_names_the_tool_search` (`:40145`) proves the guard order: the same call on a disabled tool is `tool_disabled`. |
| 5 | The advertised set only grows within a run, in deterministic order, never exceeding the soft budget; an over-bound discovery is trimmed and names what was withheld. | PASS | `a_discovery_only_grows_the_advertised_set_and_never_past_the_budget` (`main.rs:40227`) merges two discoveries, asserts nothing is removed and the order is stable; `a_discovery_never_carries_more_than_its_count_bound` (`discovery.rs:376`) asserts the trim and the `withheld` names. The budget is enforced inside `select` on the round's own serializer, and `MAX_DISCOVERED_PER_CALL` is derived and equality-asserted. |
| 6 | A run that discovers nothing completes. | PASS | `a_run_that_discovers_nothing_is_a_complete_round` (`main.rs:40275`) asserts the round is the core set and that `None` still advertises everything for a harness. End to end, the opted-out half of the plugin test is a completed run in two requests with no plugin definition and no discovery. |
| 7 | The Tools page shows the tier and the core-set sentence at 1280 and 390; the contract check is green. | PASS | `web/e2e/tools-m007.spec.ts`: `the page says what a new chat starts with, at 1280 and 390` asserts the badge (`badge--success` present on a core row, absent on a discoverable one) and the sentence at both widths, and `a discoverable toggle leaves round 1 alone and a core toggle shrinks it` proves the tier follows the owner's switch. Captures: `plans/closure/tools/007/m007-tools-1280.png` (1280x900), `m007-tools-390.png` (390x844) and `m007-tools-390-tier.png` (390x844), all read back. `check:client-api-types` is green. |
| 8 | The ADR is accepted before any of the above is implemented, and this record cites it. | PASS | ADR-0038 is **accepted** 2026-12-03 and committed at `e9e8d39`, which is this milestone's implementation baseline; the implementation follows in `960671f`. |
| 9 | The full Rust and web gates pass. | PASS | See `## Gates`. |
| 10 | The operational comparison is recorded, or recorded as `NOT MET` with its method. | NOT MET | Needs the owner's credentials and a live model. Method below. |

## Gates

Run in `/Users/davidbowman/projects/eggui` on the working tree that was then
committed unchanged as `960671f`.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,052 passed, 0 failed, 6 ignored (309.14 s). |
| `cargo test -p eggui-store -- --test-threads=1` | 335 passed, 0 failed (95.30 s). |
| `cargo test -p eggui-integrations -- --test-threads=1` | 47 passed, 0 failed (1.34 s). |
| `cargo test -p eggui-core -- --test-threads=1` | 23 passed, 0 failed (0.24 s). |
| `cargo run -p eggui-core --bin client-api-schema` | rewrote the file identically; `git diff` on the schema is empty after the run. |
| `npm --prefix web run check` | 0 errors, 0 warnings; `check:client-api-types` green. |
| `npm --prefix web run test` | 1,084 tests across 109 files passed, including the new `tierLabel`/`coreCount` test. |
| `npm --prefix web run build` | succeeded. |
| Browser gate, isolated port 4,180 | `e2e/tools-m007.spec.ts` 2 passed. The owner's instance on 4,173 was never used or restarted. |

## Deviations recorded

1. **The core rule gained a clause ADR-0038 decision 2 does not enumerate.** The
   decision lists three reasons (loop protocol, the surface's selected path, the
   discovery tool) and says "everything else is discoverable: search, fetch,
   browser, …". Decision 7 requires the opposite for two of those: "the surfaces
   with the tightest round budgets — a scheduled run and a bot wake … must have a
   core set sufficient to finish their work without a discovery round". A deep
   research run, a scheduled run, a bot wake and a delegated agent all *are* a
   retrieval loop; handing them `web_search` only through a discovery round
   spends the round they can least afford and, on a deep run, spends it before any
   research can start. The implementation therefore adds
   `CoreReason::SurfaceMechanism` and `core_on`, and `web_search`/`web_fetch` are
   core exactly on `AUTONOMOUS` (`DEEP|SCHEDULED|BOT|AGENT`) while remaining
   discoverable in an owner-steered chat, which is the case decision 2 was
   describing. ADR-0038's decisions were not rewritten (planning process §3): it
   carries a dated annotation pointing here, this record states the divergence in its
   terms, and a later ADR should reconcile decision 2 with decision 7.
2. **`research` is discoverable, not core.** The plan assumed
   `research` was on the deep surface and would therefore be core there; the
   catalog's deep surface never carried it (`research` is `CHAT_OR_LATER` and a deep
   run resolves `DEEP` only). `CoreReason::SurfaceMechanism` belongs to
   `web_search` and `web_fetch` instead, and `research` is discoverable on the
   surfaces that do carry it.
3. **The advertised set is `Option<BTreeSet<String>>`, and `None` advertises
   everything.** Every existing `ToolRunState` literal kept its meaning without
   opting in, which is the documented test-harness precedent of
   `ToolSet::default()`; the one production path is `dispatch_run`. The cost is
   that a test only exercises the filter when it opts in, which is why the new
   acceptance tests build the round explicitly and one of them also asserts the
   `None` behaviour.
4. **The page's byte figure changed meaning.** `preview_surface` measures round 1
   now, so M005's "11 KiB of a 96 KiB goal" reads "2 KiB of a 96 KiB goal" on the
   same page with the same serializer. Both are correct measurements of different
   sets; `architecture/tools.md` records the change and this is the milestone that
   made the old number describe nothing a run sends.
5. **The tier is derived on the client, not sent as a count.** `coreCount` counts
   rows with `tier === 'core'` and the sentence interpolates it, so the page adds
   one field rather than a second `ToolList` field. The count is the catalog's
   tier, not a specific run's filtered set — the memory-write filter can remove one
   wire that the page still labels core, and the page is a catalog view.
6. **The exact-list tests were repaired, not weakened.** The one test that
   asserts a surface's authorized names now includes `tool_search` in its three
   lists, because the entry is core on every surface by design. Thirteen call sites
   across the older exposure tests go through a new `without_discovery` helper
   (`main.rs:29699`), which removes the entry before their own assertions run, so
   each still measures what it was written to measure.
7. **The plugin advertising test became a discovery flow.** It used to assert
   which namespaced definitions each round advertised. It now drives a whole run —
   discovery round, plugin-tool round, final answer, three provider requests — and
   reads the request bodies, which is the only place acceptance 1's "on the round's
   payload" is literally true. The frozen name it used to assert is the pattern M005
   removed the count guard for.

## Known limits

- **The operational comparison is NOT MET.** It needs the owner's credentials and
  a live model. The method, unchanged from the plan: two fresh conversations on
  the same connection and model with the same one-line prompt, one on the pre-M007
  tree (`e9e8d39`, whose code is `14bdef5`) and one on `960671f`, reading
  `input_tokens` and the round count from the provider's usage and recording
  whether the task completed with the tools it needed. Everything measured here is
  in **bytes**, not tokens; the ~117-tokens-per-definition rate this repository has
  measured once would suggest roughly 2,000 tokens saved per chat round and one
  round's cost added per run that discovers — an estimate, not a measurement.
- **Model behaviour with progressive exposure is unmeasured, and a chat now pays a
  discovery round before it can search.** A plain chat's round 1 is two wires
  (`ask_question`, `tool_search`), so `web_search` needs one discovery turn on the
  surface where it is most often needed. The mitigation is the shape of the
  decision, not a bigger core set: `tool_search`'s description says it can be
  called with no arguments, the refusal names it, and every discovery is recorded
  as activity. Whether that is cheaper in live tokens than advertising search is
  exactly what WP5 would have measured.
- **The bound is derived from today's catalog.** A future catalog whose average
  definition grows pushes the payload ceiling down; the measurement test fails
  rather than re-picking the number quietly, which is the intended behaviour and
  also means a large-definition MCP install can hit the bound.
- **The keyword match is lexical.** A query whose words appear in no name or
  description returns nothing; `ids` is the exact route and `render` names an id
  this run cannot have, so the failure is legible rather than silent.
- **A discovery is one round and cannot be batched.** `tool_search` is
  `Exclusive` and charges no budget class, so two discoveries cost two rounds.
- **The advertised set is per run and not persisted**, as decided. A long
  conversation pays one discovery round per run rather than per conversation, and
  nothing records what a previous run had loaded.
- **`core_reason` is read only by a test.** It is documentation the compiler
  forces a new entry to write, not a runtime input; the runtime reads
  `is_core_on`.

## Handoff

None inside Tools: M005's budget is now a ceiling on a much smaller round-1
surface, and M006's wire names are what a discovery returns. Tools M004 stays
ready and independent. If a later milestone makes the core set or the advertised
set configurable per conversation, that is ADR-0038 alternative 7 — a different
decision, and a new ADR. Any future owner-authored static tools inherit this model,
because discovery is the only shape in which an unbounded owner surface is
representable.
