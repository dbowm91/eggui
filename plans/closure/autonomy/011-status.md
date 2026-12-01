# A011 — closure record

Status: **closed**, with the real VM boot run on 2026-12-01 and its latencies recorded
below, and the live database migrated from schema 56 to 60 the same day.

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
  `insert_coding_workspace_row` (`crates/eggui-store/src/lib.rs:594`) and stores it
  `stopped`; `share` copies the parent `workspace_id`; `none` stores null. A
  delegation that names no mode now defaults to `own`. The descriptor is
  `#[serde(skip)]`, so a model cannot inject a workspace through tool input.
- `rebind_agent_workspace` (`crates/eggui-store/src/agents.rs:1886`) serves the parent
  override: it validates the mode, reuses a live own workspace instead of inserting a
  duplicate, and releases the previous own workspace when the mode moves away from
  `own`.
- Dispatch runs through `resolve_workspace_tools_workspace`
  (`crates/eggui-server/src/main.rs:201`). It withholds a workspace on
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
| 3 | `none` creates no row and makes the workspace tools report unavailable without failing the run. | Same test asserts no row and a null binding; `resolve_workspace_tools_workspace` returns `(None, None)` for `mode == "none"`, which is the existing `workspace_present == false` path. | Pass at the resolver and row level; the unavailable branch is not re-exercised in the live run below, which uses `own`. |
| 4 | A parent override moves a child between the three modes and never leaves two live rows. | `workspace_override_rebinds_own_share_none_without_duplicate_rows`, plus `moving_agents_preserves_own_bindings_and_reinherits_share_bindings`. | Pass |
| 5 | Dispatch resolves the agent workspace before the conversation workspace and still serves an ordinary chat. | `workspace_resolution_prefers_agent_binding_and_preserves_chat_fallback` (`crates/eggui-server/src/main.rs`). | Pass |
| 6 | A child that never uses a workspace tool boots no VM. | The delegation test asserts the row is `stopped`; the live qualification run below asserts `running_count() == 0` immediately after delegating and only then runs the first exec, which is the boot. | Pass, including the live run. |
| 7 | Archiving the agent releases the workspace through the existing retention path. | `expired_own_workspace_cleanup_is_retryable_after_conversation_removal` and the `workspace_mode='own'` branch of the existing expiry query (`crates/eggui-store/src/agents.rs:1572`); no new deletion path was added. | Pass |
| 8 | The full gate set is green, migration 59 leaves every historical row at `share`, and one real VM boot succeeded. | Gates below; migration rehearsal below; live run below (`live_delegated_child_execs_in_its_own_tree`). | Pass |

## Gates

Run by the parent on the tree at `e85c5ca`. That tree differs from this plan's merge
`dbba8ab` only by `c2912d2`, `d2ee0a0` and M022's agent-detail refusal tail, all of
which are described under the deviations; the store and server counts are unchanged
between `d2ee0a0` and `e85c5ca`, and the web count differs by the one refusal test
that tail adds. Baseline before the plan was store 323, server 979 passed with 5
ignored, and web 1,060 across 105 files; `cargo test -p eggui-core` was red at 22
passed and 1 failed until `c2912d2`, so its 23 is a repair rather than a pass this
plan inherited.

