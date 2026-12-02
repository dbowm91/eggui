# Tools M002 — Tool result integrity and disclosure: closure record

Status: **closed**, with the live Eggsearch check from the plan's §10 not run and
stated below. Implemented in the uncommitted working tree on 2026-12-02; commit
pending. No schema.

Plan: [002-tool-result-integrity](../../implementation/tools/002-tool-result-integrity.md).
Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Decisions: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the search payloads), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the
catalog this repairs), [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(the brief whose upstream flags were already disclosed).

Baseline: the plan records `e11d6f7`, schema 60. The work sits on branch
`feat/reconcile-agent-web-memory-20261122` in the uncommitted working tree; no
commit hash exists for it yet. The tree also carries unrelated milestones,
including an untracked `crates/eggui-store/migrations/0061_memory_episode_fts.sql`;
M002 itself adds no migration.

## Implementation scope

- **Helper.** `bounded_tool_payload(text, limit, hint)` at
  `crates/eggui-server/src/main.rs:8260`. It returns the text unchanged when it
  fits. Otherwise it retains the largest prefix whose characters plus the marker
  fit the limit, prefers the last newline when that keeps at least half the
  budget, refuses to split a `[source:` or `URL:` line, and appends exactly one
  line: `[tool result truncated: {shown} of {total} characters shown. {hint}]`.
  The marker itself is counted inside the limit.
- **Hints.** Four constants at `main.rs:8224-8227`: `WEB_SEARCH_TOOL_PAYLOAD_HINT`,
  `KNOWLEDGE_BRIEF_TOOL_PAYLOAD_HINT`, `WEB_FETCH_TOOL_PAYLOAD_HINT` and
  `MEMORY_SEARCH_TOOL_PAYLOAD_HINT`.
- **Branch registry.** `MODEL_FACING_TOOL_PAYLOAD_BRANCHES` at
  `main.rs:8240-8257` pairs each of the four branches with its existing limit and
  hint. It is `#[cfg(test)]`.
- **Call sites.** The four existing cuts now call the helper:
  `memory_search` at `main.rs:14370` with `MEMORY_SEARCH_PAYLOAD_LIMIT`
  (8 KiB, `main.rs:8229`), `web_search` at `main.rs:14741`,
  `knowledge_brief` at `main.rs:14923`, and `web_fetch` at `main.rs:15158`
  (all three at `MAX_TOOL_PAYLOAD_CHARS = 12_000`, `main.rs:94`). The existing
  per-URL `truncate_payload` is kept for fetch bodies; the helper bounds the
  assembled fetch payload.
- **Research result.** The plan's §5 enumerated four call sites, but the research
  tool result is also model-facing, so it is bounded too:
  `build_research_fanout_message` (`main.rs:10011`) and
  `build_research_tool_message` (`main.rs:10063`) both end in
  `bounded_tool_payload(..., MAX_RESEARCH_TOOL_CHARS, RESEARCH_TOOL_PAYLOAD_HINT)`
  with `MAX_RESEARCH_TOOL_CHARS = 8_000` (`main.rs:157`). The new
  `build_research_tool_message_uncapped` (`main.rs:10072`) lets the
  single-bundle-with-gaps path assemble first and cut once, so the nested double
  cut is gone and exactly one marker appears.
- **Docs.** `architecture/tools.md:8` states the one-marker rule, the
  line-boundary preference and the citation/URL safety rule.
  `architecture/search-integration.md:59` adds that a transport-level cut follows
  the same in-payload disclosure rule as the upstream brief flags.

## Requirements to evidence

Plan §12, all six items.

| # | Acceptance | Status | Evidence |
|---|---|---|---|
| 1 | No model-facing tool result ends with a silent `.chars().take(...)`. | PASS | All four branches call the helper. `bounded_tool_payload_branch_registry_covers_dispatch_and_maximal_payloads` (`main.rs:30502`) asserts zero `.chars().take(` occurrences in `execute_tool_calls_sequential` and in both research builders, and asserts each registered branch contains `bounded_tool_payload(`. |
| 2 | An over-limit result carries one marker naming shown and total characters and a tool-specific next step. | PASS | Helper tests at `main.rs:30376` (one over) and `:30407` (marker counted inside the limit); per-branch tests `web_search`/`knowledge_brief`/`web_fetch`/`memory_search_tool_payload_truncation_is_disclosed` (`main.rs:30437, 30442, 30447, 30452`) go through `assert_tool_payload_branch_truncation` (`:30414`). `research_single_bundle_transport_cut_counts_gaps_once` (`:30629`) asserts exactly one marker. |
| 3 | A retained `[source:ID]` token is never partial. | PASS | `web_search_tool_payload_truncation_keeps_citations_intact` (`main.rs:30566`) asserts the retained prefix ends on a newline, keeps the complete `[source:complete_1]` token and drops the card that would be split; the helper backs up to a line boundary or to the start of a `[source:`/`URL:` line. |
| 4 | The existing knowledge-brief upstream notes still render when both cuts apply. | PASS | `knowledge_brief_transport_cut_preserves_upstream_disclosures` (`main.rs:42090`) builds a brief with `budget_exhausted` and `truncated` both set, cuts the payload one character short, and asserts "more matching developments", "clipped by the upstream character budget" and "tool result truncated:" all appear together. |
| 5 | The full gate set passes, and the live check shows a marked payload. | PARTIAL | Every listed gate passes (below). The live Eggsearch check in §10 was not run, so the "live marked payload" half is NOT RUN. |
| 6 | No tool budget, handler or stored transcript shape changes. | PASS | The bounds are unchanged: `MAX_TOOL_PAYLOAD_CHARS = 12_000` (`main.rs:94`), `MEMORY_SEARCH_PAYLOAD_LIMIT = 8 * 1024` (`main.rs:8229`), `MAX_RESEARCH_TOOL_CHARS = 8_000` (`main.rs:157`). The change is a pure string transform at the result boundary: the four handlers keep their names, arguments and result JSON shape. M002 adds no migration, route or setting. |

## Gates

Run by the parent on the final tree. The tree is uncommitted, so there is no
commit to name.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,023 passed, 0 failed, 6 ignored. |
| `cargo test -p eggui-store -- --test-threads=1` | 334 passed, 0 failed (run earlier in the same wave). |
| `cargo test -p eggui-server tool_payload` | 12 passed, 0 failed. |
| `cargo test -p eggui-server research` | 67 passed, 0 failed. |

The twelve `tool_payload` tests are the five helper tests, the four per-branch
tests, the branch-registry test, the citation-safety test and
`fitting_research_tool_payload_is_unchanged` (`main.rs:30680`).

## Deviations recorded

1. **The research result was bounded although §5 named four call sites.** §12
   acceptance 1 says no model-facing tool result may end in a silent cut, and the
   research result is model-facing. Leaving it raw would have failed the
   acceptance criterion. This is a plan defect corrected during implementation,
   not a defect in the delivered work.
2. **The nested double cut was removed.** The single-bundle-with-gaps path now
   assembles with `build_research_tool_message_uncapped` and applies the bound
   once; previously the inner builder cut and the outer builder cut again, which
   could have produced two markers or a marker inside the retained text.
3. **The enumeration guard is split.** It counts `bounded_tool_payload(` in the
   sequential dispatcher and separately asserts the two research builders,
   because those builders live outside `execute_tool_calls_sequential`.

## Known limits

- **The §10 live check was not run.** No live Eggsearch/provider session was used.
  The marker is proven on synthetic maximal payloads only; a real eight-card
  search and a real `knowledge_brief` were not inspected.
- **The enumeration guard is a source-text test** over `include_str!("main.rs")`.
  It sees the inline branches in `execute_tool_calls_sequential` plus the two
  named research builders. A future payload branch that lives in another builder
  still needs manual registration; the test cannot discover it.
- **Two cuts can legitimately coexist on `web_fetch`.** Each per-URL body still
  goes through `truncate_payload`, which appends `…`; the assembled payload then
  gets the transport marker. The body cut is per URL and the transport cut is the
  backstop, so a payload can carry both.
- **The helper assumes the limit fits its marker.** The
  `expect("tool payload limit must fit its truncation marker")` holds for every
  current limit (8 KiB, 12 KiB, 8,000 characters); a much smaller future limit
  would panic rather than silently emit an oversized marker.

## Handoff

[Tools M003](003-concurrent-tool-execution.md) extracts the handlers that call
`bounded_tool_payload`; the branch-registry test keeps the same four branches
registered after that extraction. No follow-up is required for M002.
Recommendation: **closed** for code, tests and gates, with the live check listed
as the one unrun evidence item.
