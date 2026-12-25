# Attachments M007 — Multimodal output and seamless image generation (Phase 1 `generate_image` tool)

Status: **closed for Phase 1 scope** (2026-12-24; [closure record](../../closure/attachments/007-status.md)). Phase 2/3 work is explicitly deferred and not claimed; no schema migration or new ADR; changes committed in this branch delivery. Follow-up added dedicated image quota-refusal and cancellation tests and cross-browser browser coverage.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [Multimodal and image generation](../../research/2026-12-24-multimodal-and-image-generation.md).
Process: [planning process](../../003-planning-process.md). No new ADR; no schema migration.

## 1. Objective

Make image generation seamless in chat without making the selected chat model itself image-capable: add an explicit `generate_image` tool backed by a configured image-generation provider connection/model. Persist returned bytes through the existing attachment store and Library, attach the durable reference to the assistant message so it renders and downloads like any image attachment, and gate the tool on explicit configuration. Existing multimodal image input remains unchanged.

Primary class: feature/integration — provider image adapter, catalog tool, durable asset delivery, settings/UI, and safe failure handling.

## 2. Readiness and dependencies

- **Hard:** none. Existing image input, attachment store, Library, quota reservation, generated-report delivery, and tool catalog/handler registry are present.
- **Interface:** provider connections/secrets (`eggui-integrations::catalog`, `openai` secret/bounded request helpers), settings DTO/store/UI, `AttachmentStore`/attachment registration, `library::capture_generated_asset_with_row_reserved`, `state.document_parts`, `commit_assistant_message` extra parts, `MessageItem` image attachment rendering.
- **Operational:** mock/local provider test server; no external image API call required for gates; Node 22.23.5 and Rust toolchain.

## 3. Inspected current-state evidence

- Image input exists for models marked image-capable: composer gating and `provider_content` base64 data-URL input (`crates/eggui-server/src/main.rs:26560-26612`); model output parsing recognizes text/reasoning/usage/tool-call deltas only (`crates/eggui-integrations/src/openai.rs:790-850`). No image output is requested or parsed.
- Tool exposure is catalog-driven: `ToolSpec`/catalog (`crates/eggui-server/src/tools/catalog.rs`), definition candidates (`main.rs:12748-12837`), `ToolHandler`/registry/dispatch (`main.rs:21098-21700`), availability (`main.rs:24453-24495`), completeness tests (`main.rs:32614+,44860+,54708+`). Existing `Attachments` category is available.
- Generated-report delivery shows the durable pattern: quota reserve, `AttachmentStore` persist/put, register attachment metadata, best-effort Library capture with `origin="generated"`, run/conversation IDs, and pending part recording (`documents/deliver.rs`; `main.rs:16086-16237`; `library.rs:334-405`).
- `commit_assistant_message` (`eggui-store/src/lib.rs:19429-20170`) currently allows only `"document" | "coding_result" | "coding_artifact"` extra parts and inserts `message_attachments` only for research papers; `MessageItem.svelte:184-216` already renders stored image attachments via the attachment download route.
- Settings path: `AppSettings` DTO (`client_api_dtos.rs:1178-1254`), `get_settings`/`PatchSettings`/`patch_settings` (`main.rs:9457,9669,9752`), app_settings helpers (`eggui-store/src/lib.rs:10560-11030`), web settings state/API/generated types, Settings General tab (`SettingsPage.svelte`).
- External API facts (research note): OpenAI-compatible `POST {base_url}/images/generations` with `model`, `prompt`, `n`, `size`; GPT Image models return base64 image data; URL-returning shapes are not portable and create SSRF/redirect risk.

## 4. Invariants and non-goals

- Keep image generation distinct from image-understanding/vision capability; do not overload `image_capability` or require the chat model to accept images.
- Use only the explicitly configured provider connection/model and existing server-side secret resolution; never expose credentials/bytes in logs/events, never fetch provider-returned URLs, never accept arbitrary server paths.
- Prompt/response/output are bounded: prompt 1–2000 chars, one image per call first, supported sizes `1024x1024|1536x1024|1024x1536`, connection timeout/max-response/byte caps, output MIME sniffed (PNG/JPEG/WebP/GIF), quota reserved before persistence.
- Tool success is reported only after attachment bytes and metadata are durably registered; partial failures return a safe error and do not leave a success claim, dangling message reference, or orphan quota reservation.
- Phase 1 exposes the tool to direct owner chat only (`OwnerChat`); no bots/delegated runs, no direct provider chat image output, no URL fetch, no editing/masks/multiple images, no streamed preview, no new schema/route.
- No provider-specific model names hard-coded in settings defaults; user configures connection/model explicitly.

