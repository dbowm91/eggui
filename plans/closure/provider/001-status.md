# Provider M001 Closure — Model discovery and bounded streaming

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. The bootstrap plans referenced a different, nonexistent handoff hash. Foundation M001 and the frozen `GenerationEvent` v1 contract were available before this work. `eggfetch-core` 0.3.0 provides transport; `eggui-integrations::ModelBackend` isolates protocol from run orchestration.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Private provider profiles and public metadata projection | Catalog create/edit/delete validation and Unix file permission tests; API/browser assertion that the environment-variable reference is not returned |
| Local HTTP / remote HTTPS URL policy | Catalog unit tests reject remote cleartext, credentials, query and fragment; E2E tests reject a cleartext remote endpoint |
| OpenAI-compatible model discovery | Eggfetch-backed mock `/v1/models` test; browser chat flow discovers the fixture model |
| Incremental OpenAI Chat Completions SSE | Split UTF-8/CRLF/multiline parser tests and mock streaming completion test; server integration persists each event before SSE replay |
| Truthful terminal/error states | `[DONE]` is required for completion; truncated EOF becomes interrupted; fixtures cover 401, 403, 429, 503 and request timeout |
| Reasoning/usage/tool-call handling | Adapter emits reasoning and usage only from observed fields; unknown tool-call payloads are not assistant text |
| Cancellation, bounded queues, no retry | Event receiver capacity is 32, retries and redirects are disabled; browser mock test stops a run and observes upstream disconnect |
| Browser model selection, manual model IDs, defaults/favorites and errors | Playwright configures the mock provider, discovers and selects a model, reports a 429, and exercises stop/reconnect |
| No provider key in the browser | API response contains only `authentication_configured`; secret references are write-only; test verifies key reference absent in serialized response and page |

## Verification

Focused provider tests passed with `rtk cargo test -p eggui-integrations -- --test-threads=1`. The broad workspace gate passed: formatting, clippy with warnings denied, Rust workspace tests, Svelte diagnostics, frontend unit tests, production build, and seven Chromium E2E tests. The server integration fixture verifies durable provider run completion and replay; the browser fixture verifies model discovery, incremental output, 429 error reporting, browser reload during generation, and explicit upstream cancellation. Chat screenshots are captured under `plans/closure/chat/001/screenshots/`.

Resolved direct protocol/runtime dependencies are `eggfetch-core` 0.3.0 and `eggserve-server` 0.5.0; versions are pinned by `Cargo.lock`.

## Compatibility limits and known risks

No hosted or real Eggpool account was contacted. The mock speaks the OpenAI-compatible `/v1/models` and `/v1/chat/completions` contract; a separate live Eggpool smoke remains unverified. Native Anthropic/Gemini and OpenAI Responses APIs, multimodal requests, tools, and provider-specific parameter controls are unsupported. Reasoning support depends on provider-specific fields and is not advertised as portable. A manually entered model ID is sent unchanged and may be rejected upstream. The secret remains in the server process environment and is not rotated by EggUI.

## Recommendation and handoff

**Closed.** The adapter is connected to durable run admission and replay through Persistence M001. Chat M001 can depend on the stable provider API and event contract; attachments and other optional provider surfaces remain separate planned capabilities.
