# Provider Milestone 002 — OpenCode Go chat-completions qualification

Status: conditionally closed. Fixture work passed. The live Go smoke was not run. See `plans/closure/provider/002-status.md`.

Repository baseline: `e3a850ef809dff913ca542f5d8d28d90ee643550` on `main`. The worktree also contains an uncommitted optional model-discovery URL in `crates/eggui-integrations/src/catalog.rs`, `crates/eggui-integrations/src/openai.rs`, `crates/eggui-server/src/main.rs`, `web/src/lib/api.ts`, `web/src/App.svelte`, `architecture/providers-and-events.md`, `docs/local-operations.md`, and `README.md`. This milestone owns that diff. Do not revert it while restyling the UI in Chat M003.

Source roadmap: `plans/subsystems/provider-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`. No new ADR. This stays on the accepted OpenAI Chat Completions transport. Responses, Anthropic Messages, and Gemini native routes are out of scope.

Primary class: capability

Companion plan: `plans/implementation/chat/003-chat-first-workspace.md` (soft). Protocol work does not wait for the chat-shell restyle. The restyle must keep the model-discovery URL field this milestone finishes.

## 1. Objective

Make one OpenCode Go text model that is documented as chat-completions native usable from the loopback EggUI server: discover its catalog from Go's separate models URL, stream a normal chat completion, and attach the session header Go asks coding clients to send. Prove the wire with fixtures. Record a live smoke only when the owner supplies a key.

## 2. Readiness and dependencies

HARD: Provider M001 is closed. The OpenAI-compatible adapter, private connection catalog, SSE decoder, and generation-event v1 contract already exist.

INTERFACE: `eggui_core::GenerationEvent` in `architecture/generation-event-v1.md` stays frozen. Chat M001/M002 already dispatch `ChatRequest` through `ModelBackend::stream_chat`. This milestone may add an optional connection flag and an optional outbound header. It must not change event payload types or run states.

SOFT: Chat M003. Either order is allowed if the uncommitted models URL UI is preserved.

OPERATIONAL: a live Go call needs an owner-supplied API key outside the repository. Absence of that key blocks the live smoke, not the fixture work. Closure without the live smoke is `conditionally closed`.

## 3. Current implementation evidence

Inspected at the baseline above.

- `OpenAiCompatible` posts `{base_url}/chat/completions` with `stream: true` and `stream_options.include_usage: true`. The Eggfetch client sets `User-Agent: EggUI/0.1`, disables redirects, and does not retry.
- A run becomes `completed` only when an SSE frame is exactly `[DONE]`. EOF after `finish_reason`, with no `[DONE]`, is `interrupted`. HTTP responses whose `Content-Type` does not contain `text/event-stream` fail as `provider_malformed_response`.
- `tool_calls` deltas are ignored and are not assistant text. The outbound body has no `tools` field.
- Model discovery calls `ProviderConnection::models_endpoint()`. The uncommitted catalog change uses a saved absolute `models_url` when present and otherwise `{base}/models`. Chat still uses the API base. The Connections form has an optional "Model discovery URL" field. Saved keys stay write-only.
- Remote endpoints must be HTTPS, without userinfo, query, or fragment. `https://opencode.ai/inference/go/openai/v1` fits that rule. Loopback HTTP remains allowed for local mocks and proxies.
- No hosted provider, including OpenCode Go, was contacted by the automated Provider M001 checks.

OpenCode Go, as documented at <https://opencode.ai/v2/docs/console/go/> on 2026-11-06:

- Catalog: `GET https://opencode.ai/inference/go/v1/models`.
- Chat-completions native examples include `glm-5.3-flash`, `glm-5.3`, `glm-5.2`, `kimi-k3.1-pro`, `kimi-k3`, `kimi-k2.7-code`, `longcat-2.0`, `deepseek-v4.1-flash`, `deepseek-v4-pro`, the MiMo V2.5/V2.6 ids, `minimax-m3.1-flash`, `hy4`, `hy4-preview`, `hy3`, `step-5-preview`, `beam-free`, and `iceman-contributor-free`. Their documented endpoint is `https://opencode.ai/inference/go/openai/v1/chat/completions`.
- Go's docs also say Console can translate a text model onto the other APIs. That claim is not an EggUI feature. Grok, GPT, Muse, and Crouton are documented as Responses-native. Claude Haiku, Qwen, MiniMax M3, and Gemini 4 Argon are documented as Messages or Gemini-native. Do not select those for this milestone's acceptance chat.
- Go asks clients to send their own user agent and a stable `x-opencode-session` per conversation. EggUI already sends its own user agent. It does not send the session header.
- Go is a remote HTTPS service. "Localhost" in this milestone means the EggUI process binds to loopback. The model call leaves the machine.

