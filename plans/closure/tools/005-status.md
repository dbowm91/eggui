# Tools M005 — A measured tool-surface budget and validation that names its cause: closure record

Status: **closed**, with acceptance 1, 3 and 7 recorded as partial or met below and
two evidence gaps stated in `## Known limits`: no live provider run was executed
with a 35-definition surface, and the over-budget activity has no focused test.
Implemented 2026-12-02 and committed at `14bdef5`, together with Tools M006 — the
two milestones overlap in every shared file — `main.rs`, `tools/mod.rs`, the
client contract and the Tools page — so a file-level split would have produced a
commit that does not build.
Each milestone still carries its own plan, matrix and record. Additive client
contract change; no database schema, no migration, no export change.

Plan: [005-tool-surface-budget-and-legible-validation](../../implementation/tools/005-tool-surface-budget-and-legible-validation.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Decisions: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog this
preserves), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(run budgets, unchanged).
Research: [2026-12-02 tool-surface review](../../research/2026-12-02-tool-surface-budget-and-discovery.md)
(options A and E).

Baseline: the plan records `db51f89`, schema 61. This milestone adds no migration
and no schema; the branch is `feat/reconcile-agent-web-memory-20261122`.

## Implementation scope

- **The count guard is deleted.** `validate_chat_request` no longer refuses
  `tools.len() > 32`. The function that replaced it, `validate_tool_surface`
  (`crates/eggui-integrations/src/openai.rs:1148`), validates each definition's
  name, description and parameter object and then measures the serialized array.
  A malformed definition is `InvalidToolDefinition { name }` (`:163`, raised at
  `:1157-1166`), so the message names the tool rather than the request.
- **The hard ceiling is derived, not invented.** `MAX_TOOL_SURFACE_BYTES = MAX_CHAT_REQUEST_BYTES / 2`
  (`openai.rs:21`) is 524,288 bytes. Over it, `ToolSurfaceTooLarge` (`:167`,
  raised at `:1172-1186`) carries the measured bytes, the ceiling, and the three
  largest definitions. The whole-body ceiling keeps its own class,
  `RequestTooLarge` (`:174`, raised at `:1133`).
- **The error split.** `ProviderError` (`openai.rs:152`) now has
  `InvalidModel`, `InvalidMessages`, `InvalidToolDefinition`,
  `ToolSurfaceTooLarge`, `RequestTooLarge` and `InvalidRequestOptions` beside
  the untouched `InvalidProfile`. `code()` and `user_message()`
  (`:197-258`) give each a distinct string; `InvalidProfile` still covers exactly
  a connection profile that cannot be used.
- **The soft goal.** `TOOL_SURFACE_SOFT_BUDGET_BYTES = 96 * 1024`
  (`crates/eggui-server/src/tools/mod.rs:306`), 98,304 bytes, with its
  derivation — and the before/after measurement — in its doc comment.
  `serialized_definition_bytes` (`:312`) and `largest_definitions` (`:320`)
  are pure and lock-free.
- **Measure once, record once.** The round measures its surface after the plugin
  and MCP appends (`crates/eggui-server/src/main.rs:17293`). Over the goal it
  appends one `tool_activity` with phase `tools`, the count, the bytes and the
  budget (`:17304-17312`), guarded by a run-scoped flag (`:16902`) so a
  multi-round run records it once and not per round. The run continues.
- **Refuse before the spawn.** `tool_surface_refusal` (`main.rs:6471`) is the
  hard stop: it is called before the stream task is spawned, so an over-ceiling
  surface produces no partial stream, no partial message and no orphan wake, and
  the failure is `tool_surface_too_large` (`:17284`).
- **Exposure.** The five new codes are terminal in the wake retry table
  (`crates/eggui-store/src/bot_wake_retry.rs:29-33`), the newest-wake query
  reports `tool_surface_too_large` (`crates/eggui-store/src/lib.rs:7052`), the
  provider-error response maps the request-shape variants to 400
  (`main.rs:19084-19094`), and `is_retryable_provider_error` classifies them
  permanent (`:8524-8534`).
