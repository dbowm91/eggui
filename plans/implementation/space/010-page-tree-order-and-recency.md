# Space M010 - Page tree order and recency

Status: **closed** (2026-12-10) - schema 70, portable format 13, one additive column and one new route. The migration takes slot 70 and [M009](009-page-events-and-bot-participation.md) takes slot 71. This corrects a defect the 2026-12-09 review measured rather than adding a feature: the tree is sorted by `updated_at_ms`, so any edit - including an agent appending a line - moves a page to the top of its branch. Evidence and deviations: [closure record](../../closure/space/010-status.md); the browser gate named in that record passed on 2026-12-10 (the order gate green on Chromium).

Repository baseline: `ade97d4`, schema 69, portable format 13. Take the next free migration slot at implementation time (70 at planning time). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decisions 1 and 2, the parity review findings F5 and increment 5.

Primary class: correctness of an existing surface, with one additive migration.

## 1. Objective

Sibling order is the owner's. A page keeps its place when it is edited or when an agent appends to it, and the owner can move it up or down. Recency remains available as a view, not as the tree's sort.

## 2. Readiness and dependencies

HARD: none beyond Space M001 (the tree and pages). INTERFACE: `pages` and its tree index (`crates/eggui-store/migrations/0064_pages.sql`); the list query and its `ORDER BY` (`crates/eggui-store/src/lib.rs:12969-12978`); the client tree sort (`web/src/lib/space-state.svelte.ts:55-59`); `PageTree.svelte` and its keyboard model; the page routes (`crates/eggui-server/src/main.rs:1717-1761`). OPERATIONAL: Chromium at 1440 and 390.

## 3. Inspected current-state evidence

- `pages` has no ordering column: `id, parent_id, title, body_md, revision, created_at_ms, updated_at_ms, archived_at_ms` and three provenance columns (`0064_pages.sql`). The tree index is `pages_tree(archived_at_ms, parent_id, updated_at_ms DESC)`.
- The list query orders by `updated_at_ms DESC, id` (`lib.rs:12973`), and the client re-sorts the same way when it builds the tree (`space-state.svelte.ts:55-59`).
- Every page write sets `updated_at_ms`; an agent append is a page write; therefore an agent append reorders the owner's tree. This is finding F5 and it is reproducible on the current build.
- `PageTree` exposes arrow-key navigation over `role=treeitem` buttons and a selected id (`PageTree.svelte`), but no reorder control and no per-row menu; the only structural move is the toolbar's Move, which changes the parent, not the order (`SpacePage.svelte:138-150`, button at `:309`).
- A new page is created through `POST /api/v1/pages` (`main.rs:1717`) and currently appears according to its timestamps, which is why a create looks correct today: it is the newest row.

## 4. Invariants and non-goals

Invariants: a write never changes sibling order; a reorder changes exactly two rows' positions inside one transaction; positions are unique per (parent) among non-archived siblings; a page created later sits above an older sibling; an archived page keeps its position so a restore returns it to its place; an imported page's position is derived deterministically; the tree's keyboard model is unchanged and a reorder is reachable from the keyboard.

Non-goals: fractional-index or LexoRank ordering, drag-and-drop in the tree (a row menu is enough for this pass and is more accessible), reordering across parents, a manual order for the Files view, and exporting positions.

## 5. Expected changes

### 5.1 Schema

```sql
ALTER TABLE pages ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE pages SET position = (
  SELECT COUNT(*) FROM pages AS sibling
  WHERE COALESCE(sibling.parent_id,'') = COALESCE(pages.parent_id,'')
    AND (sibling.created_at_ms < pages.created_at_ms
      OR (sibling.created_at_ms = pages.created_at_ms AND sibling.id > pages.id))
);
PRAGMA user_version = <next>;
```

`position` counts the siblings that rank **below** the row in creation order (`created_at_ms DESC, id` ascending), so the newest sibling ends at the highest value and the oldest at 0, and `ORDER BY position DESC` reads newest-created first - the order the tree has today for pages that were never edited. Counting the siblings *above* instead would invert the whole tree, so the test asserts the migrated order against an explicit expected list and not merely that positions are distinct. A page edited after its creation moves once, to its creation place, because the position it had came from `updated_at_ms`; that is a single re-sort at migration and section 8 states it. The comparison is the pair (created_at_ms, id): siblings created inside the same millisecond - which a single agent run can produce when it creates several pages - still rank deterministically, and the `id` direction matches the ascending tie-break the list query already applies. A unique index on (parent_id, position) is not added, because archived rows share the space and a restore re-inserts a value; uniqueness is enforced by the swap transaction instead.

### 5.2 The list query and the client

