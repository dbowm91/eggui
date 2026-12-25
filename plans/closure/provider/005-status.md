# Provider M005 — Configured server TTS and manual read-aloud for chats, bots and Space pages: closure record

Status: **closed**, 2026-12-24. No schema migration, no durable audio and no new ADR. One authenticated route was added. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash.

Plan: [005-tts-read-aloud](../../implementation/provider/005-tts-read-aloud.md). Roadmap: [provider roadmap](../../subsystems/provider-roadmap.md). Research: [2026-12-24 TTS output](../../research/2026-12-24-tts-output.md).

## What changed

| Area | Change |
|---|---|
| Settings/DTO/store/web | Added optional `tts_connection_id`, `tts_model`, `tts_voice` to `AppSettings`/`PatchSettings` and GET/PATCH (`crates/eggui-core/src/client_api_dtos.rs`), store helpers `crates/eggui-store/src/lib.rs:4271`–`:4294`, client types and `web/src/lib/api.ts`/`app-state.svelte.ts`. `ReadAloudSettings.svelte` in Settings → General offers connection selector, model and voice inputs, configured/unconfigured state and privacy copy; no hard-coded model or voice; Configured requires connection + model + voice. Tests `web/src/lib/components/settings/media-settings.test.ts:134`–`:199`, `:201`–`:236`. |
| Provider speech adapter | New `crates/eggui-integrations/src/speech.rs` (exported through `eggui-integrations/src/lib.rs`) uses explicit connection/model/voice, rejects empty or >4,096-character text without truncation (`SPEECH_TEXT_MAX_CHARS` `:18`), posts `{model,input,voice?,response_format:"mp3"}` to `/audio/speech` with the server-resolved secret, bounds the response at 8 MiB (`:20`) / connection cap, sniffs WAV/OGG/FLAC/MPEG (`sniff_audio_media_type` `:99`) and maps errors to safe classes. Unit/fixture tests `:224`–`:437` cover signatures, request/secret, optional voice, formats, HTML/empty/oversize/timeout/status errors and exact-limit/no-truncation. |
| Server endpoint | `POST /api/v1/tts/speech` (`crates/eggui-server/src/main.rs:2616`) is session-gated with `chat.use` (`permissions.rs:470`). `tts_speech` (`main.rs:11740`) rejects empty (`tts_text_empty`) and >4,096 characters (`tts_text_too_long`) without truncation, loads settings, rejects missing config (`tts_not_configured`), requires voice (`409 tts_voice_required`, `:11772`), resolves only the configured local/granted global connection (`tts_connection_not_found` on missing), calls the adapter, and returns audio bytes with sniffed `Content-Type`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`. Safe classes include `tts_provider_error`, `tts_timeout`, `tts_invalid_audio`, `tts_response_too_large`. Nothing is persisted, logged or metered; the handler awaits the upstream request directly. |
| Web projection/controller | `web/src/lib/read-aloud.ts` provides `messageSpeechText` (final visible text; strips Markdown, code fences/inline code, HTML, citations/link metadata and tool/work metadata) and `pageSpeechText` (title + prose, excludes code fences/raw Markdown/HTML/citations/hidden state). `read-aloud.svelte.ts` implements single-owner manual playback with loading/playing/error state, request abort, stale-result rejection, Blob URL revoke on stop/end/error/replace and safe error messages. Unit tests `read-aloud.test.ts` and `read-aloud.svelte.test.ts`. |
| UI/CSP/mock | `MessageItem.svelte` adds manual Read aloud/Stop reading for completed assistant messages (shared by regular and bot chats; unavailable while streaming); `SpacePage.svelte` adds a compact manual control and stops on page switch/unmount without changing the M030 two-row phone head. No bot completion/wake path calls read-aloud. `crates/eggui-server/src/plugins.rs:2268` and `:2291` add `media-src 'self' blob:` to the app shell CSP only; widget/preview CSP is unchanged. Mock provider serves `/v1/audio/speech` with a tiny WAV. |
| Docs | `architecture/providers-and-events.md`, `architecture/client-api.md`, `docs/local-operations.md` document settings/privacy, the 4,096-character reject-not-truncate limit, no persistence/no auto-speak, endpoint/error classes and model-name lifecycle caveat. |
| Follow-up — disconnect cancellation | `tts_client_disconnect_cancels_the_inflight_provider_request` (`crates/eggui-server/src/main.rs:60574`) starts a real EggUI server in front of a mock provider `/v1/audio/speech` that signals entry and registers a drop notice; it drives the client request until the provider observes it, drops the request, and asserts the provider handler future is dropped within 3 s (timeout 30 s response never completes). This closes the earlier "no dedicated disconnect test" caveat. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | TTS settings (connection, model, optional voice) round-trip through DTO/store/GET/PATCH/generated client/UI; no hard-coded model; missing config leaves read-aloud unavailable with actionable message and never uses browser SpeechSynthesis or an arbitrary endpoint | **Met.** Settings fields/helpers/DTO/generated types; `media-settings.test.ts` asserts no default model/voice, Configured only with all three, trimmed save and actionable empty connection state; server returns `tts_not_configured`/`tts_voice_required`; web uses only the configured endpoint and no SpeechSynthesis fallback. |
| 2 | Authenticated `POST /api/v1/tts/speech` validates non-empty ≤4,096 chars reject-not-truncate, resolves only configured local/global connection under account rules, calls provider with server-side secret, enforces timeout/byte caps, validates audio MIME/magic, returns safe audio headers/error codes with no text/audio/secret logging or persistence | **Met.** `tts_speech_validates_input_configuration_and_returns_bounded_audio` (`main.rs:60285`) covers whitespace/4097/not-configured/voice-required/missing-connection/success headers/exact 4096/provider error/invalid audio; `tts_route_requires_a_session` (`:60383`) asserts 401; adapter fixture tests cover timeout/oversize/secret/request shape; no persistence/logging/metering code. `tts_client_disconnect_cancels_the_inflight_provider_request` (`main.rs:60574`) proves a client disconnect drops the in-flight provider request through the real server without waiting for the provider response. |
| 3 | Completed assistant messages in regular and bot chats show a manual Read aloud/Stop action; streaming messages cannot be read; bot completions/unattended runs never auto-speak; playback stops/revokes on stop, end, message/conversation change or navigation | **Met.** `MessageItem.svelte` condition/owner cleanup; controller tests for manual-only start, stop/abort/revoke/end/error; `document-viewer.test.ts:63` asserts the live action; `m005-tts.spec.ts` chat and bot tests (`:124`, `:330`) prove manual play and no bot auto-speak. |
| 4 | Space pages have a manual control reading title + prose, excluding code/raw Markdown/hidden state, fitting the M030 phone layout, stopping on page change/unmount | **Met.** `pageSpeechText` tests (`read-aloud.test.ts:80`–`:110`); `SpacePage.svelte:102`–`:119` and compact action; `m005-tts.spec.ts:234` verifies title/prose playback without code and stops on close; `space-m014/15/16` pass in the focused 62-test run. |
| 5 | Single active playback, abort/retry/error states, Blob URL cleanup in unit and browser tests; CSP allows Blob audio for app shell and widget/preview CSP unchanged | **Met.** Controller tests at `read-aloud.svelte.test.ts:85`–`:295`; browser `m005` checks play/stop and request state; CSP diff changes only `BASE_APP_CSP`/`app_csp`, tests at `plugins.rs:3012`/`:3022` assert `media-src 'self' blob:`; preview CSP untouched. |
| 6 | Mock provider route and focused browser verification demonstrate manual chat/bot/page playback; focused and full Rust/web gates pass; closure record written | **Met.** Mock `/v1/audio/speech`; `m005-tts.spec.ts` three tests pass in the 4-test media run and 62-test focused run; full gates pass; this record. |
| 7 | No auto-speak, durable audio, attachment/export/quota/metering change or schema migration | **Met.** Manual-only controller/UI and bot E2E assertion; transient audio response/Blob only; no persistence/export/quota/metering code; no migration; route/DTO additions only. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 2,309 passed, 0 failed, 13 ignored (log `/tmp/eggui-rust-final.log`, exit 0) |
| `npm run check` / `npm run test` / `npm run build` / `npm run asset-budget` / `npm run check:client-api-types` (in `web`) | pass — 0/0 check; 153 files / 1,447 tests; build 6.88s; budget PASS 19.08 MB total / 2.59 MB JS; types exit 0 |
| Focused Chromium suite (includes `m005-tts.spec.ts`, `foundation.spec.ts`, `m030-visual-review.spec.ts`, `space-m014/15/16`) | **62 passed (2.3m), exit 0** (log `/tmp/eggui-focused-e2e-final.log`) |
| Media specs rerun (`m005-tts`, `m007-image-generation`) | 4 passed (9.1s), exit 0 (log `/tmp/eggui-media-e2e.log`; M005's three tests passed) |
| Focused TTS tests `cargo test -p eggui-server tts_ -- --test-threads=1` | **3 passed**, exit 0 (log `/tmp/eggui-tts-tests.log`; includes disconnect cancellation) |
| Cross-browser E2E (`chromium`, `firefox`, `webkit`; responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation; Chromium also themes and m031-visual-review) | **34 passed, 2 skipped (1.7m), exit 0** (`/tmp/eggui-followup-e2e.log`); M005's three browser tests passed on Chromium, Firefox and WebKit |

## Browser and visual evidence

Screenshots under `plans/closure/provider/005/screenshots/`, captured in Chromium and inspected:

- `settings-read-aloud-configured.png` — Settings General read-aloud card configured with connection/model/voice, status and privacy copy.
- `chat-read-aloud-playing.png` — completed chat message with the manual `Stop reading` control active during playback.
- `space-read-aloud-playing.png` — Space page showing the read-aloud playing status while the page content (including code) remains visible; code is excluded from speech.
- `bot-read-aloud-manual.png` — bot chat message with the manual Read aloud control and no automatic playback.

## Migration and compatibility

No schema migration: TTS settings use existing `app_settings` via DTO/patch/store. Additive optional settings and one authenticated route; clients without the fields remain compatible. Audio is transient in memory/Blob and is not persisted, so there is no attachment/export/backup/quota/metering migration. `media-src 'self' blob:` is added to the app-shell CSP only; widget sandbox preview CSP is unchanged. No hard-coded deprecated model ships; the adapter targets the configured OpenAI-compatible `/audio/speech` endpoint only.

## Known limits and risks

- Text longer than 4,096 characters is rejected with `tts_text_too_long`, not chunked, queued or truncated; long-text chunking/queueing is deferred to separate planning.
- Only the configured OpenAI-compatible `/audio/speech` adapter is implemented; additional TTS provider adapters require separate plans. Model/voice lifecycle remains owner-managed (no hard-coded model).
- Audio is transient only: no durable audio, offline playback, export or metering. Playback requires the EggUI server and configured provider.
- Upstream request cancellation on client disconnect drops the in-flight Axum handler/reqwest future; `tts_client_disconnect_cancels_the_inflight_provider_request` covers the provider-request drop through the real server. Behavior after the provider has already returned its body is not separately tested.
- Verification uses the local mock/fixture provider, not a paid live TTS provider. Browser coverage: the M005 chat, bot and Space read-aloud tests passed on Chromium, Firefox and WebKit; closure screenshots remain Chromium evidence (non-Chromium runs write evidence only when an override directory is supplied).
- M030 phone layout gates pass; the Space read-aloud control was checked in the browser screenshots and the Space specs (including Firefox/WebKit for the M005 spec).
- No commits were made before this delivery; the work is committed with this closure record.

## Recommendation

**closed.** All seven acceptance items are met for manual, configured-server read-aloud across regular chats, bot chats and Space pages; long-text chunking, extra adapters and durable audio are explicitly deferred.
