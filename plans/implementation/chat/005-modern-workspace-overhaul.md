# Chat Milestone 005 — Modern workspace overhaul

Status: **closed**. See [`plans/closure/chat/005-status.md`](../../closure/chat/005-status.md).

Repository baseline: `55ca58ea47411397300fea276dc3e8c222f99829` on `main`; the working tree was clean at planning time. Reassess the baseline immediately before implementation.

Source roadmap: `plans/subsystems/chat-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`; `plans/adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md` (accepted 2026-11-06). ADR-0002 is unchanged.

Primary class: polish

Companion plans: none. This plan must not change the Provider, Persistence, Attachments, Integration, or Local Ops contracts.

## 1. Objective

Make the everyday chat workspace feel like a polished local application rather than an internal tool. The overhaul must improve visual hierarchy, readability, responsive behavior, keyboard access, and action feedback without changing the run, branch, storage, provider, or search semantics that already work.

A local owner at any width from 320px to 1440px must be able to start or find a conversation, choose a model, send, stop, retry, branch, attach a file, use explicit web evidence, manage a connection, and import or export data with clear, non-overlapping feedback.

## 2. Readiness and dependencies

HARD: Chat M001 through M004 are closed. Persistence M002, Attachments M001, Integration M001 and M002, and Foundation M001 are closed. The existing browser behavior is implemented in `web/src/App.svelte` and covered by `web/e2e/foundation.spec.ts`.

INTERFACE: the conversation, run, branch, draft, attachment, folder, search, import/export, provider, and web-evidence HTTP APIs stay as they are. No database migration, API version bump, or generation-event version bump is permitted. `localStorage` keys `eggui.defaultModel`, `eggui.favoriteModels`, `eggui.draft.<id>`, `eggui.attachments.<id>`, and `eggui.models.<connection-id>` must keep working.

SOFT: none. The existing mock provider is sufficient for all browser evidence.

OPERATIONAL: ADR-0003 is accepted. The CSP, accessibility, bundle, and license smoke remains a work-package A gate before the visual stack is treated as settled.

## 3. Current implementation evidence

Inspected at the baseline above.

- `web/src/App.svelte` is 960 lines and owns the shell, both routes, all chat orchestration, connection management, organization, portability, and web evidence. `web/src/style.css` is 167 lines of global rules. `web/src/lib/api.ts` is 152 lines.
- The two views are selected by in-memory state: `let view = $state<'connections' | 'chat'>('chat')` at `App.svelte:67`. There is no router, so refresh, deep links, and browser back/forward do not restore the workspace.
- Typography is below a usable application scale. `web/src/style.css` declares 40 font sizes below 12px: 19 at 10px, 10 at 11px, 7 at 9px, 3 at 8px, and 1 at 7px. Chat prose is 12px (`style.css:85`), the composer is 12px (`style.css:100`), and many controls are 9–10px. `#777d79` on `#141719` is 4.28:1 and `#737976` on `#111318` is 4.18:1, below the 4.5:1 requirement for normal text.
- The desktop workspace is a fixed `100svh` column: `main` uses `overflow: hidden` (`style.css:8`). Below 820px, `.chat-workspace` becomes `overflow: visible` (`style.css:166`) while its parent still clips, so long content is cut off. The committed `plans/closure/integration/001/screenshots/search-evidence-mobile.png` shows the model picker clipped under the footer, and the sidebar is a permanently visible `28svh` strip rather than a drawer.
- The mobile composer is not sticky. Chat, instructions, web search, sources, context notes, alerts, and the composer form one long column, and the page footer overlays the lower controls in the current capture.
- Feedback is split between `notice` and `pageError` with inconsistent severity. Connection save, remove, and test failures write to the success-styled `notice` at `App.svelte:713`, `:735`, and `:747`. The rich desktop capture shows a green success notice and a red error at the same time; both can persist when the selected conversation changes.
- Destructive actions are immediate. Remove connection at `App.svelte:941` has no confirmation, and a replace import can be applied without a second explicit choice. The API already exposes conversation deletion (`web/src/lib/api.ts:86`), but the UI does not use it.
- The model picker presents a `<select>` and a free-text manual model ID input in the same field group (`App.svelte:848`). Connection editing calls `window.scrollTo` (`App.svelte:724`), but `.layout` is the scroll container on desktop, so the form does not reliably come into view.
- Conversation actions (rename, pin, archive, folder, version) occupy the title row; instructions and model web search share one disclosure; explicit web search and sources sit above the transcript; search, index rebuild, folders, archive, export, and import all live inside one “Organize and export” disclosure.
- Focus styling covers only `button`, `input`, and `a` (`style.css:7`). Selects, textareas, summaries, and checkboxes have no equivalent focus treatment. Several targets are below 24px: copy buttons use 3px/5px padding and 9px text, and archive/favorite controls are close to 14–15px. Conversation items lack `aria-current`; the message stream is not exposed as a labelled log; repeated controls use generic names such as “Copy”, “Edit”, “Find”, and “Add”.
- The server sends `Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'` at `crates/eggui-server/src/main.rs:2667`. Any visual stack that requires inline styles, inline scripts, remote fonts, or a CDN is incompatible without a separately reviewed security change.
- `web/package.json` uses Svelte 5 with Vite. It has no UI primitive, icon, font, accessibility-test, or visual-regression dependency. Playwright runs Chromium and checks a 390px viewport by resizing the page; there is no axe scan or screenshot assertion.
- The committed screenshots are useful evidence of the defects but are not acceptance targets: `plans/closure/chat/003/screenshots/empty-desktop.png`, `plans/closure/chat/002/screenshots/rich-mobile.png`, and `plans/closure/integration/001/screenshots/search-evidence-mobile.png`.

