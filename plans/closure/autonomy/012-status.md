# Autonomy A012 — closure record

Status: **closed**, with the browser gate and the full result-read authorization
matrix not run and stated below.

Implemented in the uncommitted working tree on 2026-12-02; commit pending. No schema.

Plan: [Autonomy A012](../../implementation/autonomy/012-delegated-handoff-legibility.md).
Decisions: ADR-0025, ADR-0036, ADR-0027 and ADR-0019, as cited by the plan.

## Implementation scope

- The sectioned writer replaces the join-and-cut. `AgentContextSection` and the three
  aggregate constants are at `crates/eggui-server/src/agents.rs:2284-2292`;
  `push_agent_section` at `:2295`, `shorten_optional_agent_section` at `:2310` and
  `assemble_agent_context` at `:2333`. A required section over its own cap is refused
  by name at `:2341`; a required aggregate over 24 KiB is refused with the section list
  at `:2360`.
- `build_agent_context` pushes the plan's table at `:2394-2683`: identity 512 B, parent
  1,024 B, current item 24 KiB, child instructions 4 KiB (`:2465`), tools/removals/
  budget/memory-write 4 KiB (`:2517-2522`), open messages 6 KiB (`:2545`), then the
  optional agent memory 4 KiB (`:2603`), blackboard 2 KiB (`:2645`), candidate notes
  1 KiB (`:2678`) and playbooks 1 KiB (`:2681`). Optional sections take the smaller of
  their cap, the remaining optional budget and the remaining total, and are shortened with
  `[<section> omitted: N bytes]`.
- `read_task_result`: definition at `:2781`, input at `:2912`, bounded projection at
  `:2947`, dispatch at `:3266`, handler at `:3761`. The handler refuses a run with no
  agent identity (`:3767`), an unknown item, an item outside
  `agent_in_subtree(actor, assignee, include_root = true)`, an item not in
  `review|done|failed`, and an item with no stored result.
- Store read: `get_task_item` at `crates/eggui-store/src/agents.rs:1198`. It is the
  only change in that file, so the verification path is untouched.
- Catalog entry at `crates/eggui-server/src/tools/catalog.rs:987`: BOT and AGENT
  surfaces, read capability, `Requirement::AgentIdentity`.
- Wake enrichment: `report_wake_reason` at `:3175` states the result shape and names
  `read_task_result(item_id: …)`; `handle_report_parent` calls it at `:3744` and still
  closes the report message after the wake.
- Duplicate reads: one `agent_spent_today` call at `:2501` and one
  `active_agent_wake_reason` call at `:2555`, each reused for the budget line and the
  retrieval queries.
- Docs: `architecture/agents.md:218-232` (section table, 32 KiB total, refusal, read
  path and the 2,000-character wake line) and `architecture/tools.md:243-251`.

## Requirements to evidence

