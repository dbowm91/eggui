# EggUI

EggUI is a local-first AI chat application. It includes a loopback-only Rust server, a compiled Svelte workspace, OpenAI-compatible provider connections, streamed conversations, and a private SQLite history/run journal. Chat supports immutable edit/regeneration branches, branch-to-new-chat, selected-branch context, sanitized Markdown, math, tables, images, code copy, streaming reasoning disclosure, local search, projects, pin/archive, persisted drafts, and bounded file/image attachments. Checksummed JSON export/import is available. Optional Eggsearch-backed web search is auto-detected when Eggsearch runs locally, with explicit evidence controls and an opt-in model search loop. Remote access is not supported.

The workspace uses a responsive sidebar and mobile drawer, hash-routed chat/connections/settings pages, a command palette (`Cmd/Ctrl+K`), a single searchable model picker, a sticky glass composer, a contextual instructions/sources/details rail opened from the chat header, and an owner profile menu for Settings and Connections. Cited web sources render as favicon-and-title inline bubbles plus a compact layered-favicon Sources control that opens the sources rail. Completed responses end with copy, a read-aloud placeholder, a branch/retry menu, and the Sources control. The browser makes no remote asset requests: the local server fetches and caches site favicons and remote Markdown images through a public-host-only proxy, preserving the CSP. Five appearance palettes are available: light, dark, cyber red, cyber green, and cyber blue. Dark is a true-black palette with violet and cyan highlights; scrollbars follow each palette. All fonts and application assets are self-hosted.

## Development

Requirements: Rust 1.89.0, Node.js 20.19.1, and npm. Rust and Node versions are pinned in `rust-toolchain.toml` and `.nvmrc`.

```sh
npm --prefix web install
npm --prefix web run dev
```

The Vite development server listens on `127.0.0.1:5173` and proxies `/api` to EggUI at `127.0.0.1:4173`. In a second terminal:

```sh
npm --prefix web run build
cargo run -p eggui-server -- serve --bind 127.0.0.1:4173
```

Open <http://127.0.0.1:4173>. The app opens on the blank chat workspace at `#/chat`; typing creates the first conversation. Connections and Settings are in the owner profile menu at the bottom of the sidebar. The optional `--bind` value must be a loopback IP socket address. Non-loopback addresses are rejected. You can put the bind value in a TOML file and pass it with `--config`; command-line settings override `EGGUI_BIND`, which overrides the config file. The health endpoint is `GET /api/v1/healthz`.

The Connections page accepts local OpenAI-compatible HTTP endpoints and HTTPS remote endpoints. Use Add connection to open the provider drawer; Ollama, LM Studio, OpenCode Go, and custom presets fill the endpoint fields but do not skip validation. Set an optional model discovery URL when a provider lists models at a different URL than its API base plus `/models`; chat requests still use the API base URL. For OpenCode Go, use API base `https://opencode.ai/inference/go/openai/v1`, model discovery URL `https://opencode.ai/inference/go/v1/models`, and enable the OpenCode session option so chat requests send this conversation's id. That option does nothing for other providers. Start with a chat-completions model such as `glm-5.3-flash`. See [local operations](docs/local-operations.md) for the smoke steps. Enter a key in the password field to save it in the private server-side `providers.toml`, or use an environment-variable reference such as `OPENAI_API_KEY`. Saved keys are write-only in the UI and are stored unencrypted with private file permissions; they are excluded from API responses, exports and backups. Enter keys only from localhost or an HTTPS page. Connection settings are stored under `$EGGUI_CONFIG_DIR`, `$XDG_CONFIG_HOME/eggui`, or `$HOME/.config/eggui` (in that order).

Web search uses Eggsearch 0.4.4 or newer. Start Eggsearch locally (`eggsearch mcp serve --bind 127.0.0.1:11320 --path /mcp`, or install its user service with `eggsearch startup install`) and EggUI auto-detects `http://127.0.0.1:11320/mcp`. Set `EGGUI_EGGSEARCH_URL` to override the endpoint or `off` to disable it. Model web search is on by default for chats when Eggsearch is ready. Use the composer **Web search** toggle to opt out for one conversation, or turn it off globally in **Settings → Tools → Web search in chats**. The explicit Sources search, fetch, and Include controls remain separate. Results and fetched excerpts remain labelled untrusted; the model loop is limited to `web_search` and `web_fetch`. See [the search integration boundary](architecture/search-integration.md).

Keyboard behavior: `Cmd/Ctrl+K` opens the command palette, Enter sends from the composer, Shift+Enter inserts a newline, and Escape closes dialogs, menus, and the mobile drawer. Approachable focus rings and 44px practical targets are used throughout. The compact composer shows context usage as a circular percentage with an estimated-token tooltip; export, import, search-index maintenance, the five theme palettes, and shortcuts are in Settings. Conversation rows show a spinner while their run is generating.

Conversation history is stored in `eggui.sqlite3` under `$EGGUI_DATA_DIR`, `$XDG_DATA_HOME/eggui`, `$HOME/.local/share/eggui`, or `.eggui-data` (in that order). On Unix, EggUI uses mode `0700` for the data directory and `0600` for the database. A generation's user message and queued run are durable before dispatch; partial output is replayable, and a restart marks unfinished runs interrupted. The Chat workspace supports routed conversation navigation, rename, one searchable model picker with discovery and custom model IDs, incremental text/reasoning, explicit Stop, bounded replay after reconnect, and per-conversation drafts in SQLite and browser storage. Editing or regenerating creates a separate branch and preserves the prior path. Context larger than 900 KiB is reported without silent truncation. Search is local FTS5; exports contain conversation data and run history, never provider configuration, drafts, or attachment bytes. Attachment objects are stored privately alongside application data.

The packaged binary serves the frontend files embedded at compile time; Node is only needed to build and check the frontend. See [local operations](docs/local-operations.md) for install paths, diagnostics, upgrades, backup/restore, and the tested support matrix. The lifecycle commands are `eggui serve`, `eggui doctor`, `eggui backup ARCHIVE.tar.gz`, and `eggui restore ARCHIVE.tar.gz`. Restore requires a stopped server and preserves replaced data in a printed rollback directory.

Run the validation suites with `cargo +1.89.0 test --workspace --all-targets --locked -- --test-threads=1`, `cargo +1.89.0 clippy --workspace --all-targets --locked -- -D warnings`, `npm ci --prefix web`, `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run build`, and `npm --prefix web run test:e2e`. Playwright browser binaries are required for the end-to-end suite. Set `EGGUI_E2E_PORT` if port 4173 is occupied; the test suite uses that port consistently for the server, base URL, and Origin headers. `scripts/package-smoke.sh PATH_TO_EGGUI_BINARY` checks a built package without Node or Python at runtime.

## Project status

See [the implementation registry](plans/registry.md), [the long-term specification](plans/000-long-term-specification.md), [storage design](architecture/conversation-storage.md), and [chat flow](architecture/chat-flow.md). The remaining plan register distinguishes shipped milestones from work that is not yet implemented.
