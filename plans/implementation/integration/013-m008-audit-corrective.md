# Integration M013 — M008 citation-audit corrective pass

Status: **closed** (2026-11-10) — D1/D2/D3 fixed, focused tests and the full Rust gate pass, and the ten stored reports were re-scored read-only. See [013-status](../../closure/integration/013-status.md).

Repository baseline: `87c3c58` with the uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001, Library M001 and Integration M008 working tree; schema 21. Preserve all of it. Do not rewrite the M008 closure.

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md). Applicable ADRs: [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md). Process: [planning process](../../003-planning-process.md) §5.

Primary class: correctness fix with verification-integrity invariants.

## 1. Why this plan exists

The M008 live scorecard measured two §14 gates below target (citation precision 81.0%, uncited factual paragraphs 10.5%) and proved two defects in `crates/eggui-server/src/research_audit.rs`. The M008 fixture suite missed both because every seeded citation ID was a short alphanumeric token with no digits, and every seeded report used a single-level `##` heading. A third live limitation is the 60-second repair budget: 8/10 live repairs timed out.

This plan fixes the two audit defects and the repair budget only. It does not lower, retarget or hide the M008 quality gates. The content-quality shortfalls remain recorded as M008 limits.

## 2. Defects and evidence

- **D1 — citation IDs parsed as numeric evidence.** `audit_report` calls `numeric_tokens(&sentence)` while the sentence still contains trailing `[source:src_<hex>]` tokens (`crates/eggui-server/src/research_audit.rs:85`). `sentences()` deliberately re-attaches a trailing citation fragment, and `research_paper` has already rewritten report citations but the audit runs before that rewrite on the stored text. Live evidence: 4,436 product mismatches across 1,048 claims; after removing citation tokens, 33/679. Every live report was forced to `draft`, so `citation audit passed` could never appear.
- **D2 — the uncited check ignores subsection headings.** `audit_report` tracks `paragraph_section` as the last heading only (`research_audit.rs:35`, `:295`), and `is_factual_section` matches markers in that one string (`:210`). A report with `## 4. Findings and Analysis` and `### 4.1 Concurrency` therefore reports `0` uncited paragraphs; the hierarchy-aware count is 31/295 (10.5%).
- **D3 — repair budget.** `REPAIR_TIMEOUT_SECS = 60` (`deep_research.rs:53`) versus a measured verifier median of 58.5 s in M007; 8/10 live audit repairs timed out, so flagged claims were not repaired before the draft was committed.

## 3. Expected changes

- `crates/eggui-server/src/research_audit.rs`: strip citation tokens before numeric extraction while keeping them for coverage/unknown-ID checks. Track a heading stack (level + text) per paragraph; `is_factual_section` evaluates the joined path so an ancestor `Findings`/`Discussion`/`Results`/`Analysis`/`Implication` keeps matching under nested subsections. Reset the stack correctly on level changes and skip fenced code as today.
- `crates/eggui-server/src/deep_research.rs`: raise `REPAIR_TIMEOUT_SECS` to 120 and clamp the call to the remaining verification reserve, so a repair never starts past its stage deadline. No other budget changes.
- Tests: a `src_<hex>` citation containing digits yields zero numeric mismatches; a hex ID fragment adjacent to a real unsupported number still flags the number; a nested `## 4. Findings` / `### 4.1` uncited paragraph is counted; a nested cited paragraph is not; deeper levels and level jumps behave; existing single-heading fixtures keep their results.
- Closure: re-score the ten stored live reports' stored Markdown with the fixed audit (a read-only recompute; no new provider calls) and record the post-fix numeric/uncited counts against the pre-fix counts. Update `plans/closure/integration/008-status.md` D1/D2/D3 entries and add the post-fix diagnostic. M008 status stays `closing — scorecard shortfall`; this plan does not close it.

## 4. Invariants and non-goals

Invariants: the audit remains deterministic and bounded; a citation ID is never numeric evidence; an ancestor factual heading applies to its subsections; the repair never starts after its stage deadline; `verified` still requires a verifier return plus a passing audit; no gate threshold changes; no report text is altered by the re-score.

Non-goals: semantic claim-support detection or a production LLM judge; writer-prompt changes; re-running the ten live tasks; raising any quality gate; ordinary search, budget profiles, planner, cards, PDF layout or M012 export work.

## 5. Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
cargo test -p eggui-server research_audit -- --test-threads=1
cargo test -p eggui-server deep_research -- --test-threads=1
```

Closure requires the focused tests, the full Rust gate, the stored-report re-score table, and the updated M008 closure diagnostic. No browser gate is required for a server-only audit fix; the M008 browser evidence remains valid.

## 6. Acceptance

1. A report whose only digits appear inside `[source:src_…]` tokens yields zero numeric mismatches.
2. A genuine unsupported number in a cited sentence is still flagged.
3. An uncited paragraph under `## 4. Findings and Analysis` → `### 4.1 …` is counted; a cited one is not.
4. Nested and skipped heading levels behave deterministically.
5. The repair call respects `min(120 s, remaining verification reserve)`.
6. The full Rust gate passes; M008's thresholds are unchanged and its scorecard shortfall remains recorded.

## 7. Stop conditions

- Stop if stripping citation tokens would also hide a genuine numeric claim inside the citation markup.
- Stop if heading-stack tracking changes results for existing single-heading fixtures.
- Stop if the re-score cannot reproduce the stored reports deterministically.
- Stop if any fix requires changing M008's thresholds or the audit's meaning of `verified`.

## 8. Closure and handoff

Record a requirements-to-evidence matrix, the exact commands/results and the pre/post re-score table in `plans/closure/integration/013-status.md`. Update the M008 closure's defect entries and the M008 plan status line only to reflect the corrective record; M008 remains `closing — scorecard shortfall` because the content-quality gates are still below target. Hand off to Integration M012 once the audit fields are frozen.
