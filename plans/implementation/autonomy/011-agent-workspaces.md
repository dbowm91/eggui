# A011 — Agent workspaces: per-agent allocation with parent override

Status: **blocked on A009 and A010** (2026-11-30). SQL migration 59, additive.
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md) is
**accepted** on 2026-11-30 by owner direction; this plan is the third in the chain
because it needs the inherited tool set from
[A010](010-tool-access-and-capability-escalation.md) to be usable at all.
Primary class: autonomy, coding.
Owner surface: Autonomy (agent tree), Coding (workspaces and their lifecycle).
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[coding roadmap](../../subsystems/coding-roadmap.md),
[A003](003-delegation-and-subagents.md),
[Coding M002](../coding/002-local-vm-workspaces.md),
[Coding M009](../coding/009-workspace-file-and-shell-tools.md),
[ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md),
[ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md),
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md),
[ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md).

## 1. Repository baseline

- HEAD 84c945d, schema 56, clean tree.
- The workspace tools decide availability from the **run conversation**, not from
  the agent: `live_coding_workspace_for_conversation` fills
  `workspace_tools_workspace` (`crates/eggui-server/src/main.rs:15139-15153`) and
  `workspace_present` is that lookup being `Some`.
- `WorkspaceToolState` (defined at `crates/eggui-server/src/main.rs:194`,
  constructed at `:15386-15390`) carries that same workspace, and only that one,
  into the tool implementations.
- `agents.workspace_id` exists and is written, and dispatch never reads it.
- Delegation copies the **root** workspace id into the child
  (`crates/eggui-store/src/agents.rs:805`), and the trigger
  `agents_inherit_root_workspace`
  (`crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:120-135`)
  then re-points every descendant at whatever workspace is created for the root
  conversation. The two mechanisms agree only because both mean one shared tree.
- `coding_workspaces` is keyed by conversation through a partial unique index
  (`coding_workspaces_conversation`, live rows only) and restricts `kind` to
  `coding` or `check`. A child conversation can therefore hold exactly one live
  workspace without a schema change to that table.
- `build_software` is the only allocator today: a child that never calls it has no
  workspace and its `workspace_*` tools report unavailable.
- Ephemeral agents and their conversation resources are retained for seven days
  (`crates/eggui-store/src/agents.rs:1094`), which is also the lifetime that
  applies to a workspace a child created.
- Live evidence from the 2026-11-30 review: delegated children had no workspace of
  their own, so any build work fell back to the root agent, and the token spend
  followed it there.

## 2. Objective

Give every delegated agent its own working tree by default, allocated by the
harness at delegation rather than by a model tool call, with the parent able to
share its tree or withhold one entirely. A child then has somewhere to work that
is not the parent tree and not another child tree.

## 3. Readiness and dependencies

- **Hard:** A009 and A010 closed. ADR-0036 acceptance was met on 2026-11-30.
- **Interface:** `coding_workspaces` rows and their live unique index, the
  supervisor that creates and stops a workspace, `WorkspaceToolState`, the
  dispatch availability lookup, the delegation transaction and the agent
  management inputs.
- **Soft:** [Bots M022](../bots/022-orchestrator-steering.md) names the workspace in
  the Team section so a bot can see which child owns which tree.
- **Operational:** a real VM boot for one allocated child workspace, because the
  allocation path must be exercised against the supervisor and not only against a
  fixture.

## 4. Inspected current-state evidence

- The dispatch lookup is a single store call, so inserting an agent-first branch
  above it changes one function and no tool implementation.
- `agents.workspace_id` is already selected into the agent row and already
  cascades on delete (`ON DELETE SET NULL`), so a binding is storable today; what
  is missing is a mode and a reader.
- The partial unique index means a second live workspace for one conversation is
  rejected by the database, which is the correct failure for a double allocation.
- Allocation must happen inside the delegation transaction or immediately after
  it. Inside the transaction is impossible today because the supervisor creates
  the VM asynchronously; the plan therefore allocates the row and lets the
  supervisor fill the runtime fields, which is how `build_software` already works.
- The trigger fires on any workspace insert with a conversation id and rewrites
  descendants of that conversation. It is harmless for a child-conversation
  insert only if the child has no descendants yet, which is true at delegation
  time; it must not be relied on later.
- Workspace disk and memory are bounded per workspace by the existing supervisor,
  so per-agent allocation multiplies a bounded cost rather than an unbounded one.

## 5. Invariants

- A delegated agent has at most one live workspace, enforced by the existing
  partial unique index.
- A child workspace is never the root workspace unless the parent chose `share`.
- A parent may always override a child mode: `own`, `share` or `none`. An override
  is a rebinding of `agents.workspace_id` and of the conversation binding, never a
  copy of an id into a second row.
- Dispatch resolves the agent declared workspace first and the conversation
  workspace second, so an override takes effect without a restart.
- Withholding a workspace (`none`) makes the workspace tools report unavailable
  instead of failing a run.
- Deleting or archiving an agent releases its workspace through the existing
  retention path; no new deletion path is added.
- The VM helper, network mode and runtime version are unchanged; this plan does
  not alter the sandbox boundary.

## 6. Non-goals

- No shared multi-agent workspace with locking.
- No new workspace backend, no new runtime, no network policy change.
- No automatic git repository initialisation for a child tree.
- No cross-agent file sharing beyond `share`.
- No change to how an owner-created coding chat allocates its workspace.

## 7. Expected changes

**Storage.** Migration 59 adds `agents.workspace_mode TEXT NOT NULL DEFAULT
'share' CHECK(workspace_mode IN ('own','share','none'))`. Historical rows keep
today meaning (one shared root tree); new delegations write `own`.

