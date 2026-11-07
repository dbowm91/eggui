# Integration M006 Closure — Perspective fanout and evidence cards

Status: **closed with known limits** (2026-11-07)

Plan: [Integration M006](../../implementation/integration/006-perspective-fanout-deep-research.md)

ADR: [ADR-0006](../../adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Implementation commit: `449faf4`

Baseline: Integration M005 at `a0699aa`.

## Implementation summary

- A deep request now starts with one bounded, non-tool planner request through the selected provider connection. The planner returns exactly five short queries in the validated 4–6 range with server-owned perspective labels and a strict JSON contract.
- The server runs 4–6 perspective `research_search` calls with 16 results, four groups, and four results per group. At most four workers run concurrently; each uses an independent MCP session and a 15-second per-call timeout.
- Canonical-URL/stable-ID merge preserves source metadata. Selection ranks by role, authority, confidence, freshness, relevance, perspective coverage, group, and domain diversity; it reads at most 16 sources first, then up to four gap-fill sources (20 total), with 4,000 focused characters per source.
- Gap fill consumes `evidence_gaps.recommended_actions` and missing-perspective coverage. It is capped at two searches and four reads.
- New deep context contains a 4,000-character coverage/conflict/gap brief and 24–32 deterministic evidence cards. Cards contain source ID, title, URL, domain, role, group, fetch timestamp, and an exact bounded excerpt. Raw fetched snapshots are not injected into the new deep provider context.
- Provider-facing tools remain exactly `web_search` and `web_fetch`; `research_search` and `batch_fetch` remain server-owned. Deep model-facing follow-up remains 8/12/12. Planner and server fanout do not consume those counts.
- Planner text/reasoning is collected internally and never appended to run events. Standard search, citations, storage schema, export/import, branches, regeneration, and attachments are unchanged.
- Failure paths are visible: invalid planner JSON, empty planner text, planner timeout, no perspective sources, one failed perspective, and all failed perspectives. Successful fanout uses card-only context; fallback keeps the existing raw-evidence path for that run only.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Bounded model planner | `deep_research.rs` planner tests validate 4–6 distinct 6–16-word queries, perspective labels, official/independent coverage, malformed JSON, wrong count, and duplicates. Browser tests cover invalid JSON and all-failed-perspective fallback; the live run also exercised empty planner text. |
| Concurrent perspective fanout | 18 of 20 live tasks planned five perspectives. Final 20-task run: 18 fanout runs, two explicit fallbacks. Per-call timeouts and independent MCP sessions prevent one slow search from hanging the run. |
| Metadata-aware merge/rank/read | Parser tests cover source/group metadata, quality summaries, and recommended gap actions. Merge/selection tests cover canonical URL/stable ID dedupe, domain caps, official-docs exception, and perspective preservation. |
| 16 + 4 reads | Live successful runs read 16 initial sources; gap-fill added up to four more. `batch_fetch` accepts at most 20 items at 4,000 focused characters. |
| 24–32 evidence cards | Every successful live fanout run produced 24 cards; E2E asserts 24 cards, 20 reads, and no raw snapshot framing. |
| Card-only deep context | E2E asserts `Evidence cards below`, exact source IDs, 24 excerpts, and absence of `Selected web sources` and raw snapshot framing. |
| Gap actions and visible coverage | E2E exercises one and two gap fills; brief includes perspective coverage, selected role coverage, claims, conflicts, gaps, and validation protocol. |
| Partial and total failure | Browser tests cover one failed perspective, all failed perspectives, planner JSON failure, and planner cancellation. |
| Cancellation | Deep cancellation test drops the in-flight planner and records cancellation; no completion event follows. |
| Compatibility | `SCHEMA_VERSION` remains 8. No migration, new event type, API endpoint, provider tool, or composer tool. Historical deep runs without cards use the previous path. |
| Standard search unchanged | Full browser suite includes standard budget, tool-loop, web-search toggle, and citation coverage. |

## Verification

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1, eggui-integrations 20, eggui-server 32,
  eggui-store 27 (80 total) — passed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  6 files, 20 tests passed

npm --prefix web run build
  passed; JS 1,102.44 kB (336.49 kB gzip),
  CSS 85.14 kB (16.37 kB gzip); existing Vite advisory remains

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  23 tests passed
```

## Live evaluation

Final 20 tasks: four broad comparisons, four contested questions, four narrow technical questions, four current-events questions, and four entity-rich landscapes. Eggsearch 0.4.4 and `ocg` / `muse-spark-1.3-contributor` were used. No provider key was printed or stored.

| Metric | Result |
|---|---|
| Completed runs | 20/20 |
| Planner valid | 18/20 (one empty planner response, one 20-second timeout; both fell back and completed) |
| Planner queries | 5 on every successful plan |
| Planner latency | median 7.6s; p95 9.3s |
| Planner output tokens | median 1,390; p95 1,902; max 2,076 |
| Discovery | median 40 sources, 21 domains; p95 50 sources, 32 domains |
| Reads | median 17 sources; max 20 |
| Cards | 24 cards on every successful fanout run |
| Unique cited sources | median 13; p95 19; max 20 |
| Citation tokens | 790; 2 unknown IDs (0.25%) filtered by the renderer |
| Provider input tokens | median 7,102; p95 16,193; max 22,855 |
| Planning + fanout | median 11.6s; p95 13.4s |
| Full evidence preparation | median 17.3s; p95 23.8s; max 24.2s |
| End-to-end | median 47.4s; p95 72.7s; max 81.8s |

A prior 20-task run with the same planner reached 19/20 valid plans; the final run was 18/20. Planner validity is therefore variance-sensitive on the live reasoning model. The fallback path completed both failed tasks. A manual sample of eight cited claims matched the supplied source excerpts in all eight cases.

## Gate deviations

The implementation and browser gates pass. The provisional evaluation gate has these measured deviations:

- planner validity 18/20 vs the target of at least 19/20;
- full evidence preparation p95 23.8s vs the 20s target (planning+fanout p95 is 13.4s);
- median unique cited sources 13 vs the target of 15 (p95 is 19);
- maximum planner completion usage 2,076 tokens vs the 2,000 target (p95 is 1,902).

The 2 unknown citation tokens are not rendered as citations. All 788 remaining citation tokens map to fetched evidence; visible citation mapping is 100%. The deep provider context itself contains no raw fetched snapshots.

These deviations are operational quality limits, not trust-boundary failures. M006 is closed with known limits; M007 exhaustive mode is not authorized until planner validity, full-prep latency, and citation breadth improve.

## Screenshots

- `plans/closure/integration/006/screenshots/tools-menu-desktop.png`
- `plans/closure/integration/006/screenshots/tool-mention-filter-desktop.png`
- `plans/closure/integration/006/screenshots/deep-research-desktop.png`
- `plans/closure/integration/006/screenshots/deep-research-planner-fallback-desktop.png`
- `plans/closure/integration/006/screenshots/deep-research-cancelled-desktop.png`

## Known limits

- Deep research is explicit and user-invoked; ordinary chats do not pay its latency.
- The planner is one selected-model request; reasoning-heavy models can produce variable latency and output usage.
- A planner failure deliberately falls back to the M005 single-search path and may reduce source breadth for that run.
- Fetched-source availability varies; some selected sources fail to fetch, and card count is built from the successful reads.
- Evidence cards are deterministic excerpts, not claim extraction. Claim support remains evidence qualification, not a truth guarantee.
- Concurrent fanout uses a separate MCP session per worker because Eggsearch 0.4.4 does not reliably serve concurrent research calls over one session.
- No exhaustive 6–8 worker tier, crawler, generic MCP runtime, or model-selected deep research is included.

## Recommendation

**Closed with known limits.** The implementation meets the architecture, trust, compatibility, browser, and bounded-execution requirements. It materially improves deep discovery and context over M005, but it does not yet reliably meet every provisional quality threshold. M007 remains gated on better planner reliability, lower full-preparation latency, and broader citation coverage.
