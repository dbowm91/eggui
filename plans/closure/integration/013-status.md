# Integration M013 Closure — M008 citation-audit corrective pass

Status: **closed** (2026-11-10)

Plan: [Integration M013](../../implementation/integration/013-m008-audit-corrective.md)

Source defect record: [Integration M008 closure](008-status.md) — D1, D2, and the repair-budget limitation

ADR: [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md)

Baseline: `main` at `87c3c58`, SQLite schema 21, plus the uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001, Library M001, and Integration M008 working tree. No commit was made; the uncommitted tree is preserved.

## Summary

M013 fixes the three defects the M008 live scorecard proved, without changing any quality gate, threshold, writer prompt, or report format:

- **D1:** `audit_report` strips `[source:…]` tokens before numeric extraction. Citation tokens are still used for citation coverage and unknown-ID checks, so a `src_<hex>` ID can never become a numeric mismatch while a genuine unsupported number in the same sentence is still flagged.
- **D2:** the report parser tracks a heading stack and evaluates `is_factual_section` against the joined path. An uncited paragraph under `## 4. Findings and Analysis` → `### 4.1 …` is now counted.
- **D3:** `REPAIR_TIMEOUT_SECS` is 120 seconds and the repair call is `min(120 s, remaining verification reserve)`. No other budget changed.

The M008 status stays `closing — scorecard shortfall`, its scorecard numbers and thresholds are unchanged, and the live shortfalls remain recorded.

## Requirements and evidence

| Requirement (plan §3, §4, §6) | Evidence |
|---|---|
| D1: strip citation tokens before numeric extraction; keep them for coverage and unknown-ID checks | `crates/eggui-server/src/research_audit.rs` — `numeric_tokens(&remove_citations(&sentence))`; `citations(&sentence)` still drives coverage and unknown IDs; an inline comment states an ID is never numeric evidence |
| Acceptance 1: a report whose only digits are in `[source:src_…]` tokens yields zero numeric mismatches | `research_audit::tests::hex_citation_ids_are_not_numeric_evidence` (zero mismatches, audit passes) |
| Acceptance 2: a genuine unsupported number in a cited sentence is still flagged | `research_audit::tests::genuine_unsupported_number_next_to_a_hex_id_is_still_flagged` (flags `9,999`, no hex fragment) |
| D2: heading stack; ancestor Findings/Discussion/Results/Analysis/Implication applies under subsections | `heading_stack: Vec<(usize, String)>` in `audit_report`; `paragraph_section` is the joined `ancestor > … > current` path |
| Acceptance 3: an uncited paragraph under `## 4. Findings and Analysis` → `### 4.1 …` is counted; a cited one is not | `research_audit::tests::uncited_paragraph_under_a_nested_factual_subsection_is_counted` (1 uncited; issue names `4.1 concurrency`; cited `4.2` not counted) |
| Acceptance 4: nested and skipped heading levels behave deterministically; fences and resets work | `heading_level_jumps_reset_the_section_path` (levels 3→4→3→2→4, 4 uncited, `## 5. Method` excluded); `fenced_code_headings_do_not_change_the_section_path` |
| Stop condition: heading-stack tracking does not change existing single-heading fixtures | All pre-existing `research_audit` tests pass; `m008_fixture_regression_metrics` still reports `seeded_audit_detected=5/5 clean_false_positive=0` |
| D3: `REPAIR_TIMEOUT_SECS = 120`; repair is `min(120 s, remaining verification reserve)`; no other budget change | `deep_research.rs` constant + doc comment; `main.rs` calls `stage_budget(report.verification_deadline, 120 s)`; `tests::repair_budget_is_min_of_two_minutes_and_the_verification_reserve` covers no-deadline, short reserve, long reserve, and expired reserve; `VERIFIER_TIMEOUT_SECS` and every other budget constant are untouched |
| Read-only re-score of the ten stored live reports; no provider or Eggsearch call; report text unmodified | Re-score inputs verify against `results.json` `report_sha256` (all ten match); no network call was made; §“Stored live-report re-score” |
| No threshold, writer prompt, planner/cards/PDF/export, ordinary-search, or M008 scorecard change | No edits to `research_paper` verification rules, prompts, planner, cards, PDF, or export; M008 aggregates/thresholds untouched; `verified` still means verifier returned + audit passed |
| Full Rust gate passes | §“Verification” — fmt, clippy, 541 workspace tests, both focused suites |
| No schema migration, no new provider path, no web-visible behavior | schema 21; no store change; no web file changed; no browser gate required |

## Fixes

### D1 — citation IDs are not numeric evidence

`audit_report` counts a claim's numeric tokens from `remove_citations(&sentence)` while the same sentence still supplies its `[source:ID]` list to the coverage and unknown-ID checks (`crates/eggui-server/src/research_audit.rs`). `remove_citations` already existed for sentence segmentation; it removes only well-formed evidence IDs, so malformed `[source:…]` markup is not silently hidden.

