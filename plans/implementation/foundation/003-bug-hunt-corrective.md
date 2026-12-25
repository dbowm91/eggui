# Foundation M003 — Bug-hunt corrective: client races, Eggsearch response cap, and stale browser gates

Status: **closed** (2026-12-24; [closure record](../../closure/foundation/003-status.md)). No schema, API or export change; changes committed in this branch delivery.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab` (working tree carries unrelated pre-existing screenshot changes; preserve them).
Source research: [Rust bug audit](../../research/2026-12-24-rust-bug-audit.md), [web bug audit](../../research/2026-12-24-web-bug-audit.md), [bugs.md](../../../bugs.md).
Process: [planning process](../../003-planning-process.md). No new ADR.

## 1. Objective

Correct every confirmed product defect and stale contract found by the 2026-12-24 bug hunt: bound Eggsearch RPC response buffering, remove six client concurrency/lifecycle races in submit, draft cleanup, SSE retry, web-search evidence, and history search, and align stale browser gates (five identified before implementation plus E2E-06 surfaced during verification) and the README build order with the current product.

Primary class: correctness — response bounds, client request lifecycle, and tests asserting departed contracts.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** existing HTTP APIs, `app-state.svelte.ts`, `api.ts`, `eggsearch.rs`, and Playwright fixtures remain unchanged in shape.
- **Operational:** Node 22.23.5 at `/opt/homebrew/opt/node@22/bin`; `web/dist` exists before Rust builds; isolated E2E ports 4183–4186, default `target/e2e-data`/`target/e2e-config`; do not touch the other worktree's server on 4173/4174.

## 3. Inspected current-state evidence

- `crates/eggui-integrations/src/eggsearch.rs:12,927-931`: `MAX_RPC_BYTES = 2 MiB`, but `post_rpc` buffers with `response.bytes().await`, then checks length and copies `to_vec()`.
- `web/src/lib/app-state.svelte.ts`: `isGenerating` (`:714`), `canSend` (`:843-849`), `searchHistory` (`:3481-3503`), `sendText` submit/cleanup (`:3771-3791,3854-3890`), web search (`:3892-3903`), `monitorRun` SSE loop (`:4280-4450`, retry counter `:4314-4319,4385-4391`).
- `web/src/lib/api.ts:336`: draft-cleanup rejection propagates into the send catch.
- `web/src/lib/components/chat/ContextPanel.svelte:158-184`, `MessageSources.svelte:6`, `web/src/lib/components/layout/SearchDialog.svelte:49`: share unowned evidence/results state.
- Failing E2E contracts: `foundation.spec.ts:563` (removed "Read aloud (coming soon)" button); `m030-visual-review.spec.ts:489` (effective search status `On` after healthy mock `/mcp`, not `On · service unavailable`); `space-m014.spec.ts:83` (title now visible `#space-page-title`); `space-m015.spec.ts:155` and `space-m016.spec.ts:142` (M030 made the phone editor head two rows; measured head 74.78 px and document top 171.17 px).
- `README.md` "Build from source" runs `cargo run` after `npm ci --prefix web` only; `rust-embed` requires `web/dist` for a self-contained build.

## 4. Invariants and non-goals

- Preserve request payloads, API shapes, provider context behavior, SSE event ordering/replay, and the M030 two-row phone editor contract (keep the current product; fix stale gates).
- RUST-01 must stop reading before exceeding the cap; do not merely check `Content-Length` (absent/chunked responses must still be bounded).
- WB fixes must not introduce duplicate sends, lost user drafts, swallowed run creation, unbounded retrying, or cross-conversation leakage.
- Do not alter unrelated screenshots, commit changes, add dependencies, change schema/API, or weaken security/auth tests.
- Do not replace the M030 Space layout with the old one-row head; update older gates to the current contract.

## 5. Expected changes

- **Server/integrations:** `crates/eggui-integrations/src/eggsearch.rs` — consume the RPC response incrementally (chunk/stream API available in the crate) into a buffer capped at `MAX_RPC_BYTES`; return the existing bounded error class before accumulating over the limit; keep JSON parse and error mapping unchanged; add tests with a local HTTP server returning a small valid body, exactly-at-cap body, and oversized body (assert error and bounded accumulation/stream stop).
- **Web client:** `web/src/lib/app-state.svelte.ts` — add a synchronous submission-in-flight guard included in `canSend`; snapshot conversation ID, draft text, and attachment owner before awaits; apply draft cleanup and local/server mutations only to the owner (clear local/server draft for the submitted conversation, only update visible active-run/draft state when that conversation is still selected); start tracking/monitoring a successfully created run before best-effort draft cleanup so cleanup errors never hide or fail the run; keep consecutive SSE failure count across retries and reset only after a successful stream/reconciliation; attach a conversation ID + request token to web-search evidence and `fetchWebSource`, discarding stale responses; attach a request token + query/archive scope to history search and paging, applying only the latest response. Adjust dependent components only if needed (`SearchDialog.svelte`, `ContextPanel.svelte`, `MessageSources.svelte`).
- **E2E/README:** update the five stale tests as described below; update `README.md` build-from-source steps to build `web/dist` before `cargo build/run`, while retaining Vite dev workflow.
- No schema, no migration, no export change, no new route/ADR.

## 6. Ordered work packages