## 5. Expected changes

1. **Settings/UI:** add `image_generation_enabled` (bool, default false), `image_generation_connection_id`, and `image_generation_model` to `AppSettings`, `PatchSettings`, GET/PATCH settings, app_settings store helpers, web state/API/generated client types. Add a compact Settings General section/card (e.g., `ImageGenerationSettings.svelte`) with enabled toggle, connection selector, model input, destination/privacy copy, and clear configured/unconfigured status. Validate/handle missing connection/model with an actionable state; changing settings does not call a provider.
2. **Provider image adapter:** add a bounded adapter module (e.g., `crates/eggui-integrations/src/images.rs`) that selects the configured connection, resolves its secret via existing provider helpers, posts `{model,prompt,n:1,size?}` to the connection's image endpoint (`{base_url}/images/generations`, using existing URL normalization), enforces timeout/response-byte caps, parses base64 `data[0].b64_json` only (reject URL-only/empty/malformed responses), decodes with a byte cap, sniffs actual image bytes and MIME, and returns bytes+MIME. Map provider/network/limit/format errors to safe classes; never log prompt/bytes/credentials. Add fixture-based tests with a local HTTP server (request path/headers/body, success, secret header, URL rejection, bad base64, non-image bytes, oversized response/body, timeout/status errors).
3. **Tool catalog/handler:** add `generate_image` to `Attachments` category: capability `Network`/`Egress` as appropriate, surface `CHAT`, requirements `OwnerChat` + new readiness requirement (e.g., `ImageGenerationReady`), exclusive execution, calls budget class, default tool enablement consistent with catalog; input schema `{prompt: string (1..2000), size?: enum(1024x1024,1536x1024,1024x1536), additionalProperties:false}`; add definition candidate, `ToolHandler::GenerateImage`, registry/dispatch branch, availability construction (enabled + connection/model resolved for the caller/account), and catalog/handler completeness tests. Tool description tells the model the generated image is returned as an attached asset; no base64 or provider URLs in the result.
4. **Durable delivery + message attachment:** on successful generation, reserve storage quota, put bytes via `AttachmentStore`, register attachment metadata (owner/conversation/run, MIME, size, kind image), capture a generated Library row using the reserved-row helper with source run/conversation/title, and record a pending `attachment` part for the run/message. Extend `commit_assistant_message` allowed extra part types with `attachment` and insert `message_attachments` rows for attachment parts (and content_json parts) so `MessageItem` renders the image with the existing download route. Release quota on pre-persist failure; best-effort library capture as in generated reports; return bounded JSON with attachment ID (and library ID if captured), MIME/size, and no image payload. Add store/server tests for delivery, attachment row/message reference, Library row, quota failure/rollback, provider failure, and message rendering/download reference.
5. **Web/tests/docs:** settings UI unit coverage; existing MessageItem image rendering test extended with generated attachment reference if needed; browser verification of Settings General on desktop/mobile (and authenticated image download/render if a fixture path is practical). Update docs (`architecture/` multimodal/tools/provider or supported-features as appropriate) with Phase 1 limits and Phase 2/3 follow-ups (OpenRouter/Gemini dedicated adapters, direct provider-chat image output, editing/multiple images). Write closure `plans/closure/attachments/007-status.md`.

## 6. Ordered work packages

1. **WP1 — Settings/DTO/store/web contract** (fields, helpers, PatchSettings, generated client types, Settings UI).
2. **WP2 — Provider image adapter** with bounded request/response, base64-only decode, MIME sniff, safe errors, fixture tests.
3. **WP3 — Tool catalog/definition/dispatch/readiness** and completeness tests.
4. **WP4 — Durable persistence + assistant message attachment** (`commit_assistant_message` extension, pending part, Library, quota, result JSON) and tests.
5. **WP5 — UI/browser verification, docs, closure, registry.** Run web/Rust gates, settings screenshot(s), and closure record.

## 7. Crash, cancel, error, and concurrency semantics

- Tool execution is exclusive for the run; cancellation/drop after quota reserve but before persistence releases the reservation; after persistence, bytes/metadata remain owned and any later message-commit failure must not claim success (surface safe error and keep cleanup/reconciliation deterministic).
- Provider timeout/transport/status/oversize/invalid-base64/non-image/URL-only responses map to safe error classes; no partial attachment row or message reference on failure. No provider retry storm; existing request timeout/bounds apply.
- Quota refusal returns a safe refusal before provider call or before persistence as appropriate (provider call should not run if quota cannot accommodate the configured max? At minimum reserve before writing; document chosen ordering) and never leaves a leaked reservation.
- Tool result does not include base64/image bytes; logs/events contain only IDs, MIME, byte size, and safe failure classes. Assistant message commit and attachment rows are transactional; image attachment is displayed only after both exist.

