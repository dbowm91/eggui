# Client API M002 — Web UI generated client

Status: **closed with known limits**; see [closure record](../../closure/client-api/002-status.md). M001 is closed with known limits. [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md) accepted 2026-11-21. No SQL schema change. This proof of concept keeps the canonical web UI on the frozen contract and demonstrates one offline non-browser client on the same local surface.

Repository baseline: implementation changes are uncommitted on `4abd0c9ac33e9f5d2b68ab4d592b5b14bf1a6334`; no implementation commit or push was requested. The final Rust-generated schema input is SHA-256 `848ddaecb5889147b4d15c7537cded0160720a925b2d4a9a2cb4b4971df3532a`, with route manifest SHA-256 `02c5eef116af9cff5df66261b7f0fac24cfbf85ae8d7c5c6ca9d2d736e88bfcb`. Do not regenerate the client types from any other contract source or reformat unrelated files.

Source roadmap: [client-api roadmap](../../subsystems/client-api-roadmap.md). Applicable ADRs: [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md), [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md). Process: [planning process](../../003-planning-process.md) §2.

Primary class: infrastructure. The consumer path is the existing web UI, not a new frontend.

## 1. Objective

Prove the M001 contract covers the canonical UI, and that a non-browser local client can use it, without changing product behavior.

M001 freezes the types and the schema. This milestone generates the TypeScript types from that schema, points `web/src/lib/api.ts` at them, and adds an offline Rust smoke that sends `Host` and `Origin` and performs a health read, a conversation create, and one SSE read. The Svelte screens stay as they are. No TUI, desktop shell, or phone client is built.

## 2. Readiness and dependencies

HARD: Client API M001 closed, including the checked-in schema, the route classification, and `architecture/client-api.md`.

INTERFACE: `web/src/lib/api.ts` (`request` at line 2160, `streamRunEvents` at line 2134, `subscribeToWorkspaceEvents` at line 1801), `web/src/lib/app-state.svelte.ts` event branches, and `web/playwright.config.ts` (ports 4173–4176, one worker, `target/e2e-data` and `target/e2e-config`).

SOFT: none.

OPERATIONAL: a local Playwright run. It is not a live-provider smoke and must not use the owner's data directory.

## 3. Inspected current-state evidence

- `api.ts` is a hand-written client of about 2,200 lines. Fetch uses relative `/api/v1` URLs. That relative base is what the embedded UI and the Vite dev server both rely on.
- `streamGenerationEvents` reads `text/event-stream` and casts each `data:` payload to `GenerationEvent`. It does not reject an unknown `event.type`. `app-state.svelte.ts` branches on the kinds it knows and does not branch on `coding_artifact`. Typing that kind must not add a visible card.
- Workspace freshness is an `EventSource` that refetches on `changed`. A non-browser client can do the same with an SSE read; it does not need `EventSource` specifically.
- Mutations from a browser send `Origin` because the page is on the listener's origin. A Rust client must set `Host` and, on mutations, `Origin: http://{bind}` itself. Admission is not changed to skip that check.
- Playwright starts its own server with `cargo run -p eggui-server --features test-fixtures` and stores data under `target/`. Ports 4173 (app), 4174 (mock provider), 4175 (widget), and 4176 (fixture plugin) must be free. One worker. The suite can rewrite tracked screenshots under `plans/closure/`; this milestone must not commit those rewrites.
- The server already has test-fixture stream routes behind the `test-fixtures` feature (`/__test/stream` and its siblings, merged only in that feature). The smoke uses those or an equivalent offline fixture. It does not call a live model provider.

## 4. Invariants and non-goals

Invariants:

- The web UI's requests stay relative `/api/v1` calls. An optional base URL defaults to empty and is not used by the Svelte app.
- Generated types are a view of the M001 schema. They are not a second contract. If the generator cannot represent a schema type, stop. Do not hand-edit the generated file to paper over it.
- Event handling branches do not change. An unknown event kind is still ignored, not thrown, and not rendered as text.
- Admission, bind, CORS, and body limits do not change.
- The smoke is offline, loopback, and uses a fresh directory under `target/`.
- No provider secret appears in the generated types, the smoke, or screenshots.

Non-goals:

- New screens, navigation, or visual changes.
- Handling `coding_artifact` live events in the web UI. The persisted part remains the reload source.
- A TUI, desktop shell, phone client, or remote bind.
- A missing-Origin exemption. The smoke sends the header; it does not weaken the check.
- Regenerating the Rust schema from TypeScript.
- Splitting `api.ts` into a new public SDK crate. A generated types module plus the existing fetch helpers is the proof.

## 5. Expected changes

Code:

- A build-time TypeScript emitter, qualified against the M001 schema before it is added. The generated `.ts` file is checked in. A test or script fails if regeneration changes it.
- `api.ts` imports those types and deletes the hand-written duplicates. Fetch, upload, and SSE functions stay. `request` gains an optional base URL argument or a module-level setter whose default is `''`. The Svelte app does not set it.
- One Rust integration test, feature-gated consistently with existing server tests, that boots the app on an ephemeral loopback port with fresh `target/` directories and performs the smoke in §6.
- No Svelte component edits unless a generated type makes an existing call fail to typecheck. That fix must be a type annotation or a field the server already returns. A required component behavior change is a stop. The implementation narrows `currentConversation` to the generated conversation-detail type and normalizes omitted `question.options` to `[]` when building the existing pending-question state (`app-state.svelte.ts:3887`); supplied options and event/render branches are unchanged, and an omitted list correctly represents free-form questions.

Storage: none.

Protocol: none beyond consuming M001. The client profile gains a "reference client" note: the web UI uses a relative base; a non-browser client passes the listener origin and the two headers. Amend `architecture/client-api.md` only for that note.