1. **WP1 — RUST-01 bounded Eggsearch RPC reads.** Implement the streaming/chunked cap in `eggsearch.rs`; extract a testable bounded-read helper if useful; add focused tests; run `cargo test -p eggui-integrations`.
2. **WP2 — WB-01/02/03 submit and draft lifecycle.** Add synchronous latch, owner snapshot, and run tracking before best-effort cleanup. Unit tests with deferred API promises prove: concurrent submit sends once; switching A→B preserves B's draft and does not attach A's run to B; cleanup failure still tracks the created run and returns success/does not invite a retry.
3. **WP3 — WB-04/05/06 monitor, evidence, and history races.** Preserve SSE failure counter across iterations; token/owner-guard web evidence and `fetchWebSource`; token-guard history search and paging. Unit tests cover repeated failure reaching the interrupted/error state, late A evidence discarded in B, and out-of-order search responses keeping the latest query only.
4. **WP4 — E2E contracts and README.** `foundation.spec.ts:563`: remove the stale coming-soon assertion (assert the placeholder is absent; plan 005 adds live read-aloud coverage). `m030-visual-review.spec.ts:489`: wait for effective `On` in `#settings-row-search-web-enabled .check-row span`. `space-m014.spec.ts:83`: exclude `#space-page-title` from the invisible textarea count. `space-m015.spec.ts:155`: align to the M030 two-row head, asserting head height ≤ 96 px and save controls remain below/within their own row. `space-m016.spec.ts:142`: align document position to the two-row head, asserting the document starts after the head and top ≤ 200 px at 390 px. Add the `web/dist` build step to README.
5. **WP5 — Verification and closure.** Run the focused web unit tests, full web check/test/build/asset-budget, focused Chromium specs, Rust checks, and write `plans/closure/foundation/003-status.md`; update registry and bugs.md statuses.

## 7. Crash, cancel, error, and concurrency semantics

- Submit latch is released in `finally` on every path; run creation remains owned by the submitted conversation; navigation during pending send never redirects UI state or clears another conversation's draft.
- Draft cleanup failure is non-fatal after run creation; the run remains tracked and visible; if local draft clearing fails, the composer stays recoverable without inviting a duplicate submit.
- SSE retry counter counts consecutive failed stream attempts across loop iterations and resets on a successful stream/reconciliation; reaching the limit transitions to the existing interrupted/error UI once.
- Stale search/evidence responses are ignored based on token and owner; they never open Sources or replace results for a newer query/conversation.
- Eggsearch stops reading and returns the existing error path as soon as the cap is exceeded; no unbounded buffer is built.

## 8. Migration and compatibility

No storage migration, export change, or API change. The README clarification is documentation-only. Browser gate updates align stale expectations to shipped M030 behavior and do not relax the underlying layout assertions.

## 9. Focused and broad tests

- Rust: Eggsearch bounded-response helper tests (small/at-cap/over-cap; no infinite read); `cargo test -p eggui-integrations`.
- Web unit: new regression tests for WB-01–WB-06 in `web/src/lib/app-state*.test.ts` (mock `api` functions with deferred promises, fake timers where needed).
- E2E focused: `foundation.spec.ts`, `m030-visual-review.spec.ts`, `space-m014.spec.ts`, `space-m015.spec.ts`, `space-m016.spec.ts`, `themes.spec.ts` on isolated ports.
- Broad: full web check/test/build/asset-budget; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo test --workspace --all-targets --locked -- --test-threads=1`.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd web && npm run check && npm run test && npm run build && npm run asset-budget
cd .. && cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cd web && EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/foundation.spec.ts e2e/m030-visual-review.spec.ts e2e/space-m014.spec.ts e2e/space-m015.spec.ts e2e/space-m016.spec.ts e2e/themes.spec.ts
```

## 11. Docs

- `README.md`: self-contained build/run order with `web/dist`.
- `bugs.md`: mark fixed items with the correcting tests/commit evidence when verified.
- `plans/closure/foundation/003-status.md`: requirements-to-evidence matrix and exact results.

## 12. Acceptance

1. Eggsearch refuses an oversized RPC response without buffering the full body; small and at-cap responses still parse; tests prove the bound.
2. Concurrent submits create at most one run; `canSend` reflects the in-flight state.
3. Switching conversations while a send is pending preserves the new conversation's draft/attachments and never attaches the old run to the new view.
4. A draft-cleanup failure after run creation still tracks and monitors the created run; no false failure/draft-retention invites a duplicate.
5. Repeated SSE stream failures reach the retry limit and terminal UI; successful streams reset the counter.
6. Late web-search evidence and `fetchWebSource` responses cannot cross conversation boundaries; Sources/citations stay consistent.
7. Overlapping history searches/paging show only the latest query's results.
8. The five deterministic E2E contracts pass with strict assertions; README build steps work from a clean checkout.
9. Full Rust and web gates plus the focused Chromium specs pass; closure record is written.

## 13. Stop conditions

- Stop if RUST-01 cannot bound reads with the crate's available HTTP client features without changing dependencies; report the required feature/dependency instead.
- Stop if submit-latch or owner-snapshot fixes require changing the public API contract or routes.
- Stop if updating an E2E gate requires weakening the M030 two-row contract or dropping an assertion rather than aligning it to the current product.
- Stop if a fix exposes an unrelated pre-existing failure; record it instead of masking it.

## 14. Closure evidence and handoff

Write `plans/closure/foundation/003-status.md` with implementation commits, a requirement-to-evidence matrix for §12, exact commands/results, focused E2E counts, known limits, and recommendation. Update `plans/registry.md` and `bugs.md`. Handoff: plan 005 replaces the removed placeholder assertion with live read-aloud coverage; plan 004 builds on the same web/Rust gates.
