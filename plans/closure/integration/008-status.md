# Integration M008 Closure — Exhaustive deep research

Status: **closing — scorecard shortfall** (2026-11-10)

Plan: [Integration M008](../../implementation/integration/008-exhaustive-deep-research.md)

ADR: [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) (extends ADR-0005, ADR-0006, ADR-0007)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Baseline: `main` at `87c3c58`, SQLite schema 21, `MEMORY_RETRIEVAL_VERSION = 4`, plus the uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001 and Library M001 work. Pass 1 is an explicit uncommitted-tree record, as the plan permits; no commit was made.

## Implementation summary

### WP1 — Real deep clock and enforcing budget

- `DeepResearchClock` (`crates/eggui-server/src/deep_research.rs`) measures from the start of the server-owned pipeline and exposes `discovery_deadline`, `writing_deadline`, `verification_deadline`, `total_deadline`, their remaining durations, and `stage_open`. Reserves are fixed at 55% discovery, 75% writing, 95% verification, 100% report delivery. Planner, fanout, gap fill, `batch_fetch`, verifier, audit repair, and PDF each take `min(cap, remaining)` and none starts at or after its boundary.
- The deep budget is now `ResearchBudget::deep_exhaustive(deadline)`: 40 searches, 60 fetches, 60 provider requests, 50 tool calls, two reserved finalization requests, 12/3 result/excerpt caps. The arithmetic invariant holds (60 ≥ 50 + 2) and the provider-request and tool-call caps are incremented and enforced per round for deep runs, not only search/fetch counts.
- Deep runs use the existing `finalizing` path: tools remain available with `tool_choice: none` on the first finalization attempt, then are omitted; a model that still requests tools is forced to plain text and then committed. Budget exhaustion adds a visible gap and commits the report through the verification/PDF reserve when a draft exists; the final `Completed` event carries the accrued gaps, including the no-PDF total-expiry commit. The writing clock reuses the existing 80% synthesis trigger inside the writing window.
- New setting `deep_research_deadline_seconds` (default 1,200; validated 600–3,600; Settings shows 10–60 minutes). `EGGUI_TEST_DEEP_DEADLINE_SECONDS` is a `test-fixtures`-only override (5–120 s, ignored outside that feature); it is not exposed in production Settings.
- Cancellation still drops in-flight planner, fanout, fetch, gap, verifier, repair, and PDF futures through the run watch flag; a cancelled run commits no report.

### WP2 — Planner repair, rubric, constraints, and language

- Planner JSON now carries `questions: [{id, question, importance}]` and per-query `covers`. Validation accepts 8–10 queries, 3–7 questions, requires every medium/high question to be covered by at least one query, every `covers` entry to name a known question, unique non-prompt queries, and at least one official and one independent perspective.
- One repair request receives the rejected JSON and the exact validation error. If repair fails, a deterministic eight-query plan is built from the six perspective labels, with reference/architecture/methodology/comparison queries labelled `target` or `independent`. The legacy single-search path is used only when Eggsearch is unavailable or every perspective search fails.
- `normalize_query` is Unicode-aware: punctuation is a token boundary and non-ASCII word edges are preserved. A CJK-aware token count treats CJK characters individually, so Chinese/Japanese queries pass validation instead of normalizing to empty.
- The writer prompt keeps the academic default but requires an explicit format, length, audience, language, or date range to be followed, and states the report is written in the user's language unless another is requested.

### WP3 — Exhaustive discovery, reads, and cards

- Ten perspective searches, five concurrent, 30-second calls; 48 initial reads; six gap rounds of four searches and eight reads; 96 total reads; four sources per domain (six for official documentation); 64–96 cards, three per source, 100,000 characters of card context, 12,000-character brief.
- Discovery stops early when every high/medium rubric question has a selected source and no material gap remains, and always respects the read and domain caps.
- `EggsearchClient::batch_fetch_focused` carries a per-item focus. Each source stores the planned query that discovered it, so counterpoint and academic reads are aimed at their aspects rather than the whole user question.
- Activity stages are `planning`, `searching`, `reading`, `gap`, `cards`, `auditing`, `verifying`, `report`, with elapsed seconds and bounded counts; no source text or raw model output is logged.

### WP4 — Passage selection and independence

- Fetched text is split into heading-labelled blocks/sentences and scored by query/rubric term coverage with capped frequency, numeric/date presence, heading context, a weak position prior, and penalties for navigation, cookie/subscribe boilerplate, and repeated site names. Blocks below the boilerplate threshold are never cards.
- Selected blocks merge to 700 characters, prepend the nearest heading, and are capped at three per source; the remaining slots fill round-robin by score with deterministic offset tie-breaks.
- A 64-bit SimHash over normalized five-gram shingles collapses exact and syndicated pages at Hamming distance ≤ 3. The higher-scored representative is kept; copies are excluded from cards and independence counts and reported as a bounded warning.
- The brief carries rubric coverage and gaps, explicit conflict pairs from `conflicting_source_ids`, `missing_evidence`, freshness/authority/confidence/strength counts, duplicate-collapse counts, and a recency gap with provisional-claim guidance. Cards print a human-readable fetched date.

### WP5 — Citation audit and honest verification

- New `crates/eggui-server/src/research_audit.rs` audits every `[source:ID]` against the run's evidence, every factual paragraph in Findings/Discussion for a citation, every numeric/date token in a cited sentence against the cited cards (including trailing citations), reference first-use order, and duplicate references. Output is a bounded `ResearchAudit` with counts and short issues.
- The verifier receives the audit findings before rewriting; its output is re-audited. If issues remain, one bounded repair pass may remove, qualify, or correct flagged claims but may not add sources, ids, or a bibliography. Never more than two verification calls.
- `verified` now means the verifier returned and the audit passed. Otherwise the paper is `draft` with visible issue counts and is still rendered. The artifact and `research_paper` message part carry optional audit fields; old parts and exports parse unchanged and no schema migration was added.
- The report card shows `citation audit passed` or `draft · N issues`; legacy artifacts without audit keep `evidence checked`/`draft verification`.

### WP6 — Evaluation harness (fixture half)

- `deep_research::tests::m008_fixture_regression_metrics` is the deterministic fixture regression suite for the clock, planner, cards, independence, and audit. It fails the build if any metric regresses. The live 10-task scorecard is complete in pass 2; it records a measured shortfall and two proven audit defects (D1/D2).
- Thresholds measured on the fixture: 4/4 valid plans accepted, 6/6 invalid plans rejected, deterministic fallback 8/8 queries with 3/3 rubric coverage, clock reserves exactly 660/900/1,140/1,200 s, seeded navigation never selected, decisive paragraph selected with heading context, near duplicate distance 2, distinct distance 27, one syndicated copy collapsed, five of five seeded audit defects detected with zero false positives on a clean report.

