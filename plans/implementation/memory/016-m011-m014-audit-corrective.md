# Memory M016 — M011–M014 audit corrective pass

Status: **closed** (corrective evidence recorded 2026-12-18).
Corrective pass for [M011](011-memory-awareness-map-and-drilldown.md),
[M012](012-retrieval-scale-and-ranking-hardening.md),
[M013](013-unified-agent-memory-retrieval.md) and
[M014](014-memory-lifecycle-cold-tier-and-health.md). The originals remain
closed as delivered; this plan fixes defects found by the 2026-12-18 review.
Closure record: [016-status](../../closure/memory/016-status.md).

Repository baseline: commit `8fd8325` with the uncommitted M011–M015 and
Agents 003/004 working tree. Schema version at audit open `SCHEMA_VERSION = 52`;
`MEMORY_RETRIEVAL_VERSION = 4`; `memory_retrieval_v5` remains default-off.
Migration 0047–0052 are present. M016 adds the additive covering-index
migration `0053_memory_awareness_upper_index.sql` and bumps
`SCHEMA_VERSION` to 53; it changes no source content or export format.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md). Applicable
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
and [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: correctness and bounded-performance corrective with no scope,
ranking or retrieval-version change.

## 1. Objective

Make the delivered M011–M014 behavior match its stated contracts:

- awareness in-context counts include inherited global items, and agent runs
  advance their awareness cursor in the same transaction as their snapshot;
- awareness snapshots do not materialize every row in a scope, dirty scopes
  are reconciled in production, and the bot block does not reserve awareness
  bytes for a map it does not render;
- unified search/open use consistent ids and effective scopes, and the root
  bot's `project_summary_version` comes from the project summary node;
- cold eligibility, warming, cold labels and health scope are complete and
  consistent across facts, episodes and summary nodes;
- the v5 derived index can be rebuilt, and M011/M012 closure records carry
  evidence from the final tree rather than an earlier failing server run.

This is a corrective pass only. It does not change v4 ranking, weights,
candidate caps, the awareness byte budgets, `MEMORY_RETRIEVAL_VERSION`, the
v5 default, export format 10 or M004 authorization.

## 2. Readiness and dependencies

HARD: none open. M011–M014 are delivered; this plan may edit their files.
INTERFACE: M011 awareness tables and `MemoryAwareness`; M012 `memory_fts_v5`
and accounting; M013 unified index and agent context; M014 cold columns,
health API and `MemoryManager.svelte`; Agents 003/004 call the same memory
policy and must keep its scope isolation.
SOFT: [Memory M017](017-m015-evaluation-integrity-corrective.md) corrects the
M015 harness; its final Months/latency run must use the corrected product.

## 3. Inspected evidence and why the original tests missed it

- **Inherited-global count.** `memory_id_visible` sets `allowed_global` only
  for a chat with no folder (`crates/eggui-store/src/agent_memory.rs:857`).
  A project chat with `inherit_global` can inject a global fact, but the
  visibility check counts it as hidden. The M011 tests covered a global chat
  and a project-only chat, not the project-plus-inherited-global split.
- **Unbounded awareness scan.** `awareness_scope_rows` materializes every
  matching fact/episode/summary row
  (`crates/eggui-store/src/agent_memory.rs:798`); `awareness_upper_bound`
  loads all rows, and `count_changes_since` loads them again
  (`agent_memory.rs:910,930,957`). The final M015 50k awareness snapshot
  measured p95 44.071 ms against the 15 ms reference target
  (`plans/closure/memory/015-gate-dossier.md`).
- **No production reconciliation.** `reconcile_memory_awareness_scope`
  (`agent_memory.rs:1169`) is called only by eval and store tests. Writes
  set `facets_dirty=1`, so production scopes remain stale and topic facets
  remain empty after the migration backfill.
- **Agent cursor never advances.** `agent_memory_context` computes awareness
  with `owner=None` (`crates/eggui-store/src/agent_memory.rs:1835`); the
  only cursor-advance call sites are chat `prepare` (`memory.rs:640`) and
  bot wakes (`bots/wakes.rs:703`). A persistent agent's awareness block
  therefore has no change line and never persists its snapshot cursor.
- **Bot reserve leak.** `bots/context.rs:869-877` passes
  `summary_reserve + awareness_reserve` to `render_memory` before the map is
  computed; when `render_memory_awareness_map` returns `None` at
  `bots/context.rs:947-953`, the ordinary items are not re-rendered without
  the reserve. The chat path does re-render (`memory.rs:544-575`).
- **v5 rebuild gap.** `rebuild_memory_index` calls only
  `rebuild_memory_fts` (`crates/eggui-store/src/lib.rs:4794`); no v5
  rebuild helper exists, so `POST /api/v1/memories/rebuild` cannot heal
  `memory_fts_v5` drift.
- **Double-prefixed agent ids.** `agent_memory_context` already returns
  `mem:<id>`, `episode:<id>` and `summary:<id>`
  (`crates/eggui-store/src/agent_memory.rs:1785,1800`), but
  `render_agent_memory_context_block` formats `[mem:{item.id}]`
  (`crates/eggui-server/src/agents.rs:2079-2084`). Facts render as
  `[mem:mem:<id>]`; `memory_open` splits on the first colon
  (`agent_memory.rs:1529-1532`) and looks up raw id `mem:<id>`, so the
  injected id cannot be opened. The test asserts only `contains("[mem:")`
  (`agents.rs:5125`).
- **Project summary version.** `bots/context.rs:916` overwrites
  `project_summary_version` for every `node.level > 1` and otherwise
  accepts the first level-1 node. Because summary nodes arrive newest-first
  (`bots/context.rs:840-857`), the value is not tied to the current project
  summary and can be a level-1 version.
- **Bot search/open mismatch.** `memory_unified_search` admits global facts
  when `policy.inherit_global` is set (`agent_memory.rs:1437`), while
  `memory_unified_open` restricts Agent/Bot fact opens to
  `scope='project'` (`agent_memory.rs:1543-1547`). Search can return an id
  that open refuses as `not_found`.
- **Project summaries never cold.** `mark_cold_candidates` selects summary
  nodes only with `scope='global' AND level=1`
  (`crates/eggui-store/src/lib.rs:3828,3849`), while production writers
  insert summary nodes with `scope='project'`
  (`agent_memory.rs:385-400`, `lib.rs:8395-8420`). Level-1 project
  summary nodes are therefore ineligible, contradicting M014 §5.2. The
  lifecycle test encodes the deviation at `tests/memory_lifecycle.rs:414`.
- **No warm path for cold episodes/summaries.** Citation warming updates only
  `memories` (`crates/eggui-store/src/lib.rs:14380`); owner warm/restore
  updates only facts (`lib.rs:4107`); cold exact-match injection accepts
  only facts (`crates/eggui-server/src/memory.rs:591-595`). M014 selects
  episodes for cold but gives them no way back into context.
- **Cold labels dropped from tools.** The store returns `cold` and
  `cold_at_ms` (`agent_memory.rs:1505`), but `memory_search_payload` and
  `memory_open_payload` omit both (`crates/eggui-server/src/main.rs:6693,6760`).
  A cold fact is rendered as `status=active`.
- **Health UI is not scoped.** The server accepts `?scope&folder_id`
  (`main.rs:4214-4237`), but `memoryStatus()` sends no query
  (`web/src/lib/api.ts:885-887`), `loadMemoryStatus` passes none
  (`web/src/lib/app-state.svelte.ts:1911`), and the panel says
  "Scope-filtered counts" while showing the global aggregate
  (`MemoryManager.svelte:325-375`). The health maintenance query also
  relies on precedence: `scope_key=?1 AND folder_id IS ?2 OR scope_key IS NULL`
  (`lib.rs:3936`).
- **Stale closure evidence.** M011 and M012 closure tables still record
  "896 passed, 1 failed" from an earlier server run and explicitly say it
  predates M015 (`plans/closure/memory/011-status.md:34`,
  `012-status.md:33`). At audit open the final workspace run recorded in
  `plans/closure/memory/015-status.md:151` was 1,236 passed, 0 failed
  (superseded by the post-M016 final tree: 1,256 passed, 0 failed, 7
  ignored). The original tests passed because the closure tables were not
  refreshed.

## 4. Invariants and non-goals

Invariants:

- Effective scope isolation is unchanged: global, project, inherited-global,
  bot hidden folder and agent folder boundaries remain exact in search, open,
  awareness and health.
- Every map/search/open/cold path remains deterministic, provider-free,
  fail-open and bounded by the existing 12 KiB / 8 KiB block caps, 1.5 KiB /
  1 KiB awareness slices, 8 KiB / 4 KiB tool payloads and per-run call budgets.
- Awareness counts remain exact for the effective policy. Quarantined content
  contributes only a count and never a facet, title, id or text.
- Cursors advance only in the snapshot transaction of a successful composition
  and only monotonically. Preview and oversight remain read-only.
- Cold is reversible and never deletes or rewrites protected rows. Only the
  existing owner cold/warm/restore and citation-warm actions may change cold
  state.
- `MEMORY_RETRIEVAL_VERSION` stays 4; v5 remains opt-in/default-off; M004
  remains unauthorized; ranking weights, candidate caps and export format 10
  are unchanged.

Non-goals:

- Flipping v5, changing ranking weights or enabling M004.
- Adding a new owner memory page, a model call, an embedding path or a remote
  service. Existing routes and `MemoryManager.svelte` are extended only as
  needed for health scope and cold actions.
- Changing the awareness byte budgets or the 12 KiB / 8 KiB memory blocks.
- Rewriting history or changing closure outcomes from M011–M014; only the
  corrective evidence is added.

## 5. Expected changes

### 5.1 Awareness correctness, cursors and reconciliation

- Make the effective-scope set one helper shared by retrieval, awareness and
  open. Pass the effective scopes into the in-context visibility check so a
  project chat with `inherit_global` counts injected global items as
  in-context. Keep a global chat's global-only view and an agent/bot folder
  view unchanged.
- Add a store transaction entry point for an agent composition that returns
  the rendered context plus the `MemorySnapshot` and records it with
  `set_run_memory_snapshot_and_advance_awareness` and the owning
  `MemoryAwarenessCursorOwner` (`owner_kind = "agent"` for a persistent
  non-root agent; the bot owner for a root bot wake). Thread the run id from
  `main.rs` into `build_agent_context` or its caller without making the
  preview path write. A first composition has no change line; a failed or
  cancelled composition does not advance a cursor.
- Replace the row-materializing upper-bound and change-count helpers with
  indexed SQL: select the latest `(updated_at_ms, id)` per artifact/scope
  with an ordered `LIMIT 1`, and count rows in the
  `(cursor, upper]` range with `COUNT(*)` per artifact. Do not allocate a
  `Vec` of every row. Verify the query plan uses existing scope/timestamp
  indexes. If a covering index is required, add an additive migration under
  the next free number, update `SCHEMA_VERSION` and the migration list in
  all closure records; no source content changes.
- Add a production bounded reconciliation call for dirty effective scopes:
  composing chat/bot/agent paths reconcile before computing the map, and the
  import/migration path marks scopes for the same pass. Preview and oversight
  remain read-only and may report `stale`. Enforce the 10,000-row budget
  across facts, episodes and summaries for one scope, not 10,000 per artifact;
  if the budget is exhausted, leave the scope dirty and report updating.
- When the awareness map renders `None` in the bot block, re-render the
  ordinary memory block without `BOT_AWARENESS_BYTES`, matching the chat
  path. The block must not lose ordinary items for a map that was not placed.

### 5.2 Unified retrieval and summary correctness

- Render agent context ids exactly once: `mem:<id>`, `episode:<id>` or
  `summary:<id>`. Add a round-trip test that every rendered id is accepted
  by `memory_open` under the same agent policy.
- Select `project_summary_version` from the project summary node only:
  choose the current level-2 project summary (highest level, newest updated
  timestamp) and otherwise leave it `None`. Do not use a level-1 node as a
  project summary version. Test zero, one and multiple summary nodes.
- Use the same effective-scope predicate in `memory_unified_search` and
  `memory_unified_open` for chats, bots with `inherit_global` and agents.
  A policy that admits global facts in search must admit them in open; a
  policy that excludes them must exclude them from both. Foreign, unknown and
  quarantined ids remain identical `not_found`.

### 5.3 Cold eligibility, warming, labels and health scope

- Select level-1 summary nodes in every applicable scope, not only
  `scope='global'`; exclude level-2/project summary nodes, pinned, profile,
  user-edited, sensitive and quarantined rows exactly as M014 requires.
  Update the lifecycle test to cover a cold project level-1 summary and a
  warm level-2 project summary.
- Make cold eligibility and warmability one contract. For every artifact
  type that `mark_cold_candidates` can mark, provide and test at least one
  warm path. Prefer extending citation warming and the existing owner
  cold/warm action to prefixed `mem:`, `episode:` and `summary:` records
  (and the existing exact-match injection to those records where applicable).
  If episodes or summaries cannot yet be warmed through an owner action in
  this pass, do not mark them cold automatically; restrict the pass to facts
  and record the deviation explicitly rather than creating un-warmable rows.
- Add `cold` and `cold_at_ms` to both `memory_search` and `memory_open`
  payloads for facts, episodes and summaries without exceeding the 8 KiB /
  4 KiB caps. A cold row must be distinguishable from a warm active row.
- Extend the existing `PATCH /api/v1/memories/{id}` contract so a prefixed
  cold artifact can be warmed by the owner where the artifact type is
  supported; no new route is required. Protected-successor restore behavior
  remains unchanged.
- Pass the selected memory scope/folder to `GET /api/v1/memories/status`
  from `memoryStatus()` and `loadMemoryStatus`; refresh when the scope
  changes and label an unfiltered response as global. Parenthesise the
  last-maintenance predicate and either scope it strictly to the selected
  scope or label a global maintenance run as global in the response.
- Make `rebuild_memory_index` rebuild `memory_fts_v5` in the same
  transaction as `memory_fts`, with the same idempotent rebuild semantics.
  A failed rebuild must leave the previous index intact.

## 6. Ordered work packages

- **WP1 — Awareness counts, cursors and visibility.** Fix effective-scope
  in-context counting, add the agent snapshot/cursor transaction and update
  chat/bot/agent callers. Tests: project chat with inherited global facts;
  agent change line on second composition; preview does not advance; failed
  composition does not advance.
- **WP2 — Bounded awareness, reconciliation and bot reserve.** Replace
  row materialization, add production reconciliation with the combined
  10,000-row cap and release the bot awareness reserve when the map is
  omitted. Tests: 10k–50k fixture query plan and p95, dirty-scope refresh,
  stale preview, no-map bot block size and ordinary item retention.
- **WP3 — Unified ids, summary version and scope agreement.** Fix double
  prefixes, project summary version and bot search/open inheritance. Tests:
  open round trip for all prefixes, multiple summary levels, inherited-global
  search/open agreement and foreign-id refusal.
- **WP4 — Cold tier and health.** Fix project summary cold eligibility,
  complete or narrow the warm contract, add cold labels, scope health UI and
  repair the maintenance predicate and v5 rebuild. Tests: project summary
  cold/warm, episode/summary warm, tool cold labels, scoped health request,
  v5 rebuild after deliberate index drift.
- **WP5 — Validation and closure.** Run the focused store/server/web checks
  and the full workspace gates, update the M011–M014 closure records with
  final-tree evidence and remove the stale pre-M015 server-failure caveat.
  Hand the corrected product to Memory M017 for the final Months/latency
  evaluation.

## 7. Crash, cancel, error and concurrency semantics

- A write that marks awareness dirty commits with the source row; a crash
  before reconciliation leaves the scope dirty and the next composing pass
  repairs it. Preview never writes.
- Cursor advance and snapshot write remain one immediate transaction. Two
  concurrent owners remain independent; a failed or cancelled run leaves the
  previous cursor unchanged.
- A snapshot failure falls back to an omitted map, not a failed chat. An
  awareness query error never blocks a bot wake or agent run.
- A cold warm/citation transaction clears `cold_at_ms` and updates the
  awareness count atomically. A restore conflict with a protected successor
  remains a 409 and writes nothing.
- A v5 rebuild failure rolls back both FTS tables; the previous index remains
  usable. v5 remains default-off and any error still falls back to v4.

## 8. Migration and compatibility

No source-table or export-format change is required. If WP2 needs a covering
index, add an additive migration after 0052, update `SCHEMA_VERSION`, and
keep export format 10 omitting all derived indexes, awareness tables and
local usage columns. Existing rows remain valid; import rebuilds derived
awareness and indexes. An older build ignores additive fields and continues
on v4.

## 9. Focused and broad verification

Focused tests to add or extend:

- `memory_awareness_retrieval`: inherited-global in-context count; agent
  snapshot/cursor capture; preview read-only; reconciliation after dirty
  scope; bounded change count; open round trip for all prefixes; bot
  search/open scope agreement; scoped health query; v5 rebuild.
- `memory_lifecycle`: project level-1 summary cold; level-2 excluded;
  episode/summary warm path or automatic-cold restriction; cold tool labels;
  health counts by scope; protected restore unchanged.
- Server payload tests for `memory_search_payload` and
  `memory_open_payload` with cold facts, episodes and summaries.
- Web tests for scoped `memoryStatus` and `MemoryManager` health labels.

Commands to run after the changes (report actual output, not planned output):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
cargo test -p eggui-store --locked
cargo test -p eggui-server --locked memory_search -- --nocapture
npm exec --yes --package=node@22 -- npm --prefix web run check
npm exec --yes --package=node@22 -- npm --prefix web run test
npm exec --yes --package=node@22 -- npm --prefix web run build
cd web && ./node_modules/.bin/playwright test e2e/memory-lifecycle.spec.ts e2e/memory.spec.ts
```

The final Months/latency rerun belongs to Memory M017, after this plan's
product fixes, so the report and docs use one code state.

## 10. Acceptance criteria

1. A project chat with `inherit_global` reports injected global items as
   in-context; hidden counts and facets remain exact.
2. Awareness upper-bound and change-count work does not materialize a scope;
   the 50k awareness snapshot is remeasured and recorded. The 15 ms reference
   target is met or the plan remains active and the default-flip blocker stays
   recorded.
3. Dirty scopes are reconciled in production with one 10,000-row combined
   budget per scope; preview remains read-only; topic facets are populated.
4. A persistent agent composition records its snapshot and advances its
   cursor atomically; the second composition has a change line; preview and
   failed/cancelled runs do not advance.
5. When the bot map is omitted, ordinary items receive the full block budget
   available without the awareness reserve.
6. Rendered agent ids have one prefix and open successfully; the root bot's
   project summary version comes from the project summary node; bot
   search/open agree on inherited scope.
7. Every artifact that can go cold has a tested warm path; project level-1
   summaries can go cold, level-2 summaries cannot; cold tool results are
   labelled; health UI counts match the selected scope.
8. `rebuild_memory_index` heals v5 drift; v4 results, ranking, candidate
   caps, `MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off, M004
   unauthorized, export format 10 and block caps are unchanged.
9. Focused and broad checks pass on the final tree, and M011–M014 closure
   records contain the final-tree results without the stale pre-M015
   failure. Any remaining defect is recorded as a known limit, not a pass.

## 11. Stop conditions

Stop for: a scope leak; an in-context or hidden count that differs from the
effective policy; an awareness query that still loads all rows after the
bounded rewrite; a cursor write from preview or a failed composition; a cold
row with no warm path; a cold label omitted from a tool result; a health
count from the wrong scope; a change to `MEMORY_RETRIEVAL_VERSION`, v4
ranking, candidate caps, M004 authorization or export format 10; a migration
number collision; or a test claimed as passing without being run.

## 12. Closure and handoff

Write `plans/closure/memory/016-status.md` with the requirements-to-evidence
matrix, exact commands/results, migration impact (if any), 50k awareness
timings, focused test names and known limits. Update
`plans/closure/memory/011-status.md` through `014-status.md`,
`architecture/memory.md`, the memory roadmap and `plans/registry.md`.
Hand off to [Memory M017](017-m015-evaluation-integrity-corrective.md) for
the final Months/latency report. M004 remains unauthorized and v5 remains
default-off.