## 4. Invariants that must not regress

- Run truthfulness: an interrupted, failed, or cancelled run is never displayed as complete. Stop remains explicit and idempotent. Retry creates the existing new-run behavior.
- Branch behavior: edit and regenerate still create immutable alternatives. The selected branch still supplies context. Switching branches does not delete history.
- Drafts and attachments: drafts survive reload and conversation navigation. Attachment limits, upload state, image previews, and forced file downloads remain.
- Markdown safety: model output, source text, and attachment metadata remain untrusted. Every rendered Markdown state passes through `DOMPurify`; intermediate streaming renders are sanitized too. Existing XSS coverage stays green.
- Provider separation: provider keys stay server-side and are never placed in browser storage, URLs, exports, logs, screenshots, or client errors. Connection setup remains localhost or HTTPS only.
- Local-first footprint: no telemetry, remote font, CDN asset, or runtime Node dependency. The packaged binary still serves the compiled frontend.
- Explicit search: Eggsearch remains optional and is never invoked by an ordinary send. Selected evidence remains explicitly labelled as untrusted.
- Context and model state: the 900 KiB context warning remains, model changes apply to later runs only, and an active run keeps its admitted model.
- Feedback clarity: errors must never use success styling, success and failure must not silently coexist, and field errors stay attached to their field.
- Responsive parity: every common action remains available by touch and keyboard. No horizontal page overflow at supported widths.
- URL and storage compatibility: existing `localStorage` keys continue to work. A route change must not discard a draft or create a second client-side history store.

## 5. Scope

IN:

- A tokenized design system with light, dark, and system appearance; self-hosted variable fonts; Lucide icons; semantic color, type, spacing, radius, elevation, focus, and motion scales.
- A component architecture that replaces the monolith with layout, chat, connections, settings, and primitive components while preserving the existing orchestration logic.
- Hash-based routing for chat, conversation, connections, and settings, with refresh and back/forward support.
- A responsive shell: desktop sidebar, mobile navigation drawer with focus trap, sticky composer, safe-area handling, and a collapsible context panel for instructions and web evidence.
- Conversation organization: pinned and folder/date grouping, folder filtering, kebab menu, rename, pin, archive, move, delete with confirmation, and an archive section.
- A command palette for conversations and common actions, with `Cmd/Ctrl+K`.
- A single accessible model combobox with favorites, defaults, discovery, and an explicit custom-model fallback.
- A redesigned chat surface: compact header, readable message layout, hover/focus actions, branch picker near affected messages, streaming Markdown, code and math presentation, sources, reasoning, and tool activity.
- A composer with auto-growth, attachment tray, context meter, send/stop, keyboard hints, and an edit-mode banner.
- A redesigned connections workspace with provider presets, compact cards, a drawer editor, test status, and a searchable model browser.
- A settings route for appearance, data portability, shortcuts, and diagnostics/help links.
- A toast/notification layer, inline validation, confirmations for destructive actions, and loading/empty/error states.
- Accessibility upgrades: landmarks, headings, skip link, focus management, live-region announcements, target sizes, contrast, reduced motion, forced-colors checks, 200% zoom, and keyboard-only flows.
- Updated Playwright, accessibility, and visual-regression coverage, plus the documentation and closure evidence required below.

OUT:

- Changes to the Rust API, SQLite schema, generation event version, export format, run admission, or provider transport.
- A new tool loop, generic MCP execution, model comparison, RAG, voice, or remote/LAN authentication.
- A SvelteKit migration. The application remains a Vite-built SPA embedded by the Rust server.
- A Tailwind or shadcn-svelte migration. ADR-0003 selects tokenized CSS, component-scoped styles, and headless Bits UI primitives for M005.
- Open WebUI parity, branded asset reuse, a plugin marketplace, multi-user shell, or knowledge-base features.
- Removing branches, attachments, local FTS, folders, or export. They move out of the first glance; they remain functional.
- A second client-side source of truth for messages or runs. The server remains authoritative.

## 6. Required production changes

### 6.1 Design contract

The implementation must use a small semantic token layer rather than raw colors and one-off font sizes. The following values are the starting contract; any change must preserve the stated contrast and size constraints.

| Token group | Light | Dark |
|---|---|---|
| Page background | `#FAF8F3` | `#12110F` |
| Surface / raised surface | `#FFFFFF` / `#F3EFE7` | `#1A1815` / `#23201B` |
| Border | `#DED7CA` | `#3A352C` |
| Primary text | `#1F1D19` | `#E6E0D5` |
| Muted text | `#625E55` | `#B0A99D` |
| Accent fill / ink | `#C98A3E` / `#17130D` | `#D9A45F` / `#17130D` |
| Accent text / link | `#8A5312` | `#E8BC7E` |
| Danger / success / warning text | `#A33B2F` / `#2F6B4F` / `#8A5A16` | `#E39A8D` / `#92C7A8` / `#E0B46F` |
| Focus ring | `#8A5312` | `#D9A45F` |

- Body and chat prose: 16px, line-height 1.6–1.7. Controls and secondary UI: 14px. Metadata and code labels: 12px minimum. Page titles: 22–24px. Display or empty-state headings: 28–32px.
- Use `rem` values with a 16px root. Do not introduce any text below 12px.
- Spacing scale: 4, 8, 12, 16, 24, 32, 48px. Control radii: 8–10px. Card/panel radii: 12–16px. Pills use a full radius.
- Interactive targets are at least 44×44px where practical and never below WCAG 2.2's 24×24px minimum without the spacing exception. Icon buttons use a 44px hit area even when the glyph is smaller.
- Focus indicators are a 2px ring with a 2px offset and at least 3:1 contrast against the adjacent surface. The ring is never removed without an equivalent visible replacement.
- Motion is 120–180ms ease-out and respects `prefers-reduced-motion`. There is no motion-driven layout shift.
- Use a self-hosted variable UI font and a self-hosted monospace font. Keep system font fallbacks. No Google Fonts or CDN URL.
- Use Lucide icons with accessible names. Do not use emoji as structural iconography.
- Prefer semantic HTML and native controls. Headless primitives may supply behavior, but the final rendering must expose correct roles, labels, expanded state, and keyboard handling.

### 6.2 Shell, routes, and navigation

- Add a small hash router with these routes: `#/chat`, `#/chat/<conversation-id>`, `#/connections`, and `#/settings`. Loading `/` normalizes to `#/chat` without a server change. Unknown hashes render a recoverable chat-empty state, not a blank screen.
- Route changes restore the selected conversation, update the document title, move focus to the new page heading, and do not discard the composer draft.
- The desktop shell has a 280px sidebar and a main column capped at a readable conversation width. The context rail is 320px when open. The top bar is a slim brand/status/command surface, not a duplicate navigation bar.
- Below 1024px, the sidebar becomes an off-canvas drawer with a backdrop, focus trap, Escape close, and focus restoration. The context rail becomes a bottom sheet or full-height drawer.
- Add a skip link to the main workspace and a visible, keyboard-operable “Open command palette” affordance.
- The sidebar order is: New chat, search/command trigger, pinned conversations, folders, recent conversations grouped by date, archive disclosure, then Connections and Settings in the footer. The local-server health indicator lives in the sidebar footer.
- Conversation items are real buttons or links with `aria-current` for the selected conversation. Each has a keyboard-reachable kebab menu for rename, pin/unpin, archive/unarchive, move to folder, and delete. Delete and remove-provider actions require a confirmation dialog. Folder filtering and archive visibility are explicit, not hidden behind a generic disclosure.
- A command palette lists actions, conversations, and navigation targets. It supports arrow keys, Enter, Escape, type-to-filter, and returns focus to the previous element. It must not expose provider secrets.

### 6.3 Chat surface

