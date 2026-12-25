# Multimodal input/output and image generation — 2026-12-24

Status: research note; no product code or tests changed. Baseline inspected: `84a4e99`.
Method: static inspection of provider, attachment, tool-catalog, Library, and chat UI code, plus primary provider documentation linked below. No provider API call, generation, benchmark, or runtime test was performed.

## 1. Summary

EggUI already supports **image input** for models explicitly marked as image-capable. Raster image bytes are stored locally and sent to the selected chat provider as base64 `image_url` content. Text/PDF and selected Office documents are locally extracted; scanned PDFs have no OCR. The UI prevents image attachment when the selected model is not marked as accepting images.

The inspected generic chat path does **not** request image output or parse generated images. It supports text/reasoning/tool-call stream deltas, and model catalog metadata represents input modalities, not output modalities. OpenRouter and provider-specific image APIs do offer image generation, but they do not form a portable OpenAI Chat Completions contract.

**Recommendation:** first add an explicit, configured `generate_image` chat tool, backed by a provider-specific image API adapter. Persist returned bytes through the existing attachment store, attach the durable reference to the assistant result, and register a generated Library asset. Keep image generation distinct from image-understanding capability and from generic chat streaming. Add native provider-chat image output only as separate, opt-in adapters where it is specifically supported.

## 2. Current state and evidence

### Image/document input

- Composer accepts PNG, JPEG, GIF, and WebP only when image capability is `allowed`; otherwise its file input accepts document/text types only (`web/src/lib/components/chat/Composer.svelte:34-37,353-363`). Selected-image capability resolves owner override first, then model metadata (`web/src/lib/app-state.svelte.ts:895-915`). The server's precedence is owner override → `EGGUI_VISION_MODELS` allowlist → provider metadata → unknown (`crates/eggui-server/src/main.rs:11240-11334`). Model discovery exposes the resolved image capability and `input_modalities` (`main.rs:11274-11334`).
- `provider_content` sends image-kind attachment bytes as base64 data-URL `image_url` parts, and refuses them unless the model is allowed. It does not send non-image attachment bytes in this path (`crates/eggui-server/src/main.rs:26560-26612`). Other attachment context is extracted text, not the original PDF/Office bytes. PDF/text/DOCX/XLSX extraction is local; no OCR is available for scanned PDFs (`web/src/lib/components/chat/Composer.svelte:62-86`).
- Upload limits and file classification are already bounded: max attachment size is 25 MiB and max eight files per message; raster images, PDFs, Office ZIP formats, UTF-8 text, and opaque files are classified, while active HTML/XHTML/SVG are blocked (`crates/eggui-server/src/main.rs:3680-3681,4674-4724,12184-12188`).
- Message rendering already displays stored image attachments with the attachment download route (`web/src/lib/components/chat/MessageItem.svelte:184-216`). No first-class audio/video attachment or output path was identified in the inspected composer/provider seams; this is a scoped observation, not a claim about every integration.

### Provider output and capability metadata

- `ModelDescriptor` records optional `input_modalities`; the generic request wire struct includes model, messages, stream, temperature, tools, tool choice, and reasoning effort, but no output modalities or image-detail setting (`crates/eggui-integrations/src/openai.rs:29-42,100-135,419-437`). Model parsing reads input modalities (`openai.rs:334-338`).
- The streaming parser recognizes text, reasoning, usage, and tool-call deltas, not image output parts (`crates/eggui-integrations/src/openai.rs:790-850`). Consequently, provider-side image output returned outside those fields would not be persisted/rendered as an image by this generic path.
- `input_modalities` and `image_capability` describe input acceptance; neither is a reliable output-generation capability. Add a distinct capability/configuration for image generation rather than overloading the vision flag (`crates/eggui-server/src/main.rs:11274-11334`).

### Tool catalog and generated assets

