# Space M012 - Closure record and roadmap truth for the M005-M010 line

Status: **closed** (2026-12-10) - documentation only: no schema, no migration, no code, no server change, no route, no tool and no test. The three statements that were not true of the tree are corrected: the M008 closure record names `page_task_items` as the function it is and cites the plan's migration section, the M008 plan records ADR-0044 as accepted, and the M010 plan, the Space roadmap and the registry record that the `?sort=recent` view was not shipped. The owner decided on 2026-12-10 to record the descoping and not to build the view. Evidence and deviations: [closure record](../../closure/space/012-status.md).

Repository baseline: `5fb90a6`, schema 71, portable format 13. Preserve all unrelated owner work.

Corrective to: [Space M008 - Living checklists](008-living-checklists.md) and [Space M010 - Page tree order and recency](010-page-tree-order-and-recency.md).
Origin: the 2026-12-10 audit of the M005-M010 line, findings F5, F6 and F7.
Owner decision: 2026-12-10 - record the recency descoping only; the `?sort=recent` view is not to be built.
Process: [planning process](../../003-planning-process.md) §5 - corrective work is a new numbered plan referencing the original and why the original tests missed the defect.

Primary class: closure-record and roadmap truth.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) (accepted 2026-12-09), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md).

## 1. Objective

Three statements in the M008 and M010 line are not true of the tree they describe.

1. **F5 - the M008 closure record calls a function a table.** The Migration impact row of `plans/closure/space/008-status.md:23` says "The `page_task_items` table predates M008" and cites the wrong plan section as its migration section.
2. **F6 - the M008 plan still says ADR-0044 is proposed.** `plans/implementation/space/008-living-checklists.md:7` says "ADR-0044 is **proposed**". It was accepted on 2026-12-09.
3. **F7 - the M010 recency view is described as shipped in three documents.** It was never built. The plan, the Space roadmap and the registry all describe a `?sort=recent` view that does not exist; the M010 closure record says correctly that it was not shipped, and nobody reconciled the other three with it.

The correction makes the plan, the closure record, the roadmap and the registry say what is true. The recency view is descoped by owner decision and is not built.

## 2. Readiness and dependencies

- **Hard:** none. M008 and M010 are closed and stay closed; this plan corrects what they say about themselves.
- **Interface:** four documents - `plans/closure/space/008-status.md`, `plans/implementation/space/008-living-checklists.md`, `plans/implementation/space/010-page-tree-order-and-recency.md`, `plans/subsystems/space-roadmap.md` - and two places in `plans/registry.md` (the Space row at `:372` and the M010 entry at `:426`).
- **Operational:** none. A documentation change needs no gate beyond the diff.

## 3. Inspected current-state evidence

### F5 - the M008 closure record's migration row

- `plans/closure/space/008-status.md:23`, the Migration impact row of the What changed table: "None. The `page_task_items` table predates M008. M008 adds no column, table, migration, or schema-version change, as recorded in the plan's migration section (`plans/implementation/space/008-living-checklists.md:90-92`)."
- `page_task_items` is not a table. It is a Rust function (`crates/eggui-store/src/lib.rs:12923`) that parses the task items out of a page's Markdown body. No migration creates a table of that name; M008 added none, which the same row says two sentences later.
- The citation is wrong. The plan's migration section is §8 at `plans/implementation/space/008-living-checklists.md:83-86` ("None. No schema, no export change. ..."), and `:90-92` is inside §9 Tests (`:87`) and reaches the §10 heading (`:91`).

### F6 - the M008 plan's ADR status

- `plans/implementation/space/008-living-checklists.md:7`: "... is written down in [ADR-0044](`../../adrs/ADR-0044-bot-page-authorship-and-page-events.md`) decision 6 as a record of this choice. ADR-0044 is **proposed**, authorizes Space M009 only, and nothing in this plan depends on its acceptance."
- ADR-0044 was accepted on 2026-12-09 by owner direction: `plans/adrs/ADR-0044-bot-page-authorship-and-page-events.md:3`. The sentence is a snapshot of the plan's authoring date that was never updated when the ADR was accepted.