- The conversation header contains the title, an accessible model chip/combobox, a branch control when alternatives exist, a sources/instructions toggle, and an overflow menu for conversation organization. Rename uses inline editing with Save and Cancel; it does not turn the header into a row of equal-weight buttons.
- The transcript is the dominant region. User turns use a compact right-aligned surface. Assistant turns use a readable full-width column so code, tables, and math do not become cramped. Message metadata and actions are visually secondary but remain visible on touch and keyboard focus.
- Message actions include Copy, Edit for user prompts, and Regenerate for assistant turns, with accessible names that include the message context. Code blocks show a language label and Copy button. Reasoning and tool activity are collapsible and do not displace the composer.
- Sources and instructions move into the context rail on desktop and a sheet on mobile. Selected source chips are visible near the composer or above the affected turn. The transcript is not permanently pushed down by web-search controls.
- Streaming output renders sanitized Markdown incrementally with a bounded, animation-frame-coalesced update. It must not render a plain-text answer and then replace it with a different final structure at completion. Auto-follow only while the reader is at the bottom; otherwise show a “New output” / “Jump to latest” control without stealing scroll position.
- Preserve the existing stop, retry, usage, context-budget, branch, tool-activity, citation, and reasoning displays. Do not invent a new run state for visual convenience.

### 6.4 Composer

- The composer is sticky within the chat column and accounts for safe-area insets. It has an auto-growing textarea with a maximum height, a clear edit-mode banner, an attachment tray with image thumbnails and removable chips, a single model combobox, a context meter, and a send/stop control in one visual group.
- The single model combobox includes connection and model selection, favorites, the saved default, discovered models, and an explicit “Use a custom model ID” path. It must not present two competing controls for the same value.
- Enter sends and Shift+Enter inserts a newline when not composing. The existing shortcut behavior is preserved. Stop is available during generation and is not hidden behind an overflow menu.
- Attachment drag/drop shows a clear drop overlay. Upload progress is visible, bounded, and removable. Pending attachments remain recoverable after reload through the existing storage behavior.
- If no connection or model is selected, the composer explains the next step and links to Connections. It does not pretend a model is ready.

### 6.5 Connections and onboarding

- Remove the permanent marketing hero from the working Connections surface. Use a compact page header, an “Add connection” action, and a list of provider cards.
- The add/edit form opens in a drawer or dialog. It supports presets for Ollama, LM Studio, OpenCode Go, and a custom OpenAI-compatible endpoint. Presets fill endpoints and the OpenCode session option but do not bypass validation.
- Preserve write-only keys, environment-variable references, the localhost/HTTPS key-entry rule, model-discovery URL, test/discover, default selection, and favorites. Do not render a saved key back into the page.
- Provider cards show connection status, base URL, credential state, model count, and the last test result. Model lists are searchable, filterable, and usable on mobile. Edit and remove actions are explicit; remove requires confirmation.
- When no connections exist, the chat empty state and Connections page both provide the same clear next step. A first-run checklist may show “connect a model”, “pick a model”, and “start a chat”, but it must not block offline history.

### 6.6 Settings, data, and appearance

- Add a Settings route with Appearance, Data, Shortcuts, and About/Help sections. Keep it reachable from the sidebar and command palette.
- Appearance offers System, Light, and Dark. Persist the choice in `localStorage` and apply it through an external, self-hosted bootstrap script or an equivalent CSP-safe method. Do not add inline scripts or inline style attributes. Set `color-scheme` so native controls match.
- Data moves export, import preflight, merge/replace selection, and apply into Settings. A replace import requires an explicit confirmation that names the destructive effect. Preserve the existing preview counts and API behavior.
- Provide a shortcuts sheet for the implemented commands. Do not advertise shortcuts that are not actually supported.
- Keep backups as the existing CLI operation unless a separate plan adds a UI. Link the local-operations documentation rather than duplicating it.

### 6.7 Feedback, loading, and errors

- Replace the global `notice`/`pageError` pattern with a small toast queue and field-level errors. Success is green, error is red, warning is amber, and informational messages are neutral. Errors never use success styling.
- Toasts are dismissible, deduplicated, announced through an appropriate live region, and positioned so they do not cover the composer or drawer close controls. Persistent errors remain until dismissed or resolved.
- Loading uses skeletons or bounded placeholders for conversation lists, transcripts, model lists, and connection tests. Avoid full-page blank states and the current “Loading…” text as the only feedback.
- Offline or health failure shows a persistent, non-blocking banner; existing history remains readable, and send actions explain why they are disabled.
- A failed operation rolls back optimistic pin/archive state and leaves the last confirmed data visible. Import failure leaves existing data unchanged. A failed connection save leaves the prior saved connection intact.

### 6.8 Accessibility and responsive acceptance rules