- Tool exposure is catalog-driven. A new tool needs a `ToolSpec`, a provider-facing definition candidate, a closed dispatch/handler registration, and tests for catalog/handler completeness (`crates/eggui-server/src/tools/catalog.rs:399-430`; `main.rs:12748-12837,21098-21200,44860-44902`). Existing categories include `Attachments`; the settings rows are catalog-fed. Adding a novel category also requires frontend category names/order/types (`crates/eggui-server/src/tools/catalog.rs:20-35`; `web/src/lib/components/settings/ToolsSettings.svelte:5-32`; `web/src/lib/tools-settings.ts:6-33,64-72`).
- The generated-report path demonstrates the storage sequence: reserve quota, `AttachmentStore::put`, register attachment metadata, then best-effort Library capture with origin `generated`, run/conversation IDs, and kind/title (`crates/eggui-server/src/main.rs:16086-16094,16151-16237`; `crates/eggui-server/src/library.rs:334-405`). This is reusable precedent, not a ready-made generic image helper. A Library row alone is not a substitute for attaching the generated asset reference to the assistant message.

## 3. External API findings

### OpenAI

- The Images API has a dedicated `POST /v1/images/generations`; its documented inputs include model, prompt, size, `n`, and quality. GPT Image models return base64 image data; `response_format` URL/base64 is legacy-model-specific and unsupported for GPT Image models. [Images: create](https://developers.openai.com/api/reference/resources/images/methods/generate.md)
- `POST /v1/images/edits` accepts one or more reference images and an optional mask, with provider-specific image-edit controls. [Images: edit](https://developers.openai.com/api/reference/resources/images/methods/edit.md)
- The Responses API exposes an `image_generation` tool; its `image_generation_call` output carries a base64 `result`. It is a separate API/response shape, not a Chat Completions delta. [Image generation tool](https://developers.openai.com/api/docs/guides/tools-image-generation.md)

### OpenRouter

- OpenRouter offers a dedicated `POST /api/v1/images` endpoint and an OpenAI-compatible `/api/v1/images/generations` alias, plus image-model discovery and per-provider endpoint information. [Image Generation](https://openrouter.ai/docs/guides/overview/multimodal/image-generation.md)
- Its current Chat Completions schema also documents `modalities: ["text", "image"]` and an assistant `images` response field. Those are documented OpenRouter capabilities/extensions, not evidence that arbitrary OpenAI-compatible endpoints implement them. [Chat Completions API](https://openrouter.ai/docs/api/api-reference/chat/create-a-chat-completion.md)

### Gemini

- Gemini's OpenAI-compatibility page documents image generation through a separate `images.generate` call at `/v1beta/openai/images/generations`, with its own supported parameter list. [OpenAI compatibility](https://ai.google.dev/gemini-api/docs/openai)
- Gemini's native image-generation documentation also describes a separate API that returns image data in output blocks. This is another explicit adapter surface, not a guarantee that generic chat-completion streaming returns images. [Image generation](https://ai.google.dev/gemini-api/docs/image-generation)

### UI pattern reference

Open WebUI separates the user-facing Image toggle and image-generation connection from the selected conversation model, while allowing model-native image generation where the API type supports it. This is a useful precedent for avoiding confusion between the chat model and image model, not a requirement to copy its admin model. [Images](https://docs.openwebui.com/features/images/)

## 4. Recommended design

### Phase 1 — explicit generation tool (portable baseline)

1. Add `generate_image` as a normal catalog tool, preferably in the existing `Attachments` category, with network-egress capability and a hard requirement that an image-generation connection/model is configured. Initially expose it only to direct owner chat. Keep provider/model settings and generation enabled-state distinct from `selectedImageCapability`.
2. Implement one explicit image endpoint adapter first. Use a configured provider/model rather than assuming the selected chat endpoint supports image generation. Reuse an existing provider credential only when the configured adapter and endpoint are known to be compatible; do not send credentials to an inferred host or silently fall back across services.
3. Bound prompt length, output count, dimensions/quality choices, response bytes, timeout, and account quota. Decode and validate the returned image bytes and MIME type. Prefer base64 responses; reject provider URLs in the initial version rather than fetching arbitrary URLs from the server. Keep generated bytes out of run text/events and logs.
4. Store each result in `AttachmentStore`, register metadata, and include its durable attachment ID in the assistant result so existing message rendering can show it. Register a `Library` row (`origin="generated"`, image kind, title, source run/conversation). Never use a temporary provider URL as the durable asset.
5. Add visible failure states for unavailable configuration, provider refusal/rate limit, timeout, invalid image bytes, and quota refusal. Tool output must not claim success before attachment registration succeeds.

This path works even when the selected chat model cannot accept image input, because generation and vision are independent capabilities. If image editing is included, pass only authorized attachment IDs from the current conversation to the adapter; do not accept arbitrary server-side paths or unvalidated URLs.

### Phase 2 — additional explicit provider adapters

Add OpenRouter Images and Gemini image-generation adapters behind provider-specific request/response mapping and capability metadata. Keep their model discovery separate from ordinary chat model discovery where API contracts differ. Add Responses-native image generation only if a selected provider connection explicitly supports the Responses API. Provider-native chat image output may be added as an opt-in extension (e.g. OpenRouter `modalities`/`images`), with output capability advertised separately and image parts parsed into the same attachment path.

### Phase 3 — editing and richer multimodal output

Add reference-image editing/masks, multiple generated images, and any streamed/partial previews only after Phase 1 has correct attachment persistence, cancellation, quota accounting, and UI rendering. Native interleaved text/image chat output needs a typed event/message representation; do not overload text deltas with encoded image data.

## 5. Risks and acceptance checks

- **Provider variability:** “OpenAI-compatible” does not promise image generation, identical parameters, or the same response shape. Adapter selection and advertised capability must be explicit; unknown capabilities remain unavailable.
- **Egress and privacy:** image prompts and any reference images are sent to the configured provider. Show the destination/configuration clearly; use only selected conversation attachments as edit inputs. Avoid logging prompts, credentials, base64, or image bytes.
- **Untrusted response data:** validate image MIME/signature, dimensions and byte size before persistence. URL-returning APIs create SSRF/redirect risks and should be out of the MVP path unless an existing hardened public-only fetcher is deliberately reused.
- **Durability and cost:** quota reservation, cancellation cleanup, provider retries, duplicate requests, and attachment/library partial failures need explicit semantics. Idempotency should prevent duplicate assets on tool retries where feasible.
- **Tests:** tool catalog/handler completeness; capability/config gating; provider request and response fixtures per adapter; malformed/oversized response rejection; timeout/cancellation; quota failure/rollback; attachment registration; generated Library row; assistant message rendering and image download; no image payload leakage into logs/events. Re-run relevant Rust and web suites after implementation.

## 6. Sources

Primary API documentation was read on 2026-12-24. Model names, availability, parameters, and provider behavior change; validate them against the selected provider at implementation time.

- [OpenAI Images generation](https://developers.openai.com/api/reference/resources/images/methods/generate.md)
- [OpenAI Images edit](https://developers.openai.com/api/reference/resources/images/methods/edit.md)
- [OpenAI Responses image-generation tool](https://developers.openai.com/api/docs/guides/tools-image-generation.md)
- [OpenRouter Images API](https://openrouter.ai/docs/guides/overview/multimodal/image-generation.md)
- [OpenRouter Chat Completions](https://openrouter.ai/docs/api/api-reference/chat/create-a-chat-completion.md)
- [Gemini OpenAI compatibility](https://ai.google.dev/gemini-api/docs/openai)
- [Gemini image generation](https://ai.google.dev/gemini-api/docs/image-generation)
- [Open WebUI image feature](https://docs.openwebui.com/features/images/)
