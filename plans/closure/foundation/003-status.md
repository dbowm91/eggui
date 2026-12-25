# Foundation M003 — Bug-hunt corrective: closure record

Status: **closed**, 2026-12-24. No schema, migration, API or export change. Implementation commit: `c0b1fe27c944c92ae17bb12491d9b19e6f1619bc` on `feat/auto-20261224-ac618ae5` (baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`). Pre-existing modified screenshots under `plans/closure/**` were neither changed nor claimed by this work.

Plan: [003-bug-hunt-corrective](../../implementation/foundation/003-bug-hunt-corrective.md). Roadmap: [foundation roadmap](../../subsystems/foundation-roadmap.md). Bug register: [bugs.md](../../../bugs.md).

## What changed

| Area | Change |
|---|---|
| RUST-01 (Eggsearch RPC cap) | `crates/eggui-integrations/src/eggsearch.rs:928` calls `read_rpc_bounded` (`:952`), which refuses a declared oversize length, then consumes `response.bytes_stream()` chunk by chunk through `append_bounded` (`:968`) and returns `RpcError::Malformed` before buffering past `MAX_RPC_BYTES`. Tests: `bounded_rpc_append_never_grows_past_the_limit` (`:2717`), `rpc_responses_are_accepted_up_to_the_cap` (`:2736`), `oversized_rpc_responses_stop_reading_at_the_cap` (`:2753`). |
| WB-01–WB-03 (submit lifecycle) | `web/src/lib/app-state.svelte.ts` adds a synchronous in-flight submit latch reflected in `canSend`, snapshots the owner conversation/draft/attachments before awaits, tracks a created run before best-effort draft cleanup, and guards visible mutations by the owner conversation. Regression tests: `web/src/lib/app-state.bug-hunt.test.ts:192` (WB-01), `:214` (WB-02), `:247` (WB-03). |
| WB-04–WB-06 (monitor/search races) | Consecutive SSE stream failures now survive loop iterations and reset only after a successful stream/reconciliation (`app-state.svelte.ts:4584`); web evidence and `fetchWebSource` carry a request token plus owner conversation check (`:4087`, `:4109`); history search and paging carry a request token and captured query/archive scope (`:3607`, `:3636`). Regression tests: `app-state.bug-hunt.test.ts:271` (WB-04, two tests), `:317` (WB-05, two tests), `:358` (WB-06, three tests). |
| Stale Chromium gates (E2E-01–E2E-05, plus E2E-06) | `web/e2e/foundation.spec.ts` removes the dead coming-soon assertion and accepts the current export format ladder (3..=13; pages fixtures observe 12); `m030-visual-review.spec.ts` waits for the effective healthy `On`; `space-m014.spec.ts` excludes the visible page-title textarea; `space-m015.spec.ts` and `space-m016.spec.ts` align to the shipped two-row phone head (head ≤ 96 px, document top ≤ 200 px at 390). The stale export-format expectation surfaced during verification and is recorded as E2E-06 in `bugs.md`. |
| README / docs | `README.md` now builds `web/dist` (`npm ci --prefix web`, `npm --prefix web run build`) before `cargo build --locked --release -p eggui-server` or `cargo run`, while retaining the Vite development workflow. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Eggsearch refuses an oversized RPC response without buffering the full body; small and at-cap responses parse; tests prove the bound | **Met.** `read_rpc_bounded` uses `bytes_stream()` and `append_bounded` caps every chunk; small/at-cap fixture responses parse; the oversize test stops reading at the cap. Tests at `eggsearch.rs:2717`, `:2736`, `:2753`. |
| 2 | Concurrent submits create at most one run; `canSend` reflects the in-flight state | **Met.** WB-01 test at `app-state.bug-hunt.test.ts:193` sends once with a deferred API promise and asserts `canSend` stays false until release. |
| 3 | Switching conversations during a pending send preserves the new draft/attachments and never attaches the old run to the new view | **Met.** WB-02 test at `:215`. |
| 4 | Draft-cleanup failure after run creation still tracks and monitors the run; no false failure or duplicate invite | **Met.** WB-03 test at `:248`. |
| 5 | Repeated SSE failures reach the retry limit and terminal UI; a successful stream resets the counter | **Met.** WB-04 tests at `:272` and `:289`. |
| 6 | Late web-search evidence and `fetchWebSource` responses cannot cross conversation boundaries | **Met.** WB-05 tests at `:318` and `:339`. |
| 7 | Overlapping history searches/paging show only the latest query's results | **Met.** WB-06 tests at `:359`, `:380` and `:407`. |
| 8 | The five deterministic E2E contracts pass with strict assertions; README build steps work from a clean checkout | **Met.** All five specs plus the corrected export-format assertion pass in the focused Chromium run (62 passed). README puts `web/dist` before Rust compile/run, and a fresh clone of commit `c0b1fe2` with no `web/dist`, `web/node_modules` or `target` passed `npm ci --prefix web`, `npm --prefix web run build` and `cargo build --locked --release -p eggui-server` (log `/tmp/eggui-fresh-clone.log`). |
| 9 | Full Rust and web gates plus focused Chromium specs pass; closure record is written | **Met.** Results below; this record is the closure. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 10 binaries: 2,309 passed, 0 failed, 13 ignored (log `/tmp/eggui-rust-final.log`, exit 0) |
| `npm run check` (in `web`) | pass — svelte-check 0 errors, 0 warnings |
| `npm run test` (in `web`) | pass — 153 test files, 1,447 tests |
| `npm run build` (in `web`) | pass — built in 6.88s |
| `npm run asset-budget` (in `web`) | PASS — 19,080,207 bytes (19.08 MB) across 116 files; JavaScript 2,587,916 bytes (2.59 MB) across 21 files |
| `npm run check:client-api-types` (in `web`) | pass (exit 0) |
| Focused Chromium suite (`foundation`, `m030-visual-review`, `space-m014/15/16`, `themes`, `m005-tts`, `m007-image-generation`, `m031-visual-review`; ports 4183–4186, state `./e2e/.auth/state-4183.json`) | **62 passed (2.3m), exit 0** (log `/tmp/eggui-focused-e2e-final.log`) |
| Media specs rerun (`m005-tts`, `m007-image-generation`) | 4 passed (9.1s), exit 0 (log `/tmp/eggui-media-e2e.log`) |
| Follow-up web gates (`npm run check`, `npm run test`, `npm run build`, `npm run asset-budget`, `npm run check:client-api-types`) | pass — 0/0 check; 153 files / 1,447 tests; build 6.02 s; budget PASS 19,081,077 bytes / 2,588,786 JS; types exit 0 (`/tmp/eggui-followup-web.log`) |
| Follow-up Rust gates (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`) | pass — **2,312 passed, 0 failed, 13 ignored** in 10 binaries (`/tmp/eggui-followup-rust-final.log`) |
| Follow-up E2E (`chromium`, `firefox`, `webkit`; responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation; Chromium also themes and m031-visual-review) | **34 passed, 2 skipped (1.7m), exit 0** (`/tmp/eggui-followup-e2e.log`) |
| Fresh-clone README build (`git clone` of `c0b1fe2` with no `web/dist`, `web/node_modules` or `target`; `npm ci --prefix web`, `npm --prefix web run build`, `cargo build --locked --release -p eggui-server`) | **pass** — npm ci 181 packages (2s), Vite built 5.84s, release build 6m44s, exit 0 (`/tmp/eggui-fresh-clone.log`) |

## Migration and compatibility

No database migration, export change, route change or public API change. `README.md` is documentation-only. E2E updates align stale expectations to shipped behavior without weakening the M030 phone layout contract or the layout assertions.

## Known limits and risks

- The E2E data directory can retain a stale SQLite WAL after an abrupt Playwright server stop, causing preflight to report `Conversation database is corrupt.`; the harness workaround is `PRAGMA wal_checkpoint(TRUNCATE)` on `target/e2e-data/accounts/.../eggui.sqlite3`. This is a test-harness caveat, not a product change.
- Full-suite, theme/visual and evidence-screenshot coverage remains Chromium; the follow-up cross-browser smoke (responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation) passed on Firefox and WebKit.
- Fresh-clone README verification used a local clone of commit `c0b1fe2` on macOS arm64 (not a network clone from GitHub); Windows remains unsupported and unclaimed.
- The delivery is committed at `c0b1fe2` on `feat/auto-20261224-ac618ae5`; pre-existing modified/untracked screenshots elsewhere remain untouched and uncommitted.

## Recommendation

**closed.** All nine acceptance items are met, including the fresh-clone README build check; the recorded harness/browser limits remain.