**Store.** Delegation gains a workspace branch: `own` inserts a
`coding_workspaces` row bound to the child conversation and stores its id,
`share` stores the parent id, `none` stores null. A rebind function serves the
parent override.

**Server.** Dispatch prefers `agents.workspace_id` over the conversation lookup
and falls back to the conversation so an ordinary chat is unaffected.
`WorkspaceToolState` carries the resolved id and its origin.

**Protocol.** `delegate_agent`, `manage_agent` and `manage_subagent` accept
`workspace_mode`; the result reports the resolved id and whether it was
allocated, shared or withheld.

**Web.** The agent detail gains a workspace block, which it does not have today:
  the mode, the tree title and its state, linking to the workspace manager
  (`web/src/lib/components/workspaces/WorkspaceManagerDialog.svelte`).

## 8. Work packages

**WP1 — Schema 59 and the mode.** Add the column with the `share` default, extend
the row mapper and the accessor. *Verifiable when:* a migration test shows every
pre-existing agent at `share` with its current workspace id untouched.

**WP2 — Allocation at delegation.** Insert the workspace row for `own` inside the
delegation transaction, leave the runtime fields for the supervisor, and store the
id. *Verifiable when:* a store test delegates with `own` and finds one live
workspace whose conversation is the child conversation, and zero for `none`.

**WP3 — Dispatch preference.** Resolve the agent workspace before the conversation
workspace and report the origin. *Verifiable when:* a dispatch test with both
present picks the agent one, and a test with only the conversation one still
works.

**WP4 — Parent override.** Accept `workspace_mode` on both management inputs and
rebind without creating a duplicate live row. *Verifiable when:* an override test
moves a child from `own` to `share` to `none` and asserts one live row each time.

**WP5 — Supervisor handshake.** Ensure an allocated-but-never-used workspace is
created lazily by the supervisor on first tool use rather than at delegation, so a
child that only researches does not boot a VM. *Verifiable when:* a delegation
with `own` boots nothing, and the first `workspace_exec` boots exactly one.

**WP6 — Release on archive.** Route an archived or deleted agent workspace through
the existing retention and deletion path. *Verifiable when:* an archive test shows
the workspace retained for the ephemeral window and then released.

**WP7 — Web and export.** Render mode, title and state in the agent detail; carry
`workspace_mode` in the portable export agent section without carrying the VM
itself. *Verifiable when:* a web test renders the three facts and an import leaves
the agent with `own` and no workspace id, to be reallocated.

## 9. Crash, cancel, error and concurrency semantics

- A crash after the workspace row commits but before the supervisor sees it leaves
  a `stopped` workspace; the first tool use boots it, so the state is recoverable.
- Two delegations with `own` for the same child conversation cannot both win: the
  partial unique index rejects the second, and the handler reports it rather than
  silently sharing.
- A cancel during allocation leaves the row for the retention sweep, which is the
  same outcome as a cancelled `build_software`.
- A supervisor failure stores `state = error` and `last_error`, and the workspace
  tools report `workspace_unavailable`; the agent run is not failed by it.
- An override racing an in-flight run takes effect at the next tool call, because
  dispatch resolves per call.
- `none` never hides the agent conversation itself, only the workspace tools.

## 10. Migration and compatibility

- Migration 59 is additive with a non-null default and rewrites no row.
- Historical agents keep `share`, which is what the trigger and the copied id
  already produced; their behaviour is unchanged after upgrade.
- An older export imports as `share`; a newer export carries the mode and an older
  importer ignores it.
- A downgrade ignores the column; the previous binary still resolves workspaces
  from the conversation, which was its only rule.
- No `coding_workspaces` schema change, so existing workspaces and their files are
  untouched.

## 11. Tests

*Focused.* Allocation for `own`, `share` and `none`; the unique-index conflict;
dispatch preference and fallback; the override chain; lazy boot on first use;
release on archive; the migration default.

*Broad.* The whole coding workspace suite, the workspace tool suite, the agent
delegation suite, the supervisor tests, and one real VM boot proving a child
workspace is usable.

## 12. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-server coding:: -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Plus one live delegation that reaches `workspace_exec` in its own tree, with the
boot and exec latencies recorded in the closure evidence.

## 13. Docs

The coding architecture page gains the per-agent allocation rule and the
resolution order; the autonomy roadmap gains the milestone row; the registry row
is updated; the workspace card documentation states that a child tree is a normal
workspace with the same retention.

## 14. Acceptance

1. A delegation with no workspace argument allocates a live workspace bound to the
   child conversation.
2. `share` binds the child to the parent tree and creates no row.
3. `none` creates no row and makes the workspace tools report unavailable without
   failing the run.
4. A parent override moves a child between the three modes and never leaves two
   live rows.
5. Dispatch resolves the agent workspace before the conversation workspace and
   still serves an ordinary chat.
6. A child that never uses a workspace tool boots no VM.
7. Archiving the agent releases the workspace through the existing retention path.
8. The full gate set is green, migration 59 leaves every historical row at
   `share`, and one real VM boot succeeded.

## 15. Stop conditions

- A009 or A010 is not closed, or ADR-0036 is amended in a way that contradicts a
  work package here.
- Allocation cannot be expressed without a second workspace table or a second
  cleanup path.
- Per-agent workspaces would exceed a host disk or memory bound in the rehearsal.
- Dispatch preference would change behaviour for an ordinary coding chat.
- Any work package would alter the VM sandbox, the network mode or the runtime
  version.

## 16. Closure evidence and handoff

The closure record gives the implementation commits, a requirements-to-evidence
matrix for the eight items, the allocation and override transcripts, the unique
index conflict result, the real VM boot and exec latencies, the migration result
on a database copy, and the workspace counts before and after an archive. Handoff:
with A009, A010 and A011 closed, the autonomy line has a delegation contract that
Bots M022 and M023 can rely on.