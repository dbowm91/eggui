# A009 — closure record

Status: **closed**, with the live observation window and two small configuration
limits stated plainly below.

Implementation commits `549b479`, `c94b5ec` and `be410d3`, merged into
`f0775c7` on branch `feat/reconcile-agent-web-memory-20261122`. Schema advanced
from 56 to **60** in the same wave; migration 57 is additive. Local commits only,
nothing pushed.

Plan: [A009](../../implementation/autonomy/009-delegation-budgets.md). Decision:
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md),
accepted 2026-11-30 by owner direction.

## Implementation scope

- Migration 57 adds `agents.budget_percent` and `task_items.budget_percent` (nullable,
  `1..100` when present) and the `agent_delegation_events` table with its
  `(parent_agent_id, created_at_ms)` index (`crates/eggui-store/migrations/0057_delegation_budgets.sql`).
  A historical row keeps a null percent and its absolute budget.
- The share resolver resolves one absolute from one percent against
  `remaining_agent_allowance`, keeps a parent reserve of the 250,000-token floor, and
  stores both the percent and the absolute (`crates/eggui-store/src/agents.rs:706-946`,
  `DELEGATION_BUDGET_FLOOR` at `:18`). An omitted budget resolves the default share of
  `100 / (free_slots + 1)` percent.
- A refused delegation writes exactly one `agent_delegation_events` row with
  `budget_floor` or `budget_over_allowance` and the shortfall in `detail`; the
  existing transaction rollback still leaves no agent, item or conversation
  (`crates/eggui-store/src/agents.rs:821-840`).
- A budget request is resolved harness-side by the nearest ancestor that can fund it,
  attributed to that ancestor, with a hop record per level and a five-level
  escalation cap (`crates/eggui-store/src/agents.rs:902-991, 4744-4827`). Nothing
  grants to itself.
- A budget stop blocks the item (`blocked`, `blocked_reason = budget_exhausted`),
  writes one request message and one parent agent wake, and settles the **run as
  cancelled**, never as failed (`crates/eggui-store/src/agents.rs:1028-1092`;
  `crates/eggui-server/src/main.rs:15895-15920, 15960-15995`, `append_run_cancelled`
  at `:14473`). A top-up returns the item to `queued`.
- The agent context states budget, spend and remaining and names `request_budget`
  (`crates/eggui-server/src/agents.rs:2336-2343`).
- `delegate_agent` accepts `budget_tokens` or `budget_percent` (no longer requires
  either) and reports the resolved absolute and percent; `manage_agent` and
  `manage_subagent` gained a `budget` action with the same two inputs.
- Web: `AgentBudget.svelte` adds Remaining and the share percent and accepts a percent
  in the adjust control; the portable export carries `budget_percent` additively.

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A delegation with no budget argument stores a resolved absolute at or above the floor, with the percent that produced it. | `delegation_shares_use_free_slots_and_preserve_absolute_provenance` (`crates/eggui-store/src/agents.rs:2817`) delegates with neither input, asserts the default share percent and that the stored absolute equals that percent of the parent allowance. |
| 2 | A delegation that cannot reach the floor is refused with a shortfall message, creates no agent, item or conversation row, and leaves exactly one refusal record. | `delegation_floor_refusal_audits_without_creating_agent_resources` (`crates/eggui-store/src/agents.rs:2952`) asserts the error code, the absence of new rows, and one `agent_delegation_events` row naming the shortfall. |
| 3 | An agent that exhausts its budget leaves a `blocked` item with `budget_exhausted` and a request message to its parent, and the run is not marked failed. | `a_delegated_run_blocks_its_item_when_its_budget_is_exhausted` (`crates/eggui-server/src/main.rs:36736`) asserts zero provider calls, a `Cancelled` terminal event, the blocked item with its reason, and a queued `request` wake on the parent. Store-level block and top-up resume: `budget_exhaustion_blocks_work_and_a_top_up_resumes_it` (`crates/eggui-store/src/agents.rs:3198`). |
| 4 | A lead funds a grandchild request within its own remaining allowance. | `budget_request_is_granted_by_the_nearest_funding_parent` (`crates/eggui-store/src/agents.rs:3036`). |
| 5 | A lead that cannot fund a request escalates and the root funds it. | `budget_request_escalates_when_the_lead_cannot_fund_the_child` (`crates/eggui-store/src/agents.rs:3108`), with one hop record per level. |
| 6 | Every agent context states budget, spent and remaining. | `every_agent_context_states_budget_spend_and_remaining` (`crates/eggui-server/src/agents.rs:5438`) covers main, lead and subagent with 1,500 tokens of real spend and asserts budget, spend, remaining and the `request_budget` instruction for each. |
| 7 | The token-tree validator still rejects an over-commit the share path could not have produced. | `token_budgets_attenuate_and_only_parent_can_raise` (`crates/eggui-store/src/agents.rs:5771`); the resolver calls the same `remaining_agent_allowance` and the write still passes through the tree validation. |
| 8 | The full gate set is green and the migration rehearsal reports the reserved schema. | Gates table below; live-data copy rehearsal below reports schema 60 with every row preserved. |

## Gates