The list orders by `position DESC, updated_at_ms DESC, id` - position first, recency only as a tie-break for rows that share a value. The client stops re-sorting by time and preserves the server order (`space-state.svelte.ts:55-59` becomes a stable tree build over the returned order). The separate `?sort=recent` view was **not shipped**: the owner decided on 2026-12-10 to record the descoping rather than build the view, so recency is available through search, whose SQL orders by `position DESC, updated_at_ms DESC, id` (`crates/eggui-store/src/lib.rs:13608-13620`).

### 5.3 Create and reorder

A new page takes `max(position) + 1` among its siblings in the same transaction that inserts it, so it appears at the top. `POST /api/v1/pages/{id}/order` with `{ direction: "up" | "down" }` swaps the page's position with the adjacent sibling's in one immediate transaction, returns the new order for that parent, and is a no-op at an edge. The route is owner-only like the other page writes and takes no revision: order is not content.

### 5.4 The UI

Each tree row gains a small menu (portalled, the Chat M015 precedent) with Move up and Move down, disabled at the edges, plus the existing Restore for an archived row. The phone's page list gets the same menu; the row keeps its 44-pixel target. Focus stays on the moved row after the list re-renders.

## 6. Ordered work packages

**A - Migration and query.** The column, the backfill, the new order, the create path, and a store test that a write leaves the order unchanged.

**B - The reorder route.** The swap transaction, the edge no-op, the returned order, and concurrent-swap tests.

**C - The client.** Stop re-sorting, build the tree over the returned order, the row menu, focus restoration, the phone list.

**D - Recency view.** The `?sort=recent` view was **not shipped**. The owner decided on 2026-12-10 to record the descoping rather than build it, so recency is available through search only.

**E - Evidence and docs.** Browser gate, the architecture note, the roadmap.

## 7. Crash, cancel, error and concurrency semantics

A swap is one immediate transaction, so a crash leaves either the old or the new order. Two swaps racing on the same parent serialize; the second sees the first's positions and swaps from there, which is the expected outcome for two clicks. A reorder on an archived page is refused. A reorder for a page whose parent changed concurrently is refused rather than applied to the wrong sibling set.

## 8. Migration and compatibility

One additive column with a deterministic backfill; the portable format stays 13 and positions are not exported. On import, positions are assigned by created_at within each parent, which gives an imported tree creation order and not the order it was exported from. An older reader ignores the column and keeps its old order; a newer reader of an imported bundle therefore orders by recency until the first reorder, which is stated as a limit. On an in-place migration the one visible change is that a page edited after its creation moves once to its creation place, because its old place came from `updated_at_ms`; every never-edited page keeps the row it had.

## 9. Tests

Focused: migration backfill order - the migrated order is asserted against an explicit expected list (creation order newest-first, `id` ascending on ties), with a fixture whose siblings share `created_at_ms` so the tie-break decides, no two siblings end equal, and the newest-created sibling holds the highest position, plus a fixture page edited after creation that lands at its creation place; a write leaving order intact; create-at-top; swap up and down; edge no-op; archived refusal; concurrent swaps. Broad: the store and Space suites. Browser gate at 1440 and 390: move a page up and down, reload and see the order, have a fixture run append to a page and confirm it does not move, and use the menu from the keyboard.

## 10. Verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo test -p eggui-store page -- --test-threads=1 && cargo test -p eggui-server page -- --test-threads=1
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH && npm run check && npm run test && npm run build
npx playwright test space-phone-order.spec.ts space-reading-order.spec.ts --reporter=list
```

## 11. Docs

`architecture/space.md`: sibling order is explicit; a write never reorders. The recency view was not shipped, so nothing documents one. The roadmap records the milestone.

## 12. Acceptance

1. Editing a page, or an agent appending to it, leaves its tree position unchanged.
2. A new page appears above older siblings.
3. Move up and Move down swap with the adjacent sibling and persist across a reload.
4. The migration gives every existing sibling a distinct position, the newest-created at the top, broken by `id` where `created_at_ms` ties; the migrated tree order is asserted against an explicit expected list, and a page edited before the migration lands at its creation place.
5. The keyboard reaches the reorder menu and focus returns to the moved row.
6. The phone list offers the same reorder and keeps its target size.

## 13. Stop conditions

Stop and report if the backfill leaves two siblings sharing a position on any fixture the migration test runs, including the equal-`created_at_ms` parent - the backfill then needs one more tie-break rather than a shipped nondeterministic order; or if the migrated order does not match the expected creation order on any fixture, because the count's direction or the `id` tie-break is then wrong; or if a reorder needs a revision check to stay safe (that would make order content and belongs in a different decision).

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/010-status.md`: commits, a matrix over the six items, commands, a frame of the reordered tree, migration impact, known risks (import ordering) and a disposition. No dependent plan: M009 does not depend on this order, and the two migrations are independent.