- One `h1` per route; logical `h2`/`h3` structure; landmarks for header, navigation, main, and complementary regions. The chat transcript is a labelled region; message articles have role-appropriate labels. Do not make the whole transcript an aggressive live region.
- Announce generation start, completion, failure, cancellation, and “new output available” through a throttled polite live region. Never announce every token.
- Provide visible labels for all inputs. Icon-only buttons have accessible names. Errors use `aria-invalid` and `aria-describedby`. Menus, dialogs, drawers, and the command palette manage focus and Escape correctly.
- Support 200% zoom and 320px reflow. Code blocks and wide tables scroll inside labelled containers; the page itself does not gain horizontal overflow.
- Support `prefers-reduced-motion`, `prefers-contrast`, and forced-colors modes. Verify focus rings and status indicators remain distinguishable without color alone.
- The existing sanitizer, XSS corpus, attachment download flags, and provider-secret rules remain mandatory security tests.

### 6.9 Performance and architecture

- Split `App.svelte` into a shell plus focused components. Move existing run, stream, draft, attachment, search, and portability logic into the new components without changing its contract. Do not rewrite the orchestration in the same pass.
- Recommended component groups:
  - `layout/`: AppShell, Sidebar, SidebarDrawer, TopBar, PageHeader, CommandPalette, ToastRegion, ConfirmDialog.
  - `chat/`: ChatWorkspace, ConversationHeader, MessageList, MessageItem, StreamingMessage, Composer, ModelPicker, AttachmentTray, ContextMeter, ContextPanel, InstructionsPanel, SourcesPanel, BranchPicker.
  - `connections/`: ConnectionsPage, ConnectionCard, ConnectionEditor, ProviderPresetPicker, ModelBrowser.
  - `settings/`: SettingsPage, AppearanceSection, DataSection, ShortcutsSection.
  - `ui/`: Button, IconButton, Field, TextInput, TextArea, Combobox, Menu, Dialog, Drawer, Switch, Checkbox, Tooltip, Badge, Skeleton, EmptyState, Kbd.
- Replace `web/src/style.css` with token/base styles and component-scoped styles. No new inline `style=` attributes. Keep styles CSP-compatible.
- Preserve `web/src/lib/api.ts` as the single HTTP boundary. Add only UI types and test helpers; do not duplicate request logic.
- Add a router module with pure parsing/normalization tests. Add a theme module and a toast store with unit tests.
- Keep streaming updates coalesced to animation frames. Render Markdown on a bounded cadence during streaming; do not sanitize or re-render on every token. Memoize completed message HTML where practical.
- Measure the long-transcript and long-stream path before adding virtualization. If virtualization is still needed, treat it as a follow-on plan because it can break search, selection, and scroll anchoring.

### 6.10 Security and runtime footprint

- The CSP header stays as-is unless a separate security review approves a change. Do not introduce inline scripts, inline styles, remote fonts, remote images, or a CDN.
- The application remains build-time-only Node and runtime self-contained under the Rust binary. Any new dependency must be bundled into `web/dist` and served as a same-origin asset.
- Verify the Rust static server serves hashed `.woff2` files with a correct content type and the existing caching behavior. If it does not, add a narrowly scoped MIME/static-asset fix and test; do not replace the server.
- No telemetry, analytics, error-reporting service, or external asset fetch is introduced by the redesign.

## 7. Ordered work packages

### Work package A — baseline, design-system decision, and regression harness

Required changes: Reconfirm the baseline commit. ADR-0003 is accepted; install the selected dependency set only after the baseline and CSP/accessibility/bundle spike are recorded. Evaluate Bits UI, Lucide, and self-hosted fonts against CSP compatibility, bundle size, accessibility, license, and maintenance. Record the rejected alternatives and resolved versions. Add a test harness for axe and visual snapshots using the existing mock provider. Preserve the current app as the behavior baseline.

Acceptance evidence: The accepted ADR is reflected in the dependency lockfile. `npm --prefix web run build` succeeds on the selected stack in a spike branch. A browser smoke records no CSP violations with dialogs, menus, comboboxes, tooltips, toasts, and both themes. The baseline screenshots, current test results, bundle delta, and license inventory are recorded. No product behavior has changed yet.

### Work package B — tokens, primitives, and component gallery

Required changes: Add semantic tokens, self-hosted fonts, icon usage, base/reset styles, and the primitive components listed above. Build a temporary development-only gallery for visual and keyboard review; remove or exclude it before closure. Replace every current control style with the primitives, including buttons, fields, checkboxes, selects/comboboxes, disclosure controls, alerts, and code-copy controls.

Acceptance evidence: Gallery and real-app spot checks at 320, 390, 768, 1024, and 1440px show no text below 12px, no invisible focus, no target below the agreed minimum, and no contrast regression. Axe reports no critical or serious findings in the gallery. Both themes and forced-colors mode render readable controls. The gallery is not present in the production bundle.