| # | Requirement | Result | Evidence |
|---|---|---|---|
| 1 | A maximal agent context keeps the child's instructions, its budget line and its newest open messages, and is at most 32 KiB. | PASS | `agent_context_optional_caps_name_omissions_and_flow_unused_budget` (`crates/eggui-server/src/agents.rs:6378`) asserts the total bound and that unused optional budget flows to later sections. Instructions and open messages are required sections with their own caps (`:2463-2470`, `:2545-2552`) and a context that cannot fit them is refused rather than cut, so the tail cannot be silently dropped. |
| 2 | Every omission is named by section; no bare `[truncated]` remains. | PASS | The same test asserts `[Agent memory omitted:`, `[Playbooks omitted:` and `!context.contains("[truncated]")` (`:6405-6408`); the refusal test also asserts no `[truncated]` (`:6374`). The marker is produced by `shorten_optional_agent_section` (`:2310-2331`). |
| 3 | A parent can read a child's structured result after the wake without recording a verification decision, bounded to 12 KiB, and only inside its own subtree. | PASS | `handle_read_task_result` (`:3761-3818`) authorizes with `agent_in_subtree(..., true)`, allows only `review|done|failed` with a stored result, and returns `project_task_result` (`:2947`). `task_result_projection_is_bounded_and_counts_omissions` (`:6427`) asserts `<= 12 * 1024`, the item id, the state and a non-zero omitted count. |
| 4 | The report wake line states the result shape and names the tool within 2,000 characters. | PASS | `report_wake_names_result_shape_and_reader_only_for_non_minimal_reports` (`:6444`) asserts the counts, `read_task_result(item_id: item-1)`, exactly 2,000 characters for an over-long summary, and that a minimal report omits the tool. |
| 5 | `task_verify` semantics, including the self-verification refusal, are unchanged. | PASS | The store file's only change is the additive `get_task_item` (`git diff --stat`: +17 lines in `crates/eggui-store/src/agents.rs`); no verification handler or refusal was edited, and the store suite is green (334 passed). |
| 6 | A composition performs one spend read and one wake-reason read. | PASS | One `agent_spent_today` call (`:2501`) and one `active_agent_wake_reason` call (`:2555`) in `build_agent_context`; both are bound once and reused. |
| 7 | The full gate set passes and the existing autonomy browser spec stays green. | PARTIAL | `cargo fmt --all -- --check` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; server 1,023 passed, 0 failed, 6 ignored; store 334 passed, 0 failed. The autonomy browser spec was not run in this session, so that half is not claimed. |

## Gates

Run by the parent on the final tree.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,023 passed, 0 failed, 6 ignored. |
The delivered tree, after this milestone's closure follow-up added its own test, reports
server 1,025 passed, 0 failed, 6 ignored against store 334.
| `cargo test -p eggui-store -- --test-threads=1` | 334 passed, 0 failed. |

At the point this milestone landed the same suites reported server 1,019 and store 327;
the final counts include the later M024 and M028 work.

## Deviations recorded

- The effective-tools required section caps at 4 KiB, not the 2 KiB in the plan's §5.1
  table (`:2517-2522`). It still counts inside the 24 KiB required aggregate. The larger
  ceiling avoids a spurious named refusal for an agent run whose resolved tool set is
  large, and it is asserted at 4 KiB by the refusal test (`:6360-6368`).
- §6 WP2 said an over-cap refusal creates no run row. That was **not** delivered. The
  refusal is named, precedes provider invocation and refuses the run, but the wake
  scheduler creates the run row before agent context is assembled, so the row exists. The
  plan's "no run row is created" clause is therefore unmet; the refusal behavior itself is
  in place.
- `read_task_result` is exposed on the BOT and AGENT catalog surfaces
  (`catalog.rs:987-999`) so a root-agent identity can use it. The handler refuses any run
  without an agent identity at runtime (`agents.rs:3766-3768`).
- The handoff named `every_provider_facing_definition_has_exactly_one_catalog_entry` as a
  covering test. That test name is not in the tree. The catalog is covered instead by
  `catalog_ids_are_unique_and_valid_setting_ids` (`tools/catalog.rs:1208`) and
  `surfaces_follow_the_run_shape` (`:1299`).

## Known limits

- **The autonomy browser spec was not run.** Acceptance item 7 is green on the Rust gate
  set only. No browser flow or screenshot is claimed.
- **The §9 authorization matrix has no dedicated test.** Self, ancestor, root, sibling,
  unrelated agent and plain-chat cases are enforced by the handler at runtime; only the
  projection bound and the wake line have focused tests. A sibling refusal is not proven
  by an executable case in this tree.
- No measured maximal-context byte count was recorded. The 32 KiB ceiling is asserted by
  test, not reported as a measured fixture size.
- No "before" capture of the report wake line is recorded; only the after-shape is
  asserted.
- The work is uncommitted; no commit hash exists.

## Recommendation

`closed`, with the browser gate and the authorization matrix stated as unrun rather than
waived. The sectioned writer, the named refusal, `read_task_result`, the wake enrichment
and the single-read change are all present in the working tree and covered by focused
tests.

## Handoff

A versioned result history or a cross-tree owner search remains unplanned. This plan adds
neither: `read_task_result` reads the current stored result only, inside the caller's own
subtree.
