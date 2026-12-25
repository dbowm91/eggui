# Foundation M004 — Harness hot-path performance: closure record

Status: **closed**, 2026-12-24. No schema, migration, API, export or new dependency change. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash.

Plan: [004-harness-performance](../../implementation/foundation/004-harness-performance.md). Roadmap: [foundation roadmap](../../subsystems/foundation-roadmap.md). Research: [2026-12-24 harness performance](../../research/2026-12-24-harness-performance.md).

## What changed and measurements

| Work package | Change and evidence |
|---|---|
| HP-01 — single context serialization | `crates/eggui-server/src/main.rs:27283` adds `provider_messages_len`, which serializes the provider messages once with `serde_json::to_vec`; `provider_messages_bytes_for_len` (`:27289`) and `context_exceeds_budget_for_len` (`:27299`) consume that one length. The provider-round call site (`:25701`) computes `context_bytes` once and uses it for both the recorded run context and the budget check. Boundary tests: `provider_context_measurement_matches_serialized_bytes_at_every_boundary` (`:37624`) covers below/at/above `MAX_CHAT_CONTEXT_BYTES` and serialization failure; `a_provider_round_records_the_exact_serialized_context_length` (`:38177`) compares the recorded bytes with the actual wire `messages` length. |
| HP-06 — typed tolerant SSE frame parser | `crates/eggui-integrations/src/openai.rs:861` parses frames through borrowed typed structs (`ChatFrame<'_>`, `parse_typed_chat_frame` at `:869`) with an explicit `parse_chat_frame_fallback` (`:946`) for shapes the typed path does not cover. Tests: `common_chat_frames_parse_into_the_typed_structs` (`:1761`), `typed_chat_frames_match_the_tolerant_parser_for_every_fixture` (`:1780`), `typed_chat_frame_fixtures_preserve_events_errors_and_split_tool_deltas` (`:1791`) and `typed_chat_frame_parsing_loop_counts_fixture_events` (`:1874`). Tolerance, event/error classification, usage and split tool-call deltas are unchanged. |
| HP-09 — lazy ChatWorkspace chunk | `web/src/App.svelte:81` loads `ChatWorkspace.svelte` through `importRoutePage` (dynamic import) instead of a static import; the existing route-loading/error/retry path and route-coalescing logic remain. The production build emits `assets/ChatWorkspace-DXgT2p0R.js` 84.19 kB (gzip 26.44 kB) and `assets/ChatWorkspace-C1Vl5oi7.css` 3.43 kB (gzip 0.90 kB), separate from the entry `assets/index-DTW9gSEi.js` 1,413.48 kB (gzip 425.36 kB). (Current build hash after follow-up: `ChatWorkspace-u7vSpdun.js` 84.19 kB, entry `index-m3hpC8YZ.js` 1,414.35 kB.) |
| Follow-up — failed-chunk fault injection and WebKit retry | `web/e2e/m004-lazy-chat.spec.ts` blocks `ChatWorkspace-*.js` with both `route.abort()` and HTTP 503, asserts the route error UI and absence of chat, then unblocks and clicks Retry to load the chat; a second test asserts a non-chat entry (`#/settings`) never requests the ChatWorkspace chunk. During cross-browser verification WebKit cached the failed module response and served it again on retry without a network request. `web/src/App.svelte` now captures failed same-origin `/assets/*.js` URLs from capture-phase resource error events (the injected `<link rel=modulepreload>` target) plus the zero-byte resource-timing fallback, and `retryRoutePageLoad` refreshes those URLs with `fetch(cache: 'reload')` before reloading. Recorded in `bugs.md` as WB-07. |

### Bundle measurements (before/after)

