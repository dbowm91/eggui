# Chat flow

EggUI opens on the chat workspace. Connections and Settings are secondary hash-routed workspaces. The Svelte client talks only to the loopback EggUI API.

## Shell and navigation

The application shell is a persistent desktop sidebar plus the active workspace. Below 1024px the sidebar becomes a focus-trapped drawer. The top bar exposes the command palette and server status; Connections and Settings live in the sidebar footer. Routes are `#/chat`, `#/chat/<conversation-id>`, `#/connections`, and `#/settings`. A deep link to a conversation survives refresh, and browser back/forward moves between the workspace, Connections, and Settings.

The sidebar leads with New chat and local search, then folders and date-grouped conversations. Each conversation has a keyboard-reachable actions menu for rename, pin, folder assignment, archive/restore, and delete. Delete requires confirmation. Opening the archive loads archived conversations and exposes Restore. The command palette (`Cmd/Ctrl+K`) filters actions and conversations and provides New chat, Search messages, Connections, Settings, and appearance switching. Local full-text search opens a dialog with paginated results and jumps to the matching message and branch.

Connections opens a compact provider list. Adding or editing a connection uses a drawer dialog with Ollama, LM Studio, OpenCode Go, and custom presets. Model discovery runs only on an explicit Test & discover action or when the model picker opens for a connection whose catalog has not been loaded. Removing a connection requires confirmation and never deletes conversations. Settings contains appearance, export/import, local index maintenance, shortcuts, and connection status.

## Conversation workspace

With no conversations selected, the empty state offers New chat when a connection exists. With zero connections it points at Connections and does not pretend a model is selected. A saved `eggui.defaultModel` value preselects that connection and model when the connection still exists. A missing connection leaves the selection empty and does not delete the stored value.

The conversation header shows the title, message count, connection, model, and version selector when branches exist. Rename is inline. Instructions, Sources, and Details open a responsive context panel: a right rail on desktop and an overlay sheet on mobile. Instructions are saved per conversation. Sources contains the explicit Eggsearch search, fetch, and Include controls. Details contains the folder selector, context usage, and branch selector.

The composer is sticky at the bottom of the chat column. It contains one accessible model picker with connection chips, searchable models, favorites, defaults, custom model IDs, and explicit discovery. A single textarea auto-grows; Enter sends, Shift+Enter inserts a newline. The composer also carries attachment chips, upload progress, the 900 KiB context meter, usage when available, and a contextual Send/Stop control. Drafts are saved for the active conversation in SQLite and browser storage and survive reload.

The user submits a message and the server commits the user message and queued run before dispatch. A bounded provider event channel feeds the durable run journal. The browser opens the run event route with a sequence cursor. SSE frames are decoded incrementally and output is coalesced to animation frames. After a dropped browser connection, the client retries from the last consumed event sequence. Selecting a conversation loads its visible branch chain and latest run. An active run resumes from the persisted cursor. An interrupted, cancelled, or failed run keeps its partial output. Explicit Stop writes `cancelled` in the store before the server signals the provider task. Retry is a new run ID, so old output is not duplicated.

Messages are server-owned. The browser does not keep a second history authority. Editing or regenerating creates a separate branch and preserves the prior path. Changing the selected version reloads the selected branch and its latest run. Assistant messages render sanitized Markdown, highlighted fenced code with a copy control, safe links, tables, and KaTeX math using MathML output so no inline style attributes are required. Raw HTML from the model is not executed. Copy controls are available on completed messages, and completed assistant messages can be regenerated. Message actions are visible to pointer and keyboard users.

The transcript follows new output only while the reader is at the bottom. Otherwise a Jump to latest control appears without stealing the reading position. Reasoning and tool activity are collapsible and do not displace the composer. Provider failures appear as a scoped alert with Retry when the run is failed.

## Web evidence and instructions

When Eggsearch is enabled, Sources exposes an explicit search field. Search, fetch, and Include run only after the user asks. Selected excerpts go out with the next run as untrusted context. Ordinary send does not call search. When Eggsearch is disabled or its status request fails, the search form is absent and chat still sends. The model is not offered tools here.

Conversation instructions are owner-authored context, stored per conversation and sent as their own system message. They remain separate from untrusted source text. Sources and instructions are only sent when selected/saved.

## Feedback, accessibility, and appearance

Transient success, warning, and error feedback uses dismissible toasts with live-region semantics. Errors never use success styling. Field errors stay attached to their field. Destructive actions use a confirmation dialog. Loading states use skeletons or bounded placeholders. An offline server shows a persistent banner while existing history remains readable.

The shell provides one `h1` per route, landmarks, a skip link, visible focus on every interactive control, 44px practical targets, keyboard focus management for dialogs/drawers, and a polite live status for generation start, completion, failure, cancellation, and new output. The message history is not an aggressive live region. Reduced motion and forced-colors modes are supported.

System, light, and dark appearance persist in `localStorage`. A same-origin bootstrap script applies the theme before the application mounts, avoiding a flash. All fonts, icons, styles, and scripts are bundled and same-origin; the existing CSP is unchanged. No inline style attributes or inline scripts are required by the shell, dialogs, menus, command palette, math renderer, or theme bootstrap.