Security: unchanged. The smoke demonstrates the existing admission rule. It does not add a client credential.

Dependency: a TypeScript generator is a frontend build-time tool, which the planning principles already allow. Qualify its public API against the checked-in schema. Do not add a runtime Node dependency to the server. If no generator can emit the tagged unions, stop rather than maintaining the types by hand.

## 6. Ordered work packages

### Work package A — Generate the types

Qualify the emitter on the M001 schema, including `GenerationEvent`, `ApiError` with optional `retry_after_ms`, and a content part with an unknown-part escape. Check in the output. Wire a drift check into `npm --prefix web run check` or a small script the check invokes. Do not point the app at the generated file until the drift check is green on its own.

### Work package B — Switch the web client

Replace hand-written DTOs in `api.ts` with the generated types. Keep function names and URLs. Keep `XMLHttpRequest` upload behavior for attachments. Keep the SSE parser's tolerance for an unrecognized event kind: the generated union must not force a throw on an unknown `type`.

If `app-state.svelte.ts` only typechecks because of the old cast, narrow the cast at the existing branches. Do not add a `coding_artifact` branch.

The optional base URL is covered by a unit test that requests `/api/v1/healthz` with an empty base and with an explicit origin. The Svelte app uses the empty base.

### Work package C — Offline non-browser smoke

In a server test, bind an ephemeral loopback port, use fresh directories under `target/`, and:

1. `GET /api/v1/healthz` with the matching `Host` and `Accept: application/json`. Expect the versioned health body.
2. `POST /api/v1/conversations` with `Host`, `Origin: http://{host}`, and `Content-Type: application/json`. Expect a conversation id. A second POST without `Origin` still returns `invalid_origin`. That negative is required; it proves this milestone did not weaken admission.
3. Read one SSE frame from the existing test-fixture stream, or from a run event written by the test store without a provider call. Parse it as `GenerationEvent`. Do not start a live generation.

The smoke is not a second client library. It is evidence that the documented headers are sufficient.

### Work package D — Canonical UI gate

Run the web unit suite, `svelte-check`, the production build, and the Playwright suite. Playwright uses its config ports and `target/` data dirs. Do not point it at `~/.local/share/eggui` or at a live owner server. If 4173–4176 are occupied, stop and say so. Do not reuse a running instance. If Playwright rewrites tracked screenshots, restore them before any commit. This milestone has no visual change.

## 7. Crash, cancel, error and concurrency semantics

Unchanged on the server. The web stream still stops when its `AbortSignal` fires, still counts parsed frames, and still surfaces a non-OK response as `ApiRequestError` with `retry_after_ms` when the body has that field.

The smoke does not cancel a live run. It does not share a data directory with another process. Playwright stays at one worker.

## 8. Migration and compatibility

No migration. The generated types must accept current responses, including omitted optional fields. A web build against the M001 server is the compatibility proof. Relative URLs keep the packaged binary and the Vite dev server working without a configured host.

## 9. Focused tests

- Regenerating the TypeScript from the M001 schema produces no diff.
- `api.ts` has no second declaration of `GenerationEvent`, `ApiError`, or `Message`.
- The empty base URL requests a relative path. An explicit base URL prefixes it and does not double a slash.
- The stream parser still delivers a frame whose `event.type` is not in the known set, without throwing.
- The Rust smoke covers health, a conversation create with `Origin`, the missing-Origin rejection, and one offline SSE frame.
- Existing `api.test.ts` cases still pass, updated only where they asserted a hand-written type alias that moved.

## 10. Broad tests and verification commands

```sh
cargo fmt --all -- --check
cargo test -p eggui-server -- --test-threads=1
cd web && npm run check && npm run test && npm run build
```

Server tests use fresh `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR` under `target/`.

Playwright, from `web/`, one run at a time, after confirming 4173–4176 are free:

```sh
npx playwright test --reporter=line --workers=1
```

The config already sets `target/e2e-data` and `target/e2e-config`. Do not override those to the owner's live directories. If `cargo fmt --all -- --check` fails only in untouched files, record that and do not reformat them.

## 11. Documentation

Amend `architecture/client-api.md` with the reference-client note: relative base for the web UI, explicit origin plus `Host` and `Origin` for a non-browser local client, and the statement that remote access is not authorized. Update the roadmap and registry only through the closure record. Do not add a public SDK guide or a phone-client guide.

## 12. Acceptance criteria

- The web UI typechecks and builds against generated types, and those types regenerate from the M001 schema.
- `svelte-check`, the web unit suite, and the production build pass.
- Playwright passes against a server started by its own config, with no committed screenshot churn.
- The Rust smoke creates a conversation only when `Origin` matches, is rejected without it, and reads one offline SSE frame.
- No Svelte behavior change, no admission change, and no new frontend.

## 13. Stop conditions

Stop if the generator cannot represent the M001 schema and the fix would be a hand-written type or a schema fork. Stop if switching types requires a route, status, or body change. Stop if a component change would alter what the owner sees. Stop if the smoke can only pass by weakening admission or by calling a live provider. Stop if Playwright requires the owner's live data directory or an already-running server. Stop if the work starts a TUI, desktop shell, or remote-access design.

## 14. Closure and handoff

Closure requires the commands in §10, the smoke transcript in the closure record, and confirmation that tracked screenshots were not rewritten. These gates passed; see [the M002 closure record](../../closure/client-api/002-status.md). The documented workspace formatting and combined strict-Clippy baselines remain exceptions in untouched code, not M002 regressions. A Playwright failure that predates this milestone stays a failure; do not lower the gate.

Handoff: the contract is proven for the canonical UI and for one offline local client. A later frontend still needs its own plan. Remote access still needs a security ADR. Neither is implied by this closure.
