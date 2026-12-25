# Foundation M004 — Harness hot-path performance: single context serialization, typed SSE frames, and lazy chat chunk

Status: **closed** (2026-12-24; [closure record](../../closure/foundation/004-status.md)). No schema, API or dependency change; changes committed in this branch delivery.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [Harness performance](../../research/2026-12-24-harness-performance.md).
Process: [planning process](../../003-planning-process.md). No new ADR.

## 1. Objective

Take the low-risk, source-proven harness hot-path wins that can be verified without a new store abstraction or schema: serialize provider context once per round instead of twice, replace the `serde_json::Value` SSE chat-frame parse with a tolerant typed representation, and load the chat component chunk on demand rather than in the initial bundle. Record measurement gates for the deferred candidates instead of guessing.

Primary class: performance/allocations — provider round accounting, stream frame parsing, and initial web transfer.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** existing provider request shape, `MAX_CHAT_CONTEXT_BYTES` budget semantics, SSE parsing outputs, routed-page loading contract in `App.svelte`, and asset budget remain unchanged.
- **Operational:** `web/dist` must be built for Rust embed checks; Node 22.23.5; baseline bundle report available from `npm run build`.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/main.rs:25038-25044` calls `provider_messages_bytes(&messages)` for run accounting and then `context_exceeds_budget(&messages)`; both helpers serialize the full message slice (`:26595-26620`), so the same round serializes it twice.
- `crates/eggui-integrations/src/openai.rs:790-850`: `parse_chat_frame` deserializes each frame into `serde_json::Value` and probes usage/choices. Streaming delta buffering already exists; this work targets only parse allocation/CPU.
- `web/src/App.svelte:7` statically imports `ChatWorkspace`, while other routed pages use dynamic imports through `importRoutePage` (`:69-80`) and the chat branch mounts eagerly (`:261-263`).
- Source research candidates HP-02/03/04/05/07/08 require runtime/query-plan profiling or store redesign and are explicitly deferred with gates below.

## 4. Invariants and non-goals

- Provider context byte count must be identical to the previous `serde_json::to_vec(messages)` length for the same messages; do not change the measured representation, budget threshold, compaction, or preflight behavior.
- Typed SSE parser must remain tolerant of provider extensions, unknown fields, missing fields, empty frames, malformed JSON, split tool-call arguments, usage frames, and error frames; emitted events must be byte-for-byte equivalent at the parser boundary.
- Chat remains the primary route: lazy load must show a bounded loading state, support retry on chunk failure, preserve navigation back to chat, and not add a blank screen; it must not introduce generic route splitting.
- No schema migration, no store rewrite, no new queue/heartbeat semantics, no dependency addition, no provider URL/API change.
- Deferred candidates: do not implement attachment materialization caching (HP-02), atomic sequence allocation (HP-03), combined idle SSE reads (HP-04), page/chat indexes (HP-05), markdown streaming cache (HP-07), worker polling backoff (HP-08) in this plan.

## 5. Expected changes

- **Server (`main.rs`):** add one shared helper that serializes provider messages once and returns the byte length (and reuse for `context_exceeds_budget`); in the provider-round path compute the length once and feed both `set_run_context_bytes` and the budget comparison. Keep the existing fallback/error behavior for serialization failure. Add unit tests for short, just-below, at, and above `MAX_CHAT_CONTEXT_BYTES`, and a test that a round records the exact serialized length.
- **Integrations (`openai.rs`):** replace `Value`-based frame probing with narrow typed/borrowed serde structs for error, usage, choices/delta content/reasoning/tool_calls; keep an explicit fallback for frame shapes not covered (malformed/unknown tolerated as today). Add fixture tests covering text, reasoning, usage, empty, error, unknown extension fields, missing fields, malformed JSON, and split tool-call deltas; preserve parser API and outputs. Add a bounded micro-benchmark-style test or count assertion where feasible (e.g., parse fixture loop) without making CI timing-flaky.
- **Web (`App.svelte`):** convert `ChatWorkspace` to a dynamic import routed through `importRoutePage` (or a dedicated awaited loader) with the existing loading/error/retry UI; remove the eager import and eager branch; ensure route-coalescing logic mounts chat when loaded, preserves props/state, and disposes cleanly. Verify production build emits a separate chat chunk and reduces initial entry bytes; `npm run asset-budget` must pass.
- **Measurements:** record before/after entry/chunk sizes and context serialization count; leave a short note in the closure record. No docs changes beyond closure/registry (architecture docs unaffected).

## 6. Ordered work packages

1. **WP1 — HP-01 single context serialization.** Implement the shared serialized-length helper and use it once per provider round; add tests for exact counts and boundary behavior; run focused server tests.
2. **WP2 — HP-06 typed SSE frame parser.** Introduce typed frame structs/parser while preserving tolerance and outputs; add fixture tests; run integrations tests.
3. **WP3 — HP-09 lazy ChatWorkspace chunk.** Route chat through the existing dynamic loader pattern with loading/error fallback; build and inspect chunk graph; verify asset budget and a chat smoke; adjust only if the chunk split regresses route loading.
4. **WP4 — Verification and closure.** Run Rust fmt/clippy/full tests and web check/test/build/asset-budget; record serialization count, parser fixtures, and bundle/chunk measurements in `plans/closure/foundation/004-status.md`; update registry.

## 7. Crash, cancel, error, and concurrency semantics

- Context serialization failure keeps the current behavior (no budget bypass; accounting is conservative as before).
- Parser must not panic on malformed/truncated frames; errors retain current classification (malformed JSON vs provider error frame).
- Lazy chat load failure shows the existing route-load error with Retry, keeps the shell/sidebar usable, and does not lose drafts or active runs (state lives in `app-state`); rapid route changes are discarded by the existing attempt/route checks.
- No new background work or locks.

## 8. Migration and compatibility

No database, export, protocol, or API change. Bundle layout changes only (chat becomes a separate JS chunk). Parser and DTO wire shapes are unchanged. Deferred HP-02/03/04/05/07/08 remain source-research candidates with gates: instrument first, then implement only with measured benefit and preserved invariants; reject changes that worsen pickup latency, search semantics, or streaming output.

## 9. Focused and broad tests

- Server: new context-size/serialization tests, existing compaction/preflight tests, full `eggui-server` suite.
- Integrations: new typed-parser fixture tests (text/reasoning/usage/tool-call/error/empty/unknown/malformed/split), existing parser tests.
- Web: `npm run check`, `npm run test` (App/routing tests as applicable), `npm run build`, `npm run asset-budget`; compare entry/chunk sizes.
- Browser smoke: focused chat/navigation E2E (e.g. `foundation.spec.ts` chat path or `themes.spec.ts` route navigation) on isolated ports.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd web && npm run check && npm run test && npm run build && npm run asset-budget
cd .. && cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test -p eggui-integrations -p eggui-server -- --test-threads=1
cargo test --workspace --all-targets --locked -- --test-threads=1
cd web && EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/themes.spec.ts
```