### Work package C — shell, routing, sidebar, command palette, and feedback

Required changes: Introduce the hash router, app shell, desktop sidebar, mobile drawer, slim top bar, skip link, toast region, confirmation dialogs, and command palette. Move connection and settings navigation out of the duplicate top nav. Implement conversation grouping, folder filter, archive section, kebab actions, delete confirmation, and deep-link/back-forward behavior. Preserve drafts across route changes.

Acceptance evidence: At desktop and 390px, the shell has no horizontal overflow, the composer is reachable, and the drawer traps and restores focus. A deep link to a conversation survives refresh. Back and forward move between chat and connections without losing the draft. A keyboard-only pass can open the drawer, command palette, and conversation menu, choose an action, dismiss a dialog with Escape, and return focus. Existing errors no longer appear as green notices. Desktop and mobile screenshots are captured for the empty, populated, and connection states.

Stop/split point: If work packages A–C exceed one reviewable pass, close the workspace-foundation slice after C and create a new numbered plan for D–F. Do not leave the shell half-migrated while starting Settings.

### Work package D — chat surface, composer, and streaming presentation

Required changes: Implement the conversation header, message layout, message actions, branch picker, context rail/sheet, instructions panel, sources panel, streaming Markdown, scroll-follow control, and the composer redesign. Replace the dual model control with one combobox. Preserve run, draft, attachment, search, and branch behavior.

Acceptance evidence: A mock conversation shows streamed sanitized Markdown without a final structural swap. A reader who scrolls up is not forced back to the bottom; the “jump to latest” control works. Stop, retry, edit, regenerate, branch switching, attachments, web evidence, and the 900 KiB warning still pass. Desktop and 390px captures show readable prose, unclipped controls, and a sticky composer. Typing remains responsive during a long mock stream. No provider key or fixture secret appears in screenshots.

### Work package E — connections, first-run flow, settings, data, and appearance

Required changes: Rebuild Connections as a compact card list with a preset-driven drawer editor, searchable model browser, test status, favorite/default actions, and confirmed removal. Add the first-run path for zero connections. Add Settings with appearance, portability, shortcuts, and help. Implement the CSP-safe theme boot path and the replace-import confirmation. Remove the green-error paths.

Acceptance evidence: A keyboard-only user can add a connection from a preset, test it, discover models, choose a default, edit it, and remove it after confirmation. A zero-connection user is routed to the same setup path from chat and Connections. Export and merge import complete; replace import requires confirmation and preserves data on failure. Light, dark, and system appearance survive reload without a flash or CSP violation. Long provider and model names wrap or truncate without clipping.

### Work package F — accessibility, performance, visual regression, documentation, and closure

Required changes: Run the full accessibility, keyboard, mobile, zoom, forced-colors, reduced-motion, CSP, and long-stream checks. Replace class-based Playwright selectors with role/label/test-id selectors. Add screenshot assertions for the primary routes and overlays. Update the architecture, README, roadmap, and registry. Create the closure record only after evidence exists.

Acceptance evidence: The command set in section 11 passes. Axe reports zero critical or serious findings on Chat, an open conversation, Connections, Settings, the command palette, the mobile drawer, and both themes. The screenshots and keyboard transcript are attached to the closure record. No horizontal page overflow at 320, 390, 768, 1024, or 1440px; 200% zoom works. Long-stream input latency is recorded and does not regress beyond the agreed baseline. Recommendation is `closed` only if every gate is executed.

## 8. Failure, cancellation, restart, and contention semantics

- A generation already admitted keeps its model, branch, and instructions snapshot even if the user changes the composer selection. The UI must not imply that changing the model changes an in-flight answer.
- Navigating away from a conversation may abort the client monitor, but it does not cancel the server run. Returning to the conversation resumes from the persisted latest-run cursor. This matches the existing behavior and must not create duplicate messages or a second monitor.
- Stop remains idempotent. A stopped run displays its terminal state and partial output without claiming completion. Retry creates a new run through the existing API.
- Branch switching aborts the previous client monitor and loads the selected branch's latest run. A failed branch fetch leaves the prior branch visible with a scoped error.
- A failed connection save, import, folder change, pin, archive, or delete leaves the last confirmed server state visible and reports a toast or inline error. Destructive actions do not optimistically remove data before confirmation.
- Import preflight failure leaves stored data untouched. Replace import requires confirmation and never runs from a stale file selection without re-reading the chosen file.
- A theme-storage failure falls back to the system theme. A malformed route falls back to the chat-empty state, not a blank page.
- Two views may coexist in memory during a route transition, but only the server remains authoritative. No second conversation or message store is introduced.
- A browser disconnect does not synthesize a completed answer. The existing replay and interruption rules remain in force.

