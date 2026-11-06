# Provider Milestone 003 — Chat Completions tool-call rounds

Status: **closed** — see [closure record](../../closure/provider/003-status.md)

Repository baseline: `6885d73fe92d7a8d956c09e7c8f68c0ca3eedfe3` on `main`.

Source roadmap: `plans/subsystems/provider-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`, `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`.

Primary class: capability

Companion plan: `plans/implementation/integration/002-model-invoked-eggsearch.md` (hard dependent of this plan). This milestone does not execute a tool and does not call Eggsearch.

## 1. Objective

Carry one OpenAI Chat Completions tool round through the existing adapter: send a caller-supplied tool list, assemble streamed `tool_calls`, and report them as a non-terminal outcome only after `[DONE]`. Leave execution to Integration M002.

## 2. Readiness and dependencies

HARD: Provider M001 is closed. The adapter, SSE decoder, error taxonomy, and `[DONE]` completion rule exist.

The live OpenCode Go smoke that keeps Provider M002 conditionally closed is operational evidence for that milestone. It is not a hard dependency of this one. Fixture coverage must not contact `opencode.ai`.

INTERFACE: `architecture/generation-event-v1.md`. This milestone adds one display event kind. It does not change the meaning of `completed`, `cancelled`, `failed`, or `interrupted`.

SOFT: Chat M004. The adapter sends the message list it receives.

## 3. Current implementation evidence

Inspected at the baseline above.

- `WireChatRequest` sends `model`, `messages`, `stream: true`, `stream_options.include_usage: true`, and optional `temperature`. It has no `tools` field. `ChatMessage` is `role` plus `content` only.
- `stream_chat` emits `text_delta` for text content, `reasoning_delta` for `reasoning_content` or `reasoning`, and `usage` when present. A `tool_calls` delta is ignored. The Go-shaped fixture `toolish` asserts that a tool-call argument does not become assistant text.
- `completed` is emitted only for an SSE frame whose data is `[DONE]`. EOF after `finish_reason` is `interrupted`. A body that is not `text/event-stream` is `provider_malformed_response`.
- `include_usage` stays on. A live HTTP 400 caused by that field is a follow-up, not a reason to drop it here.
- The adapter performs one attempt and does not retry. Dropping the receiver stops the Eggfetch read.
- User-Agent remains `EggUI/0.1`. The opt-in `x-opencode-session` header is unchanged and is still not inferred from the hostname.

## 4. Invariants that must not regress

No tool execution in this crate. No `tools` field when the caller did not supply one. Tool-call argument text never becomes `text_delta` or `reasoning_delta`. No `tool_calls_ready` outcome without `[DONE]`. HTTP 401, 403, 429, timeouts, and non-SSE bodies keep their current codes. Secrets do not appear in errors, events, or logs. `include_usage` remains requested.

## 5. Scope

IN: optional tools on the outbound chat body, assistant messages that carry `tool_calls`, `role: tool` result messages, incremental assembly of streamed tool calls, and a non-terminal ready outcome after `[DONE]`.

OUT: choosing which tools exist, calling Eggsearch, looping rounds, conversation flags, citation UI, Responses API, Anthropic Messages, and Gemini. Those belong to Integration M002 or to a future provider plan.

## 6. Required production changes

Extend `ChatMessage` so a message can represent the three shapes this round needs:

- `user` or `system` or a normal `assistant`, with content as today.
- `assistant` with optional content plus `tool_calls`: each item has `id`, `type: function`, `function.name`, and `function.arguments` as a JSON string.
- `tool` with `tool_call_id` and string content, which is the result the caller already computed.

`ChatRequest` gains `tools: Option<Vec<ToolDefinition>>`. A definition is only `name`, `description`, and a JSON Schema object the caller provides. The adapter does not invent schemas. Omit `tools` and `tool_choice` from the body when `tools` is `None`. When it is `Some`, send `tool_choice: "auto"` and that array. Never send `required`.

While decoding one stream, accumulate `delta.tool_calls` by `index`. Concatenate `function.arguments` fragments in order. `id` and `function.name` may arrive once; later empty fragments must not erase them. Cap the assembled call count at 8 and the concatenated arguments at 4 KiB per call. Beyond either cap, fail that attempt as `provider_malformed_response` and do not emit a ready outcome.

Emit text, reasoning, and usage as today. Do not emit a generation `completed` for a round whose `finish_reason` is `tool_calls`. After `[DONE]`, if that finish reason was `tool_calls` and at least one call has a non-empty id and a non-empty name, emit one new event:

```json
{ "type": "tool_calls_ready", "calls": [{ "id": "call_123", "name": "web_search", "arguments": "{\"query\":\"example\"}" }] }
```