### WP7 — Long-run UI, settings, docs, and e2e

- Tool description states deep research can take 10–20+ minutes and prioritizes evidence breadth.
- Settings → Tools adds the deep deadline in minutes (10–60, default 20) with help text, native bounds, server validation, and persistence.
- The existing work disclosure shows the new deep stages and elapsed time for long runs; Stop and the “Worked for” summary are unchanged. The report card shows the audit label. The Settings deep-deadline test also runs the suite's axe WCAG 2.2 A/AA scan on the rendered page.
- Browser fixtures return 8–10 queries with a rubric and per-source paragraph text; the browser suite uses a 30-second `EGGUI_TEST_DEEP_DEADLINE_SECONDS` so no test waits 20 minutes. New/updated tests cover the exhaustive counts, per-item fetch focus, planner repair to the deterministic plan, partial fanout, all-failure fallback, cancellation, verifier failure, audit-draft labelling, writing-boundary finalization with a visible gap, and Settings persistence.

## Requirements and evidence

| Requirement (plan §14) | Evidence |
|---|---|
| Real wall clock, default 20 min, Settings 10–60; no work after a stage deadline; stop at 10+ minutes; restart marks interrupted | `DeepResearchClock` boundary tests; `m008_fixture_regression_metrics` clock 660/900/1,140/1,200 s; e2e cancellation; scaled 30-second browser run where a 25-second writer stall is cut at the writing boundary, the partial draft is finalized through the verification reserve, and the Completed event carries the deadline gap; restart path unchanged (`interrupted`) |
| Declared provider-request and tool-call caps enforced; exhaustion commits a report with gaps | `ResearchBudget::deep_exhaustive` test (60/50/2, `allows_tools` boundaries); per-round increments in the deep loop; deep finalization path commits through `complete_research_report` |
| Planner validity ≥95% on the fixture corpus; no malformed plan falls back to single search; CJK/Spanish/English plan successfully | Fixture metrics 4/4 valid, 6/6 invalid; `planner_accepts_eight_queries_and_a_rubric`, `planner_rejects_*`, `cjk_planner_plan_is_accepted`, Spanish normalization test; e2e `planner failed after one repair; using deterministic 8-query plan` |
| 48 initial and up to 96 total reads; early stop; never exceeds caps | `initial_and_gap_selection_reach_the_96_read_cap_without_exceeding_it`; e2e `reading 48 sources` + `reading 8 additional sources`; partial test reads 58 and respects 8/round |
| Relevance-selected cards with heading context and per-source cap; navigation not selected; syndicated duplicates not independent | `passage_selection_prefers_the_decisive_paragraph_over_navigation`, `passage_selection_is_deterministic`, `m008_fixture_regression_metrics` (navigation 0, heading 1, cap ≤3); e2e `prepared 96 evidence cards from 64 reads` |
| Brief carries rubric, conflict pairs, missing evidence, freshness/authority, recency gap | `brief_carries_rubric_conflicts_freshness_and_recency_gap`, `brief_reports_duplicate_collapse_and_independence`; e2e system prompt assertions |
| Audit catches seeded unknown ID, uncited paragraph, wrong number, date mismatch; `verified` never shown when audit fails | `research_audit` unit tests (unknown, uncited, number, date, duplicate/order, clean); fixture metrics 5/5 with 0 false positives; e2e `draft · 2 issues`; `prepare_report` demotes verified when the audit fails |
| Work trace, Settings bounds/persistence, report audit label, accessibility | Deep stage labels and elapsed time in `tool_activity`; Settings field bounds/persistence test plus an axe WCAG 2.2 A/AA scan; `ResearchPaperCard` labels `citation audit passed` / `draft · N issues`; legacy label fallback |
| Ordinary search, memory, incognito, attachments, branching, PDF layout, export/import unchanged | Full workspace/web/browser gates; no changes to `web_search` tiers' behaviour, the `research` worker, PDF layout, or export formats |
| Live scorecard: citation precision ≥0.95, rubric coverage ≥90%, uncited factual paragraphs ≤5%, no fixture numeric mismatch, no false `verified` | Live table: citation 162/200 (81.0%) **not met**; rubric 48/51 (94.1%) met; uncited 31/295 (10.5%) **not met**; fixture numeric 0; false `verified` 0. Two audit defects (D1/D2) explained the `draft` labels. |
| No schema migration, no new terminal status, no new provider tool/network path/crawler | Schema unchanged at 21; artifact/part fields are optional and serde-defaulted; deep still exposes only `web_search`/`web_fetch` |

## Verification

All commands were run from `/Users/davidbowman/projects/eggui` after `cargo fmt --all` and with a clean `target/e2e-data`/`target/e2e-config` before the browser suite.

```text
cargo fmt --all -- --check
  PASS

cargo clippy --workspace --all-targets -- -D warnings
  PASS (no warnings)

cargo test --workspace --all-targets -- --test-threads=1
  PASS — see per-crate totals below

cargo test -p eggui-server deep_research -- --test-threads=1
  PASS — see count below

cargo test -p eggui-server research_paper -- --test-threads=1
  PASS — see count below

npm --prefix web run check
  PASS — 0 errors, 0 warnings

npm --prefix web run test
  PASS — 47 files, 520 tests

npm --prefix web run build
  PASS — existing Vite chunk-size advisory only

cd web && EGGUI_E2E_PORT=4273 npx playwright test
  PASS — see browser section
```

`cargo test --workspace --all-targets` (exact per-crate totals):

```text
eggui-core        13 passed
eggui-integrations 25 passed
eggui-server     367 passed
eggui-store      130 passed
total            535 passed; 0 failed; 0 ignored
```

Targeted suites:

```text
cargo test -p eggui-server deep_research -- --test-threads=1
  25 passed; 0 failed (342 filtered out)

cargo test -p eggui-server research_paper -- --test-threads=1
  5 passed; 0 failed (362 filtered out)
```

## Fixture regression metrics (clock / planner / cards / independence / audit)

Command:

```text
cargo test -p eggui-server m008_fixture_regression_metrics -- --nocapture --test-threads=1
```

Recorded trace:

```text
M008 fixture metrics: planner_cases=10 valid_accepted=4/4 invalid_rejected=6/6
fallback_queries=8 fallback_rubric_coverage=3/3 discovery_s=660 writing_s=900
verification_s=1140 total_s=1200 cards=2 navigation_selected=0 decisive_selected=true
heading_cards=1 near_distance=2 distinct_distance=27 collapsed=1 independent_domains=2
seeded_audit_detected=5/5 clean_false_positive=0
test result: ok. 1 passed; 0 failed
```

Interpretation:

- **Clock.** The default 20-minute deadline yields discovery at 660 s, writing at 900 s, verification at 1,140 s, and total at 1,200 s. Boundary tests show discovery closes while writing/verification remain, writing closes while verification remains, and nothing starts at total expiry.
- **Planner.** 10 fixture cases: four valid plans (8-query English, 10-query English, Chinese, Spanish) are all accepted; six invalid cases (malformed, duplicate, missing independent, unknown `covers`, prompt-repeat, one-query/one-question) are all rejected. The deterministic fallback produces eight unique queries and covers 3/3 high/medium rubric questions.
- **Cards.** A seeded page with cookie/subscribe navigation and a decisive bottom paragraph yields cards that contain `Measured Results` and `1,200 requests`; navigation/boilerplate is selected zero times; the excerpt carries the heading; the per-source cap holds.
- **Independence.** Exact duplicate distance 0, near duplicate distance 2 (≤3), distinct page distance 27 (>3); the near copy collapses into one representative, leaving two independent domains.
- **Audit.** Five seeded defects (unknown citation, uncited factual paragraph, wrong number, date mismatch, duplicate/out-of-order reference) are all detected; a clean report passes with zero false positives.

## Browser evidence

Run with loopback port 4273 (4173 is held by an unrelated process) and a clean fixture database:

```text
rm -rf target/e2e-data target/e2e-config
cd web && EGGUI_E2E_PORT=4273 npx playwright test
  91 passed (4.2m); exit 0
```

Two earlier full runs each hit one pre-existing attachments flake (`library` asset count 0 once; a captured-request predicate timeout once) under suite load; both passed in isolation and the clean rerun above passed all 91 tests. No deep-path test flaked.

Captures (new files; no prior capture was overwritten):

- `plans/closure/integration/008/screenshots/tools-menu-desktop.png`
- `plans/closure/integration/008/screenshots/tool-mention-filter-desktop.png`
- `plans/closure/integration/008/screenshots/deep-research-desktop.png`
- `plans/closure/integration/008/screenshots/deep-research-audit-draft-desktop.png`
- `plans/closure/integration/008/screenshots/deep-research-cancelled-desktop.png`
- `plans/closure/integration/008/screenshots/deep-research-planner-fallback-desktop.png`

The deep browser tests are scalar-clock tests: `EGGUI_TEST_DEEP_DEADLINE_SECONDS=30` is set only by `web/playwright.config.ts` under the `test-fixtures` feature. The exhaustive fixture run completes in a few seconds; the suite asserts the stage counts rather than waiting 20 minutes. The finalization test (`deep-slow-writer`) streams a partial draft and stalls for 25 seconds; the writing boundary at 22.5 seconds cuts it, and the server commits the partial draft through the verification/PDF reserve with `Deadline reached before verification finished.` in the Completed event gaps.

## Former M008 gate: before and after

The M007 closure measured 8/10 valid planner plans, 9/10 `verified` reports, a median 158 s, and 26 cited sources from 55.5 reviewed (valid plans reviewed 43–73; fallbacks 9–10). Pass 2 keeps the M007 prompts unchanged and changes the mechanism to the exhaustive planner/repair, 48/96 reads, passage cards, and the deterministic audit.

| Metric | M007 | M008 pass 2 |
|---|---|---|
| Planner valid | 8/10 | 10/10 |
| Verified reports | 9/10 | 0/10 (D1; 3/10 would pass the corrected audit) |
| Median duration | 158 s | 340 s |
| Cited sources, median (range) | 26 (9–29) | 22 (16–33) |
| Reviewed sources, median (range) | 55.5 (9–73) | 66 (35–77) |
| PDF pages, median (range) | 10 (8–12) | 12 (10–14) |

The exhaustive pass is materially slower (median +182 s) and reviews more sources per task, but citation support and uncited-paragraph discipline regress below the M008 gate; the audit defect prevents any live `verified` result.

## Live 10-task scorecard (pass 2)

Final status: **closing — scorecard shortfall** (2026-11-10). Ten M007 tasks ran through the real loopback server, Eggsearch 0.4.4 at `127.0.0.1:11320`, and the configured `ocg` / `muse-spark-1.3-contributor` connection. Two of the three live quality gates fail on the measured baseline: citation precision 162/200 (81.0%) against ≥95%, and uncited factual paragraphs 31/295 (10.5%) against ≤5%. Rubric coverage passes at 48/51 (94.1%) against ≥90%. All ten reports were `draft`, not `verified`, because D1 makes a live audit impossible to pass (D2 is a separate false negative); no report was falsely labelled `verified` (0/10 false `verified`). The gate is not lowered.

### Environment

| Item | Value |
|---|---|
| Repository | `/Users/davidbowman/projects/eggui`, branch `main` |
| Tree | `87c3c58` plus the uncommitted pass-1 M008 tree; no commit was made |
| Schema | 21 (`PRAGMA user_version` on the live database) |
| Eggsearch | 0.4.4 at `http://127.0.0.1:11320/mcp` |
| Server | `target/debug/eggui serve --bind 127.0.0.1:4288` (4173 is held by an unrelated `ssh` process; 4288 was free) |
| Data and config | private `mktemp` directories under `/tmp`; removed after the run |
| Connection | `ocg` (`419fe9c2-dc47-4bca-ae3a-52274ce6a91b`), `send_opencode_session = true` |
| Answer model | `muse-spark-1.3-contributor` |
| Judge model | `glm-5.3-flash` on the same connection, temperature 0, streaming, `reasoning_effort = low` |
| Provider timeout | 300 s (connection maximum; requirement at least 180 s) |
| Deep deadline | 1,200 s (production default; Settings shows 20 minutes) |
| Key handling | read from `~/.config/eggui/providers.toml` into the server process environment (`M008_LIVE_KEY`); never printed, written to the repository, or recorded |