### F7 - the recency view is described as shipped and does not exist

- `plans/implementation/space/010-page-tree-order-and-recency.md:52` states: "A separate `?sort=recent` view keeps the old order for an explicit recent list."
- `:70` offers it as work package D: "**D - Recency view.** `?sort=recent` on the pages list, if the owner wants it kept; otherwise the plan records that recency is available through search only."
- `:97` tells the docs that "recency is a view".
- `plans/subsystems/space-roadmap.md:31` says "recency kept as a view rather than the tree's sort", and `plans/registry.md:426` says "recency stays a view rather than the tree's sort". Read on its own, either line says a view exists.
- No `?sort=recent` exists. There is no `sort` parameter on the page list route, nothing in `web/src` reads one, and the page listing follows the server order `position DESC, updated_at_ms DESC, id`.
- The M010 closure record says so correctly: `plans/closure/space/010-status.md:13` ("The separate `?sort=recent` view was not shipped.") and `:69` ("Work package D's separate `?sort=recent` view is not shipped. The page listing follows the server order. ...").
- The plan, the roadmap and the registry were never reconciled with that closure record, and work package D's own alternative - record that recency is available through search - is the outcome that happened.

### Why the original tests missed the defect

These are documentation defects, and no test covers them. The M008 closure record's citations were checked mechanically: the file existed and the line range existed, so the check passed. What is wrong is the claim attached to them, not where they point. The M010 closure record recorded its descoping correctly, and the plan, the roadmap and the registry kept their pre-decision wording because nothing reconciles a plan's §5 with the closure record that supersedes it. The 2026-12-10 audit found all three by reading the closure records against the plans, the roadmap and the registry.

## 4. Invariants and non-goals

**Invariants.**

- Every statement in a plan, a closure record, a roadmap line or a registry entry is true of the tree it describes.
- A feature that was descoped is recorded as descoped everywhere it was promised.
- A closure record's verdict is not rewritten by a documentation correction unless the verdict itself was wrong. A dated correction is preferred to a deletion.

**Non-goals.**

- Building the `?sort=recent` view. The owner decided on 2026-12-10 to record the descoping and not to ship the feature; no new implementation plan is opened for it.
- Rewriting the M008 or M010 closure records' verdicts or their Result sections.
- Re-opening M008 or M010. Both stay closed.
- Any code, schema, migration, API, route, tool or test change.
- The M009 line's code corrections. Those are [Space M011](011-page-event-content-and-dispatch-corrections.md).

## 5. Expected changes

### Records

- `plans/closure/space/008-status.md:23`: the Migration impact row stops calling `page_task_items` a table, names it as the function it is (`crates/eggui-store/src/lib.rs:12923`), and cites the plan's migration section correctly (`plans/implementation/space/008-living-checklists.md:83-86`). The row's verdict - M008 added no column, table, migration or schema-version change - is unchanged.

### Docs

- `plans/implementation/space/008-living-checklists.md:7`: ADR-0044 is recorded as accepted on 2026-12-09. The sentence's substance - ADR-0044 authorizes Space M009 only and nothing in M008 depends on its acceptance - stays.
- `plans/implementation/space/010-page-tree-order-and-recency.md:52`: the sentence about the `?sort=recent` view is replaced by one that records the descoping and says recency is available through search.
- `plans/implementation/space/010-page-tree-order-and-recency.md:70`: work package D records the outcome - the view was not shipped and recency is available through search - instead of offering it.
- `plans/implementation/space/010-page-tree-order-and-recency.md:97`: the docs line says recency is not a shipped view.
- `plans/subsystems/space-roadmap.md:31`: the M010 milestone line says the recency view was not shipped.
- `plans/registry.md:426`: the M010 entry says the same.

## 6. Ordered work packages

**A - The M008 closure record's migration row.** Correct the two false statements in the row and leave the verdict.

