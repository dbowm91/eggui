# Provider M005 — Configured server TTS and manual read-aloud for chats, bots, and Space pages

Status: **closed** (2026-12-24; [closure record](../../closure/provider/005-status.md)). No schema migration, no durable audio and no new ADR; changes committed in this branch delivery. Follow-up added the real-server client-disconnect cancellation test and cross-browser browser coverage.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [TTS output](../../research/2026-12-24-tts-output.md), [bugs.md](../../../bugs.md).
Process: [planning process](../../003-planning-process.md). No new ADR; no schema migration.

## 1. Objective

Wire read-aloud so a user with a configured TTS model (provider connection + model + optional voice in Settings) can manually play completed assistant messages in regular chats and autonomous-bot conversations, and read Space pages (title + prose). Synthesis runs through an authenticated server endpoint using the configured provider; no browser-only SpeechSynthesis baseline, no auto-speak for bot output or any unattended run, and no persisted audio in this phase.

Primary class: feature/integration — authenticated server TTS adapter, settings, speech projection, and playback UI/lifecycle.

## 2. Readiness and dependencies

- **Hard:** none. Existing provider connections/secrets/bounds helpers, settings DTO/store/routes, shared `MessageItem`/`MessageList` for chat and bots, Space page Markdown/editor, and plugin CSP are present.
- **Interface:** `AppSettings`/`PatchSettings`/app_settings helpers; local and global provider resolution; provider connection timeout/max-response bounds; `MessageItem` completed-message actions; `PageEditor`/`SpacePage` page draft title/body; CSP constants in `plugins.rs`.
- **Operational:** local mock provider route for audio fixtures; Node 22.23.5; Rust toolchain; browser verification on isolated ports.

## 3. Inspected current-state evidence

- No audio output/read-aloud path exists. `web/src/lib/components/chat/document-viewer.test.ts:71` asserts the removed Read aloud action; `foundation.spec.ts:563` expects the removed coming-soon placeholder.
- Regular and bot conversations share `MessageList`/`MessageItem` (`ChatWorkspace.svelte:14,266`; `MessageList.svelte`; `MessageItem.svelte:224-261` assistant action row). Completed messages vs live streaming are tracked in app state; MSG action must target completed visible messages.
- Space pages render Markdown in `PageEditor` from `draftTitle`/`draftBody` (`SpacePage.svelte:614-617`; `PageEditor.svelte:753-780` head includes format bar, save/insert/details controls; phone head is a 2-row grid per M030, M031 must stay intact). Raw Markdown/code fences must not be spoken.
- Settings are session-gated via GET/PATCH `/api/v1/settings` (`main.rs:2611,9457,9752`), DTO `AppSettings` (`client_api_dtos.rs:1178`), persistence `app_settings` (`eggui-store/src/lib.rs:10560-11030`), web`api.ts`/`app-state`/Settings General tab.
- Provider connections hold endpoint/credential source/timeout/response-byte caps; secrets resolve server-side (`catalog.rs`, `openai.rs:1004-1015,1030-1089`). Local connections use `state.providers`; global connections resolve via existing global-provider helpers.
- `BASE_APP_CSP`/`app_csp` (`plugins.rs:2268-2293`) lack `media-src`; Blob audio playback needs `media-src 'self' blob:` in both.
- OpenAI-compatible `POST /v1/audio/speech` accepts `model`, `input` (max 4,096 chars), `voice`, optional `instructions`/`response_format`/`speed`, returns `application/octet-stream`. Current OpenAI speech model names are scheduled for shutdown 2027-01-06; no default/hard-coded deprecated model may ship. Adapter must validate/sniff audio bytes and bound output.

## 4. Invariants and non-goals