## 4. Invariants that must not regress

Provider keys stay in private `providers.toml` or an environment-variable reference. They are absent from API responses, browser storage, logs, exports, backups, and screenshots. Cancellation still drops the upstream body. EOF without `[DONE]` is still `interrupted`. Unknown vendor payloads, including `tool_calls`, are still not assistant text. A missing or failing Go endpoint does not block startup or local history. Loopback-only bind is unchanged. No automatic retry after any visible output.

## 5. Scope

IN:

- Finish the optional absolute model-discovery URL, including persistence, validation, API projection, and tests around the uncommitted diff.
- An explicit per-connection opt-in that sends `x-opencode-session` on chat requests, set to the EggUI conversation id.
- Fixture coverage for a Go-shaped chat-completions stream and a separate models URL.
- Setup documentation for one chat-completions native Go model.
- A live smoke procedure the owner can run. Record the result in the closure note. Do not invent a pass.

OUT:

- OpenAI Responses, Anthropic Messages, and Gemini native adapters.
- Relying on Go's cross-API translation for non-chat-completions models.
- Advertising `tools` or executing `tool_calls`.
- Bundling Eggsearch, changing web-evidence semantics, or a model-invoked search loop. That remains unauthorized; see the integration roadmap.
- A local Go proxy as a required component. A loopback OpenAI-compatible proxy may be used as a manual fixture, not as the product path.
- Storing Go account, billing, or allowance state.
- Weakening the `[DONE]` completion rule to make a non-conformant stream look successful.

## 6. Required production changes

Connection catalog:

- Keep `models_url` optional. Validate it with the same scheme, host, userinfo, query, and fragment rules as the API base. Chat requests ignore it.
- Add a boolean connection setting, default false, public name `send_opencode_session`. Persist it in `providers.toml`. Return it in the connection DTO. It is not a secret.
- Do not infer the flag from the hostname. A local proxy in front of Go would be missed, and a test mock is not `opencode.ai`.

Outbound chat request, only when the flag is true:

- Set header `x-opencode-session` to the conversation id already on the run. The header is conversation identity, not a credential. Do not log it.
- Model-list requests do not send it. There is no conversation yet.
- Keep `User-Agent: EggUI/0.1` unless the crate version is already available without a new versioning scheme. Do not fall back to the HTTP library's default agent.
- Keep `stream: true`. Keep `stream_options.include_usage` for this milestone. If a captured Go response rejects that field with HTTP 400, stop and add an explicit omit flag in a follow-up rather than deleting usage for every provider inside this pass.

Decoder:

- Leave the `[DONE]` rule in place. Add fixtures; do not retune success.
- Continue ignoring `tool_calls`.

No SQLite migration. No generation-event version bump.

## 7. Ordered work packages

### Work package A — separate model catalog URL

Required changes: Land and test the uncommitted `models_url` path. `models_endpoint()` returns the saved absolute URL when set. `endpoint("chat/completions")` still joins the API base. Invalid discovery URLs fail at save time with the existing URL policy. The public connection object includes `models_url` and never includes key material. The Connections form keeps the optional field; Chat M003 moves that form without dropping the field.

Acceptance evidence: A mock whose `/v1/models` would 404 is discovered through a different absolute URL. A chat against that same connection still posts to `{base}/chat/completions`. Clearing the discovery URL returns discovery to `{base}/models`.

### Work package B — session header opt-in

Required changes: Persist `send_opencode_session`. Thread the conversation id into the chat request builder. When the flag is false, the header is absent. When true, the header value equals that conversation id on every attempt for the run, including the single attempt this adapter already makes.

Acceptance evidence: Header on/off fixtures. The header value does not appear in provider error logs or API responses. Other connections are byte-for-byte unchanged aside from tests that already ignore header maps.

### Work package C — chat-completions fixtures shaped like Go

Required changes: Add a local fixture server that speaks the current EggUI contract: `GET` a models document `{ "data": [{ "id": "glm-5.3-flash" }] }` at a non-default path, and `POST .../chat/completions` as `text/event-stream` with incremental `delta.content`, a final `finish_reason`, and `data: [DONE]`. Cover the negative cases already defined by Provider M001: 401, non-event-stream body, EOF after `finish_reason` without `[DONE]`, and a `tool_calls` delta that must not become text.

Acceptance evidence: Those fixtures pass without a network call to `opencode.ai`. The no-`[DONE]` case remains `interrupted`.

### Work package D — owner live smoke, not a CI dependency

Required changes: Document this configuration and the smoke steps in `docs/local-operations.md` and `architecture/providers-and-events.md`:

- API base `https://opencode.ai/inference/go/openai/v1`
- Model discovery URL `https://opencode.ai/inference/go/v1/models`
- API key saved from localhost or referenced by environment variable
- `send_opencode_session` enabled
- First model: a chat-completions native id from the inspected list, preferably `glm-5.3-flash` if the catalog still lists it

Smoke steps: start EggUI on loopback, save the connection, discover models, start a chat, send one short prompt, observe streaming text, and confirm the run reaches `completed` only if `[DONE]` arrived. Repeat stop on a second prompt. Confirm a wrong key surfaces `provider_unauthorized` and does not create a successful assistant message.

Acceptance evidence: The closure record quotes the model id, whether `[DONE]` was present, the terminal run state, and that the key was not stored in the record. If no key was available, the record says the live smoke was not run and recommends `conditionally closed`.

## 8. Failure, cancellation, restart and contention semantics

401, 403, 429, and other upstream statuses stay distinct. A discovery failure does not mark an existing conversation failed. A chat-stream timeout before the first byte is `failed` with `provider_timeout`. Cancellation still aborts the Eggfetch body and settles `cancelled` only from the explicit stop path. Process crash mid-stream remains the existing restart behavior: unfinished runs become `interrupted`. One active run per conversation stays enforced by the current store. This milestone adds no second in-flight provider call.

If Go omits `[DONE]`, the run stays `interrupted` and the closure record says chat-completions qualification failed for that model. Do not map `finish_reason` plus EOF to `completed` in this milestone.

## 9. Compatibility and migration

Existing `providers.toml` files without the new flag load with `send_opencode_session = false` and `models_url` absent. Discovery for those connections stays `{base}/models`. Event v1 and the SQLite conversation schema are unchanged. Manual model ids still bypass discovery and still show the existing warning.

## 10. Required tests

- Catalog round-trip for `models_url` and `send_opencode_session`, including omitted fields on old files.
- URL rejection: query string, fragment, userinfo, and non-loopback HTTP on both the API base and the discovery URL.
- Discovery against an absolute URL while chat posts to the API base.
- Session header present only when enabled, value equals the conversation id, absent on model list.
- SSE success with `[DONE]`, EOF without `[DONE]`, non-SSE content type, 401, and ignored `tool_calls`.
- Secret redaction on the new settings path.
- No test places a real Go key in the tree or calls `opencode.ai` from CI.

## 11. Required verification commands

These are planned commands, not results. Run them and paste actual output into the closure record.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

The live Go smoke is manual and stays out of CI. Record the commands actually used, with the key redacted.

## 12. Documentation updates

Update `architecture/providers-and-events.md` with the discovery URL, the session-header flag, and the Go compatibility limit: chat-completions native models only, `[DONE]` required, no tool calls, no Responses or Messages adapter. Update `docs/local-operations.md` with the connection values and the smoke steps. Update `architecture/supported-features.md` only to name the qualified surface; do not claim every Go model. Point the registry at this plan while it is ready, and at its closure record when evidence exists.

## 13. Acceptance criteria

An owner can point EggUI at OpenCode Go's OpenAI chat-completions base, discover models from the separate catalog URL, select a chat-completions native model, and hold a streamed conversation on loopback EggUI. Stop and a bad key behave as they do for any other OpenAI-compatible connection. Fixture tests pass with no network access to Go. A live smoke is recorded honestly. Connections that do not opt in are unchanged.

## 14. Stop conditions

Stop if Go's models document is not an object with a `data` array of `{ "id": string }` records. Capture a redacted fixture and extend the parser in this milestone only for fields that are actually present; do not guess a second schema.

Stop if the live stream has no `[DONE]` and someone proposes treating that as success. That is a protocol change to a closed invariant and needs its own note in the closure record plus a follow-up plan.

Stop if `stream_options.include_usage` is rejected. Do not silently drop it for all providers.

Stop if the work starts calling Responses or Messages endpoints, advertising tools, or putting the API key in the frontend.

Stop if qualifying Go requires editing the OpenCode Go service or another Eggstack repository.

## 15. Closure evidence required

Implementation commits. Fixture list and command output. A short wire note: models URL used, whether `include_usage` was accepted, whether `[DONE]` arrived, terminal state, and stop behavior. Confirmation the key is absent from the record, screenshots, and logs. Recommendation `closed` only when the live smoke succeeded against a chat-completions native model. Otherwise `conditionally closed` with the missing live evidence named. Known limit: other Go model families are unclaimed.

## 16. Handoff notes

Implement this before or alongside Chat M003 so the discovery URL field survives the shell restyle. Chat M003 does not need a live Go key. After a conditional or full close, the next product gap is still the chat-first shell, not a tool loop. Model-invoked web search stays on the integration roadmap as unauthorized until a new ADR reverses the "do not execute model-written tool calls" rule.
