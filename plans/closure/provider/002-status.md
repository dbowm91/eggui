# Provider M002 Closure — OpenCode Go chat-completions qualification

Status: **conditionally closed**

Plan: [Provider M002](../../implementation/provider/002-opencode-go-chat-completions.md)

## Implementation

Working tree on top of `e3a850ef809dff913ca542f5d8d28d90ee643550`. No commit was created. The uncommitted model-discovery URL is now part of this change, with `send_opencode_session`.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Optional absolute model-discovery URL, chat still uses the API base | `catalog::tests::model_discovery_url_uses_the_provider_url_policy` checks the two URLs diverge. `openai::tests::go_shaped_catalog_is_separate_from_chat_and_session_header_is_opt_in` discovers `glm-5.3-flash` at `/go/v1/models` while `/openai/v1/models` stays at 0 hits and chat posts to `/openai/v1/chat/completions`. |
| Invalid discovery URLs rejected | Same catalog test rejects non-loopback HTTP, userinfo, query, and fragment. |
| Clearing the discovery URL returns to `{base}/models` | `models_url_and_session_flag_round_trip_without_leaking_the_key` |
| `send_opencode_session` defaults off for old files and is not inferred from the host | `legacy_catalog_defaults_session_header_off`. Omitted updates keep the stored flag. |
| Header only on chat, value is the conversation id, absent from model list and from error text | Go-shaped fixture. Enabled value `conv-go-session`. Disabled call sends no header. Catalog requests send none. The 401 message does not contain `conv-should-not-leak` or the fixture key. |
| User-Agent stays `EggUI/0.1` | Asserted on the chat request in the Go-shaped fixture. |
| `[DONE]` completes; EOF after `finish_reason` stays interrupted | Go-shaped fixture `truncated` model. Existing completion fixture still passes. |
| Non-SSE body is `provider_malformed_response` | Go-shaped fixture `plain` model. |
| 401 is `provider_unauthorized` | Go-shaped fixture `unauthorized` model. |
| `tool_calls` are not assistant text and `tools` is not sent | Unit test plus Go-shaped `toolish` stream. `include_usage` is still requested. |
| Secrets stay out of the public connection object and Debug | Legacy and round-trip tests. The UI still submits keys only from the Connections form. |
| Live OpenCode Go smoke | **Not run.** No owner key was available. CI does not call `opencode.ai`. |

## Verification

Commands were executed in this workspace. Clippy finished with no warnings under `-D warnings`. Formatting check passed before the final frontend edits; those edits did not touch Rust.

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

Observed Rust results: `eggui-core` 1 passed, `eggui-integrations` 13 passed, `eggui-server` 17 passed, `eggui-store` 23 passed. The workspace command exited 0.

Frontend commands for the shared tree are recorded in the Chat M003 closure.

## Wire note

Fixture only. Models URL was a loopback `/go/v1/models` document `{ "data": [{ "id": "glm-5.3-flash" }] }`. `stream_options.include_usage` was accepted by the fixture. `[DONE]` produced `completed`. EOF after `finish_reason` produced `interrupted`. Stop behavior is unchanged from Provider M001 and was not re-smoked against Go. No API key is in this record.

## Compatibility

Old `providers.toml` files load with `send_opencode_session = false` and no discovery URL. Event v1 and the SQLite schema are unchanged. Responses, Anthropic Messages, and Gemini routes are not implemented.

## Recommendation

**Conditionally closed.** Fixture qualification is complete. Full closure needs one live chat against a chat-completions native Go model, preferably `glm-5.3-flash`, using the steps in `docs/local-operations.md`. If that stream has no `[DONE]`, do not mark it completed.