**B - The M008 plan's ADR status.** Replace "proposed" with the accepted status and its date, and keep the sentence's substance.

**C - The M010 plan's recency statements.** Amend `:52`, `:70` and `:97` so they record the descoping.

**D - The roadmap and the registry.** Amend the M010 milestone line (`plans/subsystems/space-roadmap.md:31`) and the M010 registry entry (`plans/registry.md:426`) so they say the recency view was not shipped.

**E - The closure record for this plan.** The record, the link check and the diff.

A, B, C and D are independent edits to four different files. E lands last.

## 7. Crash, cancel, error and concurrency semantics

None. Documentation only: no runtime behaviour changes, no schema, no migration, no API, no event and no export. Nothing a user can observe changes, and nothing is deployed.

## 8. Migration and compatibility

None. No schema, no migration, no export change, no API change and no route change. The change is to documents that describe a tree, not to the tree.

## 9. Focused tests

None. No code path changes, so there is nothing to assert at runtime. The check is mechanical and is re-runnable:

- `plans/closure/space/008-status.md` makes no "table" claim about `page_task_items`, and the plan section it cites is §8 Migration.
- `plans/implementation/space/008-living-checklists.md:7` says ADR-0044 is accepted, with `plans/adrs/ADR-0044-bot-page-authorship-and-page-events.md:3` as the source of that status.
- No file under `plans/` says the `?sort=recent` view was shipped, and `grep -rn "sort=recent" web/src crates/eggui-server/src` prints nothing.
- Every relative Markdown link in the four edited documents resolves to a file that exists.

**Why the earlier checks missed this.** A citation check verifies that a file and a line range exist. All of these citations existed and were in range; what was wrong was the claim attached to them, and that is what the audit read.

## 10. Broad tests and verification commands

`sh
cd /Users/davidbowman/projects/eggui
grep -rn "sort=recent" web/src crates/eggui-server/src
grep -n "page_task_items" plans/closure/space/008-status.md
grep -n "proposed" plans/implementation/space/008-living-checklists.md
git diff --stat -- plans
`

The first command must print nothing; the second and third must print the corrected lines; the fourth must show only the four documents this plan names. No cargo and no web gate: no code changes.

## 11. Docs

The four documents are the change. `architecture/space.md` is not touched by this plan.

## 12. Acceptance

1. `plans/closure/space/008-status.md` no longer calls `page_task_items` a table and cites the plan's migration section correctly; the row's verdict that M008 added no column, table, migration or schema-version change is unchanged.
2. `plans/implementation/space/008-living-checklists.md` records ADR-0044 as accepted on 2026-12-09, and the sentence that nothing in M008 depends on its acceptance stays.
3. No document under `plans/` describes the `?sort=recent` view as shipped; the M010 plan, the Space roadmap and the registry all record that it was descoped and that recency is available through search.
4. `grep -rn "sort=recent" web/src crates/eggui-server/src` prints nothing, and no new plan proposes building the view.
5. Every relative Markdown link in the four edited documents resolves, and the diff touches documentation only: no code, no schema, no test.

## 13. Stop conditions

- Stop and report if correcting the M008 closure record would require changing its verdict on any acceptance item. The correction is a wording fix, not a re-judgement.
- Stop if the owner reverses the descoping decision. Then this plan's F7 work is replaced by a new implementation plan for the view, and F5 and F6 stand on their own.
- Stop if the documents cannot be made true without deleting a historical statement. A dated correction is preferred to a deletion.
- Stop if a correction turns out to need a code change. The code part belongs to [Space M011](011-page-event-content-and-dispatch-corrections.md) or to a new plan.

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/012-status.md`: the four corrected excerpts before and after, the link-check output, the diff stat, a requirements-to-evidence matrix over the five acceptance items, and the owner's descoping decision quoted with its date. Update the Space roadmap and the registry.

Handoff: none. This plan changes documents only. The code corrections for the same audit are [Space M011](011-page-event-content-and-dispatch-corrections.md).