- **Configured TTS model is required:** no browser SpeechSynthesis fallback or unconfigured read-aloud. Missing/wrong config yields an actionable safe error/disabled control; never call an arbitrary endpoint or infer credentials.
- No automatic speech: bot completions/unattended wakes never speak; only explicit owner button/menu activation triggers playback (manual bot-message playback is allowed).
- Never log or persist text-to-speak, audio bytes, prompts, or provider credentials; audio is transient only (no attachment/Library/backup/export/quota/metering change). No provider-returned URL fetching.
- Bounded input (non-empty, ≤4,096 characters, reject not truncate) and bounded output (byte cap + timeout); validate audio magic/MIME (mp3/wav/ogg/flac) instead of trusting headers; map failures to safe error codes.
- Single active playback in the UI; stop/abort/revoke Blob URLs on stop, end, content change, route/page change, or new request; no accumulating audio queue.
- Preserve M030 phone head geometry and M031 visual corrections; do not auto-start audio on page load or run completion. No schema migration, no new ADR, no chat-model coupling.

## 5. Expected changes

1. **Settings/DTO/store/UI:** add `tts_connection_id`, `tts_model`, `tts_voice` (optional voice; provider adapter requires a voice when its contract requires one, or server rejects `tts_voice_required` if empty) to `AppSettings`, `PatchSettings`, GET/PATCH, store helpers, web state/API/generated client types. Add `ReadAloudSettings.svelte` in Settings General (or a clearly linked section in General) with connection selector (local/global connections available to the account), model input, voice input, configured/unconfigured status, and privacy copy that text is sent to the configured provider. No hard-coded deprecated model defaults; placeholders only.
2. **Provider speech adapter:** add bounded adapter module (e.g., `crates/eggui-integrations/src/speech.rs`) that takes an explicit resolved connection and model/voice/text, posts `{model,input,voice?,response_format:"mp3"}` to `{base_url}/audio/speech` via existing provider request/secret/timeout/bounds patterns, buffers under a strict byte cap, validates audio magic (MP3/WAV/OGG/FLAC) and maps to safe MIME (`audio/mpeg`, `audio/wav`, `audio/ogg`, `audio/flac`), rejects empty/HTML/non-audio/oversized/timeout/status errors with safe classes. Never logs input/audio/secrets; unit/fixture tests with a local HTTP server (request shape/secret, valid tiny WAV/MP3, invalid bytes, wrong content type, oversized, timeout, provider error).
3. **Server endpoint:** add session-gated `POST /api/v1/tts/speech` accepting `{text}`; validate non-empty and ≤4,096 chars (count characters, not bytes) without truncation; load TTS settings; resolve explicit local/global connection under the caller's account; reject missing config with `tts_not_configured` (and safe specific classes `tts_text_empty`, `tts_text_too_long`, `tts_connection_not_found`, `tts_voice_required`, `tts_provider_error`, `tts_timeout`, `tts_invalid_audio`, `tts_response_too_large`); return audio bytes with validated `Content-Type`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`; no persistence/events/metering; request drop cancels upstream. Add routes/DTO and tests for auth, missing config, invalid/over-limit text, success, provider errors, bounds, no secret/text/audio leakage.
4. **Web speech projection + controller:** add testable `read-aloud.ts` projection helpers: message speech from final visible assistant text (strip Markdown syntax, code fences/inline code, citations/links metadata, tool/work metadata; keep readable prose); page speech includes title + rendered prose and excludes code/raw Markdown/hidden editor state/attachment bytes. Add playback controller (`read-aloud.svelte.ts` or equivalent) with single active playback keyed by owner (message/page), request abort, Blob URL revoke on stop/end/error/replace/navigation, loading/playing/error states, and safe user-visible error messages (including over-limit configuration guidance). Unit tests with fake Audio/fetch/URL cover extraction, single-active stop/retrigger, abort/revoke, error mapping, and no auto-start.
5. **UI integration:** add a manual `Read aloud` / `Stop reading` action to completed assistant `MessageItem` actions (shared by regular and bot chats; unavailable/hidden while streaming; no bot auto-play path); add a page-level `Read aloud` / `Stop reading` control for Space pages (title + prose) that fits the current M030 two-row phone head without increasing height/overflow (e.g., compact action in the page editor/actions area/menu that remains keyboard accessible). Update `document-viewer.test.ts` and `foundation.spec.ts:563` to assert the live manual control (no coming-soon placeholder). Add a focused browser test that configures the mock TTS route/connection via UI or fixture, clicks Read aloud on a completed chat message and a Space page, observes the `/api/v1/tts/speech` request/playback state, and stops playback (manual bot-message path included if practical). Update CSP: add `media-src 'self' blob:` to both `BASE_APP_CSP` and `app_csp` and their tests.
6. **Mock provider + docs:** add a mock provider `/v1/audio/speech` route returning a valid tiny WAV fixture for tests/visual verification. Update docs (`architecture/provider`/voice/read-aloud or `docs/local-operations.md`) with configuration, privacy boundary, 4,096-char limit, no-persistence/no-auto-speak contract, and model lifecycle caveat. Write closure `plans/closure/provider/005-status.md`.