## 8. Migration and compatibility

No schema migration: settings live in existing `app_settings`; attachment/message/Library tables already support image attachments and generated assets. Existing chat/image-input behavior is unchanged when image generation is disabled (default). Phase 1 adds one additive tool and optional settings fields; clients ignoring them remain compatible. Phase 2 (OpenRouter Images/Gemini/Responses) and Phase 3 (editing/multi-image/streaming) are separate plans; no compatibility promise for provider-native chat image output yet.

## 9. Focused and broad tests

- Integrations/provider adapter fixtures: request shape/secret, base64 decode, URL rejection, bad/empty data, MIME sniff (PNG/JPEG/WebP/GIF), non-image, oversized body/output, timeout, status errors, no secret/prompt/bytes in errors/logs.
- Server: catalog/handler completeness, readiness gating (disabled/unconfigured vs configured), owner-chat-only availability, arg validation (prompt length/size/additional properties), provider success→attachment+library+message attachment+tool result, provider failure/quota failure/rollback, assistant message commit accepts attachment part and rejects bad part types, download/rendering reference test, no image payload in events/logs.
- Web: settings state/API/types and Settings General UI test; MessageItem generated attachment rendering if component-tested; build/check/test/asset-budget.
- Browser: Settings General desktop/mobile smoke and screenshot; if feasible, scripted E2E with mock provider image endpoint showing generated image in chat (otherwise record why unverified and cover server path).
- Broad: full Rust gates and web gates.

## 10. Verification commands

```bash
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cd web && npm run check && npm run test && npm run build && npm run asset-budget
cd .. && cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```
After DTO changes run `npm run generate:client-api-types` / `npm run check:client-api-types` in `web` as the repository requires.

## 11. Docs

- Update `architecture/` multimodal/tools/provider/settings documentation with Phase 1 capability, gating, privacy/egress, limits, and deferred phases.
- `plans/closure/attachments/007-status.md`: requirements-to-evidence matrix, commands/results, browser/settings evidence, known limits/Phase 2–3 handoff.
- `plans/registry.md`, `bugs.md`/research note if statuses updated.
- No new ADR required: image generation rides the existing provider connection/secret boundary and adds no canonical storage/protocol break.

## 12. Acceptance

1. Settings expose enabled/connection/model for image generation through DTO/store/GET/PATCH/generated types and a Settings General UI with clear configured/unconfigured/privacy copy.
2. A configured owner chat can call `generate_image`; an unconfigured/disabled chat, bot, or delegated run does not see/execute it; prompt/size validation is enforced.
3. Adapter sends the configured model/prompt to the configured connection's `/images/generations` with server-side secret and bounded timeout/response; accepts base64 images only, sniffs valid MIME, rejects URL/malformed/oversized/non-image responses, and leaks no prompt/bytes/secrets.
4. Successful generation persists bytes via `AttachmentStore`, registers an image attachment, creates a generated Library row, attaches the durable image reference to the assistant message, and renders/downloads it through existing image UI; tool result contains IDs/metadata, never base64.
5. Failure/quota/cancel paths leave no success claim, dangling attachment/message reference, or leaked quota reservation; safe errors surface in UI/tool result.
6. Gate and library/registration tests pass; no image payload in logs/events; full Rust/web gates and closure record complete.
7. Phase 2/3 work (other adapters, direct provider-chat image output, editing/multiple/streaming) is explicitly documented as deferred/separate planning.

## 13. Stop conditions

- Stop if image generation cannot ride the existing connection/secret/bounds boundary without exposing credentials or adding URL fetching.
- Stop if durable attachment/library/message linking requires a schema migration or changes canonical message parts incompatibly; reassess/extend DTO/plan rather than forcing.
- Stop if a provider response cannot be validated/sniffed safely or limits cannot bound memory/bytes; refuse that response shape.
- Stop if owner-chat-only gating cannot be enforced by the existing requirement/availability surface; do not ship an ungated tool.
- Stop if testing would require a real paid provider call to claim closure; use local fixtures and record the limit.

## 14. Closure evidence and handoff

Write `plans/closure/attachments/007-status.md` with commits, requirements-to-evidence matrix, exact commands/results, Settings/browser evidence, provider fixture coverage, quota/rollback evidence, known limits, and Phase 2/3 handoff. Update registry/docs. Handoff: OpenRouter/Gemini adapters, Responses/OpenRouter native image output, editing/masks/multi-image, and streamed previews are follow-up plans.
