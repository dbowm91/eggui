# Provider Connectivity Roadmap

Status: M001 closed. M002 is conditionally closed pending a live OpenCode Go smoke. M003 closed. M004 is conditionally closed (thinking-level capability and effort control; gates pass, committed at `27171ee`). M005 is **closed** (2026-12-24; configured server TTS and manual read-aloud for regular chats, bot chats and Space pages; no schema or durable audio; [closure](../closure/provider/005-status.md)). Further protocol families still require separate planning.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001, ADR-0002.

## Purpose / owner

Own model connection configuration, model list, capability metadata, outbound HTTP adapter, streaming protocol decoder, error normalization and resource limits. Does not persist conversations, decide branching, or execute tools.

## Invariants

Credentials never enter browser or logs; connections are independent of Eggpool; stream terminal evidence is authoritative; no text/reasoning/tool event misclassification; unknown event types bounded and handled explicitly; cancellation propagates; model identities are connection-scoped.

## State / dependencies

Foundation M001 is closed. Interface: Persistence M001 for per-run usage and model metadata. The generation event envelope in `architecture/generation-event-v1.md` stays version 1; M003 adds the non-terminal `tool_calls_ready` kind. Eggpool HTTP routes are stable integration surface, not code to vendor.

## Milestones

- **M001 — OpenAI-compatible model discovery and bounded chat streaming** (capability; closed). Configurable local/remote endpoints, model discovery/manual fallback, typed events, connection test and failure/cancel handling. See `plans/closure/provider/001-status.md`.
- **M002 — OpenCode Go chat-completions qualification** (capability; conditionally closed). Optional absolute model-discovery URL, opt-in `x-opencode-session`, and fixture proof for one chat-completions native Go model. The live smoke was not run. Responses, Messages, and Gemini routes stay out. See `plans/closure/provider/002-status.md`.
- **M003 — Chat Completions tool-call rounds** (capability; closed). Optional caller-supplied tools, assembled `tool_calls` only after `[DONE]`, and a non-terminal ready event. Tool execution is Integration M002. See `plans/closure/provider/003-status.md`.
- **M004 — Thinking-level capability and effort control** (capability; conditionally closed). Parse the provider-published `capabilities.reasoning` scale from model discovery, expose the levels in the model picker, and send the selected level as `reasoning_effort`. Default omits the field. Advertised levels only; no probing, no toggle or budget controls, no other provider adapters. See `plans/implementation/provider/004-thinking-level-capability-and-effort.md` and `plans/closure/provider/004-status.md`.
- **M005 — Configured server TTS and manual read-aloud for chats, bots, and Space pages** (capability; closed). Adds configured TTS connection/model/voice settings, an authenticated `POST /api/v1/tts/speech` endpoint with `chat.use` permission, reject-not-truncate 4,096-character input, required voice (`409 tts_voice_required`), configured-connection resolution, server-side secret, bounded timeout/response and audio sniffing (WAV/OGG/FLAC/MPEG), safe error classes and no persistence/logging/metering. Web speech projection and a single-playback controller drive manual Read aloud/Stop controls on completed assistant messages in regular and bot chats and on Space pages; no auto-speak and no browser SpeechSynthesis fallback. CSP adds `media-src 'self' blob:` to the app shell only; widget/preview CSP is unchanged. A real-server test verifies client disconnect drops the in-flight provider request, and the chat/bot/Space read-aloud browser tests pass on Chromium, Firefox and WebKit. No schema and no durable audio. See [the M005 plan](../implementation/provider/005-tts-read-aloud.md) and [closure](../closure/provider/005-status.md).

## User-visible exit / risks

User can discover/select models and see meaningful connection errors; streaming can recover from malformed chunks and premature EOF without false success. Some Ollama/LM Studio features are not necessarily portable over OpenAI compatibility; gate explicitly. M002 adds a separate discovery URL and an opt-in session header so one documented Go chat-completions model can be used from loopback EggUI. M003 reports a finished tool-call round and still does not execute it. Responses and Anthropic native routes stay unplanned. M005's read-aloud is manual-only and requires the EggUI server plus a configured TTS connection/model/voice; text over 4,096 characters is rejected rather than truncated, audio is transient (no durable audio, export or metering), and long-text chunking plus additional TTS provider adapters require separate planning.