## 11. Docs

- `plans/closure/foundation/004-status.md`: implementation summary, before/after bundle/chunk bytes, serialization count, fixture and gate commands/results, deferred candidates with measurement gates.
- `plans/registry.md`: status and closure link.
- No product docs change required; note deferred candidates remain research-only.

## 12. Acceptance

1. A provider round serializes the context once and records exactly the same byte count as before; boundary tests below/at/above the limit pass.
2. The typed SSE parser produces output-equivalent frames for all fixtures, including malformed/unknown/split cases, without `serde_json::Value` as the frame probe.
3. Chat loads on demand as a separate production chunk, with loading/error/retry states; non-chat entry does not eagerly load `ChatWorkspace`; `asset-budget` passes.
4. Full Rust and web gates pass; focused browser smoke passes; closure record records measurements and deferred work.
5. No schema/API/export change and no new dependency.

## 13. Stop conditions

- Stop if provider context bytes would change or compaction/preflight tests disagree with the new helper.
- Stop if the typed parser changes tolerance/error classification for any fixture, or requires changing the provider streaming contract.
- Stop if lazy chat loading causes a blank route, breaks direct chat reload/navigation, or fails the asset budget; revert the split and record the measurement instead of forcing it.
- Stop if a candidate requires a schema migration or a new store API; that is separate planning.

## 14. Closure evidence and handoff

Record commits, requirements-to-evidence matrix, exact commands/results, bundle/chunk sizes, serialization count, and deferred gate notes in `plans/closure/foundation/004-status.md`; update registry. Handoff: HP-02/03/04/05/07/08 require runtime/query-plan measurement before any separate plan.