A private capture proxy (`node /tmp/m008_proxy.js`, loopback 4290) forwarded `/v1/chat/completions` to `https://opencode.ai/inference/go/openai/v1/chat/completions` without altering the authorization header, and recorded only request bodies and response bodies. It is a measurement harness, not shipped code, and it recorded no `Authorization` header. It made the runtime writer brief (planner rubric, conflict pairs, recency gap, and the exact 96 evidence cards) available to the judge; without it the planner rubric and card text are not persisted.

### Exact commands

```sh
LIVE=$(mktemp -d /tmp/eggui-m008-live.XXXXXX)
CFG=$(mktemp -d /tmp/eggui-m008-config.XXXXXX)
# $CFG/providers.toml contains only identifiers and an environment reference:
#   id = "419fe9c2-dc47-4bca-ae3a-52274ce6a91b", name = "ocg",
#   base_url = "http://127.0.0.1:4290/v1/", api_key_env = "M008_LIVE_KEY",
#   send_opencode_session = true, timeout_seconds = 300
node /tmp/m008_proxy.js &                       # scratch capture; not shipped
RUST_LOG=info M008_LIVE_KEY=... target/debug/eggui serve \
  --bind 127.0.0.1:4288 --data-dir "$LIVE" --config-dir "$CFG"
python3 /tmp/m008_live.py --label broad-rust-runtimes
python3 /tmp/m008_live.py --from-label sqlite-wal
python3 /tmp/m008_live.py --recompute-label all
python3 /tmp/m008_live.py --rejudge-low all
pdfinfo plans/closure/integration/008/live/<task>.pdf
pdftotext -layout plans/closure/integration/008/live/<task>.pdf -
```

The first task was run once as a harness shakedown, discarded because the first parser read only the first system message and missed the brief, and re-run with the corrected parser. The discarded run is not in the table.

### Metric definitions

- **Planner validity**: `valid` when the planner logged a completed plan on the first parse; `repaired` when one repair succeeded; `deterministic` when it fell back. Accepted = valid + repaired. All ten were valid.
- **Rubric coverage**: the runtime planner rubric captured from the writer brief; judge A marks a high/medium question answered only when the report gives a substantive, evidence-bearing answer. Coverage = answered high/medium questions / planned high/medium questions.
- **Citation precision**: 20 evenly spaced claim sentences per task, each judged against **all** source excerpts that sentence cites. A sentence is supported only when the union entails its specific numbers, comparisons, dates, and mechanism statements; explicit reasoning/provisional framing is judged on its factual premise. Missing or unparseable verdicts are counted unsupported. This is stricter and fairer than judging a compound sentence against one of its citations.
- **Uncited factual paragraphs**: paragraphs of at least 40 alphanumeric characters in factual sections (a heading path containing findings/discussion/results/analysis/implication, including subsections) with no known `[source:ID]` token. The product audit's own count is also recorded; it only sees the last heading and therefore under-counts subsections.
- **Numeric accuracy**: every numeric/date token in a cited sentence **after removing `[source:ID]` tokens** must appear in the union of that sentence's cited card excerpts. This is the audit's intended rule; the product applies it without removing the IDs (D1).
- **Conflict recall**: judge A checks the brief's conflict pairs and a pre-registered task tension; a report counts only when it explicitly reports disagreement, contrary evidence, or a genuine trade-off.
- **Independence**: distinct domains among the cited source IDs, after the documented SimHash collapse in the product brief.
- **Freshness**: judge A checks whether time-sensitive claims carry a date or are marked provisional.
- **Duration and usage**: server `updated_at_ms - created_at_ms`; usage is the run's main-answer usage event. The run stream emits one usage event (the writer); planner, verifier, and repair usage is in the server log only.

### Results

#### Run table

| Task | Area | Status | Duration | Planner | Rubric (answered/planned) | Cited / reviewed | Verification | Usage in/out | PDF |
|---|---|---|---|---|---|---|---|---|---|
| broad-rust-runtimes | broad comparison | completed | 419.9 s | valid | 5/5 | 19/71 | draft | 27,342/11,288 | 11 pp / 323,845 B |
| sqlite-wal | narrow technical | completed | 87.6 s | valid | 5/5 | 16/56 | draft | 27,024/9,694 | 13 pp / 345,851 B |
| broad-postgres-sqlite | broad comparison | completed | 455.4 s | valid | 2/5 | 17/35 | draft | 18,707/11,142 | 14 pp / 396,447 B |
| narrow-crdt | narrow technical | completed | 391.6 s | valid | 5/5 | 23/73 | draft | 25,910/9,560 | 10 pp / 297,549 B |
| current-local-ai | current events | completed | 460.5 s | valid | 5/5 | 28/77 | draft | 24,907/10,989 | 12 pp / 374,330 B |
| entity-python-packaging | entity landscape | completed | 332.5 s | valid | 5/5 | 21/66 | draft | 26,681/10,791 | 11 pp / 331,953 B |
| broad-ssg-frameworks | broad comparison | completed | 82.7 s | valid | 6/6 | 23/66 | draft | 25,329/11,054 | 12 pp / 338,361 B |
| entity-vector-databases | entity landscape | completed | 348.1 s | valid | 5/5 | 22/53 | draft | 23,966/11,636 | 12 pp / 324,508 B |
| contested-pdf-archival | contested evidence | completed | 311.1 s | valid | 5/5 | 19/57 | draft | 25,548/9,836 | 10 pp / 306,262 B |
| current-rust-2024 | current events | completed | 307.7 s | valid | 5/5 | 33/67 | draft | 27,301/9,705 | 13 pp / 344,937 B |

#### Quality table

| Task | Citation precision | Uncited factual paragraphs | Numeric accuracy (citation-stripped) | Product audit numeric mismatches | Conflicts surfaced | Freshness |
|---|---|---|---|---|---|---|
| broad-rust-runtimes | 20/20 (100.0%) | 0/27 (0.0%) | 44/45 (97.8%) | 575 | yes | yes |
| sqlite-wal | 10/20 (50.0%) | 0/31 (0.0%) | 86/87 (98.9%) | 289 | yes | yes |
| broad-postgres-sqlite | 20/20 (100.0%) | 11/34 (32.4%) | 61/62 (98.4%) | 326 | yes | yes |
| narrow-crdt | 14/20 (70.0%) | 5/24 (20.8%) | 25/25 (100.0%) | 288 | yes | yes |
| current-local-ai | 16/20 (80.0%) | 4/31 (12.9%) | 60/65 (92.3%) | 377 | yes | yes |
| entity-python-packaging | 20/20 (100.0%) | 1/26 (3.9%) | 87/96 (90.6%) | 545 | yes | yes |
| broad-ssg-frameworks | 13/20 (65.0%) | 0/30 (0.0%) | 118/118 (100.0%) | 650 | yes | yes |
| entity-vector-databases | 19/20 (95.0%) | 2/33 (6.1%) | 38/38 (100.0%) | 640 | yes | yes |
| contested-pdf-archival | 10/20 (50.0%) | 6/26 (23.1%) | 33/38 (86.8%) | 342 | yes | yes |
| current-rust-2024 | 20/20 (100.0%) | 2/33 (6.1%) | 94/105 (89.5%) | 404 | yes | yes |

