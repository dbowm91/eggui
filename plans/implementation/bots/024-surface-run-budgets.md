# Bots M024 — Surface run budgets for bot wakes and agent runs

Status: **closed** (2026-12-02), implemented in the uncommitted working tree; commit pending; closure record at [plans/closure/bots/024-status.md](../../closure/bots/024-status.md). No schema.
Repository baseline `e11d6f7`, schema 60. Companion research:
[2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F4).
Primary class: capability, autonomy.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md) and
[autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable decisions: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(whose scope is ordinary chat), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
(the daily budget and the wake), [ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
and [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md) (delegated
budgets). Process: [planning process](../../003-planning-process.md) §2.

## 1. Objective

A bot wake and a delegated agent run get the execution envelope their work needs, without
inventing a number or a new setting. They use the **existing** Thorough profile — 60
provider requests, 50 tool calls, 20 searches, 30 fetches, a 10-minute default deadline —
while an ordinary chat keeps the existing Standard profile and deep research keeps its
exhaustive profile. The owner's `web_search_max_tier` cap still applies: an owner who caps
the tier at Standard gets Standard on every surface.

The daily token budget remains the cost authority. The profile only decides how much work
one run may attempt before it must answer.

## 2. Readiness and dependencies

- **Hard:** none. ADR-0009 is not amended; this plan defines two surfaces it explicitly
  left outside its scope.
- **Interface:** `dispatch_run` (`crates/eggui-server/src/main.rs:15073`), the budget
  selection (`:15480-15486`), `ResearchBudget` (`crates/eggui-server/src/web_search.rs:170-238`),
  `allows_tools` (`:234-237`), `BudgetClock`, the surface facts already carried by
  `ToolAvailability`, and the wake entry (`bots/wakes.rs:706`) and agent entry
  (`agents.rs:1637`).
- **Soft:** [Bots M023](../bots/023-wake-supervision-and-failure-legibility.md)
  owns the settle path for a run that stops; no change is needed here.
- **Operational:** one observed wake and one delegated run long enough to cross 14 tool
  calls, on a scratch database copy.

## 3. Inspected current-state evidence

- `dispatch_run` selects `ResearchBudget::deep_exhaustive` only when `deep_requested` and
  `ResearchBudget::standard` for every other run (`main.rs:15480-15486`). The selection
  reads no surface.
- Bot wakes call `crate::spawn_dispatch_run` (`bots/wakes.rs:706`) and agent runs do the
  same (`agents.rs:1637`), so both inherit that branch.
- Standard is 16 provider requests, 14 tool calls, 6 searches, 8 fetches, 2 reserved for
  finalization and a subagent share of 4 (`web_search.rs:184-197`); `allows_tools` refuses
  when `used + 2 >= 16` or `tool_calls >= 14` (`:234-237`).
- The standard deadline is `web_search_standard_deadline_seconds`, default 180 s, clamped
  60–600 (`main.rs:15422-15429`). The Thorough deadline already exists:
  `web_search_thorough_deadline_seconds`, default 600 s, clamped 300–1,200
  (`:15430-15437`).
- Thorough is 60 / 50 / 20 / 30 with the same finalization reserve and a subagent share of
  12 (`web_search.rs:196-209`). It is already used by chat when a run escalates, so it is a
  bounded, accepted profile rather than a new one.
- ADR-0009's scope section states: "This ADR applies to regular web search in ordinary
  chat." It therefore neither authorises nor forbids a bot or agent profile; the current
  behaviour is an unspecified default.
- The wake lease is 5 minutes with a 60-second heartbeat and a 2-hour hard maximum
  (`bots/wakes.rs:17-28`). A 20-minute maximum Thorough deadline is well inside it, so no
  lease change is required.
- The daily budget check runs before each provider call and stops the run when the bot's
  allowance is spent, independent of the profile.

## 4. Invariants and non-goals

Invariants:

- Ordinary chat keeps the Standard profile and the existing escalation path byte-identically
  for an owner who has not changed a setting.
- Deep research keeps `deep_exhaustive`; its planner, cards and report are untouched.
- No new numbers: the plan uses the Thorough profile and the Thorough deadline that already
  exist. No new setting, no new migration.
- The owner's `web_search_max_tier` cap is respected on every surface. A cap of Standard
  yields Standard for bot wakes and agent runs.
- The daily token budget, the item budget and the root aggregate remain the cost authority;
  a larger profile cannot spend past them.
- `reserved_finalization`, the arithmetic invariant
  `provider_requests >= tool_calls + reserved_finalization`, and the finalization message
  are unchanged.
- One wake in flight per bot, two concurrent wakes and the 2-hour maximum runtime are
  unchanged.
- The profile is resolved once per run and never changes mid-run.

Non-goals:

- Raising the Thorough numbers or adding a third profile.
- A per-bot or per-agent profile field; the surface decides.
- A new setting or a Settings control.
- Changing the tool catalog, the per-tool budgets or any handler.
- Changing what a bot may schedule or how often it wakes.
- Changing the daily budget window, its default or its enforcement.

## 5. Expected changes

**Profile selection.** A small resolver beside the budget selection:

```rust
fn run_budget(deep: bool, surface: RunSurface, max_tier: SearchTier,
              standard: Duration, thorough: Duration) -> ResearchBudget
```

- `deep` → `deep_exhaustive`.
- `surface` is chat → Standard, unless the run escalated (existing behaviour).
- `surface` is bot or agent → Thorough when `max_tier` is Thorough, otherwise Standard.
- The deadline is the matching setting.

`dispatch_run` already knows `deep_requested`, the run's agent identity and its bot wake;
the surface can be read from the same facts used to build `ToolAvailability` rather than
re-derived.

**Clock.** The `BudgetClock` uses the selected profile's deadline. The coding extension
(`clock.extend` for `build_software`) is unchanged and still applies on top.

**Legibility.** The existing "budget reached" gap text already names what was still
unverified. Add the profile's exhausted dimension to the activity label ("tool calls", "searches",
"fetches", "provider requests") so the owner can tell which limit bound the run. No new
event type.

## 6. Ordered work packages

- **WP1 — Resolver.** Add `run_budget` with the selection matrix and unit tests; call it from
  `dispatch_run` in place of the two-branch expression. *Verifiable when:* the matrix test
  passes and every existing budget test is unchanged.
- **WP2 — Clock and deadline.** Use the selected profile's deadline for the run clock and
  for the deadline-expiry message. *Verifiable when:* a bot run reports the thorough
  deadline and a chat run reports the standard one.
- **WP3 — Legibility.** Name the exhausted dimension in the gap/activity label.
  *Verifiable when:* each of the four limits produces its own label in a unit test.
- **WP4 — Docs and registry.** `architecture/bots.md` states the wake envelope,
  `architecture/agents.md` the agent envelope, `architecture/search-integration.md` records
  that ADR-0009's chat numbers are the chat numbers only, and the roadmaps and registry
  record M024.

## 7. Crash, cancel, error and concurrency semantics

- The profile is computed once before the loop and stored in the run state; a restart
  re-derives it from the same facts.
- Cancellation is unchanged: the watch receiver is checked at the loop boundary and inside
  tool execution.
- A run that exhausts the profile follows the existing finalization path: a final
  tool-free answer, or `budget_exhausted` when even that fails.
- The daily budget check still pre-empts the profile; a wake with a 60-request envelope but
  no tokens stops immediately.
- Two concurrent wakes each get their own profile; the concurrency cap bounds the aggregate
  provider load, not the per-run envelope.
- A settings read failure falls back to Standard, the conservative choice, and records a
  bounded diagnostic.

## 8. Migration and compatibility

No schema, no setting, no route. An existing install changes behaviour on bot and agent
runs only: they may now use up to the Thorough limits. A rollback is reverting the resolver
to Standard. Stored runs are unchanged; only new runs have the larger envelope. An owner
who wants the old ceiling sets `web_search_max_tier` to Standard, which is the existing
control.

## 9. Focused tests

- Matrix: chat → Standard; bot → Thorough; agent → Thorough; deep → exhaustive; bot with
  `max_tier = standard` → Standard; agent with the same → Standard.
- Arithmetic: the selected profile satisfies `provider_requests >= tool_calls + reserved_finalization`.
- `allows_tools`: a bot run accepts its 15th tool call and refuses its 51st; a chat run
  refuses its 15th.
- Deadline: a bot run's clock deadline equals the thorough setting; a chat run's equals the
  standard setting.
- Pre-emption: a bot with insufficient daily allowance stops before the profile is
  exhausted, with the existing `budget_exhausted` path.
- Chat regression: every existing Standard-budget test stays byte-identical.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-store -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Live check on a scratch data directory: one bot wake that performs more than 14 tool calls
completes instead of finalizing early, and its run record shows the thorough profile; the
same task in an ordinary chat still stops at the Standard limits.

## 11. Docs

`architecture/bots.md`: the run envelope for a wake, and that the daily budget remains the
cost authority. `architecture/agents.md`: the same for a lead or subagent run.
`architecture/search-integration.md`: ADR-0009's numbers govern chat; bot and agent runs
use Thorough unless the tier cap says otherwise. `plans/subsystems/bots-roadmap.md` and
`plans/registry.md`: M024.

## 12. Acceptance

1. A bot wake and an agent run resolve the Thorough profile by default.
2. An ordinary chat resolves the Standard profile exactly as before.
3. Deep research resolves its exhaustive profile exactly as before.
4. `web_search_max_tier = standard` gives Standard on bot and agent runs.
5. A run exhausting the profile still produces a final answer or the existing
   `budget_exhausted` outcome, and the label names the dimension that bound it.
6. The daily budget still stops a run before the profile is exhausted.
7. The full gate set passes.

## 13. Stop conditions

- The Thorough profile turns out to break the wake lease, the watchdog or the 2-hour maximum
  runtime; stop and size a lease change rather than raising the maximum silently.
- The daily budget cannot pre-empt a profile mid-run.
- Chat behaviour changes for an owner who has not touched a setting.
- Deep research is affected.
- The surface cannot be resolved reliably at dispatch for a run that is both a bot wake and
  an agent run.

## 14. Closure evidence and handoff

Closure record at `plans/closure/bots/024-status.md` with the requirements-to-evidence
matrix for the seven acceptance items, the exact commands and results, the selection matrix,
and the live before/after run records for one wake and one chat. Handoff: if an owner later
asks for a per-bot envelope, that is a new setting and a new plan; this one deliberately
uses the surface as the only input.
