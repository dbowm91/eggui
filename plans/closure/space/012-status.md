# Space M012 - Closure record and roadmap truth for the M005-M010 line: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M012 - Closure record and roadmap truth for the M005-M010 line](../../implementation/space/012-closure-record-and-roadmap-truth.md)
- ADRs: [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) (accepted 2026-12-09), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md)
- Repository baseline: `5fb90a6` on `feat/reconcile-agent-web-memory-20261122`; schema 71, portable format 13. Documentation only: no code, no schema, no migration, no route, no tool and no test.
- Owner decision: 2026-12-10 - record the descoping only; the `?sort=recent` view is not to be built.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

M012 corrects three statements in the M008 and M010 line that were not true of the tree they describe, and records the descoping of the M010 recency view. No code, schema, route or test changed; the diff touches four documents and the Space roadmap and registry.

## What changed

| Area | Change |
|---|---|
| M008 closure record | The Migration impact row names `page_task_items` as the function it is (`crates/eggui-store/src/lib.rs:12923`) instead of a table, and cites the plan's migration section at `plans/implementation/space/008-living-checklists.md:83-86` instead of `:90-92`, which is inside §9 Tests. The row's verdict - M008 added no column, table, migration or schema-version change - is unchanged (`plans/closure/space/008-status.md:23`). |
| M008 plan | ADR-0044 is recorded as accepted on 2026-12-09 (`plans/adrs/ADR-0044-bot-page-authorship-and-page-events.md:3`) rather than proposed. The sentence's substance - ADR-0044 authorizes Space M009 only and nothing in M008 depends on its acceptance - stays (`plans/implementation/space/008-living-checklists.md:7`). |
| M010 plan | §5.2 (`:52`), work package D (`:70`) and the docs line (`:97`) record that the `?sort=recent` view was not shipped and that recency is available through search, whose SQL orders by `position DESC, updated_at_ms DESC, id` (`crates/eggui-store/src/lib.rs:13608-13620`). |
| Roadmap and registry | The M010 milestone line (`plans/subsystems/space-roadmap.md:31`) and the M010 registry entry (`plans/registry.md:426`) say the recency view was not shipped and name the owner's decision. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | The M008 closure record no longer calls `page_task_items` a table and cites the plan's migration section correctly; its verdict is unchanged. | `plans/closure/space/008-status.md:23` reads "`page_task_items` is a function that parses a page's task items out of its Markdown body (`crates/eggui-store/src/lib.rs:12923`), not a table" and cites `:83-86`. The verdict sentence "M008 adds no column, table, migration, or schema-version change" is unchanged. | pass |
| 2 | The M008 plan records ADR-0044 as accepted on 2026-12-09 and keeps the sentence that nothing in M008 depends on its acceptance. | `plans/implementation/space/008-living-checklists.md:7` reads "ADR-0044 was **accepted** on 2026-12-09 by owner direction, authorizes Space M009 only, and nothing in this plan depends on its acceptance." The source of that status is `plans/adrs/ADR-0044-bot-page-authorship-and-page-events.md:3`. | pass |
| 3 | No document under `plans/` describes the `?sort=recent` view as shipped. | `grep -rn "sort=recent" web/src crates/eggui-server/src` prints nothing, and the three documents that mentioned the view - the M010 plan (`:52`, `:70`, `:97`), the Space roadmap (`:31`) and the registry (`:426`) - now say it was not shipped. | pass |
| 4 | No code reads a `sort` parameter and no new plan proposes building the view. | The grep in item 3 exits 1 with no output. No implementation plan in `plans/implementation/space/` mentions building it; M012 records the descoping instead. | pass |
| 5 | Every relative Markdown link in the edited documents resolves and the diff touches documentation only. | The link check over the nine documents (the two plans, the M008, M009 and M010 closure records, the M008 and M010 plans, the Space roadmap and the registry) reports 0 dead links. The diff stat touches six tracked documents and no source file. | pass |

## Commands and results

Run from the repository root on 2026-12-10:

| Command | Result |
|---|---|
| `grep -rn "sort=recent" web/src crates/eggui-server/src` | no output, exit 1: no such parameter exists in the client or the server |
| `grep -n "proposed" plans/implementation/space/008-living-checklists.md` | no output, exit 1: the plan no longer calls the ADR proposed |
| `grep -n "page_task_items" plans/closure/space/008-status.md` | line 23, the corrected Migration impact row |
| link check over the nine touched documents | dead_count 0 |
| `git diff --stat -- plans architecture/space.md` | the six tracked documents this plan and M011 name; no source file |

No cargo and no web gate: this plan changes no code.

## Deviations and interpretations

- The M008 closure record's Result, its verdict and its acceptance matrix are untouched. Only the wording of one row changed, and the row's verdict is the same sentence as before.
- The M010 closure record already said the recency view was not shipped. It is not edited; this plan reconciles the plan, the roadmap and the registry with it.
- The M010 plan's §5.2 sentence now points at the search SQL rather than at a view. The search path was always available and orders by `position DESC, updated_at_ms DESC, id`, so the pointer is to existing behaviour.
- The owner decision of 2026-12-10 is recorded in the plan, in the roadmap line, in the registry entry and here. It is the reason the view is not built, and no later plan proposes it.
