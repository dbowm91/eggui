# Tools M007 — Progressive tool exposure behind a discovery tool

Status: **closed** (2026-12-03): implemented and committed at `960671f` under
[ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md), accepted the same day. No
database schema, no migration, no export change. Repository baseline `db51f89`
(schema 61); implementation baseline `6055150`. Evidence:
[closure record](../../closure/tools/007-status.md) — the operational comparison is
`NOT MET` with its method stated, and the core rule needed one clause ADR-0038
decision 2 does not enumerate (a surface's own mechanism, because decision 7 requires
the surfaces with no owner in the loop to reach retrieval without a discovery round),
recorded there under `## Deviations`.

Companion plans: [Tools M005](005-tool-surface-budget-and-legible-validation.md) (the budget this
plan advertises inside), [Tools M006](006-consolidate-tool-families.md) (the wire names this plan
advertises progressively).
Companion research: [2026-12-02 review](../../research/2026-12-02-tool-surface-budget-and-discovery.md)
(option C).
Origin: the same review, and the owner's direction that the long-term answer to tool cost is
consolidation, tiered exposure or discovery rather than a number.

Primary class: capability and provider-contract shape. **This plan changes a recorded invariant**
and therefore cannot start without its ADR.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable ADRs: the **new ADR this plan requires** (not written — §2 lists its required content),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) whose decision 5 it supersedes,
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md) (budgets
unchanged), [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0022](../../adrs/ADR-0022-browser-automation-boundary.md),
[ADR-0023](../../adrs/ADR-0023-general-mcp-client.md) (the families this plan exposes on request).
Process: [planning process](../../003-planning-process.md) §2, §3, §4, §5.

## 1. Objective

One outcome: a run **authorizes once and advertises progressively**. It resolves its tool set at
start exactly as today, but the provider is given a small core set plus one discovery tool, and
receives any other authorized definition only after asking for it.

Three properties make this the only option that scales to owner-added tools:

1. **Per-round cost follows the task, not the install.** Round 1 carries the core set whatever
   the catalog has grown to; a plugin or MCP server that adds sixty definitions costs nothing
   until one is discovered.
2. **Authorization never moves.** Discovery returns definitions from the run's already-resolved
   set and from nowhere else. It cannot widen a surface, a grant or a setting; the dispatch guard
   is unchanged and remains the only thing that decides whether a call may execute.
3. **Nothing is refused for size.** A run cannot fail because of how many tools exist, which is
   M005's goal stated as an architecture instead of a number.

## 2. Readiness and dependencies

- **Hard:** Tools M006 is closed. This plan's core set is stated in M006's wire names, and its
  measurement inherits M005's instrumentation.
- **Hard:** the ADR is accepted. It is **not written**, and writing it is **not an implementer
  work package** — it is a design decision with alternatives, and starting implementation before
  it is accepted would be exactly the undocumented breaking behavior
  [planning process](../../003-planning-process.md) §3 forbids.
