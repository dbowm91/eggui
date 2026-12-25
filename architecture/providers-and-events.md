# Provider connections and events

`eggui-integrations` owns endpoint validation, private provider settings, Eggfetch transport, OpenAI-compatible model discovery and SSE decoding. A connection can set an optional full model discovery URL when the provider serves its catalog on a different path; chat continues to use the API base URL. A connection can also set `send_opencode_session`. When that flag is true, each chat request adds `x-opencode-session` set to the EggUI conversation id. Model discovery does not send the header, and the flag is never inferred from the hostname. `eggui-server` exposes same-origin connection CRUD, connection test and model list routes under `/api/v1/connections`. The Svelte settings screen receives `authentication_configured`, `models_url`, and `send_opencode_session`. It never receives key material or environment-variable names back from the server.

Provider settings live in `providers.toml` under the configured local settings directory. On Unix, the directory is mode `0700` and the file is mode `0600`. The Connections page can save a write-only API key in this file or reference a process environment variable. Keys are resolved only by the server process, redacted from debug output, and never returned by the API, written to browser storage, logs, conversation exports or backups. Saved keys are unencrypted at rest. The UI submits them only from localhost or an HTTPS page.

HTTP is accepted only for loopback provider hosts; all remote endpoints must use HTTPS. URLs with user info, query strings or fragments are rejected. Redirect following, automatic decompression and canceled-request retries are disabled. Provider input and model responses are bounded. Model IDs include their connection identity at the API/UI boundary; duplicate upstream model names remain separate entries.

`SseDecoder` normalizes CR, LF and CRLF line endings, handles multiline data and arbitrary byte splits including a CRLF split across chunks and split UTF-8, and enforces a 64 KiB event cap that counts comment and blank lines. Unknown fields are ignored; unknown vendor payloads are never treated as assistant text. The OpenAI-compatible adapter emits only observed text, reasoning and usage fields. A `[DONE]` frame is required for `completed` and is recognized after trimming surrounding whitespace, including multiline `data:` framing; EOF after `finish_reason` is `interrupted`. HTTP 401, 403, 429, other upstream statuses, timeouts, transport failures, malformed responses and response-size failures have distinct error codes. The event envelope is shared and versioned in `generation-event-v1.md`.

`ModelBackend` isolates provider protocol from run management. Its OpenAI-compatible implementation's `stream_chat` returns a bounded event receiver; dropping it stops polling the Eggfetch body stream and releases upstream work. The run service first commits the user message and queued run, then passes the selected connection-scoped model to the backend. Each event is committed to SQLite before the replay route sends it to a browser. The browser reconnects with an explicit sequence cursor and only explicit Stop cancels upstream work.

The adapter sends a single attempt for an ordinary chat: a rate-limited or failed response ends the run and the owner retries it by hand. A bot wake asks for a bounded retry instead (three attempts, a growing wait up to eight seconds), because nobody is watching it and a provider that is briefly busy must not end the bot's turn. The retry happens before the first byte of the stream is read, so it never duplicates output the model already sent. Model discovery is explicit, and manually entered model IDs are sent unchanged after a visible warning. `stream_options.include_usage` is requested, but usage is recorded only when the server returns it. Reasoning is emitted only when `reasoning_content` or `reasoning` appears in a delta. `tool_calls` are ignored and are not assistant text. The request does not advertise tools. The fixture server qualifies model discovery, a separate catalog URL, the opt-in session header, successful incremental output, 401 and non-SSE failures, EOF without `[DONE]` as `interrupted`, 429 reporting, terminal completion and cancellation. No real hosted provider is contacted by the automated checks.

## Thinking levels (Provider M004)

Model discovery reads the provider-published `capabilities.reasoning` object when the endpoint returns one. Only an effort scale is represented. `levels` keeps the canonical names `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`, deduplicated and ordered low to high; names outside that set are dropped in this milestone. `default` is present only when the catalog declares an `effort` default that is also in the list. A non-object `capabilities` value, a non-object `reasoning`, `supported: false`, a toggle-only entry or an empty scale yields no capability, and the composer shows no control rather than guessing.

The models route adds `thinking: { levels, default, source }` only when the capability exists. `source` is `provider` for catalog data. The composer remembers one level per `connection:model` in local storage, clamps a remembered level to the current model's advertised list, and sends the selection as `reasoning_effort` on chat completions. Default omits the key entirely, which is also what every request did before this milestone. The run row records the effective level; `NULL` means the field was omitted.

The API accepts only the seven canonical names and rejects anything else with `invalid_thinking_level` before a run is created. EggUI never probes for a level and never sends an unadvertised one: OpenCode Go accepts unknown values silently, and at least one model rejects an unadvertised `none` with an upstream error. Toggle controls (`thinking`), token budgets, and native Messages, Responses or Gemini effort fields are out of scope; a later plan owns them. The portable export keeps format 7 and omits the run field when it is `NULL`.


