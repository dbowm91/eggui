# Text-to-speech output for EggUI — 2026-12-24

Status: research/design note; no product source or tests changed. Baseline inspected: `84a4e99`.
Method: targeted static inspection of chat, Space, settings, provider, attachment, quota, and account-export paths; read the primary API/browser documentation linked below. No synthesis request, runtime test, or benchmark was run.

## 1. Summary

EggUI has no first-class read-aloud/audio-output path in the inspected chat or Space UI. A prior message “Read aloud” action is explicitly asserted absent by a test. Chats and bot conversations share the same message renderer, while Space page bodies are Markdown. These are natural places for explicit, user-triggered playback.

**Recommendation:** add an opt-in, user-initiated read-aloud control for completed assistant messages and a page-level control for Space pages. Use the browser Web Speech `SpeechSynthesis` API as the small, zero-server-call baseline, while being honest that voice availability and local-vs-remote processing vary. Keep cloud synthesis behind a provider adapter and authenticated server proxy, not as an assumed extension of chat completions. Do not hard-code OpenAI’s current `/v1/audio/speech` models: the official docs say the listed models are scheduled to shut down on 2027-01-06, shortly after this research date.

Do not auto-speak bot output, including unattended runs. Do not persist synthesized audio in the first slice; it is derived, regenerable output and durable audio would introduce attachment, retention, quota, backup, and download work without an established requirement.

## 2. Current state and evidence

### Chat and Space surfaces

- The removed “Read aloud” message action is covered by `web/src/lib/components/chat/document-viewer.test.ts:71`.
- Regular and bot conversations use the shared `MessageList` / `MessageItem` path (`web/src/lib/components/chat/ChatWorkspace.svelte:14,266`; `web/src/lib/components/chat/MessageList.svelte:8,30,34,68,103,107,116,141,151`). `ChatWorkspace` separately identifies bot conversations; `MessageItem` has bot-specific presentation (`web/src/lib/components/chat/MessageItem.svelte:34`). A single message action can therefore cover both while retaining a bot-autoplay prohibition.
- `MessageList` handles saved messages separately from live streaming and terminal partial text; the state stores live text and run completion (`web/src/lib/app-state.svelte.ts:469,778-779,4323-4324,4407`). MVP playback should target a completed visible assistant message, not partial streaming deltas. The UI should stop playback on explicit stop, content change, or navigation.
- Space pages pass `draftTitle` and `draftBody` into `PageEditor` (`web/src/lib/components/space/SpacePage.svelte:614-617`). The body is Markdown rendered as sections/blocks, not plain speech-ready text (`web/src/lib/components/space/PageEditor.svelte:32-33,117-118,900-956`). Read visible prose/title rather than sending raw Markdown, code fences, hidden editor state, or attachment bytes.
- No audio element, `SpeechSynthesis` handling, or audio attachment kind was found in the inspected UI/server paths (`crates/eggui-server/src/main.rs:3500-3570`). This is a scoped observation, not a claim about every dependency or platform.

### Configuration, credentials, storage, and security

- App settings are served through `/api/v1/settings` with GET/PATCH handlers (`crates/eggui-server/src/main.rs:2611,9457,9752`) and session middleware (`main.rs:3366`). The typed client DTO is `AppSettings` (`crates/eggui-core/src/client_api_dtos.rs:1178`); the browser API helpers are in `web/src/lib/api.ts:1151,1251`. Persisted settings use the `app_settings` table (`crates/eggui-store/migrations/0008_web_search_defaults.sql:1-8`).
- Provider connections already represent endpoint, credential source, timeout, and response-byte limits (`crates/eggui-integrations/src/catalog.rs:13-32,136-159`). Credentials may be stored API keys or environment references and are resolved server-side (`crates/eggui-integrations/src/openai.rs:1004-1015`). Any cloud adapter must use an explicitly selected connection and never expose its credential to the browser or infer/send it to another host.
- Existing response handling bounds the request and response path (`crates/eggui-integrations/src/openai.rs:1030-1089`). TTS additionally needs audio content-type validation and an output-byte cap; audio bytes should not enter chat logs, run events, or application logs.
- Storage quotas/reservations are for durable objects (`crates/eggui-server/src/quotas.rs:262-316`). Account export is a hashed account bundle (`crates/eggui-server/src/account_move.rs:322-333,334-488`), not a media playback API. Transient audio avoids new attachment/export semantics. If persistence is later requested, reuse the attachment path deliberately and define quota, retention, backup, and deletion behavior.
- Bot token accounting is a durable event ledger based on provider-reported input/output tokens (`crates/eggui-server/src/bots/budget.rs:208-248,293-317`). It does not define audio-duration/provider-cost accounting. Do not silently treat TTS as chat tokens or charge it to bot budgets; define a separate policy only if cloud TTS billing/accounting is required.
- The inspected plugin CSP has no explicit `media-src` directive (`crates/eggui-server/src/plugins.rs:2268`). If a cloud adapter returns a Blob URL for browser playback, verify the effective CSP and add only the needed media source allowance.

