# Attachments M007 — Multimodal output and seamless image generation (Phase 1 `generate_image` tool): closure record

Status: **closed** (Phase 1 scope), 2026-12-24. No schema migration, no new route and no new ADR. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash. Phase 2/3 work is explicitly deferred and is **not** claimed complete.

Plan: [007-multimodal-and-image-generation](../../implementation/attachments/007-multimodal-and-image-generation.md). Roadmap: [attachments roadmap](../../subsystems/attachments-roadmap.md). Research: [2026-12-24 multimodal and image generation](../../research/2026-12-24-multimodal-and-image-generation.md).

## What changed

| Area | Change |
|---|---|
| Settings/DTO/store/web | Added `image_generation_enabled` (default false), `image_generation_connection_id` and `image_generation_model` to `AppSettings`/`PatchSettings` (`crates/eggui-core/src/client_api_dtos.rs`), store helpers in `crates/eggui-store/src/lib.rs:4241`–`:4264`, GET/PATCH settings, regenerated client schema/types and `web/src/lib/api.ts`/`app-state.svelte.ts`. Settings → General renders `ImageGenerationSettings.svelte` with enabled toggle, connection selector, model input, configured/unconfigured guidance and destination/privacy copy. |
| Provider image adapter | New `crates/eggui-integrations/src/images.rs` (entered via `eggui-integrations/src/lib.rs`) posts `{model,prompt,n:1,size?}` to the configured connection's `/images/generations` with the server-resolved secret and connection timeout/response caps. It accepts only base64 `data[0].b64_json`, decodes with `IMAGE_OUTPUT_MAX_BYTES` (12 MiB), sniffs PNG/JPEG/GIF/WebP bytes (`sniff_image_media_type` `:134`) and never fetches a provider URL. Safe error classes; no prompt/bytes/secret logging. Fixture tests at `images.rs:269`, `:287`, `:313`, `:340`, `:361`, `:380`, `:417`. |
| Tool catalog and gating | `generate_image` is an Attachments-category Egress tool in the `CHAT` surface, default on, exclusive execution, calls budget class and discoverable tier, with requirements `OwnerChat` plus `ImageGenerationReady` (`crates/eggui-server/src/tools/catalog.rs`, definition `main.rs:14007`). Readiness (`main.rs:11360`) requires enabled + saved connection/model + resolved connection. Handler dispatch is `main.rs:22301`; handler is `main.rs:11446`. Bots, delegated runs, scheduled runs and deep research do not receive it. |
| Durable delivery and rollback | `handle_generate_image` validates prompt (1..2,000 chars), optional size (`1024x1024`, `1536x1024`, `1024x1536`) and unknown keys; reserves storage quota via shared `quotas::reserve_storage` (`main.rs:11586`); persists bytes via `AttachmentStore`, registers the attachment row, captures a generated Library row with row reservation (`:11629`), records a pending `attachment` part (`library_asset_id`, `title`, ids/metadata) and returns bounded JSON with ids/MIME/size only — no base64 or provider URL. Failures roll back (`rollback_registered_attachment`, `:5649`); cancellation checks run before the provider call and before storage. `commit_assistant_message` accepts `attachment` extra parts and inserts `message_attachments` rows (`crates/eggui-store/src/lib.rs:20222`). |
| Web/browser/tests | `MessageItem` renders generated image attachments through the existing attachment route. `web/e2e/m007-image-generation.spec.ts` configures Settings General and verifies a generated image renders in chat. `media-settings.test.ts` covers the image settings component and app-state media fields. Mock provider serves `/v1/images/generations` with a tiny PNG. |
| Follow-up — quota/cancel coverage | `crates/eggui-server/src/main.rs:60285` adds `generate_image_quota_refusal_leaves_no_attachment_library_asset_or_part`: with storage quota 0 the handler returns `quota_exceeded`/`storage_bytes`, leaves zero pending parts, attachments and Library rows, releases the reservation, and a retry after raising the quota succeeds. `main.rs:60370` adds `generate_image_cancellation_leaves_no_attachment_library_asset_or_part`: a pre-cancelled call never reaches the provider, and a mid-provider cancellation (slow fixture branch in `media_provider_fixture`) leaves zero pending parts, attachments and Library rows; both assert `ToolCallOutcome::Cancelled`. |
| Docs | `architecture/attachments.md` (Generated images), `architecture/tools.md` (Image generation), `architecture/providers-and-events.md` (Image and speech adapters) and `architecture/client-api.md` document Phase 1, privacy/limits and the deferred Phase 2/3 items. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Settings expose enabled/connection/model through DTO/store/GET/PATCH/generated types and a Settings General UI with clear configured/unconfigured/privacy copy | **Met.** DTO/store/API/generated client fields; `ImageGenerationSettings.svelte`; `media-settings.test.ts:69`–`:132` (defaults/off, no hard-coded model, empty connections, save/trim, Configured only with enabled+connection+model); `m007` browser test. |
| 2 | Configured owner chat can call `generate_image`; unconfigured/disabled chat, bot or delegated run does not see/execute it; prompt/size validation enforced | **Met.** Catalog requirement `OwnerChat` + `ImageGenerationReady`; readiness test `image_generation_requires_explicit_configuration_and_owner_chat` (`main.rs:60029`); invalid arguments (empty/over-2000/bad size/extra key) and no-provider-call assertions in `generate_image_rejects_invalid_arguments_and_provider_failures_cleanly` (`:60213`). |
| 3 | Adapter sends configured model/prompt to `/images/generations` with server-side secret and bounded timeout/response; base64-only; sniffs MIME; rejects URL/malformed/oversized/non-image; leaks no prompt/bytes/secrets | **Met.** `images.rs` request/secret/path, base64 decode caps, sniffing, URL-only/malformed/non-image/oversize/timeout/status fixtures at `:269`–`:417`; server maps failures to safe classes and does not log prompt/bytes. |
| 4 | Successful generation persists bytes via `AttachmentStore`, registers image attachment, creates generated Library row, attaches durable image reference to assistant message and renders/downloads through existing image UI; tool result IDs/metadata only | **Met.** `generate_image_delivers_an_attachment_library_asset_and_message_part` (`main.rs:60092`) asserts attachment row, Library row and message part link; handler returns ids/MIME/size only; `m007` browser test renders the generated image in chat via the existing route. |
| 5 | Failure/quota/cancel paths leave no success claim, dangling attachment/message reference or leaked quota reservation; safe errors surface in UI/tool result | **Met.** Provider/invalid-response failure test asserts no pending part, no attachment row and no Library row (`main.rs:60222`); `generate_image_quota_refusal_leaves_no_attachment_library_asset_or_part` (`main.rs:60285`) verifies quota refusal returns `quota_exceeded` (`storage_bytes`), calls the provider once, leaves zero pending parts/attachments/Library rows and releases the reservation so a retry after raising the quota succeeds; `generate_image_cancellation_leaves_no_attachment_library_asset_or_part` (`main.rs:60370`) verifies pre-provider and mid-provider cancellation leave zero pending parts/attachments/Library rows and record `Cancelled`; register/Library failures roll back. |
| 6 | Gate and library/registration tests pass; no image payload in logs/events; full Rust/web gates and closure record complete | **Met.** Tool/catalog completeness and server delivery tests pass; only ids/name/MIME/size appear in tool result/activity/events; full Rust and web gates pass (below); `m007` and media E2E pass; this record. |
| 7 | Phase 2/3 work (other adapters, direct provider-chat output, editing/multiple/streaming) explicitly documented as deferred/separate planning | **Met.** `architecture/attachments.md`, `architecture/tools.md` and `architecture/providers-and-events.md` state the deferred items. This closure claims Phase 1 only. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 2,309 passed, 0 failed, 13 ignored (log `/tmp/eggui-rust-final.log`, exit 0) |
| `npm run check` / `npm run test` / `npm run build` / `npm run asset-budget` / `npm run check:client-api-types` (in `web`) | pass — 0/0 check; 153 files / 1,447 tests; build 6.88s; budget PASS 19.08 MB total / 2.59 MB JS; types exit 0 |
| Focused Chromium suite (includes `m007-image-generation.spec.ts`) | **62 passed (2.3m), exit 0** (log `/tmp/eggui-focused-e2e-final.log`) |
| Media specs rerun (`m005-tts`, `m007-image-generation`) | 4 passed (9.1s), exit 0 (log `/tmp/eggui-media-e2e.log`; M007's one browser test passed) |
| Focused image tests `cargo test -p eggui-server generate_image -- --test-threads=1` | **4 passed**, exit 0 (log `/tmp/eggui-image-tests.log`; includes quota-refusal and cancellation coverage) |
| Cross-browser E2E (`chromium`, `firefox`, `webkit`; responsive-a11y, m004-lazy-chat, m005-tts, m007-image-generation; Chromium also themes and m031-visual-review) | **34 passed, 2 skipped (1.7m), exit 0** (`/tmp/eggui-followup-e2e.log`); M007's browser test passed on Chromium, Firefox and WebKit |

## Browser and visual evidence

Screenshots under `plans/closure/attachments/007/screenshots/`, captured in Chromium and inspected:

- `settings-image-generation-configured.png` — Settings General image-generation card in configured state with privacy/destination copy.
- `settings-image-generation-390.png` — the same card at phone width, no overflow, readable controls.
- `chat-generated-image.png` — a completed chat showing the generated image attachment rendered from the durable attachment route.

## Migration and compatibility

No database migration or new route: settings live in existing `app_settings`; attachments, Library assets and `message_attachments` already support image/generated sources; the assistant-message part uses the existing `attachment` type with optional `library_asset_id`/`title` fields and `commit_assistant_message` accepts it. Existing chat/image-input behavior is unchanged when image generation is disabled (default). The `base64` crate was already declared in workspace `Cargo.toml:17` as `base64 = "0.22"`; the change only adds `base64.workspace = true` to `crates/eggui-integrations/Cargo.toml` and the matching `Cargo.lock` dependency edge — no new crate version. Phase 1 adds one additive tool and optional settings fields; clients ignoring them remain compatible.

## Known limits and risks

- **Phase 2/3 deferred and not claimed:** OpenRouter/Gemini dedicated adapters, native provider-chat image output (Responses/OpenRouter), editing/masks, multiple images and streamed previews require separate plans. The adapter supports only the OpenAI-compatible `/images/generations` base64 `data[0].b64_json` response shape; URL-only responses are refused.
- **Quota/cancel behavior:** storage quota refusal happens after the provider call (the final byte size is known only then); the refusal returns `quota_exceeded`, releases the reservation and leaves no attachment, Library row or pending part, as covered by the dedicated quota test. Cancellation is checked before the provider call and before storage; a mid-provider cancellation waits for the bounded provider response and then leaves no attachment, Library row or pending part. No provider-side cancellation of an in-flight image request is claimed.
- No paid provider image call was made; adapter/server verification uses local fixtures and the mock provider.
- Browser coverage: the M007 browser spec passed on Chromium, Firefox and WebKit. Closure screenshots remain Chromium evidence (non-Chromium runs write evidence only when an override directory is supplied).
- No commits were made before this delivery; the work is committed with this closure record.

## Recommendation

**closed** for the Phase 1 plan scope. Phase 2/3 remain open follow-up planning and are explicitly excluded from this closure.