- **The page.** `tools/routes.rs` measures the preview surface with the same
  builder and serializer the round uses (`:106`) and adds one `surface` object to
  the payload (`:87-99`); `ToolSurfaceBudget { definition_bytes, soft_bytes, hard_bytes }`
  is on `ToolList` (`crates/eggui-core/src/client_api_dtos.rs:1139`, `:1151`),
  the store carries it (`web/src/lib/tools-state.svelte.ts:28`, `:92`), and the
  summary line renders it with an over-goal state
  (`web/src/lib/components/settings/ToolsSettings.svelte:93-98`, `:343`).

## The constants and their derivation

| Constant | Value | Derivation |
|---|---|---|
| `MAX_TOOL_SURFACE_BYTES` | 524,288 (512 KiB) | `MAX_CHAT_REQUEST_BYTES / 2` — a share of the existing 1 MiB body ceiling, not a new limit |
| `TOOL_SURFACE_SOFT_BUDGET_BYTES` | 98,304 (96 KiB) | the next 32 KiB boundary above twice the measured maximum default surface (2 x 38,020 = 76,040) |

Neither is a provider limit, because no provider publishes one (the review records
that as not established). The soft constant is a goal the run measures itself
against; the hard one is the only size stop, and it is derived from the ceiling
that already existed.

## Requirements to evidence

Plan §12, seven items.

| # | Acceptance | Status | Evidence |
|---|---|---|---|
| 1 | A surface of 35 definitions — the one that broke Eggbot — starts a run and reaches the provider. | PARTIAL | The refusal is gone and 33, 35 and 64-definition arrays validate: `a_tool_surface_is_bounded_by_size_not_by_count` (`openai.rs:1361`). The maximum default surface resolves and builds: `maximum_default_surface_fits_the_soft_budget` (`main.rs:39759`). No live provider run with a 35-definition surface was executed — that needs the owner's credentials — so "reaches the provider" is proven at the validation boundary and by the browser suite's mock-provider runs, not observed end to end. |
| 2 | The maximum default surface fits the soft budget, proven by a test. | PASS | `maximum_default_surface_fits_the_soft_budget` asserts the fixture authorizes more than the 32 entries the old guard refused, that the built surface is at most 98,304 bytes, that it is also at most 524,288, and that the goal keeps at least 2x headroom over it. Measured on this tree: **27 definitions, 30,147 bytes** (50 and 38,020 before Tools M006), so the goal carries 3.26x headroom. |
| 3 | An over-budget surface runs; one `tool_activity` event records the count, bytes and budget. | PARTIAL | The path is implemented and run-scoped (`main.rs:16902`, `:17294-17312`). No test drives a surface over 96 KiB, so the event is unasserted. This is an evidence gap, not a known behaviour defect: the same measurement and the same flag are what the test at `:39759` exercises in the under-budget direction. |
| 4 | An over-ceiling tools array or request body returns `tool_surface_too_large` or `request_too_large`, never `invalid_connection`. | PASS | `an_over_ceiling_surface_is_refused_with_its_largest_definitions` (`main.rs:39797`) drives 300 definitions and asserts the message names the largest; `an_oversized_tool_surface_names_its_largest_definitions` (`openai.rs:1378`) asserts the measured bytes and the ceiling; `an_oversized_request_body_is_a_request_failure_not_a_connection_one` (`:1410`); `every_request_shape_failure_has_its_own_code` (`:1451`) asserts six distinct codes. The guard that must not regress is covered by the profile tests: an unusable base URL is still `InvalidProfile`. |
| 5 | Every new code is terminal in the wake retry table and visible in the newest-wake query. | PASS | `bot_wake_retry.rs:29-33` maps all five to `Some(false)`, and `known_codes_are_explicit_and_unknown_codes_are_not_retryable` (`:61`) pins the table including the existing classifications. The newest-wake query (`eggui-store/src/lib.rs:7052`) now includes `tool_surface_too_large`, and `the_sidebar_reports_a_tool_surface_failure_and_ignores_an_unrelated_code` (`:19727`) proves it reports that code and ignores an unrelated one. The sixth code added beyond §5, `invalid_request_options`, is not named in that table: an unlisted code is not retryable, so its behaviour is terminal, but it is not visible in the sidebar. Recorded under deviations rather than counted here. |
| 6 | The Tools page shows the measured size against the budget at 1280 and 390. | PASS | The summary renders `Tool definitions: <measured> of a <goal> goal for a new chat` from the payload, with an over-goal state that says a surface over the goal still runs (`ToolsSettings.svelte:93-98`). The 1280 capture reads "11 KiB of a 96 KiB goal": the page previews the **new-chat** surface — 10 active tools in this install — which is a subset of the every-fact-true fixture that measures 30,147 bytes in the table above. `web/e2e/tools-m006.spec.ts` asserts the summary at 1280x900 and at 390x844, and both captures were read back. M006's spec is the gate for this item because the two milestones share the page. |
| 7 | The full Rust and web gates pass, and the regenerated client contract is green. | PASS | See `## Gates`; every command was run on the tree that became `14bdef5`. |

