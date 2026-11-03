# Message branches, context and rendering

## Branch semantics

Messages are immutable rows linked by `parent_id`. Each branch points to one tip, and a conversation selects one branch for display and continuation. Editing a user message creates a new branch at that message's original parent and inserts the edited prompt as a new row. Regenerating an assistant answer creates a new branch at the preceding user prompt. Both paths remain available after restart. Selecting a branch never changes messages or runs on sibling branches.

Runs capture `branch_id` and `parent_message_id` at admission. Context is assembled by traversing the captured branch's parent chain, in chronological order, and contains only user/assistant text. A later branch selection cannot change an in-flight provider request. Context over 900 KiB is rejected with a durable failed run and a visible error; history is not silently truncated. The UI reports the selected branch's serialized context size. Draft text stays in per-conversation browser local storage and is not sent until the user submits it.

## Rich message rendering

Markdown-it renders GitHub-style tables, lists, fenced code and math. Raw HTML parsing and automatic linkification are disabled. DOMPurify sanitizes rendered output; KaTeX runs with `trust: false`. Code highlighting uses a small registered language set, and code is copied through an explicit keyboard-focusable button. The browser never executes code blocks. Clipboard failure is reported in the UI.

Reasoning is shown only when a provider emitted typed `reasoning_delta` events. EggUI does not infer or synthesize reasoning. Provider usage remains a separate typed event. Assistant text and reasoning are stored separately in run fields.

## Keyboard and draft behavior

Enter submits a normal prompt, Shift+Enter inserts a newline, and message edit loads prior user text into the composer without modifying history. Branch selection is a native labeled select. Drafts are scoped by conversation ID in local storage; they are browser-local and are not included in server exports.