#### Aggregates

| Metric | Measured | Threshold | Result |
|---|---|---|---|
| Completed runs | 10/10 | 10/10 | PASS |
| Planner validity (accepted: valid + repaired) | 100.0% ({'valid': 10}) | fixture ≥95%; live not gated | REPORT |
| Rubric coverage (high/medium answered) | 48/51 (94.1%) | ≥90% | PASS |
| Citation precision | 162/200 (81.0%) | ≥95% | FAIL |
| Uncited factual paragraphs | 31/295 (10.5%) | ≤5% | FAIL |
| Numeric accuracy (citation-stripped) | 646/679 (95.1%) | fixture mismatches 0 | REPORT |
| Conflict recall | 10/10 (100.0%) | no threshold | REPORT |
| Independence (median distinct cited domains) | 12.0 | no threshold | REPORT |
| Freshness (time-sensitive tasks) | 10 tasks, score 100.0% | no threshold | REPORT |
| Duration | median 340.3 s; p95 460.5 s; max 460.5 s | ≤1200 s | PASS |
| Usage | median in 25,729 / out 10,890; total in 252,715 / out 105,695 | no threshold | REPORT |
| Verification | 0 verified / 10 draft; false verified 0 | no false verified | PASS; 0/10 verified because of D1 |
| Corrected-audit diagnostic | 3/10 would pass after removing citation-ID tokens | diagnostic | REPORT |

#### Prompts

- `broad-rust-runtimes` (broad comparison): Compare Tokio, async-std, and smol for a production Rust web service in 2026. Produce an evidence-based academic report covering maturity, performance, ecosystem support, cancellation semantics, and operational risks.
- `sqlite-wal` (narrow technical): Analyze SQLite WAL mode for a production local-first application with concurrent readers and one writer. Cover checkpointing, busy handling, durability tradeoffs, and operational limits in an evidence-based academic report.
- `broad-postgres-sqlite` (broad comparison): Compare PostgreSQL and SQLite for local-first desktop applications in 2026, covering operational complexity, concurrency, durability, portability, and backup strategy in an evidence-based academic report.
- `narrow-crdt` (narrow technical): How does CRDT conflict resolution work in collaborative text editors? Produce an evidence-based technical report covering sequence CRDTs, tombstones, garbage collection, and practical failure modes.
- `current-local-ai` (current events): Survey recent developments in local-first AI chat applications during 2026. Produce an academic report on architecture, privacy, model integration, and open-source ecosystem trends.
- `entity-python-packaging` (entity landscape): Survey the Python packaging ecosystem: uv, Poetry, PDM, and pip. Produce a comparative academic report on resolver behavior, lockfiles, performance, standards adoption, and migration risk.
- `broad-ssg-frameworks` (broad comparison): Compare static site generators with server-rendered web frameworks for content-heavy sites. Produce an evidence-based report on performance, caching, accessibility, deployment, and maintenance costs.
- `entity-vector-databases` (entity landscape): Survey local vector database options: sqlite-vec, LanceDB, Qdrant, and Chroma. Produce an academic report comparing indexing, persistence, filtering, operational limits, and local-first fit.
- `contested-pdf-archival` (contested evidence): Is PDF a suitable archival format for long-term research reports? Analyze contested evidence on longevity, accessibility, reproducibility, and digital preservation in an academic report.
- `current-rust-2024` (current events): Analyze the Rust 2024 edition migration status and ecosystem readiness in 2026, covering compiler changes, async ecosystem impact, tooling, and adoption risks in an evidence-based report.

#### Per-task notes

- `broad-rust-runtimes`: completed; 419.9 s; planner valid (10 queries / 5 questions); brief 95215 chars, 57 source IDs, coverage 5/5; audit claims 124, flagged 124, unknown 0, uncited 0, numeric 575 (corrected 1 of 45); pipeline 10 perspectives / 64 reads / 96 cards; gaps [].
- `sqlite-wal`: completed; 87.6 s; planner valid (10 queries / 5 questions); brief 96534 chars, 44 source IDs, coverage 5/5; audit claims 107, flagged 105, unknown 0, uncited 0, numeric 289 (corrected 1 of 87); pipeline 10 perspectives / 56 reads / 96 cards; gaps [].
- `broad-postgres-sqlite`: completed; 455.4 s; planner valid (9 queries / 5 questions); brief 65407 chars, 26 source IDs, coverage 5/5; audit claims 72, flagged 72, unknown 0, uncited 0, numeric 326 (corrected 1 of 62); pipeline 9 perspectives / 35 reads / 69 cards; gaps [].
- `narrow-crdt`: completed; 391.6 s; planner valid (9 queries / 5 questions); brief 92913 chars, 41 source IDs, coverage 5/5; audit claims 79, flagged 79, unknown 0, uncited 0, numeric 288 (corrected 0 of 25); pipeline 9 perspectives / 64 reads / 96 cards; gaps [].
- `current-local-ai`: completed; 460.5 s; planner valid (9 queries / 5 questions); brief 85363 chars, 52 source IDs, coverage 5/5; audit claims 103, flagged 103, unknown 0, uncited 0, numeric 377 (corrected 5 of 65); pipeline 9 perspectives / 72 reads / 96 cards; gaps [].
- `entity-python-packaging`: completed; 332.5 s; planner valid (9 queries / 5 questions); brief 94861 chars, 53 source IDs, coverage 5/5; audit claims 119, flagged 119, unknown 0, uncited 0, numeric 545 (corrected 9 of 96); pipeline 9 perspectives / 64 reads / 96 cards; gaps [].
- `broad-ssg-frameworks`: completed; 82.7 s; planner valid (9 queries / 6 questions); brief 88712 chars, 47 source IDs, coverage 6/6; audit claims 158, flagged 158, unknown 0, uncited 0, numeric 650 (corrected 0 of 118); pipeline 9 perspectives / 64 reads / 96 cards; gaps [].
- `entity-vector-databases`: completed; 348.1 s; planner valid (9 queries / 5 questions); brief 80970 chars, 50 source IDs, coverage 5/5; audit claims 114, flagged 114, unknown 0, uncited 0, numeric 640 (corrected 0 of 38); pipeline 9 perspectives / 53 reads / 96 cards; gaps [].
- `contested-pdf-archival`: completed; 311.1 s; planner valid (9 queries / 5 questions); brief 89388 chars, 38 source IDs, coverage 5/5; audit claims 79, flagged 79, unknown 0, uncited 1, numeric 342 (corrected 5 of 38); pipeline 9 perspectives / 57 reads / 95 cards; gaps [].
- `current-rust-2024`: completed; 307.7 s; planner valid (9 queries / 6 questions); brief 94144 chars, 58 source IDs, coverage 5/5; audit claims 93, flagged 93, unknown 0, uncited 0, numeric 404 (corrected 11 of 105); pipeline 9 perspectives / 64 reads / 96 cards; gaps [].