## 3. External API findings

### OpenAI Speech API

- `POST /v1/audio/speech` accepts `model`, `input` (maximum 4,096 characters), `voice`, optional `instructions`, `response_format`, and `speed` (0.25–4.0). The docs list MP3, Opus, AAC, FLAC, WAV, and PCM output; document 13 built-in voices; and specify an `application/octet-stream` response. The adapter must map the selected output format to a safe browser playback MIME type instead of trusting arbitrary provider headers. [Create speech](https://developers.openai.com/api/reference/resources/audio/subresources/speech/methods/create.md)
- The text-to-speech guide covers voice and format behavior. The deprecations page marks `tts-1`, `tts-1-hd`, and `gpt-4o-mini-tts` for shutdown on **2027-01-06**. The named replacement is on the Realtime API and is not a drop-in `/v1/audio/speech` model. Verify the live support matrix before implementing an OpenAI adapter; treat the endpoint as one provider-specific adapter, not the architecture contract. [Text-to-speech guide](https://developers.openai.com/api/docs/guides/text-to-speech.md) · [Deprecations](https://developers.openai.com/api/docs/deprecations/)

### Browser SpeechSynthesis

- The Web Speech API exposes `speak()`, queue control, `cancel()`, and a browser-provided voice list. Voice availability, pronunciation, and behavior vary by browser/OS. `SpeechSynthesisVoice.localService` indicates whether a given voice is local, but does not make a blanket guarantee that every browser voice is local or private. Provide a stop control and avoid promising a specific voice across devices. [MDN SpeechSynthesis](https://developer.mozilla.org/en-US/docs/Web/API/SpeechSynthesis) · [MDN localService](https://developer.mozilla.org/en-US/docs/Web/API/SpeechSynthesisVoice/localService)

## 4. Recommended design

### Phase 1 — explicit browser playback

1. Add a “Read aloud” action for completed assistant messages and a page-level action for Space title/body. Use shared message rendering so bots get the same manual control, but never trigger speech automatically from bot completion or unattended execution.
2. Extract text from the visible rendered content. For Space, include the title and rendered prose; exclude code, raw Markdown syntax, hidden/editor-only state, and attachment payloads. For chat, speak the final visible assistant text, not tool metadata or streaming partials.
3. Use `SpeechSynthesis` with the platform’s available voices. Provide play/stop and a modest rate/voice selector only if the voice list is available. Handle empty text, unavailable voices, rapid retriggers, and page/message changes. Cancel previous speech before starting another item; avoid an accumulating speech queue.
4. Make the processing boundary clear: a browser voice may be local or remote. Do not label it “offline” or “private” based only on this API. Do not make an audio file or store a speech result.

### Phase 2 — optional provider-backed synthesis

1. Add a provider interface independent of chat completion. A cloud TTS setting should name an explicit provider connection and supported model/voice/format; keep it distinct from the current chat model. Store only references/defaults in app settings and resolve secrets on the server.
2. Add an authenticated, session-gated server endpoint that accepts bounded text/options, calls only the selected provider, applies timeout and output-byte limits, validates status/content type/format, and returns audio bytes. Never accept a user-supplied URL or fetch a provider-returned URL in the MVP.
3. Make provider availability explicit. Reject text beyond the selected adapter’s limit (4,096 chars for the documented OpenAI speech request) with an actionable response; do not silently truncate. Long-text chunking, sequencing, and interruption can be a later feature.
4. Let the client play a transient response, stop/abort requests, revoke Blob URLs, and replace/clear prior audio. Avoid durable attachment storage in this phase. Add a narrowly scoped CSP change only if browser verification shows it is needed.
5. Do not ship a hard-coded OpenAI model from the soon-to-be-deprecated set. Select an adapter/model only after confirming current endpoint availability and migration path; keep OpenAI request/response mapping isolated so another provider can be added without changing message rendering.

## 5. Work breakdown and acceptance checks

1. **Text extraction and UI:** add testable helpers for message/page speech text; add accessible explicit controls and playback lifecycle. Verify code/hidden Markdown does not leak into spoken text, no partial message auto-starts, manual bot-message playback works, and unattended bot runs never speak.
2. **Browser adapter:** wrap `SpeechSynthesis` behind a small client interface for deterministic tests. Verify voice-list refresh, unavailable/empty voice handling, cancel/stop/retrigger, and navigation cleanup. Check keyboard and screen-reader semantics.
3. **Optional server adapter/config:** only after a supported provider is chosen, add settings DTO/store/UI, authenticated endpoint, provider mapping, timeout/byte limits, safe content types, and error mapping. Test missing config, auth, over-limit text/response, provider failure, cancellation, and credential redaction.
4. **Security/quality:** test CSP-backed playback in the browser, ensure prompts/audio bytes/secrets do not appear in logs or run events, and review privacy copy for browser-provided and cloud voices. Add a distinct metering/billing design only if product policy requires it.

## 6. Risks and assumptions

- **OpenAI model lifecycle:** all three named Speech API models are scheduled to shut down 2027-01-06, so implementation that assumes one of them will become a near-term breakage. Re-verify the docs and replacement compatibility at implementation time.
- **Voice and privacy variance:** browser voices are platform-dependent and may be remote; server TTS sends selected message/page text to the configured provider. Tell users which path is active and do not claim local processing without evidence.
- **Content extraction:** Markdown, tool output, attachments, and partial assistant text need a deliberate speech projection. Reading all serialized content risks speaking code, metadata, or hidden editor state.
- **Playback lifecycle:** concurrent requests, page changes, user stop, failed provider calls, long text, and browser autoplay policies require explicit UI state. Manual activation avoids surprise audio and unattended bot output.
- **Audio handling:** untrusted/malformed bytes, oversized responses, MIME mismatch, CSP, Blob URL cleanup, and accidental persistence/logging need tests. Durable generated audio would also add backup and quota scope.
- **Accounting:** current bot budgets meter token usage, not audio duration or TTS provider charges. Usage display/chargeback remains an explicit product decision, not part of the browser-only slice.

Assumptions: the first release is an on-demand read-aloud UX, not downloadable/generated audio, continuous streaming narration, or autonomous bot speech. Browser-native speech is an acceptable initial baseline; cloud voice consistency is optional and requires a separately selected, currently supported provider. These assumptions should be revisited if a specific cloud provider/model is a hard requirement.

## 7. Sources

Primary API/browser documentation read on 2026-12-24; provider availability and dates should be checked again when implementation begins.

- [OpenAI Speech API: create speech](https://developers.openai.com/api/reference/resources/audio/subresources/speech/methods/create.md)
- [OpenAI text-to-speech guide](https://developers.openai.com/api/docs/guides/text-to-speech.md)
- [OpenAI deprecations](https://developers.openai.com/api/docs/deprecations/)
- [MDN: SpeechSynthesis](https://developer.mozilla.org/en-US/docs/Web/API/SpeechSynthesis)
- [MDN: SpeechSynthesisVoice.localService](https://developer.mozilla.org/en-US/docs/Web/API/SpeechSynthesisVoice/localService)
- [Open WebUI self-hosted TTS](https://docs.openwebui.com/features/voice/self-hosted-tts/) — implementation precedent only, not a compatibility contract.