- Pre-work baseline build (log `/tmp/eggui-web-build.log`, 2026-12-24 05:53, baseline tree): entry `assets/index-Dl7iCZGw.js` **1,707.52 kB (gzip 509.63 kB)**, CSS `assets/index-5rsGynWY.css` 190.25 kB (gzip 32.77 kB). The research note's uncorroborated estimate was ~1.71 MB JS / ~510 kB gzip, consistent with this measured baseline.
- Final build (log `/tmp/eggui-web-final.log`, 2026-12-24 19:59): entry `assets/index-DTW9gSEi.js` **1,413.48 kB (gzip 425.36 kB)** plus lazy `ChatWorkspace-DXgT2p0R.js` **84.19 kB (gzip 26.44 kB)** and its CSS 3.43 kB (gzip 0.90 kB). Entry + chat chunk is 1,497.67 kB (gzip 451.80 kB), 209.85 kB (gzip 57.83 kB) below the pre-work entry. **Caveat:** the final tree also contains the same-day Chat M031, Attachments M007 and Provider M005 UI work, so the total delta is not attributable solely to HP-09; the separate `ChatWorkspace` chunk in the build graph is the direct proof of the split.
- Serialization count: the provider-round call site has one `provider_messages_len(&messages)` call per round; the budget check and run accounting both use that value. No separate instrumentation counter was added; the single call site and the exact-wire-bytes test are the evidence.

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A provider round serializes context once and records the exact same byte count as before; boundary tests below/at/above pass | **Met.** One `provider_messages_len` call at `main.rs:25701`; boundary and wire-equality tests at `:37624` and `:38177`; full server suite passes. |
| 2 | Typed SSE parser is output-equivalent for all fixtures, including malformed/unknown/split, without `serde_json::Value` as the frame probe | **Met.** Typed `ChatFrame<'_>` path plus fallback; fixture-equivalence and split tool-call tests at `openai.rs:1761`–`:1874`; full integrations suite passes. |
| 3 | Chat loads on demand as a separate production chunk with loading/error/retry; non-chat entry does not eagerly load ChatWorkspace; asset-budget passes | **Met.** Dynamic import at `App.svelte:81`; separate `ChatWorkspace` JS/CSS chunks in the production build; asset-budget PASS; chat smoke in `foundation.spec.ts` passes; dedicated `web/e2e/m004-lazy-chat.spec.ts` covers failed fetch/retry for both abort and HTTP 503 plus the non-chat no-eager-load case on Chromium, Firefox and WebKit. |
| 4 | Full Rust and web gates pass; focused browser smoke passes; closure records measurements and deferred work | **Met.** Rust 2,309 passed/0 failed/13 ignored; web 153 files/1,447 tests, check, build, asset-budget and client types pass; focused Chromium 62 passed; this record lists deferred candidates. |
| 5 | No schema/API/export change and no new dependency | **Met for M004.** No schema, migration, export or wire change; M004 adds no dependency. (The same tree's M007 adds an edge to the already-declared workspace `base64 = "0.22"` dependency; no new crate version.) |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 2,309 passed, 0 failed, 13 ignored (log `/tmp/eggui-rust-final.log`, exit 0) |
| `npm run check` / `npm run test` / `npm run build` / `npm run asset-budget` / `npm run check:client-api-types` (in `web`) | pass — svelte-check 0/0; 153 files / 1,447 tests; build 6.88s; budget PASS 19.08 MB total / 2.59 MB JS; client types exit 0 |
| Focused Chromium suite (includes `themes.spec.ts` and `foundation.spec.ts` chat path) | **62 passed (2.3m), exit 0** (log `/tmp/eggui-focused-e2e-final.log`) |
| Follow-up E2E (`chromium`, `firefox`, `webkit`; responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation; Chromium also themes and m031-visual-review) | **34 passed, 2 skipped (1.7m), exit 0** (`/tmp/eggui-followup-e2e.log`); m004-lazy-chat passed all 3 tests on each of Chromium, Firefox and WebKit |
| Follow-up web gates (`npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`) | pass — 0/0 check; 153 files / 1,447 tests; build 6.02 s; budget PASS 19,081,077 bytes / 2,588,786 JS; types exit 0 (`/tmp/eggui-followup-web.log`) |

## Deferred candidates and measurement gates

HP-02 (reuse stable provider attachment materialization), HP-03 (allocate event sequence in append), HP-04 (combine idle SSE event/terminal-status reads), HP-05 (page/conversation list query-plan/index decision), HP-07 (bound repeated Markdown work during streaming) and HP-08 (worker idle polling) remain research-only. Each requires its stated runtime/query-plan/browser measurement before a separate plan: no savings are claimed here. HP-09's own chunk split is measured above, with the same-tree feature caveat recorded.

## Migration and compatibility

No database migration, export change, protocol change or new route. Bundle layout changes only: `ChatWorkspace` is a separate JS/CSS chunk, served by the existing static asset path. Parser API and DTO wire shapes are unchanged. The lazy loader keeps the existing route-load error/retry path and does not move conversation/draft state out of `app-state`.

## Known limits and risks

- Bundle before/after numbers include other 2026-12-24 feature work in the final tree; the split is proved by the chunk graph, not by attributing the full byte delta to HP-09.
- WebKit's failed-module cache behavior is handled by refreshing failed same-origin asset URLs before reload; this is deliberately scoped to route chunk scripts under `/assets/`. Other failed static assets (CSS/font/images) are not tracked by this retry path.
- No serialization instrumentation counter was added; the single call site and exact-wire-bytes test prove the per-round count.
- Browser coverage: the lazy-chat fault-injection test and responsive/axe smoke passed on Chromium, Firefox and WebKit; media/theme/visual evidence screenshots remain Chromium captures.
- No commits were made before this delivery; the work is committed with this closure record.

## Recommendation

**closed.** All five acceptance items are met; deferred HP candidates are explicitly gated research and are not part of this closure.