The two regression tests are the plan's stop-condition pair: the first proves a `src_9778070202700542`-only report has zero numeric mismatches and can pass; the second proves `9,999` beside `[source:src_b605caf35cbbf8a8]` is still flagged and no hex fragment (`605`) appears.

### D2 — heading path for the uncited check

The parser now keeps `(level, lowercased text)` entries. On a heading it pops every entry at the same or deeper level, pushes the new heading, and joins the remaining path with ` > `. Paragraphs inherit the path when they start. Level changes, jumps in either direction, and a reset at a shallower heading are deterministic; fenced code is skipped exactly as before, including headings inside a fence. `in_references` remains a property of the current heading, so reference collection is unchanged.

`is_factual_section` is unchanged in what it matches; it now receives the joined path, so an ancestor marker keeps applying under a nested subsection.

### D3 — repair budget

`REPAIR_TIMEOUT_SECS` is raised from 60 to 120 (`crates/eggui-server/src/deep_research.rs`). The caller already expresses the required clamp through `stage_budget(report.verification_deadline, 120 s)`, which is `min(cap, deadline − now)` and is checked for zero before the repair starts; M013 adds the regression test rather than a second clamp. `VERIFIER_TIMEOUT_SECS` remains 180 and no other reserve or cap changed.

## Stored live-report re-score (read-only)

Inputs: the ten `.md` files in `plans/closure/integration/008/live/`. Each SHA-256 equals the `report_sha256` in `results.json` (all ten match), so the re-score is over the exact stored report text. No file was written, no provider or Eggsearch call was made, and the reports/PDFs were not modified.

Method: the fixed `audit_report` was invoked over each report with an evidence map containing the report's own cited IDs and empty card text. Every live citation was a known Eggsearch ID (`unknown_citations = 0` in the recorded product audit), so this reproduces the citation-coverage check exactly for the uncited count. Because empty text supports no number, the same call also yields the exact set of numeric tokens the fixed audit examines: it is the plan's citation-stripped token set, with no ID fragments.

### Numeric pre/post

| Task | Pre-fix product mismatches | Post-fix mismatches (live strip recheck) | Fixed-audit tokens examined |
|---|---:|---:|---:|
| broad-rust-runtimes | 575 | 1 | 45 |
| sqlite-wal | 289 | 1 | 87 |
| broad-postgres-sqlite | 326 | 1 | 62 |
| narrow-crdt | 288 | 0 | 25 |
| current-local-ai | 377 | 5 | 65 |
| entity-python-packaging | 545 | 9 | 96 |
| broad-ssg-frameworks | 650 | 0 | 118 |
| entity-vector-databases | 640 | 0 | 38 |
| contested-pdf-archival | 342 | 5 | 38 |
| current-rust-2024 | 404 | 11 | 105 |
| **Total** | **4,436** | **33** | **679** |

The fresh fixed-audit run examines exactly the recorded citation-stripped count, 679 tokens (45/87/62/25/65/96/118/38/38/105 per task), and zero citation-ID fragments. The 33 mismatch split is the M008 live recheck (`results.json` `markdown.numeric_mismatches`), which applied the same strip-then-check-cards rule. The live card excerpts were not retained in the repository, so a fresh support classification cannot be made from the stored artifacts alone; §“Known limits” records that.

The pre-fix total reproduces the M008 record: 4,436 mismatches across 1,048 checked claims, with all ten reports forced to `draft`.

### Uncited factual paragraphs pre/post

| Task | Pre-fix product uncited (last heading) | Post-fix fixed audit uncited / factual paragraphs |
|---|---:|---:|
| broad-rust-runtimes | 0 | 0/27 |
| sqlite-wal | 0 | 0/31 |
| broad-postgres-sqlite | 0 | 11/34 |
| narrow-crdt | 0 | 5/24 |
| current-local-ai | 0 | 4/31 |
| entity-python-packaging | 0 | 0/25 |
| broad-ssg-frameworks | 0 | 0/30 |
| entity-vector-databases | 0 | 2/33 |
| contested-pdf-archival | 1 | 6/26 |
| current-rust-2024 | 0 | 2/33 |
| **Total** | **1** | **30/294 (10.2%)** |

The fixed audit counts 30 uncited factual paragraphs, not the M008 hierarchy-aware 31. The difference is one fenced ` ```chart ` JSON payload in `entity-python-packaging` under `4.3 Performance`: the M008 Python metric appended fenced content as paragraph text, while the product audit has always skipped fenced code. A read-only replica of the audit's paragraph walk (same heading stack, fence skip, and 40-alphanumeric-character threshold) reproduces every per-task uncited count and the 294 denominator. The fixed audit is therefore the intended rule; the M008 scorecard's recorded 31/295 and its failing 10.5% remain unchanged as the historical measurement.

Uncited factual paragraphs remain far above the ≤5% gate (10.2%); this pass corrects the audit, not report content quality.

## Verification

Commands were run from `/Users/davidbowman/projects/eggui`.

```text
cargo fmt --all -- --check
  PASS (exit 0)