## Gates

Run in `/Users/davidbowman/projects/eggui` on the working tree that was then
committed unchanged as `14bdef5`.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,037 passed, 0 failed, 6 ignored (290.79 s). |
| `cargo test -p eggui-store -- --test-threads=1` | 335 passed, 0 failed (93.64 s). |
| `cargo test -p eggui-integrations -- --test-threads=1` | 47 passed, 0 failed (1.34 s). |
| `cargo test -p eggui-core -- --test-threads=1` | 23 passed, 0 failed. |
| `cargo run -p eggui-core --bin client-api-schema` | rewrote the file identically: `git diff` on the schema is empty after the run, so the checked-in contract matches the server's types. |
| `npm --prefix web run check` | 0 errors, 0 warnings; it runs `check:client-api-types` first, which was independently green. |
| `npm --prefix web run test` | 1,083 tests across 109 files passed. |
| `npm --prefix web run build` | succeeded (6 s). |
| Browser gate, isolated port 4,180 | `tools-m006.spec.ts`, `settings-mobile.spec.ts` and `tools-m001.spec.ts` pass. The owner's instance on 4,173 was never used or restarted. |

## Deviations recorded

1. **`InvalidRequestOptions` is a sixth variant the plan did not list.** §5 named
   five. The next-sequence, temperature, reasoning-effort and empty-tools-array
   checks had no honest class among them — they are request-option faults, not
   connection faults and not definition faults — so they got one, with its own
   code (`invalid_request_options`) and message. It is additive; no planned
   variant was changed or removed. It is **not** in the wake retry table: an
   unlisted code is not retryable, so its behaviour is already terminal, but the
   sidebar's newest-wake query does not report it. That is the one place this sixth
   code is less visible than the five §5 asked for, and it is recorded rather than
   smoothed over.
2. **The soft budget is bytes, not tokens.** §13's first stop condition is
   respected: no provider-specific tokenizer was introduced, and the closure does
   not convert the goal into tokens.
3. **The over-budget activity has no test** (acceptance 3). Recorded rather than
   claimed.
4. **M005 and M006 landed in one commit.** Process divergence from §5's
   one-milestone-per-implementation-commit expectation, forced by overlapping
   files. Both plans, matrices and records are separate and each cites the same
   commit.
5. **The page's measurement is a preview surface, not a run's.** `preview_surface`
   resolves the set for a new chat and measures it with the round's builder; it
   does not observe a live run. The line therefore describes what a new chat
   will start with, which is what the plan asked for.

## Known limits

- **No live run at 35+ definitions.** Acceptance 1's end-to-end half is unproven.
  The refusal that caused the original failure is gone, and every gate that can be
  run without the owner's credentials passes.
- **The soft goal is advisory.** Over it, a run proceeds and records one event.
  Nothing is trimmed, because trimming silently removes capability. A future
  milestone (Tools M007) is what makes the surface proportional instead.
- **Bytes are not tokens.** A definition's token cost depends on the provider's
  tokenizer; the measured 117 tokens per definition is one provider's rate.
- **Owner-added definitions are measured but not bounded per source.** Plugin and
  MCP definitions are appended after resolution (`main.rs:17284` onward) and are
  now included in the measurement and in the hard refusal, but the per-source caps
  (64 each) still do not bound their sum.
- **The M001 Tools-page captures now predate the grouped page.** They were
  re-rendered by this session's browser runs and restored rather than committed,
  because they are M001's evidence of the page as it was then. M006's captures are
  the current ones.

## Handoff

Tools M006 became ready when this closed and is closed on the same commit. Tools
M007 remains blocked on the ADR its plan requires; that ADR is now written as
[ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md), **proposed** and
awaiting the owner's acceptance. No corrective plan is opened by this record: the
two evidence gaps above are gaps in what was run, not defects in what was built.