The server row was then re-run on the tree that adds this plan's own ignored live
test (`live_delegated_child_execs_in_its_own_tree`), which is why it now reports six
ignored rather than five. The extra test is
the live qualification below; it is `#[ignore]`d because it needs the installed
runtime and boots a real VM, so the ordinary gate skips it and the row below records
its separate run.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean, 0 files would change. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Clean. |
| `cargo test -p eggui-store --lib -- --test-threads=1` | 327 passed, 0 failed (baseline 323; this plan adds four). |
| `cargo test -p eggui-core --lib -- --test-threads=1` | 23 passed, 0 failed. |
| `cargo test -p eggui-server -- --test-threads=1` | 980 passed, 6 ignored, 0 failed, 269.48 s (baseline 979 passed / 5 ignored, plus this plan's ignored live test). |
| `npm --prefix web run test` (Node 22) | 105 files, 1,061 tests passed (baseline 1,060). |
| `npm --prefix web run check` | 0 errors, 0 warnings. |

`cargo test -p eggui-core` is not in the plan's section 12 command list and is listed
here because it is the only gate that compares the frozen client schema against the
Rust wire types. It was red on this line before `c2912d2` — see the deviations.

Node 22 is required for the web suite on this machine: `jsdom@30` pulls `undici@8`,
which fails to load under the default Node 20 with `Cannot read properties of undefined
(reading 'bind')`. Pre-existing environment fault, not a change from this plan.

## Live VM boot and exec latencies

Section 12 asks for one live delegation that reaches `workspace_exec` in its own tree
with the boot and exec latencies recorded. That is now
`coding::tools_tests::live_delegated_child_execs_in_its_own_tree`
(`crates/eggui-server/src/coding/tools_tests.rs`), marked `#[ignore]` because it needs
the installed runtime and boots a real VM:

```sh
EGGUI_LIVE_RUNTIME_DIR=$HOME/.local/share/eggui/coding/runtime \
  cargo test -p eggui-server --bin eggui \
  coding::tools_tests::live_delegated_child_execs_in_its_own_tree \
  -- --ignored --nocapture --test-threads=1
```

The test points `RuntimeManager::for_tests` at the installed runtime,
`Store::delegate_agent`s an `own` child with the same `prepare_agent_workspace`
descriptor `handle_delegate_agent` builds, then execs through the supervisor's
one-shot `run_command_once` — the call `workspace_exec` makes.

What it asserts:

- The child row reads `workspace_mode = own` and binds the allocated id, the allocated
  row is `stopped`, its `conversation_id` is the child conversation, and
  `running_count() == 0` immediately after the delegation — acceptance item 6, a
  delegation with `own` boots nothing.
- The first exec runs `printf a011-live > /workspace/a011-live.txt` in the guest and
  reads it back, exiting 0.
- The second exec reads the same file back **and** `uname -a`, and the recorded line
  must contain `Linux`, which is what separates a guest run from a host fallback.
  The kernel observed was
  `Linux eggui 6.18.56 #1 SMP Fri Oct 16 18:39:36 UTC 2026 aarch64 GNU/Linux`.
- `running_count() == 0` again after the exec, so the one-shot helper does not outlive
  the call.
- The guest write is present at
  `<data-dir>/coding/workspaces/<child-workspace-id>/root/a011-live.txt` on the host,
  read through `WorkspaceLayout`, proving the write landed in the child's own tree and
  not the shared root tree.

Latencies, three runs of the same test on this machine (Apple silicon,
Node 22 guest image `docker.io/library/node:22-bookworm-slim`):

| Run | First exec incl. boot | Second exec incl. boot |
|---|---|---|
| 1 | 505 ms | 533 ms |
| 2 | 613 ms | 436 ms |
| 3 | 444 ms | 545 ms |

Both columns are around half a second, and that is the point rather than an artefact:
`run_command_once` calls `runtime.run(spec)` for every call and stops the VM before it
returns (`crates/eggui-server/src/coding/supervisor.rs:1841`, in `execute_exec`), so a one-shot exec never
inherits a warm helper — each one pays a full boot. The two columns are labelled first
and second rather than cold and warm for that reason. A warm path only exists for a
persistent helper started with `start`, which is mutually exclusive with
`run_command_once` on the same workspace by design (`supervisor.rs:1718` returns
`Busy`), and that is the reason this run drives the one-shot path: it is the path
`workspace_exec` takes.

## Migration rehearsal on real data

A copy of the live database was taken to `/tmp/a011-rehearsal/eggui.sqlite3`; the live
file was not opened for writing during the rehearsal and still reported
`user_version = 56` with its 10 agents at that point. It was migrated separately
afterwards — see the end of this section. Before: schema 56, 10 agents, all 10 bound to the single
shared workspace id `181ce5df-b250-4137-854a-5cdb937bcb5f`. Migrations 0057-0060 were
applied in order. After: `user_version = 60`, `PRAGMA integrity_check` = `ok`, all 10
agents at `workspace_mode = share`, 10 still bound, and the per-agent
`id:workspace_id` listing is byte-identical to the before state. Migration 59 therefore
rewrites no row and rebinds no agent, which is what section 10 claims.

**The real database was then migrated, with owner authorization, on 2026-12-01.** The
live file had stayed at 56 while the closed code expected 60, and a stale server built
before this plan held it open, so the sequence was: build the current binary, take an
archive with `eggui backup` (the online-backup API, consistent while the server is
running), record the pre-state, stop the server, and start the rebuilt one — whose
`Store::open` runs `initialize` (`crates/eggui-store/src/lib.rs:14050`) before it binds.

The result matched the rehearsal exactly. `user_version` 60, `PRAGMA integrity_check`
`ok`, and 10 agents, 1 bot, 379 messages and 19 coding workspaces all still present;
all 10 agents at `workspace_mode = share`; the `id:workspace_id` listing byte-identical
to the pre-migration file. The four migrations added exactly what they declare —
`budget_percent` on `agents` and `task_items` and the `agent_delegation_events` table
with its index (0057), `agents.tools_mode` (0058), `agents.workspace_mode` (0059) and
three `bots.wake_*` columns (0060) — and `/api/v1/agents` now serves
`workspace_mode: "share"`, `tools: []`, `tools_mode: "restricted"` and
`budget_percent: null` for the root agent. The pre-migration archive is at
`/tmp/eggui-migrate/pre-migration-20261201-0515.tar.gz`.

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

- **What the live run does not cover is a model-driven child turn.** The run above
  proves the tool path against a real guest, but the child in it never decides on its
  own to call `workspace_exec` — the test calls the same supervisor entry point
  directly. Whether a model picks the tool, and whether its arguments survive
  validation, is covered by the tool-catalogue tests rather than by this run. The run
  also used a throwaway data directory with the installed runtime, so that run did not
touch the live database and no owner-visible state changed; migrating the real database
was a separate, authorized action recorded under the migration section.
- A root agent reads `workspace_mode = share`, which is accurate (a root owns no
  separate tree) but reads oddly in the detail block next to the workspace title. Not
  changed here.
- `workspace_mode` is not editable for a root through the web surface, only through
  `manage_agent`; the plan asks for a parent override over children, which is what
  exists.

## Recommendation

`closed`. All eight acceptance items carry evidence and none is waived, but two of them
rest on a shorter proof than the others and it is worth saying so rather than calling
the set uniformly proven. Item 3's "unavailable without failing the run" half is argued
from the resolver returning no workspace — the pre-existing
`workspace_present == false` path — and not from a live `none` run. Item 6's live half
was proven by driving the supervisor's tool entry point directly, not by a model-driven
child turn that chooses the tool. Both limits are stated in the matrix and in the
measured limits above.

What is unambiguous: migration 59 was rehearsed on a copy of real data with every
binding preserved, the gate set is green on the merged tree, and a delegated child's own
workspace booted a real `aarch64` Linux guest and ran a command inside it with a
host-visible write.


