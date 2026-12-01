# A010 — closure record

Status: **closed**, with the live delegated-workspace-tool run and the browser
session stated plainly below as not run.

Implementation commits `d959cfb` and `375f95e`, merged into `e8ac61e`, plus
`e657b6a` which adds the root regression guard described under requirement 6, all on
branch `feat/reconcile-agent-web-memory-20261122`. Schema advanced from 56 to **60** in
the schema wave; migration 58 is the one this plan owns and it is additive. Local
commits only, nothing pushed.

Plan: [A010](../../implementation/autonomy/010-tool-access-and-capability-escalation.md).
Decision: [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md),
accepted 2026-11-30 by owner direction.

## Implementation scope

- Migration 58 adds `agents.tools_mode TEXT NOT NULL DEFAULT 'restricted'` with a
  two-value check (`crates/eggui-store/migrations/0058_agent_tools_mode.sql`). Every
  historical row reads `restricted`, which is what the delegation subset check
  already produced, so no live child gains a tool by migrating.
- `delegate_agent` resolves the mode from its inputs: an explicit `tools` list
  forces `restricted`, an omitted list takes `tools_mode` and otherwise defaults to
  `inherit` (`crates/eggui-store/src/agents.rs:808-816`).
- The resolver `effective_agent_tools` walks the agent chain from the root and
  applies, at every level below the root: inherit-or-restrict against the parent
  effective set, the owner-facing strip, the ephemeral `memory_search` rule, the
  `tool:` grant restoration, and a removal reason for each tool it drops
  (`crates/eggui-store/src/agents.rs:1314`). A root starts from the full resolved
  catalog, so the reported set is truthful for a root as well.
- The owner-facing group is one predicate, `is_owner_facing_tool`: `ask_question`,
  `notify_owner`, `memory_manage` and every `set_bot_` tool
  (`crates/eggui-store/src/agents.rs:390`). It is applied inside the per-level loop,
  so it holds at every depth and cannot be readded by a grant.
- Escalation writes both grant rows in one transaction, for the requesting agent and
  its immediate parent, and refuses when the grantor is not an ancestor or the bot's
  owner withdrawal list denies the capability (`grant_agent_tool_pair`,
  `crates/eggui-store/src/agent_grants.rs:439`).
- A refused tool request names the next level that can grant it
  (`crates/eggui-server/src/agents.rs:3818`, and the inheritance-without-a-direct-row
  case at `:3863`).
- Dispatch resolves the effective set for **every** agent, not only children, and
  restricts the run to it (`crates/eggui-server/src/main.rs:15299-15312`). This is
  deliberate: the live root stores `tools_json = '[]'`, and dispatch already ignored
  that list for a root, so a write-time copy would have handed every child an empty
  set. Resolution happens at dispatch, against the current catalog.
- The context reports the set that survived resolution, recomputed per agent inside
  `build_agent_context` (`crates/eggui-server/src/agents.rs:2368-2372`), so a child is
  never told it holds a tool it does not, and no agent is shown an empty list while
  it holds tools.
- Catalog: the three attachment read tools and the nine `browser_*` tools move to
  `CHAT | BOT | AGENT`, and each browser entry flips `default_enabled` from false to
  true (`crates/eggui-server/src/tools/catalog.rs:466-500, 863-960`). Browser
  reachability still follows the owner master switch plus an installed browser
  through the existing `BrowserReady` requirement, which is unchanged.
- Web: a new `web/src/lib/components/agents/AgentTools.svelte` shows the effective
  set and the removal reasons, mounted from `AgentDetail.svelte:45`.
- The portable export carries `tools_mode` additively and an older import reads
  `restricted` (`crates/eggui-store/src/portable.rs`, assertions in
  `portable_tests.rs:111`).

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A delegation that omits `tools` gets the parent effective set minus surface and owner-facing removals. | `delegated_tools_inherit_with_surface_limits_and_root_only_exclusions` (`crates/eggui-store/src/agents.rs:3071`) delegates without `tools`, asserts the inherited child set, the surface-removed tool and its reason, and that no owner-facing tool appears. |
| 2 | An explicit list still restricts, in both modes. | Same test asserts the restricted child; the mode rule is `crates/eggui-store/src/agents.rs:808-816` (an explicit list forces `restricted` regardless of the mode input), and the resolver applies the list under `if !inheriting` (`:1376-1391`). |
| 3 | No lead or subagent ever receives `ask_question`, `notify_owner`, `memory_manage` or a `set_bot_` tool. | `is_owner_facing_tool` (`:390`) is applied in the per-level loop (`:1392-1397`); the same test asserts the absence at both depths, and the grant step re-checks it before restoring anything (`:1409-1414`). |
| 4 | A `tool:` grant restores a withheld tool only with the grant at the agent and its immediate parent. | `tool_grants_restore_a_tool_for_the_agent_and_its_immediate_parent` (`:3190`) asserts the two rows suffice, that a sibling inheriting the same restricted parent gains nothing, and that the restricted parent keeps its own empty set. |
| 5 | A request for a tool the parent does not hold is refused with a reason naming the level that can grant it. | `crates/eggui-server/src/agents.rs:3818` emits "escalate to {next_grantor}, the next level that can grant it", and `:3863` covers the case where the parent holds the tool by inheritance but has no direct grant row. |
| 6 | The context states the effective set, not the requested one, for a root as well as a child. | `build_agent_context` recomputes `effective_agent_tools` from the resolved catalog (`crates/eggui-server/src/agents.rs:2368`) and prints it (`:2372`); dispatch passes the resolved catalog for every agent, root included (`main.rs:15299-15312`). `a_root_with_an_empty_stored_list_reports_the_whole_resolved_catalog` (`crates/eggui-store/src/agents.rs:3071`, added in `e657b6a`) pins the load-bearing case directly: a root whose stored list is empty and whose mode is `restricted` still resolves the whole catalog, so a future refactor that applies the stored list to a root fails here rather than silently emptying every root. |
| 7 | The browser and attachment tools are reachable from the bot and agent surfaces, and browser availability follows the master switch and an installed browser. | `tools::tests::widened_attachment_and_browser_tools_reach_bot_and_agent_surfaces` (`crates/eggui-server/src/tools/mod.rs:558`), `browser_tools_need_the_master_switch_and_default_on_when_ready` (`:492`) and `browser_tools_stay_off_surfaces_and_when_unready` (`:588`). |
| 8 | The full gate set is green and migration 58 leaves every historical row at `restricted`. | `migration_58_keeps_existing_agents_restricted_by_default` (`crates/eggui-store/src/agents.rs:3045`); gates table below. |