## 9. Compatibility and migration

- No database migration. No API version change. No generation-event version change. No export-format change.
- Existing `localStorage` keys keep their values. New UI preferences use new namespaced keys such as `eggui.theme` and `eggui.sidebarCollapsed`; no key is silently deleted.
- Existing conversations, drafts, attachments, folders, pins, archives, favorites, and saved default models remain visible after the upgrade.
- `/` still opens the chat workspace. The new hash routes are additive. A conversation ID may appear in the hash, but provider configuration and drafts must never appear in a URL.
- The existing Playwright paths that rely on `.model-picker select`, `.web-evidence`, `.message-card`, and similar classes are updated in the same change. Add stable `data-testid` hooks for high-value elements before the markup moves. Do not leave class-based tests failing as known debt.
- The frontend remains a Vite SPA embedded by the Rust server. No Node runtime, SvelteKit server, remote font host, or CDN is introduced.
- The CSP remains unchanged. If a chosen primitive requires inline style or script injection, the implementation stops and revisits ADR-0003 rather than weakening the header.
- Browser support targets current Chrome, Safari, and Firefox with CSS custom properties, container queries where useful, and modern layout. System font and native-control fallbacks are required.

## 10. Required tests

Unit and component tests:

- Router parsing, normalization, unknown routes, conversation deep links, and back/forward transitions.
- Toast queue severity, deduplication, dismissal, and live-region behavior.
- Theme selection, persistence, system fallback, and CSP-safe boot behavior.
- Model combobox filtering, favorite/default selection, custom-ID path, and keyboard navigation.
- Composer Enter/Shift+Enter, edit mode, stop state, auto-growth, attachment tray, and disabled-state explanations.
- Conversation menu actions, confirmation dialogs, focused-return behavior, and optimistic rollback.
- Markdown streaming sanitization at intermediate and final states, including malicious HTML and source citations.
- Connection form validation, provider presets, write-only key behavior, and test/discover states.
- Import preflight, merge/replace confirmation, and failure rollback.

Browser end-to-end tests, desktop and 390px:

- Open `/`, finish first-run setup, create a conversation, select a model, send, stream, stop, and reload.
- Deep-link refresh, back/forward, browser history, and draft survival across navigation.
- Search a conversation, open a result, and reach the matching message.
- Rename, pin, archive, move, delete with confirmation, and restore from archive view.
- Edit, regenerate, and switch branches without losing history.
- Attach an image and a file, verify progress, reload, and download.
- Search web evidence, include sources, and verify the run body and trust labels. Verify that a disabled integration shows no search controls.
- Add, test, edit, and remove a connection; verify secrets never appear in the DOM, storage, screenshots, or export.
- Export and merge import; verify replace import requires confirmation and failure preserves data.
- Toggle System/Light/Dark and verify persistence and control colors.
- Keyboard-only path through the shell, composer, command palette, dialogs, menus, and connection editor.
- 320, 390, 768, 1024, and 1440px widths; 200% zoom; no horizontal page overflow; composer reachable; no clipped controls.
- Axe scans for the empty chat, populated chat, connections, settings, command palette, mobile drawer, and both themes.
- Visual snapshots for the primary states. Compare stable, fixture-driven screenshots; do not include real keys or user data.
- Console check for CSP violations during dialogs, menus, comboboxes, tooltips, and theme changes.

Rust tests: the existing suite must remain green. Add a static-asset test only if the font/type change exposes a missing MIME or embedded-asset behavior.

## 11. Required verification commands

These are planned commands, not results claimed by this plan.