## 6. Ordered work packages

1. **WP1 — Settings/DTO/store/web/client types + Settings General UI** for TTS connection/model/voice.
2. **WP2 — Provider speech adapter** with bounded auth request, audio sniff/MIME, safe errors, and fixture tests.
3. **WP3 — Authenticated server endpoint + DTO/route + tests** (config, auth, limits, errors, redaction, cancellation) and mock provider route.
4. **WP4 — Speech projection + playback controller + unit tests** (chat/message and page extraction, single playback, abort/revoke, no auto-speak).
5. **WP5 — Chat/bot MessageItem action + Space page control + CSP + web tests/E2E**, keeping M030/M031 layout gates green.
6. **WP6 — Verification, docs, closure, registry.** Run Rust/web gates and focused browser TTS test/screenshots; write closure record; update registry/bugs.md.

## 7. Crash, cancel, error, and concurrency semantics

- Server validates before calling provider; provider timeout/oversize/invalid audio returns a safe JSON error with no partial audio; dropping the request aborts upstream work. Missing/invalid settings produce `tts_not_configured` (or safe specific error), never a fallback provider or browser speech.
- Client makes one request per manual activation; a new activation stops/aborts/revokes the prior playback; stop, audio end, message/page change, or unmount cancels fetch/playback and revokes the Blob URL. Concurrent clicks cannot leave two audios or stale state.
- Errors surface inline/accessible status and reset the button; playback failure never crashes chat/page; no auto-retry loops. Bot completion/wake state machine has no call into read-aloud.
- No server-side storage/lock/queue; synthesized audio is transient in memory/blob. Text is sent only to the explicitly configured connection host chosen by settings.

## 8. Migration and compatibility

No schema migration: TTS settings use existing `app_settings` via DTO/patch/store. Additive optional settings and one authenticated endpoint; clients without fields remain compatible. Audio is not persisted, so no attachment/export/backup/quota/metering migration. CSP adds `media-src 'self' blob:` to the app policy only (widget sandbox preview CSP unchanged). No hard-coded OpenAI model; the adapter is a provider-specific endpoint mapping so another TTS provider can be added later without changing UI/projection. If a future provider needs a different request/response, add a new adapter; do not silently map unsupported settings.

## 9. Focused and broad tests