The full per-task record, including the sampled claim-citation verdicts and reasons, is in `plans/closure/integration/008/live/results.json`; the ten reports are `.md`, the ten PDFs are retained (291–387 KiB, 10–14 pages, no raw `[source:` tokens, zero out-of-range citation numbers), and all judge prompts and raw verdicts are in `judge.jsonl`. `results.json` is checkpointed after every task with an atomic replace, so a cancellation or crash cannot lose earlier evidence.

### Proven audit defects (fixed in M013)

Product code was not changed in pass 2. Two deterministic defects made live verification unreliable in opposite directions. The fixture suite passed because its IDs (`src_a`, `src_b`) contain no digits and its factual body sat directly under a flat `Findings and Analysis` heading. [Integration M013](013-status.md) fixed both defects and the repair budget on the uncommitted baseline; the pass-2 measurements in this record are retained unchanged. M008 remains `closing — scorecard shortfall` because the content-quality gates are still below target.

#### D1 — citation IDs are parsed as numeric evidence (false positives)

`research_audit.rs` called `numeric_tokens(&sentence)` (pass-2 line 85) while the sentence still contained its trailing/inline `[source:ID]` tokens. `sentences()` (pass-2 `:225`) only removed leading citation fragments via `split_leading_citations` (`:297`); trailing citations stayed. Live Eggsearch IDs are `src_<hex>`, so every digit run in an ID becomes a numeric token that the card text does not contain.

| Task | Product audit numeric mismatches | Recheck after removing `[source:ID]` (mismatches / checked) |
|---|---:|---:|
| broad-rust-runtimes | 575 | 1/45 |
| sqlite-wal | 289 | 1/87 |
| broad-postgres-sqlite | 326 | 1/62 |
| narrow-crdt | 288 | 0/25 |
| current-local-ai | 377 | 5/65 |
| entity-python-packaging | 545 | 9/96 |
| broad-ssg-frameworks | 650 | 0/118 |
| entity-vector-databases | 640 | 0/38 |
| contested-pdf-archival | 342 | 5/38 |
| current-rust-2024 | 404 | 11/105 |

Totals: 4,436 product mismatches across 1,048 checked claims (1,046 flagged), versus 33 genuine mismatches in 679 checked tokens after stripping citation tokens. Examples: `numeric mismatch: 9778070202700542` is the body of `[source:src_9778070202700542]`; `605` is a fragment of `src_b605caf35cbbf8a8`; `2026` is the only genuine token in most lists. The result is that every live report fails the audit, `claims_flagged` is essentially `claims_checked`, the verifier receives a failing audit, and the report is forced to `draft`; the report card can never show `citation audit passed` for a live run.

Minimal fix (owner to apply and re-run verification): pass `remove_citations(&sentence)` to `numeric_tokens`, and add a fixture with a `src_<hex>` ID. One line, plus one regression test.

**Post-fix (M013).** `audit_report` now extracts numeric tokens from `remove_citations(&sentence)` and keeps the citation list for coverage and unknown-ID checks. Focused tests cover a `src_<hex>`-only report (zero mismatches, audit passes) and a genuine unsupported `9,999` beside a hex ID (flagged; no hex fragment appears as an issue). A fresh read-only run of the fixed audit over the ten stored reports examines exactly 679 numeric tokens — the same citation-stripped count recorded above — and zero citation-ID fragments; the recorded post-strip mismatch split is 33/679 (see the diagnostic below).

#### D2 — the uncited-paragraph check ignores subsection headings (false negatives)

The audit stored only the most recent heading as `paragraph_section` (pass-2 `research_audit.rs:41-60`) and `is_factual_section` (pass-2 `:210`) matched `finding`, `discussion`, `results`, `analysis`, or `implication`. A report that uses `## 4. Findings and Analysis` followed by `### 4.1 ...` stores every paragraph under `4.1 ...`, which has no marker, so the paragraph is not checked. The fixture puts its body directly under the flat heading, so it passes.

| Task | Product audit uncited | Hierarchy-aware uncited (uncited / paragraphs) |
|---|---:|---:|
| broad-rust-runtimes | 0 | 0/27 |
| sqlite-wal | 0 | 0/31 |
| broad-postgres-sqlite | 0 | 11/34 |
| narrow-crdt | 0 | 5/24 |
| current-local-ai | 0 | 4/31 |
| entity-python-packaging | 0 | 1/26 |
| broad-ssg-frameworks | 0 | 0/30 |
| entity-vector-databases | 0 | 2/33 |
| contested-pdf-archival | 1 | 6/26 |
| current-rust-2024 | 0 | 2/33 |

Totals: the product reports 1 uncited paragraph across the ten reports; the hierarchy-aware count is 31/295 (10.5%). Task 3 is the clearest case: 11 of 34 factual paragraphs (32.4%) are `Finding:` summaries, gap statements, or interpretive closers without a citation, while the product reports 0 for that task (1 across all ten). A clean audit could therefore be shown while a third of the factual paragraphs in a report have no citation.

Minimal fix: carry a heading stack into `paragraph_section` and test the joined path in `is_factual_section`; seed a fixture with a subsection and an uncited paragraph.

