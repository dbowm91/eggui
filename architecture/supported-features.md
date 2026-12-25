# Supported features

EggUI runs as a local web application and connects to an OpenAI-compatible model provider you configure. The server listens on loopback only. Remote and LAN access are not supported.

| Area | Available features |
|---|---|
| Chat | Streaming responses, conversation history, edit and regenerate branches, search, projects, drafts, and Markdown with math, tables, and code blocks. |
| Providers | Local or remote OpenAI-compatible endpoints, model discovery, custom model IDs, and provider-specific connection settings. |
| Files | Up to eight attachments per message and 25 MiB per file. Text extraction supports PDF, DOCX, XLSX, CSV, TSV, JSON, Markdown, and UTF-8 text. Images can be sent to models that support them. |
| Library | Local collection of uploaded files, generated research reports, and generated images. Library items reuse attachment storage. |
| Space pages | Nested Markdown pages with revision history, a sanitized rendered preview, and Library asset references; the Files view reuses Library. |
| Agent page authorship | Chat-scoped tools search, read, create and revise pages against revisions, attach Library files by reference, and support page-scoped chats. |
| Memory | Owner-controlled global and project memory, with manual editing and optional automatic capture. Memory can be paused without deleting saved items. |
| Media output | Configured image generation (`generate_image`) in owner chats through an OpenAI-compatible `/images/generations` connection, with durable attachment and Library delivery. Manual Read aloud of completed assistant messages and Space pages through a configured server TTS connection, model and voice. |
| Web search | Optional regular web search and explicit deep research through the separately run Eggsearch service. Search sources and research reports are available in the chat. |
| Scheduled tasks | Recurring or one-time tasks, run history, and in-app notifications. Optional browser notifications require the EggUI page to remain open. |
| Bots | Fresh installations include an unconfigured Eggbot. Bots have their own conversation, memory scope, and daily token budget. They can schedule wakes and run deterministic checks in an offline workspace. |
| Coding | Coding workspaces run in a local Linux VM. The coding runtime is supported on macOS 26 or later with Apple silicon. |
| Portability | Conversation export and import, plus local backup and restore. A backup includes referenced attachment files; portable exports do not include attachment bytes or provider configuration. |
| Appearance and navigation | Responsive desktop and mobile layouts, light and dark palettes, keyboard navigation, and a command palette. |

## Important limits

- EggUI does not bundle a model provider or Eggsearch. Configure a provider before chatting, and run Eggsearch separately to use web search.
- Scheduled tasks and bots run only while the EggUI server is running.
- EggUI does not support remote or LAN access. Windows is not a supported release target.
- There is no OCR or scanned-PDF recovery. PPTX files can be attached, but their text is not extracted.
- Deep research is a separate, longer task and does not read chat attachments.
- Coding workspaces require the macOS coding runtime. They are not available on Linux or Windows.
- Image generation and read-aloud require a configured provider connection and model. Image generation accepts only base64 image responses from `/images/generations` and never fetches provider-returned URLs; bots, delegated runs, scheduled runs and deep research cannot call it. Read-aloud refuses text over 4,096 characters rather than truncating it, is manual-only (bot runs never auto-speak), and does not save audio.