Run by the parent on the implementation tree at `be410d3`, which is exactly the
tree merged as `f0775c7`. Baseline on the parent tree before any change is in
parentheses.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean. |
| `cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 312 passed, 0 failed (baseline 305). |
| `cargo test -p eggui-server -- --test-threads=1` | 973 passed, 5 ignored, 0 failed (baseline 971 + 5 ignored, 0 failed). |
| `npm --prefix web run test` (Node 22) | 104 files, 1,055 tests passed (baseline 1,054). |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

Those are the worktree numbers at `be410d3`, which does not contain the Bots M023
merge, so they do not include that plan's tests. The same commands on the merged
tree report store **317**, server **975** passed with 5 ignored, and web **1,058**
across 104 files, with formatting and Clippy clean. The merged tree is the number a
reader can reproduce.

Node 22 is required for the web suite on this machine: `jsdom@30` pulls
`undici@8`, which fails to load under the default Node 20 with
`Cannot read properties of undefined (reading 'bind')`. That is a pre-existing
environment fault, not a change from these plans.

## Migration rehearsal on real data

A copy of the live database was taken to `/tmp/a009-rehearsal/eggui.sqlite3`; the
live file was never opened for writing. Before: schema 56, 10 agents, 10 task
items, 1 bot, 375 messages. The four migrations 0057-0060 were applied in order.
After: `user_version = 60`, the same 10 / 10 / 1 / 375 rows, all 10 agents at
`budget_percent = NULL`, `tools_mode = restricted` and `workspace_mode = share`,
the bot at `wake_consecutive_failures = 0`, `agent_delegation_events` present and
empty, and `PRAGMA integrity_check` reporting `ok`.

Two corrections to the plan's rehearsal command: the CLI has no `doctor --db`
option, and `doctor` is a read-only diagnostic that never migrates (`local_ops::doctor`).
The rehearsal therefore applied the migration files directly to the copy, which is
the code `Store::open` runs. A separate test,
`delegation_budget_migration_replays_on_a_schema_56_copy`
(`crates/eggui-store/src/agents.rs:3306`), exercises the same path through
`Store::open`.

## Deviations recorded

- The plan says to keep `notify_budget_exhausted` as the report path. When an item
  is actually blocked, the block itself writes the request message and the parent
  wake, so `notify_budget_exhausted` is called only when no item could be blocked
  (for example a run with no assigned item). The parent is told exactly once in
  both shapes; the plan's wording would have told it twice.
- The floor is a compile-time const (`DELEGATION_BUDGET_FLOOR`), not an owner
  setting. The plan calls it configured; a setting was not introduced because no
  owner surface exists for it yet.
- The A004 fixture `a004_owner_allocation_actions_change_one_budget_or_slot_without_a_side_effect`
  had a 50,000-token root, which can no longer fund any child under a 250,000-token
  floor plus reserve. Its root budget was raised to a valid scale and its
  unchanged-root assertion updated; the behaviour it asserts is unchanged.
- The wire golden for `AgentTreeNode` now includes `budget_percent: null`. The
  expected JSON was updated deliberately; the field is additive.
- The bot-list wire golden was red on the integrated tree until commit `acd31fa`,
  which is the sibling Bots M023 defect recorded in its own closure record: its
  three `wake_*` columns widened the bot DTO and its focused gate could not see the
  golden outside the `bots::` module. It is fixed in this record's merged numbers,
  and no part of it is A009's.
- **`549b479` hand-edited both generated client artifacts, and that is A009's.**
  It added `budget_percent` to `schema/client-api.schema.json` in four
  definitions and to `web/src/lib/client-api.generated.ts` in four interfaces
  without adding the field to the Rust wire types those files are generated from.
  The shape it wrote cannot be produced by the generator: `fix_serialized_null_fields`
  (`crates/eggui-core/src/client_api.rs:291`) appends every property carrying
  `"default": null` to `required`, so a checked-in `budget_percent` with a null
  default and no `required` entry is a state only a text editor reaches. The field
  itself is real — the store records, `task_items` and
  `crates/eggui-server/src/agents.rs:4917` all carry it, and the `/api/v1/agents`
  golden asserts `budget_percent: null` — so the contract was wrong rather than the
  artifacts. `cargo test -p eggui-core` was consequently red from `549b479` onward,
  including through this record's own merged-tree numbers. It went unseen because no
  plan in the chain lists that crate in its verification commands, and the
  `-p eggui-store -p eggui-server` Clippy line above does not build it either.
  Commit `c2912d2` adds the field to `AgentRecord`, `AgentTreeNode`,
  `TaskItemRecord` and `OwnerLifecycleRequest`, regenerates both artifacts with
  their own tools, and completes the nine web fixtures the tightened contract made
  incomplete. The corrected gate set includes `cargo test -p eggui-core`: 23 passed.

## Measured limits

- **No live observation window was run.** The plan asks for one window long enough
  to see a child exhaust and recover. The live database and the running dev
  instance were left untouched, so this item is proven by tests only and is not
  claimed as observed.
- The context line's `Spent today` uses the host's local day
  (`strftime(..., 'localtime')`), while the bot allowance uses the owner's
  configured day. On a server whose timezone differs from the owner's, the two can
  disagree by one day's boundary. Not changed here.
- `agent_spent_today` sums the agent's subtree plus, for an agent bound to a bot,
  the bot's own usage rows. A root therefore sees its whole team's spend, which is
  what its allowance is, but the label reads `Spent today` rather than `Tree spend`.

## Recommendation

`closed`. Every acceptance item has an executable test, the gate set is green on the
merged tree, and the migration was rehearsed on a copy of real data with no row
rewritten. The live observation window remains unrun and is stated rather than
waived.
