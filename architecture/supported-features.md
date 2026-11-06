# Supported feature matrix

| Area | Current state |
|---|---|
| Local Rust server and bundled UI | Available |
| Loopback-only bind and same-host checks | Available |
| Versioned health endpoint | Available |
| OpenAI-compatible connections and model discovery | Available |
| Bounded OpenAI-compatible text/reasoning/usage streaming | Available where the provider sends those fields |
| Durable conversations, message history and run replay | Available; SQLite schema v3 |
| Restart recovery, explicit cancellation and reconnect | Available; unfinished runs become interrupted |
| Conversation rename, GFM Markdown, sanitized HTML, math, code copy and local drafts | Available |
| Message edit/regeneration branches and selected-branch context | Available; 900 KiB explicit request budget |
| Local FTS search, folders, pin/archive and persisted drafts | Available |
| Checksummed JSON export/import | Available; merge and explicit replace, 32 MiB limit |
| Attachments | Available; images require an explicit `EGGUI_VISION_MODELS` qualification |
| Chat-first workspace | Available; `/` opens the conversation workspace and Connections is secondary |
| OpenCode Go | Chat Completions only, with an optional separate model-discovery URL and an opt-in `x-opencode-session` header. Responses, Messages, and Gemini routes are not implemented. No live Go smoke is recorded in CI. |
| Remote/LAN access | Unsupported |