## Gates

Run by the parent on the merged tree at `e8ac61e`, which is the tree this record
describes. Baseline before the plan was store 317, server 975 passed with 5
ignored, web 1,058 across 104 files.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean, 0 files would change. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 321 passed, 0 failed (320 on the merged tree before `e657b6a` added the root guard). |
| `cargo test -p eggui-server -- --test-threads=1` | 976 passed, 5 ignored, 0 failed. |
| `npm --prefix web run test` (Node 22) | 105 files, 1,060 tests passed. |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

Node 22 is required for the web suite on this machine: `jsdom@30` pulls
`undici@8`, which fails to load under the default Node 20 with
`Cannot read properties of undefined (reading 'bind')`. Pre-existing environment
fault, not a change from this plan.

## Deviations recorded

- **The grant rule was corrected against the plan's own acceptance wording.** The
  implementing worker read acceptance item 4 ("the grant at every level") literally
  and made the resolver require a `tool:` grant row on every ancestor. That is not
  what ADR-0036 D5 decides: it requires the grant on the requesting agent and its
  immediate parent, and it explains that the every-level rule "would require a grant
  row on every ancestor for a tool they already hold by inheritance, which would
  make escalation unimplementable". The worker's own three-level test proved the
  point it did not notice: with the every-level rule the escalation produces no
  tool, because the root never carries a grant row for a tool it holds natively.
  Commit `375f95e` restores the pair rule and rewrites the test to assert the ADR
  contract, including that the grant restores one agent rather than its subtree.
  The plan's wording is the weaker source here and is recorded rather than quietly
  overridden.
- **The browser default contradiction is resolved in favour of WP4.** Plan section 7
  says to keep `default_enabled: false`; WP4 says to change the nine entries to true.
  ADR-0036 D6 decides true, and gives the reason the plan's own WP4 gives: "leaving
  the default off would make the surface widening decorative, because an inherited
  set could never contain a browser tool". Implemented as true.
- The agent-tree wire golden gained `tools` and `tools_mode`
  (`crates/eggui-server/src/main.rs:18405`). The focused suites do not cover that
  golden, so the integrated suite failed on it first; this is the second plan in a
  row to widen a DTO and miss a golden that lives outside its focused module.
- The context line changed from `Allowed tools: ...` to
  `Effective tools (N; catalog policy, ...): ...`, and one existing context test now
  passes the runtime-restricted catalog into the builder instead of relying on an
  empty stored list. The assertions it makes are unchanged in meaning and none was
  deleted.

## Measured limits

- **The live bot run was not performed.** The plan asks for one delegated task that
  needs a workspace tool and reaches it without an escalation, against the dev
  instance. The live database and the running dev instance were left untouched, so
  this remains proven by tests only and is not claimed as observed.
- **No live browser session was exercised.** Acceptance item 7 is proven by the
  catalog policy tests and the readiness gate, not by driving a real browser.
- The frozen `schema/client-api.schema.json` does not list `tools` or `tools_mode`
  on `AgentTreeNode`. Nothing is violated — the definition leaves
  `additionalProperties` unset and the generated TypeScript has a
  `[k: string]: unknown` index signature, which is the same pattern the bot fields
  already use — but the frozen document is now two fields short. It was not
  regenerated here because that touches the ADR-0029 contract, and the gap is
  recorded instead.
- A root's stored `tools_json` remains advisory: a root with an explicit stored list
  still runs the full resolved catalog. That is ADR-0036 D4's explicit preservation
  of existing behaviour, not an oversight, and the change here is that the reported
  set is now truthful rather than empty.

## Recommendation

`closed`. Every acceptance item has an executable test, the gate set is green on the
merged tree at `e8ac61e`, migration 58 rewrites no row, and the one decision that
contradicted the ADR was caught and corrected before merge rather than shipped
behind a green focused suite. The live delegated-workspace-tool run and the live
browser session remain unrun and are stated rather than waived.
