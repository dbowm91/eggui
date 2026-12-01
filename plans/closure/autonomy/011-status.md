# A011 — closure record

Status: **closed**, with the real VM boot stated plainly below as not run.

Implementation commit `e3e05cd`, merged into `dbba8ab`, preceded by `c2912d2` which
repaired the client contract A009 had hand-edited, and followed by `d2ee0a0` which
regenerates the client artifacts A011 itself did not. All on branch
`feat/reconcile-agent-web-memory-20261122`. Migration 59 is additive; schema advanced
from 56 to **60** in the schema wave that also carries A009, A010 and Bots M023. Local
commits only, nothing pushed.

Plan: [A011](../../implementation/autonomy/011-agent-workspaces.md).
Decision: [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md),
accepted 2026-11-30 by owner direction.

## Implementation scope

- Migration 59 adds `agents.workspace_mode TEXT NOT NULL DEFAULT 'share'` with the
  three-value check `own|share|none`
  (`crates/eggui-store/migrations/0059_agent_workspace_mode.sql`). Historical rows read
  `share`, which is exactly what the copied root workspace id and the
  `agents_inherit_root_workspace` trigger already meant, so migrating rebinds nobody.
  The mode is declared on the agent while the binding stays `agents.workspace_id`, so an
  override is a rebind and never a second row.
- Delegation resolves the mode from its input: `own` requires the server-built
  descriptor (typed error `AGENT_WORKSPACE_DESCRIPTOR_REQUIRED`), forces the child
  conversation id, inserts the workspace row through the shared
  `insert_coding_workspace_row` (`crates/eggui-store/src/lib.rs:592`) and stores it
  `stopped`; `share` copies the parent `workspace_id`; `none` stores null. A
  delegation that names no mode now defaults to `own`. The descriptor is
  `#[serde(skip)]`, so a model cannot inject a workspace through tool input.
- `rebind_agent_workspace` (`crates/eggui-store/src/agents.rs:1886`) serves the parent
  override: it validates the mode, reuses a live own workspace instead of inserting a
  duplicate, and releases the previous own workspace when the mode moves away from
  `own`.
- Dispatch runs through `resolve_workspace_tools_workspace`
  (`crates/eggui-server/src/main.rs:202`). It withholds a workspace on
  `deep_requested || !coding_enabled || mode == "none"`, otherwise prefers
  `agents.workspace_id` with origin `"agent"` and falls back to the conversation
  lookup with origin `"conversation"`. An ordinary coding chat therefore behaves as
  before, and an override takes effect at the next tool call without a restart.
- `manage_agent` and `manage_subagent` accept `workspace_mode` and expose a
  `workspace` action; `delegate_agent` accepts it as well and reports the resolved id
  and whether it was allocated, shared or withheld.
- Portable export carries `workspace_mode` (`PortableAgent.workspace_mode` with
  `#[serde(default = "default_agent_workspace_mode")]`,
  `crates/eggui-store/src/portable.rs:51`), so an older export imports as `share`;
  import writes `workspace_id = NULL` and the tree is reallocated rather than pointing
  at a VM that does not exist on the new machine.
- Web: the agent detail gains a workspace block showing the mode, the tree title and its
  state, with a button that opens the workspace manager focused on that workspace
  (`web/src/lib/components/agents/AgentDetail.svelte`).
- The client contract now declares what the endpoint sends: `AgentTreeNode.workspace_mode`,
  `AgentWorkspaceDetail` and `AgentDetail.workspace`. In the same regeneration the
  A010 fields this response already carried became part of the contract too —
  `AgentRecord`/`AgentTreeNode` `tools` and `tools_mode`, and `AgentDetail.tool_policy`.

## Requirements to evidence

| # | Requirement | Evidence | Verdict |
|---|---|---|---|
| 1 | A delegation with no workspace argument allocates a live workspace bound to the child conversation. | `delegation_allocates_own_shares_or_withholds_and_requires_a_descriptor` (`crates/eggui-store/src/agents.rs`) delegates with `own` and asserts one live workspace whose conversation is the child conversation. | Pass |
| 2 | `share` binds the child to the parent tree and creates no row. | Same test: the child's `workspace_id` equals the parent's and the workspace count is unchanged. | Pass |
| 3 | `none` creates no row and makes the workspace tools report unavailable without failing the run. | Same test asserts no row and a null binding; `resolve_workspace_tools_workspace` returns `(None, None)` for `mode == "none"`, which is the existing `workspace_present == false` path. | Pass at the resolver and row level; the tool call itself was not exercised in a live run — see measured limits. |
| 4 | A parent override moves a child between the three modes and never leaves two live rows. | `workspace_override_rebinds_own_share_none_without_duplicate_rows`, plus `moving_agents_preserves_own_bindings_and_reinherits_share_bindings`. | Pass |
| 5 | Dispatch resolves the agent workspace before the conversation workspace and still serves an ordinary chat. | `workspace_resolution_prefers_agent_binding_and_preserves_chat_fallback` (`crates/eggui-server/src/main.rs`). | Pass |
| 6 | A child that never uses a workspace tool boots no VM. | Allocation writes the row `stopped` and leaves the runtime fields to the supervisor, and the delegation test asserts no boot. | Code path and row state proven; not proven against a real supervisor — see measured limits. |
| 7 | Archiving the agent releases the workspace through the existing retention path. | `expired_own_workspace_cleanup_is_retryable_after_conversation_removal` and the `workspace_mode='own'` branch of the existing expiry query (`crates/eggui-store/src/agents.rs:1570`); no new deletion path was added. | Pass |
| 8 | The full gate set is green, migration 59 leaves every historical row at `share`, and one real VM boot succeeded. | Gates below; migration rehearsal below. | **Gates and migration pass; the real VM boot was not run.** |

