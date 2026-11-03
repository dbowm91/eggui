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
| Attachments | Not implemented |
| Remote/LAN access | Unsupported |