- Provider adapter fixtures: request path/body/secret, WAV/MP3/OGG/FLAC sniffing, invalid/HTML/empty, oversized output, timeout, provider status mapping, no text/audio/secret logging.
- Server endpoint: unauthenticated refusal, missing/invalid settings, connection not found (local/global), empty/over-4,096-character text, success returns validated audio + no-store/nosniff, provider failure/timeout/invalid audio, cancellation, no persistence/log leakage.
- Web unit: projection strips Markdown/code/citations/tool metadata, page includes title/prose and skips code; controller single active playback, stop/abort/revoke, error/loading/playing states, no auto-start; settings state/API/types/UI test; updated `document-viewer.test.ts`.
- Browser: focused TTS spec on isolated ports with mock provider audio route, manual chat message playback + stop, Space page playback, bot message manual control (and verify unattended bot completion does not auto-speak), CSP/playback works; screenshots/measurements for Settings/Chat/Space; M030 visual spec remains green.
- Broad: full Rust gates and web gates; client API type check.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd web && npm run check && npm run test && npm run build && npm run asset-budget
# after DTO changes: npm run generate:client-api-types && npm run check:client-api-types
cd .. && cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cd web && EGGUI_E2E_PORT=4183 EGGUI_MOCK_PROVIDER_PORT=4184 EGGUI_WIDGET_PORT=4185 EGGUI_FIXTURE_PLUGIN_PORT=4186 EGGUI_E2E_STATE_PATH=./e2e/.auth/state-4183.json npx playwright test --project=chromium e2e/<focused-tts-spec>.spec.ts e2e/foundation.spec.ts e2e/m030-visual-review.spec.ts
```

## 11. Docs

- Update provider/voice/read-aloud architecture docs and `docs/local-operations.md` (where TTS settings/model lifecycle are documented) with configuration, egress/privacy, limits, no persistence, manual-only bots, and model-name lifecycle warning.
- `plans/closure/provider/005-status.md`: requirement-to-evidence matrix, commands/results, mock/provider fixture evidence, browser/visual evidence, known limits.
- `plans/registry.md`, `bugs.md`: statuses/closure links.
- No new ADR: reuses provider connection/secret boundary, app_settings, existing auth middleware, and existing message/page surfaces; no durable storage/protocol change.

## 12. Acceptance

1. TTS settings (connection, model, optional voice) round-trip through DTO/store/GET/PATCH/generated client/UI; no model is hard-coded; missing configuration leaves read-aloud unavailable with an actionable message and never uses browser SpeechSynthesis or an arbitrary endpoint.
2. Authenticated `POST /api/v1/tts/speech` validates bounded text (non-empty, ≤4,096 chars, reject not truncate), resolves only the configured local/global connection under account rules, calls the provider speech endpoint with server-side secret, enforces timeout/byte caps, validates audio MIME/magic, and returns safe audio headers/error codes with no text/audio/secret logging or persistence.
3. Completed assistant messages in regular and bot chats show a manual Read aloud/Stop action; partial streaming messages cannot be read; bot completions/unattended runs never auto-speak; playback stops/revokes on stop, end, message/conversation change, or navigation.
4. Space pages have a manual Read aloud/Stop control that reads title + prose, excludes code/raw Markdown/hidden state, fits the M030 phone layout, and stops on page change/unmount.
5. Single active playback, abort/retry/error states, and Blob URL cleanup work in unit and browser tests; CSP allows Blob audio for the app shell and widgets/preview CSP is unchanged.
6. Mock provider route and focused browser verification demonstrate manual chat/bot/page playback; focused and full Rust/web gates pass; closure record written.
7. No auto-speak, durable audio, attachment/export/quota/metering change, or schema migration was introduced.

## 13. Stop conditions

- Stop if read-aloud would require a browser SpeechSynthesis fallback or an unconfigured/default model; the user requires a configured TTS model.
- Stop if provider credentials cannot be resolved through the existing connection boundary or the endpoint would accept arbitrary URLs/chat-model use.
- Stop if the audio response cannot be byte/MIME-bounded safely or would need to be persisted to make playback work.
- Stop if adding page/chat controls breaks M030 phone head geometry or causes overflow; choose a compact existing action/menu placement before weakening gates.
- Stop if any provider call in tests requires a real paid API key; use local fixtures and record limits.
- Stop if automatic speech is introduced for bots/unattended runs; manual activation only.

## 14. Closure evidence and handoff

Write `plans/closure/provider/005-status.md` with commits, requirement-to-evidence matrix, exact commands/results, provider fixture and server endpoint evidence, browser manual playback/stop/no-auto-speak evidence, settings/space visual checks, known limits, and SDK/model lifecycle note. Update registry/docs/bugs.md. Handoff: long-text chunking/queueing, additional TTS provider adapters, and any durable audio/metering policy require separate plans; no hard-coded deprecated model ships.