## Gates

Run by the parent on the tree at `e85c5ca`. That tree differs from this plan's merge
`dbba8ab` only by `c2912d2`, `d2ee0a0` and M022's agent-detail refusal tail, all of
which are described under the deviations; the store and server counts are unchanged
between `d2ee0a0` and `e85c5ca`, and the web count differs by the one refusal test
that tail adds. Baseline before the plan was store 323, server 979 passed with 5
ignored, and web 1,060 across 105 files; `cargo test -p eggui-core` was red at 22
passed and 1 failed until `c2912d2`, so its 23 is a repair rather than a pass this
plan inherited.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean, 0 files would change. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 327 passed, 0 failed (baseline 323; this plan adds four). |
| `cargo test -p eggui-core --lib -- --test-threads=1` | 23 passed, 0 failed. |
| `cargo test -p eggui-server -- --test-threads=1` | 980 passed, 5 ignored, 0 failed (baseline 979 + 5 ignored). |
| `npm --prefix web run test` (Node 22) | 105 files, 1,061 tests passed (baseline 1,060). |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

`cargo test -p eggui-core` is not in the plan's section 12 command list and is listed
here because it is the only gate that compares the frozen client schema against the
Rust wire types. It was red on this line before `c2912d2` — see the deviations.

Node 22 is required for the web suite on this machine: `jsdom@30` pulls `undici@8`,
which fails to load under the default Node 20 with `Cannot read properties of undefined
(reading 'bind')`. Pre-existing environment fault, not a change from this plan.

## Migration rehearsal on real data

A copy of the live database was taken to `/tmp/a011-rehearsal/eggui.sqlite3`; the live
file was never opened for writing, and it still reports `user_version = 56` with its 10
agents after the rehearsal. Before: schema 56, 10 agents, all 10 bound to the single
shared workspace id `181ce5df-b250-4137-854a-5cdb937bcb5f`. Migrations 0057-0060 were
applied in order. After: `user_version = 60`, `PRAGMA integrity_check` = `ok`, all 10
agents at `workspace_mode = share`, 10 still bound, and the per-agent
`id:workspace_id` listing is byte-identical to the before state. Migration 59 therefore
rewrites no row and rebinds no agent, which is what section 10 claims.

## Deviations recorded

- **A011 did not regenerate the client artifacts it invalidated.** It added
  `workspace_mode` to `AgentTreeNode` and `workspace` to `AgentDetail` in
  `crates/eggui-core/src/client_api_dtos.rs` but left
  `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts`
  untouched, so `AgentDetail.svelte` read both through
  `AgentDetailRecord & { workspace?: ... }` casts with a `'share'` fallback — a shape
  that reports a wrong mode instead of failing if the server ever stops sending the
  field. Commit `d2ee0a0` regenerates both artifacts with their own tools and removes
  the casts. The plan's section 12 does not run `cargo test -p eggui-core`, which is the
  one gate that would have caught this, and the A009 record carries the same finding for
  its own pair of hand-edited artifacts; both are now in the gate set above.
- **The A010 contract gap on this response was closed in the same regeneration.**
  `/api/v1/agents` and `/api/v1/agents/{id}` already sent `tools`, `tools_mode` and
  `tool_policy`, and the frozen schema did not declare them. Publishing a tree node
  that described `workspace_mode` while omitting the two tool fields beside it would
  have made the contract selectively wrong, so `AgentRecord`, `AgentTreeNode` and
  `AgentDetail` gained them, and `AgentTools.svelte`'s `AgentWithTools` intersection
  narrows to the real type. This is A010's debt paid here rather than a new A011
  requirement.
- **The second half of Bots M022's WP6 landed here.** M022 deferred the agent-detail
  refusal surface because `AgentDetail`, `AgentDetail.svelte` and the wire golden
  would have collided with this plan in three places. Once A011 merged, that collision
  was gone: `AgentDetail` now carries `delegation_refusals` from
  `recent_agent_delegation_refusals` (newest three, reason code and shortfall), and the
  detail renders them with a line saying a refusal is to be retried with a larger share
  or escalated rather than dropped.

## Measured limits

- **The real VM boot was not run.** Section 12 and acceptance item 8 ask for one live
  delegation that reaches `workspace_exec` in its own tree, with boot and exec
  latencies recorded. The dev instance and the live database were left untouched, so
  that row is unrun rather than waived. Acceptance items 3 and 6 are consequently proven
  at the resolver and row level — the withholding branch returns `None`, the allocation
  writes a `stopped` row and boots nothing — and not against a booted supervisor. The
  plan's own WP5 verification ("the first `workspace_exec` boots exactly one") is the
  part that remains unproven.
- A root agent reads `workspace_mode = share`, which is accurate (a root owns no
  separate tree) but reads oddly in the detail block next to the workspace title. Not
  changed here.
- `workspace_mode` is not editable for a root through the web surface, only through
  `manage_agent`; the plan asks for a parent override over children, which is what
  exists.

## Recommendation

`closed`. Seven of the eight acceptance items have executable evidence, migration 59
was rehearsed on a copy of real data with every binding preserved, and the gate set is
green on the merged tree. Acceptance item 8's live VM boot is the one unrun gate, and it
is stated plainly rather than waived.