```bash
npm --prefix web ci
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

Run `npm --prefix web run build` before `test:e2e` because the server embeds `web/dist`. If the browser suite is split into projects, record the exact project command and result in the closure record. Do not point any test at a live provider or real API key.

## 12. Documentation updates

- Keep `plans/adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md` in sync with any superseding decision; do not silently change the stack.
- Update `architecture/chat-flow.md` for the routed shell, streaming Markdown, context rail, and toast/error behavior.
- Update `architecture/supported-features.md` for the shipped UI capabilities and the new settings/onboarding surfaces.
- Update `architecture/runtime-and-http.md` if the static-asset test or theme boot path changes runtime behavior; keep the CSP and local-first constraints explicit.
- Update `README.md` with the routes, keyboard shortcuts, theme support, and the fact that Connections/Settings are secondary workspaces.
- Update `plans/subsystems/chat-roadmap.md` and `plans/registry.md` when this plan is added and when it closes.
- Add closure screenshots under `plans/closure/chat/005/screenshots/`. Do not use real keys, personal history, or unredacted attachments.

## 13. Acceptance criteria

- Opening `/` shows a coherent chat workspace at desktop and 390px. The composer is always reachable, the transcript is readable, and no control is clipped by a footer or fixed-height parent.
- The primary text is at least 16px, metadata is at least 12px, all text meets 4.5:1, and every interactive target meets the agreed size rule.
- A conversation can be opened from history or a deep link, survives refresh, and participates correctly in browser back/forward.
- The sidebar/list can be navigated and managed by keyboard and touch. Delete, remove connection, and replace import require confirmation. Feedback is correctly severe and dismissible.
- The model selector is a single accessible control. A custom model ID is still possible without competing with the selector.
- Sending, stopping, retrying, editing, regenerating, branching, attaching, searching the web, and importing/exporting all preserve the existing server-owned behavior.
- Streaming Markdown is sanitized at every update and does not visibly reflow from plain text to a different final structure.
- Instructions and sources are reachable without permanently displacing the transcript. Selected evidence remains explicitly untrusted.
- Connections can be added from presets, tested, edited, and removed without exposing secrets. The first-run path works when no connection exists.
- Light, dark, and system appearance work and persist. No inline script, inline style, remote asset, or CSP weakening is required.
- Axe reports zero critical or serious findings on the required routes and overlays. Keyboard-only, 200% zoom, 320px reflow, forced-colors, and reduced-motion checks pass.
- All commands in section 11 pass, and the existing Rust behavior and security tests remain green.

## 14. Stop conditions

- Stop if the design requires a database, API, event-version, export-format, run-state, or provider-contract change.
- Stop if any dependency needs inline styles, inline scripts, a remote font/CDN, a Node runtime, or a CSP change. Record a separate security decision; do not weaken the header to make a component library work.
- Stop if implementing the visual design would delete or hide branch, attachment, draft, search, export, or accessibility behavior rather than reorganizing it.
- Stop if a provider key, environment reference, or other secret reaches browser storage, a URL, an export, a log, or a screenshot.
- Stop if the model picker, dialog, drawer, combobox, or command palette cannot meet the keyboard and focus requirements without a new ADR.
- Stop if the work drifts into Open WebUI parity, generic MCP tools, model comparison, RAG, voice, remote authentication, or a second client-side data store.
- Stop if the full accessibility and mobile matrix cannot be executed. A visually improved shell without those gates is not closure.
- Stop if a dependency selected by ADR-0003 cannot be shown to work under the existing CSP, accessibility, license, or bundle gates.

## 15. Closure evidence required

- Implementation commits and a requirements-to-evidence matrix.
- Exact commands and results from section 11.
- ADR-0003 and any follow-up decision record.
- Desktop and 390px screenshots of: empty chat, populated chat, streaming response, sources/instructions panel, command palette, connection list, connection editor, settings, and both themes. Include a long-title/long-model-name state and an error state.
- A keyboard transcript covering drawer, command palette, conversation menu, confirmation dialog, composer, model combobox, and connection editor.
- Axe output for the required routes and overlays, with zero critical or serious findings.
- A CSP console log from a full interaction pass showing no violations.
- Visual-regression snapshot results and the long-stream input-latency measurement.
- Evidence that existing drafts, favorites/defaults, branches, attachments, search, import/export, and run truthfulness still work.
- Confirmation that no provider secret is present in the DOM, `localStorage`, export, logs, or screenshots.
- Documentation diffs for the files in section 12.
- Recommendation `closed` only if every gate passes. Otherwise record `conditionally closed`, `blocked`, or `corrective pass required` with the exact missing evidence.

## 16. Handoff notes

Start with WP A. ADR-0003 is accepted; begin by re-baselining the repository and running the CSP, accessibility, bundle, and license spike. Reassess the working tree first; the current planning baseline is `55ca58e`. Keep the Rust server, API client, run orchestration, and persisted data model stable while the shell is split apart.

Use the existing mock provider and fixture key for every browser pass. Never paste a live key into a test, screenshot, fixture, or log. Add stable test ids before changing selectors; do not preserve old class names solely to avoid updating tests.

The safest sequencing is tokens/primitives first, shell and routing second, chat surface third, then Connections/Settings and the full accessibility matrix. If review size becomes a problem, split after WP C into a workspace-foundation closure and a follow-on plan for WP D–F. Do not mark this plan ready-to-close until the closure record contains the executed evidence, not merely green unit tests.
