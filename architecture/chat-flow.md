# Chat flow

EggUI opens on the chat workspace. Connections are a separate page in the header. The Svelte client talks only to the loopback EggUI API.

The workspace fills the viewport under the top bar. The sidebar leads with New chat and the conversation list. Search, folders, archive, and JSON import/export stay in the collapsed "Organize and export" disclosure. On a narrow screen the list sits above the open conversation.

With no conversations selected, the empty state offers New chat when a connection exists. With zero connections it points at the Connections page and does not pretend a model is selected. A saved `eggui.defaultModel` value preselects that connection and model when the connection still exists. A missing connection leaves the picker empty and does not delete the stored value.

The user chooses a connection and model, starts a conversation, and submits a message. The server commits the user message and queued run first. It then sends the conversation's visible text history to `ModelBackend`. A bounded provider event channel feeds the durable run journal.

The browser opens the run event route with a sequence cursor. SSE frames are decoded incrementally and output is coalesced to animation frames. After a dropped browser connection, the client retries from the last consumed event sequence. Selecting a conversation loads its visible branch chain and latest run. An active run resumes from the persisted cursor. An interrupted, cancelled, or failed run keeps its partial output. Explicit Stop writes `cancelled` in the store before the server signals the provider task. Retry is a new run ID, so old output is not duplicated.

Sent messages are stored in SQLite. The browser does not keep a second history authority. Drafts are saved for the active conversation in SQLite and in browser storage, and they survive reload. Editing or regenerating creates a separate branch and preserves the prior path. Context larger than 900 KiB is reported without silent truncation.

The renderer uses MarkdownIt with sanitized HTML, highlighted fenced code, a copy control, and KaTeX math. Raw HTML from the model is not executed. Copy controls are available on completed assistant messages. Usage is stored in the event journal when the provider returns token counts.

When Eggsearch is enabled, the open conversation shows an explicit search strip. Search, fetch, and Include run only after the user asks. Selected excerpts go out with the next run as untrusted context. Ordinary send does not call search. When Eggsearch is disabled or its status request fails, the strip is absent and chat still sends. The model is not offered tools.

Keyboard behavior: Enter sends from the composer, Shift+Enter inserts a newline, and controls are native buttons, inputs, textareas, or disclosures. No token-level screen-reader announcement is made. The message list uses a polite live region for run status.
