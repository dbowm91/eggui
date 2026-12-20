# Chat Experience Roadmap

Status: M001 through M007 closed at implementation commit `41deeb3`; M008, the owner-requested sidebar density and project home changes, is closed at `ea69ca1`; M009, the glassy dark palette family, is closed at `e06d697`; M010, interface polish and production UX, is conditionally closed (2026-12-20); its 20% bundle target is missed (15.9% gzip reduction) and the full Chromium gate remains red outside the plan's targeted tests.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001, ADR-0003, ADR-0012.

## Purpose / owner

Own the everyday browser chat interface and its API-side orchestration of provider runs and persisted messages; not underlying provider transport or SQLite transaction internals.

## Non-regression properties

UI must not mark an interrupted stream complete; stop is idempotent; latency-sensitive rendering uses bounded updates; drafts cannot disappear on navigation; keyboard and mobile use have functional parity for common actions. Markdown and code are sanitized, with copy and keyboard access; changing models does not erase history.

## State / dependencies

M001 is closed against Foundation, Provider and Persistence M001. M002 hard: Chat M001 and Persistence M001; interface: Provider capability flags for reasoning/attachments. M006 had no hard dependency. M007 hard: Chat M006 and ADR-0012, both satisfied; interface: the shipped Memory M001–M003 project memory modes and the Chat M004 conversation-instruction snapshot pattern.

## Milestones

- **M001 — Streaming chat surface and usable conversation navigation** (capability; closed). Responsive navigation, composer, model picker, run lifecycle and durable replay. See `plans/closure/chat/001-status.md`.
- **M002 — Rich messages, edits, regeneration and branch navigation** (capability; closed). Safe GFM/code/math, typed reasoning display, immutable prompt edits and answer regeneration, persistent alternatives, selected-branch context, draft protection and accessible interactions. See `plans/closure/chat/002-status.md`.
- **M003 — Chat-first workspace** (polish; closed). Default screen is the conversation workspace. Connections are secondary. Existing explicit Eggsearch controls stay in the chat column. See `plans/closure/chat/003-status.md`.
- **M004 — Per-conversation instructions** (capability; closed). One owner-written instruction field, sent as its own system message on later runs, kept separate from untrusted web evidence. See `plans/closure/chat/004-status.md`.
- **M005 — Modern workspace overhaul** (polish; closed). Readable typography, responsive shell and drawer, routed deep links, componentized chat surface, accessible model and conversation controls, clearer feedback, and a settings/onboarding pass. No API, schema, run, or search semantics change. See `plans/closure/chat/005-status.md`.
- **M006 — Sidebar navigation shell** (polish; closed at `41deeb3`). A draggable, persisted desktop width; Pinned, Projects, and Recents as independent collapsible sections; one undated Recents list with an 8/all toggle over the first 100 loaded conversations; and an icon-only pin on each chat row. No schema, API, export, event, provider, or CSP change. See `plans/implementation/chat/006-sidebar-navigation-shell.md`.
- **M008 — Sidebar density and project home** (polish; closed at `ea69ca1`). One-line Recents with no project label and no `All chats` filter; a project name expands its last five chats with More/Less; a `Project home` page at `#/project/<id>` with recency-ordered lazy loading and a composer; and no conversation record until the first message is sent. Adds an optional `folder_id` filter to the existing conversation list route. See `plans/implementation/chat/008-sidebar-density-and-project-home.md`.
- **M007 — Projects as first-class workspaces** (capability; closed at `41deeb3`). Project pin, icon, and color; project rows with new chat, rename, settings, and delete; project instructions applied to future runs through a run snapshot; the existing project memory modes surfaced in project settings; schema 15 and export format 6. Deleting a project keeps its chats, per the owner decision. No chat-level icons or per-project model/tool defaults. See `plans/implementation/chat/007-projects-as-first-class-workspaces.md` and [ADR-0012](../adrs/ADR-0012-project-identity-and-project-instructions.md).

- **M009 — Glassy dark palette family** (polish; closed). Adds four subdued dark palettes—Tidal Glass, Plum Mist, Ember Glass and Pine Glass—with matched radial-glow backgrounds and glass tokens; preserves Dark/Light and the standard MCP Apps theme contract. Focused theme/bridge tests, browser visual/axe checks and the full web unit suite pass. The 3:1 meaningful-boundary criterion applies to the four new palettes, which meet it; by owner decision on 2026-11-19 the preserved Dark/Light border tokens keep their current values and their measured contrast. No schema or API change. See `plans/implementation/chat/009-glassy-dark-palettes.md` and [closure evidence](../closure/chat/009-status.md).
- **M010 — Interface polish and production UX** (polish; conditionally closed, 2026-12-20). Fixes the Library layout and mobile Settings Advanced horizontal overflow P0 defects, enforces the 12 px visible-text floor and sidebar `aria-current` semantics, adds a Settings entry/section index and first-run chat onboarding, offline/retry and route focus handling, route-level code splitting, and Chromium plus Firefox/WebKit responsive/axe gates. The targeted responsive suite passes (7 passed, 2 Chromium-only skips), and the full Chromium run now passes the Library/tab-scroll fix; initial JS gzip fell 15.9% to 488.93 kB, short of the 20% target. The full Chromium suite still has 12 unrelated failures. No schema or API change. See [plan](../implementation/chat/010-interface-polish-and-production-ux.md) and [closure](../closure/chat/010-status.md).

## User-visible exit / risks

Browser-driven QA must include desktop and mobile, empty/loading/error/long-message states, keyboard navigation and interruptions. Heavy messages should not degrade typing latency; avoid DOM churn for token-by-token updates. M003 replaces the connections-first landing page with that chat workspace. M004 adds the instructions editor and does not implement model-invoked tools. M006 must not move data or change the project API; M007 must not change memory isolation, rewrite instructions, delete chats on project delete, or add chat-level icons. Optional model comparison remains future work; project sharing, per-project model/tool defaults, and conversation pagination require separate planning.