- **What the ADR must decide** (a plan cannot pre-empt it; this list is the input):
  1. The replacement invariant, stated positively: *a run authorizes its tool set once at start
     and advertises it progressively within a budget*. This **supersedes**
     [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) decision 5 ("The tool set is resolved
     once at run start and stays fixed for that run, so a schema cannot change mid-conversation")
     and the roadmap invariant that repeats it. ADR-0024 is superseded, never rewritten.
  2. The classification rule: which tools are core (always advertised) and which are discoverable,
     and why that split is stable enough to be a contract rather than a tuning knob.
  3. The discovery tool's contract: its name, its input schema, its result format and its bound.
  4. The refusal semantics for a call to an authorized but not-yet-advertised tool.
  5. The per-run discovery bound and how it is derived from the measured budget.
  6. Whether a conversation's advertised set persists across runs or resets — this plan says it
     resets, and the ADR must say so explicitly because the opposite is the intuitive reading of
     "progressive".
  7. The consequences for subagents, scheduled runs and bot wakes, which resolve their own sets.
- **Interface:** `run_tool_definitions_with` and the round's `tools` assembly
  (`crates/eggui-server/src/main.rs:6434`, `:17079`), the finalization branch (`:17099`), the
  dispatch guard (`:13940`, `tools/mod.rs:165`), M005's per-round measurement and soft budget,
  M006's `wire`/`action` classification.
- **Operational:** the tree is committed before the closure record is written
  ([planning process](../../003-planning-process.md) §5).

## 3. Inspected current-state evidence

- The round already rebuilds its provider request per round:
  `run_tool_definitions_with(&tool_state.tool_set)` is called inside the loop
  (`main.rs:17079`), after the context preflight and before the plugin and MCP appends
  (`:17084`, `:17093`). A per-round advertised set is therefore a shape the loop already
  supports; what is missing is a state that says *which* of the authorized tools to advertise.
- The run's authorization is a single immutable `ToolSet` in run state, resolved once
  (`tools/mod.rs:124`, stored at dispatch) and never re-resolved. `restrict_to` (`:192`) can
  only remove entries, which is how a child agent is attenuated today.
- The finalization path keeps the definitions and forces `tool_choice: "none"`
  (`main.rs:17099-17105`) on its first attempt, then drops both on the second. Progressive
  exposure does not disturb it: whatever is advertised is passed with `none`.
- The dispatch guard refuses a call that is not in the run's set
  (`execute_tool_calls_sequential`, `main.rs:13940` onward, through `tool_set.block`), and the
  refusal is a tool result rather than a run failure. That is the mechanism a not-yet-advertised
  refusal will reuse.
- M005 turns the surface into a measured quantity per round and defines a soft budget; the
  existing context precedent is a 900 KiB budget with a preflight and a recovery path
  (`main.rs:92`, `:17023`) rather than a count that aborts.
- M006 gives each wire tool an `action` enum built from the run's enabled actions, which is what
  makes a discovered definition expressible as one more definition rather than nine.
- The catalog already distinguishes tools by category and capability (`catalog.rs`), and the
  Tools page already reports an effective set for a new chat
  (`web/src/lib/components/settings/ToolsSettings.svelte`), so a tier is a field on an existing
  row, not a new surface.

### Why the current tests would not catch this

There is no test that asserts *what a run advertises in a given round*. The definition tests
assert that the whole resolved set appears in one list
(`every_provider_facing_definition_has_exactly_one_catalog_entry`, `main.rs:39289`), and the
support tests assert set membership, never the per-round payload. A change that advertised the
core set and silently dropped everything else would pass every existing test and fail only in
production, as an answer that could not use a tool it was authorized for. That is why §9 requires
a test on the round's `tools` value, not on the set.

## 4. Invariants and non-goals

**Invariants.**

- **Discovery never widens authorization.** It returns only definitions whose catalog ids are in
  the run's resolved `ToolSet`, in catalog order. A disabled, surface-refused or grant-less tool
  is never returned and is still refused at dispatch by the same guard.
- **An authorized but unadvertised call is refused legibly**, with its own code, a message that
  names the discovery tool, and no handler execution. It is a tool result; the run continues.
- **The advertised set only grows within a run.** A discovery never removes a tool; a second
  discovery adds to the first.
- **Everything advertised in a round fits the budget.** With M005's soft budget as the target and
  its hard ceiling as the stop, discovery cannot be used to build a surface that would have been
  refused.
- **Determinism.** The same set and the same discoveries produce the same definitions in the same
  order. A discovery result that is cut says so, in the one disclosure vocabulary M002 and M004
  established.
- **A run that never discovers is still a complete run.** The core set must make progress
  possible on every surface; a missing core tool is a capability regression, not a discovery
  miss.
- **The security model is untouched:** surfaces, requirements, grants, MCP approval, per-tool
  settings, and the one guard before every handler.
- **Settings still apply to the next run**, and a settings change during a run still cannot alter
  that run's authorized set.

**Non-goals.** Changing consolidation (M006) or the guard and its budget (M005). Replacing the
catalog with a user-authored tool list. Semantic or embedding search over tool descriptions — a
keyword and id match is enough for the measured catalog and needs no new dependency. A
per-conversation tool policy. Persisting a discovered set across runs.

## 5. Expected changes

### Code

- `crates/eggui-server/src/tools/catalog.rs`
  - `ToolSpec` gains `tier: ToolTier` (`Core` | `Discoverable`). The classification rule is the
    ADR's; the implementation must be able to state it as data, not as a match arm scattered
    across the builder.
  - A test asserts every entry has a tier, the core set is non-empty on every surface, and every
    tool a surface *requires* to make progress (a bot's wake scheduler, an agent's reporting tool,
    the selected memory-write path) is core there.
- `crates/eggui-server/src/tools/discovery.rs` (new)
  - `tool_search` definition: an input with an optional free-text `query` and an optional list
    of exact ids, bounded in length, plus the description that tells the model it can call it
    with no arguments to list what else exists.
  - `search(wire_names, query) -> Vec<&'static str>`: a keyword match over wire name, action
    names and the entry descriptions of the run's authorized but unadvertised tools, in catalog
    order, capped by the bound.
  - The result is the definitions' names, descriptions and parameter schemas as text, through
    M002/M004's disclosure helper so a cut is declared.
- `crates/eggui-server/src/main.rs`
  - Run state gains the advertised set, initialized to the core subset of the resolved
    `ToolSet`, and `run_tool_definitions_with` becomes
    `run_tool_definitions_with(&tool_set, &advertised)`.
  - The discovery handler adds the returned ids to the advertised set, emits one
    `tool_activity` event whose `phase` names discovery and whose `label` names the ids
    (`phase` is a `String` in `eggui_core/src/lib.rs:93`, so no event contract change), and
    returns the definitions as the tool result.
  - The guard gains `tool_not_advertised` beside `tool_disabled`: an id in the set but not in
    the advertised set produces it, and the message names `tool_search`.
  - The finalization branch is unchanged; it advertises whatever is currently advertised.
- `web/src/lib/components/settings/ToolsSettings.svelte`
  - Each row shows its tier ("core" or "on request"), and the summary line states that a new chat
    starts with the core set. The toggle keeps its meaning: the owner's choice governs the
    *authorized* set, and discovery never overrides it.
- `schema/client-api.schema.json`, `web/src/lib/client-api.generated.ts`: `ToolRow` gains the
  tier field; regenerate as in M006.

### Storage, protocol, security

- **Storage:** none. The advertised set is run state, not persisted.
- **Protocol:** `ToolRow` gains one field; the generated types are regenerated. New error codes are
  free strings (`ApiError.code: String`, `crates/eggui-core/src/lib.rs:16`) and are not
  enumerated in the schema.
- **Security:** none. Discovery is a read of the run's own resolution.

## 6. Ordered work packages

**WP1 — Classify.** Add `tier`, state the rule as data, land the tests that every entry has one
and every surface's required tools are core. Deliverable: the classification, with the rule
written down where the code and the ADR both point at it.

**WP2 — The discovery tool.** Definition, keyword search over the authorized-but-unadvertised
set, the bounded disclosed result, and the activity event. Deliverable: a tool that returns
definitions and cannot return anything outside the set.

**WP3 — Advertise progressively.** Run state, the per-round builder, and the
`tool_not_advertised` refusal. Deliverable: a run whose round-1 payload is the core set, that
expands after a discovery, and that refuses an unadvertised call legibly.

**WP4 — Measure and set the bound.** Record round-1 definitions and bytes with the core set, the
added cost of a discovery round, the latency of one discovery, and the largest advertised set
that fits M005's soft budget. Set the per-run bound from that measurement. Deliverable: the
numbers, the bound, and the derivation in the closure record.

**WP5 — The comparison.** The same task on the pre-M007 and post-M007 trees, comparing input
tokens, rounds, tool-selection success and completion. Deliverable: operational evidence with its
method, or `NOT MET` with the method stated. This is not an acceptance gate because it needs the
owner's credentials and a live model.

**WP6 — The page.** The tier field, the summary sentence, regeneration, captures at 1280 and 390.
Deliverable: an owner can see which tools a new chat starts with.

Each package lands in order. WP1 and WP2 are inert without WP3; WP4 needs WP3; WP5 and WP6 need
the rest.

## 7. Crash, cancel, error and concurrency semantics

- A discovery during a round cannot change the round in flight: its result is a tool result, and
  the next round advertises the union. This is the same "resolved for this round" discipline the
  run already has.
- Two discoveries in one round merge into one advertised set; the bound is checked after each and
  a result that would exceed it returns the tools it can and says so.
- A discovery result that exceeds the tool payload bound is cut with the established disclosure —
  the model is told what it did not receive, never given a silent partial list.
- A call to an unadvertised but authorized tool is refused `tool_not_advertised`; a call to a
  tool that is not authorized at all keeps today's refusal (`tool_disabled` or the hard code),
  which takes precedence. Authorization is checked first; advertisement second.
- Cancel and the research deadline check are unchanged and take precedence over discovery.
- Concurrency: `tool_search` is `Exclusive` and `ToolBudgetClass::None`; it charges no counter. It
  must not join a concurrent-read batch, and a test pins that.
- A run that fails, is cancelled or hits its budget leaves no advertised state behind: the set is
  run state and dies with the run.

## 8. Migration and compatibility

- **No database schema, no migration, no export change.** No stored row records an advertised set, so
  nothing to backfill.
- **Provider-facing:** round 1 carries fewer definitions and one more (the discovery tool). A
  provider that never sees the rest is not missing them — the model is told they exist.
- **Invariant change, recorded:** ADR-0024 decision 5 and the roadmap invariant "a run resolves
  its tool set once at start" are superseded by the new ADR. Until that ADR is accepted, the tree
  must keep today's behaviour; this plan cannot be partially applied.
- **Client:** one additive `ToolRow` field.
- **Conversations in flight** keep their run's advertised state; a new run starts from the core
  set. The page says so, in the same place it already says a settings change applies to the next
  run.

## 9. Focused tests

- Round 1 of a run with the maximum authorized surface advertises exactly the core set plus the
  discovery tool, asserted on the round's `tools` value, not on the set.
- A discovery returns exactly the requested ids that are authorized and unadvertised, in catalog
  order, and nothing else.
- A discovery for an id that is disabled, surface-refused or outside the set returns nothing for
  it and does not add it.
- A call to an authorized but unadvertised tool is refused `tool_not_advertised`, names
  `tool_search`, and runs no handler.
- A call to a disabled tool is still `tool_disabled`, not `tool_not_advertised`.
- A second discovery merges; the advertised set never shrinks; the order is deterministic.
- A discovery result over the payload bound is cut with the standard disclosure marker.
- The advertised surface never exceeds M005's soft budget in any test round, and a discovery that
  would exceed the per-run bound is trimmed with a message naming what was withheld.
- A run that never discovers completes and reaches the provider.
- `tool_search` is `Exclusive` and charges no budget class; the concurrent-read allowlist test
  still passes unchanged.
- The Tools payload carries the tier, and the page renders it at 1280 and 390.

**What the new tests must not do.** They must not assert a frozen core list. The rule — not the
current membership — is the invariant, and the test should derive the expectation from the rule so
a new tool with the right tier joins without editing a list. A frozen list is how the count guard
outlived the catalog it was written for.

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

Browser gate: Settings → Tools at 1280 and 390 showing the tier per row and the core-set sentence;
one per-action toggle exercised through a group.

Operational comparison (WP5), not an acceptance gate: the same task on both trees, same connection
and model, reading `input_tokens`, round count, and whether the task completed with the tools it
needed. Recorded with its method, or `NOT MET`.

## 11. Docs

- The **new ADR** (§2's list is its input). Written before implementation, accepted by the owner.
- `plans/adrs/ADR-0024-…`: untouched, with the superseding ADR naming decision 5.
- `architecture/tools.md`: the authorized-versus-advertised distinction, the core rule, the
  discovery contract, `tool_not_advertised`, and the statement that discovery can never widen a
  grant.
- `plans/subsystems/tools-roadmap.md`: the invariant list, where "a run resolves its tool set once
  at start" becomes "authorizes once, advertises progressively".
- `plans/registry.md` and the research note: M007's status and the measured numbers.
- If the implementation diverges from the ADR in any material way, the closure record states the
  divergence in the ADR's terms ([planning process](../../003-planning-process.md) §6).

## 12. Acceptance

1. Round 1 of a maximum-surface run advertises only the core set plus the discovery tool, proven
   on the round's payload.
2. Every surface's required tools are core, proven from the classification rule rather than a
   list.
3. A discovery returns exactly the authorized, unadvertised ids it matches and can return nothing
   else.
4. An authorized but unadvertised call is refused `tool_not_advertised` naming `tool_search`, and
   no handler runs; a disabled call keeps `tool_disabled`.
5. The advertised set only grows within a run, in deterministic order, and never exceeds M005's
   soft budget; an over-bound discovery is trimmed with a message naming what was withheld.
6. A run that discovers nothing completes.
7. The Tools page shows the tier and the core-set sentence at 1280 and 390; the contract check is
   green.
8. The ADR is accepted before any of the above is implemented, and the closure record cites it.
9. The full Rust and web gates pass.
10. The operational comparison is recorded, or recorded as `NOT MET` with its method.

## 13. Stop conditions

- **Stop if the ADR is not accepted.** This is the first and hardest condition: the invariant
  change is the decision, and the code is downstream of it.
- Stop if discovery can return a definition whose id is not in the run's resolved set, in any
  path, including a child agent's attenuated set.
- Stop if the core set cannot be stated as a rule and only as a list of current tools; that would
  make the contract a snapshot, which is the defect M005 exists to remove.
- Stop if the per-run bound cannot be derived from a measurement and only from a guess.
- Stop if the round-1 saving is smaller than the added round a discovery costs, measured on the
  comparison task; record it and stop, rather than shipping a mechanism whose best case is break-even.
- Stop if the change requires a new provider request field, a new event kind or a schema migration.
- Stop if the work would change the dispatch guard's authorization semantics rather than adding a
  refusal beside them.
- Stop if a required core tool is missing on any surface and fixing it means widening that
  surface's authorization. That is a different decision.

## 14. Closure evidence and handoff

Record the ADR and its acceptance, the implementation commits, a requirements-to-evidence matrix
for §12, the exact commands and results, the classification rule as implemented, the measured
round-1 and post-discovery definition counts and bytes, the derived bound, the browser captures,
the operational comparison or its `NOT MET` with its method, and the list of any material
divergence from the ADR. Update the roadmap, the registry, the research note and the invariant
list.

Handoff: none inside Tools. If M005 recorded a surface that still exceeded the soft budget after
M006, this plan is what closes it — and if it does not, the honest outcome is that the budget
stays a goal and the closure record says so. Any later work on user-authored static tools
(roadmap Future) inherits the discovery model, because that is the only shape in which an
unbounded owner surface is representable.