`tool_calls_ready` is not terminal. The receiver then ends. The caller decides whether to start another `stream_chat`. If `finish_reason` is `tool_calls` but no call is complete, emit `failed` with `provider_malformed_response` instead of `tool_calls_ready`. If `[DONE]` arrives with any other finish reason, emit `completed` and drop incomplete tool fragments. EOF without `[DONE]` stays `interrupted` and drops the fragments.

`GenerationEventKind` in `eggui-core` gains `ToolCallsReady`. Document it in `architecture/generation-event-v1.md` as display and handoff data for the live run. The persistence worker must store it and must not settle the run when it arrives. Settling remains the job of a later terminal event from the server loop. Until Integration M002 owns that loop, a `tool_calls_ready` event followed by no further terminal is an interrupted run on process restart, which is already how an unfinished run settles. Do not execute anything from the stored event.

## 7. Ordered work packages

### Work package A — request body

Required changes: message and tool types, conditional `tools` / `tool_choice`, unchanged body when tools are absent, session header and `include_usage` preserved.

Acceptance evidence: a fixture records no `tools` key for a normal chat, records the supplied schema and `tool_choice: "auto"` when tools are present, and records an assistant `tool_calls` message plus a `tool` result message on a follow-up request.

### Work package B — stream assembly

Required changes: index accumulation, bounds, `[DONE]` gating, and the new event. Keep the existing `toolish` assertion that argument text is not assistant text, and extend it to expect `tool_calls_ready` only on the fixture that sends a complete tool call and `[DONE]`.

Acceptance evidence: split TCP chunks still assemble one call; a truncated stream without `[DONE]` is `interrupted` and has no ready event; a `text/plain` body is malformed; argument text is absent from `text_delta`.

### Work package C — persistence non-terminal

Required changes: the store accepts and replays the new event kind. Replay does not mark the run completed and does not invoke a callback that could run a tool.

Acceptance evidence: a run with text deltas plus `tool_calls_ready` and no terminal event is `interrupted` after reopen. A later `completed` appended by the caller still completes it once.

## 8. Failure, cancellation, restart and contention semantics

One `stream_chat` call is one upstream HTTP request. Dropping the receiver cancels that request and does not emit `tool_calls_ready`. Provider 400 while tools are present is `provider_error` with the status; this crate does not retry without tools. Restart recovery is unchanged: no terminal event means `interrupted`. This crate holds no conversation lock.

## 9. Compatibility and migration

No SQLite migration. Event version stays 1. Old events decode as before. A log or export that contains `tool_calls_ready` will not decode on an older binary; Integration M002 owns the export format bump that makes that explicit. Until that bump, tests that persist the new event use the current database only.

## 10. Required tests

Absent tools field, present tools field, follow-up tool-result body, split-chunk assembly, missing `[DONE]`, missing id or name, overlong arguments, non-SSE content type, 401, tool arguments excluded from text and from error strings, `include_usage` still true, session header still opt-in and absent from model discovery. No test opens a socket to `opencode.ai`.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

Frontend commands are not required unless a type change forces `web/src/lib/api.ts` to know the new event. If the UI compiles against the event union, also run `npm --prefix web run check`. Do not add a tool-execution browser flow in this milestone.

## 12. Documentation updates

`architecture/generation-event-v1.md` and `architecture/providers-and-events.md`. State that a tool round is ready only after `[DONE]`, that this crate does not execute tools, and that Go Responses remains out of scope. Update the provider roadmap and registry at closure.

## 13. Acceptance criteria

A fixture client can send a normal chat with no tools, send a chat that asks for two named functions, observe assembled calls only after `[DONE]`, and send the tool result back on a second request. Incomplete streams do not report a ready call. Nothing in `eggui-integrations` opens an Eggsearch connection.

## 14. Stop conditions

Stop if a correct ready signal cannot be represented without treating `finish_reason: tool_calls` as run completion, if the implementation needs to call Eggsearch or branch on a provider hostname, or if `[DONE]` would no longer be required for a successful round. Do not remove `include_usage` to satisfy a guessed Go 400.

## 15. Closure evidence required

`plans/closure/provider/003-status.md` with the fixture transcript assertions and the exact cargo commands. A live Go tool call is not required for `closed`. Record it later as operational evidence if the owner runs one; do not paste a key.

## 16. Handoff notes

Integration M002 is blocked on this closure. It should call `stream_chat` in a loop, execute only `web_search` and `web_fetch`, and append the terminal run event itself. The ready event is an input to that loop, not a second executor.

When code lands, update the source roadmap, this plan's status, and `plans/registry.md`. Promote Integration M002 to ready only in that same registry edit, after this closure record exists.
