# Message branches, context and rendering

## Branch semantics

Messages are immutable rows linked by `parent_id`. Each branch points to one tip, and a conversation selects one branch for display and continuation. Editing a user message creates a new branch at that message's original parent and inserts the edited prompt as a new row. Regenerating an assistant answer creates a new branch at the preceding user prompt. Both paths remain available after restart. Selecting a branch never changes messages or runs on sibling branches.

Runs capture `branch_id` and `parent_message_id` at admission. Context is assembled by traversing the captured branch's parent chain, in chronological order, and contains only user/assistant text. A later branch selection cannot change an in-flight provider request. Owner sends and edits above 256 KiB are refused before a row is written; `GET /api/v1/conversations/{id}/context` reports this `max_message_bytes` and the composer uses it. The 900 KiB assembled-context cap remains the final guard. Before a non-bot dispatch over the cap, EggUI attempts one prefix compaction ending before the pending message and reassembles once; if the prompt is still too large, the run fails with `context_too_large` and identifies the blocking message. The pending message is not archived, history is not silently truncated, and bot runs use their composed context instead of this preflight. The client reports the server's effective-context measure (`GET /api/v1/conversations/{id}/context`), not the serialized stored branch. Draft text stays in per-conversation browser local storage and is not sent until the user submits it.

## Page context (Space M002)

A page chat adds a bounded `<page>` block assembled from the page title, path, revision, a body excerpt (up to 24 KiB, with cuts disclosed) and its asset list. The block is framed as untrusted data in a user-role position alongside the other context blocks; it never enters the system prompt. The authoritative persisted copy is `runs.page_context_snapshot`, not `instructions_snapshot`, which holds owner instructions that reach the system prompt.

## Closed prefixes and effective context (Bots M016, Chat M010)

Compaction installs a summary and archives the prefix it covers in one transaction (`messages.archived_at_ms`, schema 56). Archived messages are never deleted: they stay stored, exportable and searchable (message FTS indexes every row), and the chat renders them only in the read-only archived transcript. Live branch reads — the chat timeline, provider assembly and accounting — exclude them; the explicit `all` read mode serves export, history search and the transcript view. Assembly consumes an installed summary as one labeled system message followed by the live tail, so the provider prompt stays bounded. Editing or regenerating an archived message is refused instead of silently unarchiving it. M018 keeps up to the newest eight visible owner/assistant messages within a 64 KiB visible-text budget; `[bot-wake-brief]` messages count toward neither limit. Briefs after the summary watermark may remain live without consuming either budget, while older briefs close with the prefix. If no visible message is pending, compaction does not advance the summary or watermark; an all-brief branch waits for a visible turn.

## Rich message rendering

Markdown-it renders GitHub-style tables, lists, fenced code and math. Raw HTML parsing and automatic linkification are disabled. DOMPurify sanitizes rendered output; KaTeX runs with `trust: false`. Code highlighting uses a small registered language set, and code is copied through an explicit keyboard-focusable button. The browser never executes code blocks. Clipboard failure is reported in the UI.

Reasoning is shown only when a provider emitted typed `reasoning_delta` events. EggUI does not infer or synthesize reasoning. Provider usage remains a separate typed event. Assistant text and reasoning are stored separately in run fields.

## Keyboard and draft behavior

Enter submits a normal prompt, Shift+Enter inserts a newline, and message edit loads prior user text into the composer without modifying history. Branch selection is a native labeled select. Drafts are scoped by conversation ID in local storage; they are browser-local and are not included in server exports.
