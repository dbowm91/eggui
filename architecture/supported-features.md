# Supported feature matrix

| Area | Current state |
|---|---|
| Local Rust server and bundled UI | Available |
| Loopback-only bind and same-host checks | Available |
| Versioned health endpoint | Available |
| OpenAI-compatible connections and model discovery | Available |
| Bounded OpenAI-compatible text/reasoning/usage streaming | Available where the provider sends those fields; completed runs persist a collapsed worked-time disclosure with reasoning and ordered tool steps |
| Durable conversations, message history and run replay | Available; SQLite schema v11 |
| Restart recovery, explicit cancellation and reconnect | Available; unfinished runs become interrupted |
| Conversation rename, GFM Markdown, sanitized HTML, math, tables, labeled code blocks, images, source citation bubbles and local drafts | Available; math renders as sanitized MathML-compatible output; cited sources use cached site favicons and title bubbles; remote images and favicons load through a local public-host-only asset proxy |
| Message edit/regeneration branches, branch-to-new-chat, and selected-branch context | Available; 900 KiB explicit request budget |
| Local FTS search, projects, pin/archive and persisted drafts | Available; search is available from the sidebar and command palette; project filters hide when no projects exist |
| Checksummed JSON export/import | Available; merge and explicit replace, 32 MiB limit; managed from Settings |
| Attachments and transcript images | Available; uploaded images require an explicit `EGGUI_VISION_MODELS` qualification; Markdown images are fetched by the local server with size, type, redirect, and private-address checks |
| Chat-first workspace | Available; `/` opens a blank composer-first workspace and Connections is secondary; generating conversations show sidebar spinners, live work uses a working timer, and transcript dates appear only as day separators |
| Routed workspaces and deep links | Available; `#/chat`, `#/chat/<id>`, `#/connections`, `#/settings` survive refresh and back/forward |
| Responsive navigation | Desktop sidebar with owner profile menu; compact mobile navigation bar; focus-trapped drawer; sticky composer |
| Command palette and message search | Available; `Cmd/Ctrl+K` and local FTS dialog |
| Contextual instructions and web sources | Available in the responsive context panel; Eggsearch is auto-detected locally, model web search is on by default with a global Settings opt-out and per-conversation toggle, and explicit Sources search remains available. Ordinary chat search scales automatically: a 3-minute Standard budget (16 provider requests, 14 tool calls, 6 searches, 8 fetches) may escalate once to a 10-minute Thorough budget (60/50/20/30). Results are deterministically filtered, deduplicated, and annotated with Eggsearch quality metadata before the main context. |
| Composer tools and deep research | Available; `+` and the inline `@` filter use a data-driven tool registry, Deep research is the default research tool, Attach files moved into that list, and deep runs use one bounded planner, six perspectives, 24 initial reads plus up to eight gap-fill reads, 32–48 evidence cards, a 16/24/20 model budget, a post-draft verification pass, and a locally rendered PDF download card. Deep research remains explicit, separate, and structurally deeper than ordinary chat search. |
| Search subagent and evidence bundles | Available; ordinary chat may call a bounded `research` worker that returns cited evidence bundles (summary, claims, sources, coverage, gaps). Up to four aspects run in parallel with defaults of three workers per run and ten globally (Settings 1–5 and 1–20). Bundles persist in the derived `research_bundles` table and as a portable `research_bundle` message part; the worker cannot read memory, run code, use a shell, clone a repository, or spawn another worker. |
| Adaptive search settings | Available in Settings → Tools: maximum tier (Thorough by default), Standard deadline 180 s (60–600), Thorough deadline 600 s (300–1200), subagent on/off (on), optional worker model, global/per-run concurrency (10/3), and up to 32 extra resolver hosts. There is no composer tier picker; escalation is automatic and visible. |
| Scoped memory | Available; manual/explicit and asynchronous automatic global/project memory with FTS retrieval, temporal supersession, project modes (`project_only`, `inherit_global`, `off`), derived summaries, a bounded labelled prompt block, run snapshots, assistant memory disclosure, owner-edit protection, pause/resume/capture controls, read-only `memory_search`, edit/delete/clear and export format 3. No embeddings or external memory service. |
| Privacy modes | Available; memory-off saved chats remain durable/searchable without memory reads or writes, and incognito is an ephemeral text-only session with no local conversation, run, event, draft, attachment, FTS, memory, summary, job, export or backup trace. Provider egress remains. |
| Accessible component primitives | Bits UI dialogs, menus, combobox, tooltip, and command behavior behind local styling; keyboard and axe coverage in Playwright |
| Appearance | Light, dark, cyber red, cyber green, and cyber blue themes with CSP-safe early bootstrap; Dark is true black with violet/cyan highlights and scrollbars follow the palette |
| Feedback and destructive actions | Toast notifications, inline field errors, offline banner, confirmation dialogs, retry/stop states |
| OpenCode Go | Chat Completions only, with an optional separate model-discovery URL and an opt-in `x-opencode-session` header. Responses, Messages, and Gemini routes are not implemented. No live Go smoke is recorded in CI. |
| Remote/LAN access | Unsupported |