cargo clippy --workspace --all-targets -- -D warnings
  PASS (exit 0; no warnings)

cargo test --workspace --all-targets -- --test-threads=1
  PASS (exit 0)
  eggui-core         13 passed
  eggui-integrations 25 passed
  eggui-server      373 passed
  eggui-store       130 passed
  total             541 passed; 0 failed; 0 ignored

cargo test -p eggui-server research_audit -- --test-threads=1
  PASS — 12 passed; 0 failed; 0 ignored (361 filtered out)

cargo test -p eggui-server deep_research -- --test-threads=1
  PASS — 25 passed; 0 failed; 0 ignored (348 filtered out)

cargo test -p eggui-server m008_fixture_regression_metrics -- --nocapture --test-threads=1
  PASS — 1 passed; 0 failed (372 filtered out)
  M008 fixture metrics: planner_cases=10 valid_accepted=4/4 invalid_rejected=6/6
  fallback_queries=8 fallback_rubric_coverage=3/3 discovery_s=660 writing_s=900
  verification_s=1140 total_s=1200 cards=2 navigation_selected=0 decisive_selected=true
  heading_cards=1 near_distance=2 distinct_distance=27 collapsed=1 independent_domains=2
  seeded_audit_detected=5/5 clean_false_positive=0
```

No browser gate was run: this is a server-only audit and budget fix with no web-visible behavior, label, API shape, or fixture change. The M008 browser evidence remains valid. `npm --prefix web run check` and `npm --prefix web run test` were not run for the same reason.

## Invariants

- The audit remains deterministic and bounded (`MAX_ISSUES` and issue-length caps unchanged).
- A citation ID is never numeric evidence; a malformed `[source:…]` token is not treated as a citation.
- An ancestor factual heading applies to its subsections.
- A repair never starts after its deadline; the clamp is `min(120 s, remaining verification reserve)`.
- `verified` still requires a verifier return plus a passing audit; `research_paper` demotion is unchanged.
- No gate threshold, prompt, planner, cards, PDF, export, or ordinary-search change.
- No schema migration; schema remains 21.

## Known limits

- **Numeric support split is a live-run measurement, not a fresh evidence check.** The ten live card excerpts (up to three cards/source) were never persisted in the repository; only `results.json` aggregates, `judge.jsonl` claim excerpts, and the reports/PDFs survive. The fixed audit's fresh run proves the exact examined token set (679) and zero citation-ID fragments, and the recorded strip recheck supplies the 33 unsupported tokens. A partial evidence reconstruction from `judge.jsonl` over-flags tokens whose source excerpt was truncated or absent, so it is not used as a substitute. If a future pass needs a fully evidence-based re-score, it must persist the audit evidence with the live record.
- The audit remains a deterministic heuristic: it proves citation presence, paragraph coverage, numeric/date support, and reference shape, not semantic entailment. `verified` is still “verifier returned and audit passed”.
- The M008 scorecard's 31/295 includes one fenced chart paragraph that the product audit correctly skips; the historical number is retained and the gate still fails at 10.2% on the corrected count.
- The repair may now consume up to 120 seconds of the verification reserve. The call is clamped and skipped at zero remaining, but a long repair can still leave only the fixed PDF/commit reserve.
- `plans/implementation/integration/008-exhaustive-deep-research.md` and `plans/adrs/ADR-0013-exhaustive-deep-research.md` retain their historical “60-second repair” text as pass-2 records; `architecture/search-integration.md` was updated to the current 120-second, reserve-clamped behavior.

## Files changed or created

Server:

- `crates/eggui-server/src/research_audit.rs` — D1 numeric extraction, D2 heading stack, five focused tests.
- `crates/eggui-server/src/deep_research.rs` — `REPAIR_TIMEOUT_SECS = 120` with the clamp contract documented.
- `crates/eggui-server/src/main.rs` — regression test for the existing `stage_budget` clamp (no production change).

Documentation and plan:

- `architecture/search-integration.md` — current audit-repair ceiling and reserve clamp.
- `plans/closure/integration/013-status.md` (this record).
- `plans/closure/integration/008-status.md` — D1/D2/D3 post-fix entries and the pre/post diagnostic; status, scorecard, and thresholds unchanged.
- `plans/implementation/integration/013-m008-audit-corrective.md` — status line closed.

No commit was made. The uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001, Library M001, and Integration M008 work is preserved.