**Post-fix (M013).** The parser now keeps a `(level, heading)` stack and joins the ancestor path; level changes, jumps, resets, and fenced code are covered by focused tests. A fresh read-only run of the fixed audit over the ten stored reports counts **30 uncited / 294 factual paragraphs (10.2%)**. The one-paragraph difference from the 31/295 above is a fenced ```` ```chart ```` JSON payload in `entity-python-packaging` under `4.3 Performance`: the pass-2 Python metric appended fenced content as paragraph text, while the product audit has always skipped fenced code. The recorded 31/295 is retained as the historical measurement; either count is far above the ≤5% gate, which still fails.

#### D3 — observed repair budget limitation (fixed in M013)

`REPAIR_TIMEOUT_SECS = 60` (`deep_research.rs:53`) is much shorter than the verifier's 180 s. For the final ten runs, 8 of 10 audit repairs timed out at 60 s (the other two completed in 21 s and 25 s); because the audit always fails (D1), every run pays this pass and most abandon it. This is a live observation, not a separate code defect, but it means the bounded repair pass is effectively a no-op for long reports.

**Post-fix (M013).** `REPAIR_TIMEOUT_SECS` is 120 s. The call is already `stage_budget(report.verification_deadline, REPAIR_TIMEOUT_SECS)`, i.e. `min(120 s, remaining verification reserve)`, and is skipped when the reserve is zero; M013 adds a regression test for no-deadline, short-reserve, long-reserve, and expired-reserve cases. `VERIFIER_TIMEOUT_SECS` (180 s) and every other budget constant are unchanged.

### Post-fix re-score diagnostic (M013)

The ten stored reports in `plans/closure/integration/008/live/*.md` were re-scored read-only with the fixed audit. Their SHA-256 hashes match the `report_sha256` values in `results.json`; no report, PDF, or live record was modified and no provider call was made.

| Task | Numeric: pre-fix → post-fix | Uncited: pre-fix → post-fix (fixed audit) |
|---|---:|---:|
| broad-rust-runtimes | 575 → 1/45 | 0 → 0/27 |
| sqlite-wal | 289 → 1/87 | 0 → 0/31 |
| broad-postgres-sqlite | 326 → 1/62 | 0 → 11/34 |
| narrow-crdt | 288 → 0/25 | 0 → 5/24 |
| current-local-ai | 377 → 5/65 | 0 → 4/31 |
| entity-python-packaging | 545 → 9/96 | 0 → 0/25 |
| broad-ssg-frameworks | 650 → 0/118 | 0 → 0/30 |
| entity-vector-databases | 640 → 0/38 | 0 → 2/33 |
| contested-pdf-archival | 342 → 5/38 | 1 → 6/26 |
| current-rust-2024 | 404 → 11/105 | 0 → 2/33 |
| **Total** | **4,436 → 33/679** | **1 → 30/294 (10.2%)** |

Numeric provenance: the fixed audit's fresh run examines exactly 679 tokens (0 citation-ID fragments). The 33-token mismatch split is the pass-2 citation-stripped recheck recorded in `results.json` `markdown.numeric_mismatches`; the live card excerpts were not persisted, so the support classification cannot be recomputed from the repository alone. The uncited counts are a fresh fixed-audit result; the one-paragraph difference from 31/295 is the fenced chart payload described under D2.

The scorecard aggregates above, the gate thresholds, and the `closing — scorecard shortfall` status are unchanged.

### Judge

Model `glm-5.3-flash`, temperature 0, streaming, `reasoning_effort = low`, maximum 10,000 output tokens. The provider caps a single response at 10,000 completion tokens; with the default reasoning effort the model occasionally spent the whole budget on reasoning and returned empty content (task 4, twice), so the uniform low-effort setting was used for all ten claim-set judgments. The earlier default-effort results are retained as `citation_sample_default_reasoning` where they completed; they do not change any gate result. Each call and its raw response is in `judge.jsonl`.

```text
JUDGE_SYSTEM:
You are a strict evaluator of a research report. Use only the supplied report and source excerpts. Never credit a claim that is merely mentioned, hedged without evidence, or supported only by a different source. Return only a JSON object, no prose and no code fence.

JUDGE_A_TEMPLATE:
TASK PROMPT:
{task}

REPORT MARKDOWN:
{report}

RUNTIME RUBRIC (high/medium questions the planner planned):
{rubric}

CONFLICT PAIRS SUPPLIED TO THE WRITER:
{conflicts}

KNOWN TENSION FOR THIS TASK (for conflict recall):
{tension}

RECENCY GAP FLAG FROM THE RUNTIME: {recency}

Evaluate strictly:
1. For each rubric question, answered=true only when the report gives a substantive, evidence-bearing answer to that question (not a passing mention).
2. conflicts_surfaced=true only when the report explicitly reports disagreement, contrary evidence, or a genuine trade-off on the supplied conflict pairs or the known tension. A one-sided confident claim is false.
3. freshness: "yes" if time-sensitive claims carry a year/date or are explicitly marked provisional; "partial" if some do; "no" if none do; "not_applicable" if the task has no time-sensitive claims.

Return exactly:
{{"rubric":[{{"id":"q1","answered":true,"reason":"..."}}],"conflicts_surfaced":true,"conflicts_reason":"...","freshness":"yes|partial|no|not_applicable","freshness_reason":"..."}}

JUDGE_B_SET_TEMPLATE:
TASK PROMPT:
{task}

Each item is a claim sentence from the report and ALL the sources it cites. Decide whether the cited evidence set supports the claim's specific assertion, including its numbers, comparisons, dates, and mechanism or causal statements.

Rules:
- "supported" only if the union of the excerpts entails the assertion. Background-only or tangential excerpts are "unsupported".
- If the sentence explicitly frames a statement as reasoning, inference, recommendation, or provisional, judge the factual premise it relies on; do not require the excerpt to contain the recommendation itself.
- A claim the excerpts contradict is "contradicted".

CLAIMS:
{claims}

Return exactly:
{{"verdicts":[{{"n":1,"verdict":"supported|unsupported|contradicted","reason":"..."}}]}}
```

### Observed failures and handling

- The judge provider returned `403 Forbidden` when called without the streaming `Accept` header, `User-Agent: EggUI/0.1`, and `x-opencode-session`. The harness now sends the same headers EggUI uses; no product behavior changed.
- One claim-set judge call (task 4) returned empty content at the 10,000-token cap twice, then an unparseable truncation. The harness records it as a judge error, not as 0/20 supported; the uniform low-effort re-judge returned 14/20 with reasons.
- The first harness version read only the first system message, so task 1's brief and cards were empty. The parser was fixed and task 1 re-run; the discarded run is excluded.
- No run failed, was cancelled, or hit the 1,200 s deadline. There were no provider or Eggsearch errors; all nine server warnings were audit-repair timeouts (eight final runs plus the discarded task-1 run).
- `broad-postgres-sqlite` discovered only 29 readable sources and produced 26 cards; it answered 2/5 rubric questions and declared the concurrency, durability, and backup evidence absent. That is a discovery-breadth limitation, not a harness failure.

### What the scorecard means

- **Rubric coverage passes** (94.1%). Planner validity is 10/10, and the deterministic fallback did not run.
- **Citation precision fails** (81.0%). The dominant failure is over-attribution: the writer asserts mechanisms, dates, and specific dimensions that the cited card excerpt does not contain. Task 2 (10/20) attributes WAL frames, `*-wal`/`*-shm`, and SQLite 3.7.0 to excerpts that do not mention them; task 9 (10/20) attributes five NARA risk dimensions and OAIS representation information to a card that only mentions a risk matrix. The audit cannot catch this: it checks presence and numbers, not entailment.
- **Uncited factual paragraphs fail** (10.5%; 18.9% on the broader all-body count). The product audit reports 1 because of D2.
- **Verification is blocked by D1**, not by the verifier: the verifier returned on all ten runs, and the corrected audit would pass 3/10 after removing citation-ID tokens. `verified` is never falsely shown.
- **Conflict recall, freshness, independence, duration, and the PDF/citation mapping are sound**: 10/10 conflicts surfaced, 10/10 freshness, median 12 independent domains, median 340 s and maximum 461 s against a 1,200 s deadline, zero out-of-range citation numbers, zero raw source tokens in the PDFs.


## Known limits

- There is still no restart resume. A 20-minute run is more exposed to restart and settles `interrupted`; persisted evidence remains readable.
- The audit is a deterministic heuristic. It proves citation presence, paragraph coverage, numeric/date support, and reference shape; it cannot prove that a source truly supports an interpretation. `verified` means “verifier returned and audit passed”, not “factually true”.
- The passage scorer and SimHash are deterministic heuristics with bounded inputs; a hostile page can still influence selection within its source cap.
- The live scorecard found two audit defects the fixture does not cover: citation IDs parsed as numeric evidence (D1, false positives) and subsection headings ignored by the uncited-paragraph check (D2, false negatives). Neither was fixed in pass 2; `verified` could not be earned live until D1 was fixed. M013 fixed both; see the D1/D2 post-fix entries and the re-score diagnostic.
- The live baseline is below the M008 gate: citation precision 81.0%, uncited factual paragraphs 10.5% (18.9% on the broader all-body count), against 95% and 5%. Rubric coverage 94.1% passes. The gate was not lowered.
- `REPAIR_TIMEOUT_SECS = 60` (`deep_research.rs:53`) was much shorter than a long writer/verifier call; 8 of 10 audit repairs timed out in the final live run. Combined with D1, the bounded repair pass was effectively a no-op for long reports. M013 raises the cap to 120 s, clamped to the remaining verification reserve.
- The live provider timeout remains the per-call ceiling. A connection timeout below 180 seconds cuts writer/verifier calls and produces a visible draft or failure.
- One writer call must fit the provider timeout; section-by-section writing is a follow-up if the live scorecard shows depth saturation.
- Report export formats and the report-card format menu are M012, not this pass.
- Pass 1 did not inspect the live Eggsearch `tools/list` schema, so it added no `research_search` freshness/date parameter: the `recent` perspective relies on the returned `freshness` metadata and the brief's recency gap, which the plan permits. If the live schema advertises a supported date filter, pass 2 may pass it; do not send an unsupported parameter.
- The browser suite uses the fixture-provider deadline override; it does not exercise a real 20-minute run.

## Files changed

Server and core:

- `crates/eggui-core/src/lib.rs` — optional `ResearchPaperArtifact.audit`, `ResearchAudit`.
- `crates/eggui-store/src/lib.rs` — `deep_research_deadline_seconds` accessor, optional audit in the `research_paper` part, tests.
- `crates/eggui-integrations/src/eggsearch.rs` — `batch_fetch_focused`.
- `crates/eggui-server/src/web_search.rs` — `ResearchBudget::deep_exhaustive`, clock comment.
- `crates/eggui-server/src/deep_research.rs` — clock, planner/rubric/repair, CJK normalization, exhaustive discovery, per-item focus, passage cards, SimHash, brief, verifier/repair budgets, fixture metrics tests.
- `crates/eggui-server/src/research_audit.rs` — new deterministic citation audit and tests.
- `crates/eggui-server/src/research_paper.rs` — audit-aware verification demotion, audit on `PreparedReport`.
- `crates/eggui-server/src/main.rs` — deep profile/clock, enforced caps, deep finalization, report/audit/repair path, Settings, artifacts, tests.

Web and fixtures:

- `web/src/lib/tools.ts`, `web/src/lib/api.ts`, `web/src/lib/api.test.ts`, `web/src/lib/app-state.svelte.ts`
- `web/src/lib/components/settings/SettingsPage.svelte`
- `web/src/lib/components/chat/ResearchPaperCard.svelte`
- `web/e2e/mock-provider.mjs`, `web/e2e/foundation.spec.ts`, `web/playwright.config.ts`

Documentation and plan:

- `architecture/search-integration.md`, `architecture/chat-flow.md`, `architecture/supported-features.md`, `architecture/conversation-storage.md`
- `docs/local-operations.md`, `README.md`
- `plans/implementation/integration/008-exhaustive-deep-research.md` (status line)
- `plans/closure/integration/008-status.md` (this record), `plans/closure/integration/008/screenshots/`, and `plans/closure/integration/008/live/` (`results.json`, `judge.jsonl`, ten report `.md` files, ten PDFs)

`plans/001-terminology-and-domain-model.md` already carried the deep-research clock, evidence rubric, evidence card, syndicated source, claim audit, and report export terms from the plan preparation; no wording change was needed for the implemented subset.

## Compatibility

- No schema migration; schema remains 21.
- `ResearchPaperVerification` values are unchanged; only the meaning of `verified` tightened.
- Existing events, messages, PDFs, export/import bundles, and old `research_paper` parts parse unchanged.
- Ordinary web search, the Standard/Thorough tiers, the `research` worker, memory, incognito, attachments, branching, and PDF layout are unchanged.
- The uncommitted Memory M005–M008, Attachments M002–M004, Scheduled Tasks M001 and Library M001 work is preserved; no commit was made.
