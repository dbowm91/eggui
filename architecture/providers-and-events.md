# Provider connections and events

`eggui-integrations` owns endpoint validation, private provider settings, Eggfetch transport, OpenAI-compatible model discovery and SSE decoding. A connection can set an optional full model discovery URL when the provider serves its catalog on a different path; chat continues to use the API base URL. A connection can also set `send_opencode_session`. When that flag is true, each chat request adds `x-opencode-session` set to the EggUI conversation id. Model discovery does not send the header, and the flag is never inferred from the hostname. `eggui-server` exposes same-origin connection CRUD, connection test and model list routes under `/api/v1/connections`. The Svelte settings screen receives `authentication_configured`, `models_url`, and `send_opencode_session`. It never receives key material or environment-variable names back from the server.

Provider settings live in `providers.toml` under the configured local settings directory. On Unix, the directory is mode `0700` and the file is mode `0600`. The Connections page can save a write-only API key in this file or reference a process environment variable. Keys are resolved only by the server process, redacted from debug output, and never returned by the API, written to browser storage, logs, conversation exports or backups. Saved keys are unencrypted at rest. The UI submits them only from localhost or an HTTPS page.

HTTP is accepted only for loopback provider hosts; all remote endpoints must use HTTPS. URLs with user info, query strings or fragments are rejected. Redirect following, automatic decompression and canceled-request retries are disabled. Provider input and model responses are bounded. Model IDs include their connection identity at the API/UI boundary; duplicate upstream model names remain separate entries.

`SseDecoder` handles CRLF, multiline data, arbitrary byte splits including split UTF-8, and a 64 KiB maximum event. Unknown fields are ignored; unknown vendor payloads are never treated as assistant text. The OpenAI-compatible adapter emits only observed text, reasoning and usage fields. A `[DONE]` frame is required for `completed`; EOF after `finish_reason` is `interrupted`. HTTP 401, 403, 429, other upstream statuses, timeouts, transport failures, malformed responses and response-size failures have distinct error codes. The event envelope is shared and versioned in `generation-event-v1.md`.

`ModelBackend` isolates provider protocol from run management. Its OpenAI-compatible implementation's `stream_chat` returns a bounded event receiver; dropping it stops polling the Eggfetch body stream and releases upstream work. The run service first commits the user message and queued run, then passes the selected connection-scoped model to the backend. Each event is committed to SQLite before the replay route sends it to a browser. The browser reconnects with an explicit sequence cursor and only explicit Stop cancels upstream work.

The adapter sends a single attempt; it does not retry. Model discovery is explicit, and manually entered model IDs are sent unchanged after a visible warning. `stream_options.include_usage` is requested, but usage is recorded only when the server returns it. Reasoning is emitted only when `reasoning_content` or `reasoning` appears in a delta. `tool_calls` are ignored and are not assistant text. The request does not advertise tools. The fixture server qualifies model discovery, a separate catalog URL, the opt-in session header, successful incremental output, 401 and non-SSE failures, EOF without `[DONE]` as `interrupted`, 429 reporting, terminal completion and cancellation. No real hosted provider is contacted by the automated checks.

## OpenCode Go

EggUI can use OpenCode Go only as an OpenAI Chat Completions connection. This does not cover Go models whose documented native API is Responses, Anthropic Messages, or Gemini, and it does not rely on Console translating those families. A completion still requires a `[DONE]` frame. EOF after `finish_reason` stays `interrupted`.

Use these connection values, and enable **Send an OpenCode session id with chat requests**:

| Field | Value |
|---|---|
| API base URL | `https://opencode.ai/inference/go/openai/v1` |
| Model discovery URL | `https://opencode.ai/inference/go/v1/models` |
| API key | Saved from localhost, or an environment-variable reference |
| First model to try | `glm-5.3-flash`, if that id is still in the catalog |

The outbound `User-Agent` is `EggUI/0.1`. The session header value is the conversation id, not a credential, and it is not written to API responses or error text. The live smoke steps are in `docs/local-operations.md`. Automated tests use a loopback fixture and do not call `opencode.ai`.