## CodeGG provider configuration (Coding 008)

`build_software` does not call the provider directly. It hands CodeGG an inline
provider descriptor inside the host session, and CodeGG inside the VM calls the
same connection:

```json
{
  "id": "eggui",
  "displayName": "EggUI",
  "baseUrl": "<connection base URL>",
  "protocol": "chat_completions",
  "headers": [{ "name": "x-opencode-session", "value": "<conversation id>" }],
  "credential": { "kind": "api_key", "value": "<resolved key>" },
  "models": [{ "id": "<model>", "contextWindow": 128000, "maxOutputTokens": 8192, "supportsTools": true }]
}
```

The descriptor travels on the child's **stdin** as the `provider` field of
`session/open`. There is no config file, no `CODEGG_TUI_CONFIG`, no seed
directory and no relay: Coding 008 replaced all three. Field names are camelCase
because they are CodeGG's wire spelling, and the contract of record is CodeGG's
`docs/embedding.md`.

The provider id is the constant `eggui`, registered for that session only, so a
connection id never has to exist in CodeGG's registry and the reviewed-model
restriction does not apply. The model id is sent **unchanged** — no remap to a
CodeGG catalogue. `headers` carries `x-opencode-session` only when the connection
sets `send_opencode_session`; the value is the conversation id, not a credential.
CodeGG validates header names, refuses reserved families and rejects CR/LF, so a
descriptor cannot split a request. `models` is filled from EggUI's discovery data
when it has facts CodeGG would otherwise guess; EggUI's discovery publishes no
context window, so the entry usually carries `id` and `supportsTools` and is
omitted entirely when there is nothing to declare.

The key is resolved exactly as the OpenAI-compatible client resolves it: a saved
API key wins, otherwise the environment variable named by `api_key_env`. It
exists only in the frame that carries it: it is not written to disk, not
persisted in the database, not returned by any API, not logged, and redacted out
of helper stderr, activity rows, events and results. The server's own provider
connection summary still exposes only `authentication_configured`.

A missing connection or key aborts the tool with `coding_provider_unconfigured`
and a Settings link; a model or agent that cannot be resolved aborts with
`coding_model_unavailable` or `coding_agent_unavailable`. A provider failure
surfaces as the class-mapped code from [`coding-workspaces`](coding-workspaces.md#host-transport)
— `auth` → `coding_provider_unconfigured`, `model_not_found`/`model_not_supported`
→ `coding_model_unavailable`, `context_length` → `coding_context_too_large`,
`rate_limit` → `coding_rate_limited`, `transport`/`protocol` →
`coding_runtime_crashed`. There is no silent fallback to another provider, host
process or model.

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

## Image and speech adapters (Attachments M007, Provider M005)

`eggui-integrations::images` is a bounded OpenAI-compatible image-generation
adapter. `generate_image` uses the explicitly saved connection and model and
asks for one image (`model`, `prompt`, `n: 1`, optional `size`). It reads only
base64 `data[0].b64_json`, enforces the connection's timeout, an
image-specific response-body cap sized for a 12 MiB decoded image plus base64
and JSON overhead (16 MiB + 64 KiB, independent of the 2 MiB default text
response cap), and a 12 MiB decoded-image cap, and sniffs the actual
PNG/JPEG/GIF/WebP signature; a URL-only, empty, malformed or non-image response
is refused and provider URLs are never fetched. Errors map to fixed safe
classes, and neither prompts, image bytes, provider URLs nor credentials are
logged.

`eggui-integrations::speech` is the read-aloud adapter. It uses the explicitly
configured `tts_connection_id`, `tts_model` and `tts_voice` settings (no
hard-coded model or voice), refuses empty or over-4,096-character text instead
of truncating it, and posts one `/audio/speech` request with
`response_format: "mp3"`. The response is bounded at 8 MiB and sniffed as
WAV/OGG/FLAC/MPEG audio; a JSON or HTML error page is never treated as audio.

`POST /api/v1/tts/speech` is session-gated with the `chat.use` permission. It
reads those settings on every request, requires a voice (otherwise
`409 tts_voice_required`), resolves the connection from the local or granted
global-provider boundary, and returns transient audio bytes with the sniffed
`Content-Type`, `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`.
Errors are safe JSON classes (`tts_text_empty`, `tts_text_too_long`,
`tts_not_configured`, `tts_voice_required`, `tts_connection_not_found`,
`tts_provider_error`, `tts_timeout`, `tts_invalid_audio`,
`tts_response_too_large`). Text, audio and credentials are never logged,
persisted or metered. The web UI offers read-aloud only as a manual action on
completed assistant messages and Space pages; bots and unattended runs never
auto-speak, and there is no browser SpeechSynthesis fallback. The app shell CSP
allows `media-src 'self' blob:` for the transient Blob URL; widget and preview
CSPs are unchanged.

## OpenCode Go
