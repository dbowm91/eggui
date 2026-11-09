# Chat Milestone 008 — Sidebar density and project home

Status: **closed** (2026-11-09) at implementation commit `ea69ca1`; see the [closure record](../../closure/chat/008-status.md). No hard dependency; Chat M006 and Chat M007 are closed at `41deeb3`. [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) governs project identity and instructions; [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) governs the CSP and accessible primitives.

Repository baseline: `4091bc7` on `main` (2026-11-09), schema 15, export format 6. Baseline gates are green: 334 Rust tests, 458 web tests, 58 Playwright tests on Chromium.

Source roadmap: [`plans/subsystems/chat-roadmap.md`](../../subsystems/chat-roadmap.md)

Applicable ADRs: ADR-0003 for the CSP, focus, and primitives; ADR-0012 for project identity and the project-only instruction and memory rules this milestone must not disturb; ADR-0001 for the compiled local SPA.

Primary class: polish

## 1. Objective

Make the sidebar denser and make projects navigable in their own right. The `All chats` chip disappears, a chat row is always one line with no project label, clicking a project expands its last five chats underneath instead of filtering Recents, and a project's menu opens a real project home page with lazy-loaded history and a composer that starts a new chat in that project. Creating a chat no longer writes anything until the owner sends the first message.

The owner-visible test: click New chat five times and find no new rows; open a project and see its last five chats under the name without Recents changing; click More; open Project home and scroll through more than one page of chats; type in the project composer and land in a new chat that belongs to the project.

## 2. Readiness and dependencies

HARD: Chat M006 and Chat M007 are closed at `41deeb3`.

INTERFACE: the existing conversation list route and its 1–100 clamp; `AppState.conversations`, `newConversation`, `newConversationInFolder`, `sendMessage`, and the blank-composer creation path; the project row and menu; the hash router; Bits UI and Lucide; the `style-src 'self'` CSP.

SOFT: none.

OPERATIONAL: Chromium remains the required browser. What is not tested is recorded: real touch scroll paging, Safari/Firefox, and a project with more than a few hundred chats.

## 3. Current implementation evidence

Inspected at `4091bc7`.

- The Projects section still renders an `All chats` chip (`web/src/lib/components/layout/SidebarContent.svelte`), and `openFolderFilter` swaps Recents for that project's chats through `selectedFolderId`.
- A conversation row still renders a second line naming its project (`conversation-meta` / `conversation-project`), which is the vertical space the owner wants back.
- `newConversation` posts `POST /api/v1/conversations` before any message exists and prepends the row; repeated clicks create empty chats (`web/src/lib/app-state.svelte.ts:1301` before this milestone).
- `sendMessage` already handles a blank workspace: when `selectedConversationId` is empty it creates the conversation, inserts it, and then starts the run.
- The list route accepts `limit`, `offset`, and `include_archived` only (`crates/eggui-server/src/main.rs:2596`); there is no project filter, so a project page cannot page one project's history.
- The router knows `chat`, `connections`, and `settings` (`web/src/lib/routes.ts`).

## 4. Invariants that must not regress

- Project memory isolation, project instructions, the run snapshots, export format 6, and project deletion semantics are unchanged.
- Recents is always the global list: pinning, archiving, project assignment, and project expansion never filter it.
- A chat row is one line at every width; no project name, pinned marker, or timestamp is added back.
- New chat persists nothing until the first send; the sidebar row appears after the conversation is created by that send.
- The project home lists only that project's non-archived chats, by recency, with stable paging and no duplicates.
- The new `folder_id` query parameter filters the existing route; no new route path, schema, event, part, provider tool, or CSP directive.
- Every new control is keyboard reachable with an accessible name; the expansion reports `aria-expanded`/`aria-controls`.
- The mobile drawer keeps its width and focus trap, and the project home fits 390px.

## 5. Scope

IN:

- Remove the `All chats` chip and the project filter state.
- One-line chat rows with no project or pinned second line.
- Inline project expansion: last five chats, More in ten-chat steps, Less back to five, per-project state shared by the sidebar and the drawer.
- A `Project home` menu item and a `/project/<id>` route.
- `GET /api/v1/conversations?folder_id=` for recency-ordered paging.
- The project home page: header, 25-per-page lazy loading with a Load more fallback, empty/error/missing states, and a composer that starts a chat in the project.
- Deferred chat creation: New chat and New chat in project open a blank workspace; the first send creates the conversation with the pending project.

OUT:

- Pagination of the global Recents list; it stays the first 100 loaded conversations.
- Project-scoped search, project file attachments, or per-project model defaults.
- Reordering projects, nested projects, or project sharing.
- A project route for connections or settings.
- Chat-level icons or a per-chat project badge.

## 6. Required production changes

### 6.1 Sidebar density and expansion

- Delete the `All chats` chip block, `openFolderFilter`, and `selectedFolderId`; `activeConversations` keeps only the archived filter.
- Remove the `conversation-meta` line from the row snippet. The row keeps title, generating spinner, pin, and menu.
- `projectChats(folderId)` returns the loaded, non-archived chats of one project, newest first.
- `projectChatLimits: Record<string, number>` is session-only state on `AppState`: absent means collapsed, present holds the visible count. `toggleProjectChats` opens at five and closes; `showMoreProjectChats` adds ten; `showLessProjectChats` returns to five.
- The project name button becomes a disclosure: `aria-expanded`, `aria-controls` pointing at a scoped id, a chevron that rotates when open. The expanded block lists the visible chats as buttons that open the chat, an empty line when the project has none, and More/Less controls at the bottom.

### 6.2 Project home route and page

- `routes.ts` adds `{ name: 'project'; folderId: string }`, parses `/project/<id>` (a missing id falls back to the empty chat), and round-trips the id through `routePath`.
- `App.svelte` renders `ProjectHome` for that route and titles the page with the project name.
- `ProjectHome.svelte` loads through `AppState.openProjectHome`/`loadMoreProjectChats`: 25 per page, appended by offset, de-duplicated, `exhausted` on a short page, stale responses discarded by a request token, and errors surfaced without dropping the loaded list.
- The page shows a back button, the project icon and name, a recency-ordered list of title + absolute timestamp, a Load more button, and an IntersectionObserver sentinel with a 240px margin for scroll paging.
- The composer selects the model with the existing picker, disables Start chat until a model and non-empty text exist, and calls `AppState.startProjectChat`. A missing project renders a short explanation and a back link.
- `deleteProject` leaves the page when its project is deleted and clears any expansion and draft state for it.

### 6.3 Deferred chat creation

- `newConversation()` clears the conversation and navigates to `/chat`; it calls no API.
- `newConversationInFolder(id)` records `draftFolderId`, clears, and navigates to `/chat`.
- The blank composer shows "New chat in <project>" while a draft project is pending.
- `sendMessage` creates the conversation with `draftFolderId`, clears it, and then runs as before.
- `startProjectChat(folderId, text)` stages the folder and text and sends; it returns false when no model is ready.

### 6.4 Server project listing

- Add `list_conversations_in_folder(folder_id, limit, offset)` to the store: non-archived, `updated_at_ms DESC, id`, limit clamped 1–100.
- Accept `folder_id` on `GET /api/v1/conversations` and use the folder query when present; `include_archived` is ignored for that branch and a missing project returns an empty list.

## 7. Ordered work packages

### A — deferred creation

Changes: 6.3. Evidence: unit tests for the draft state and create-on-send; browser test that five New chat clicks create nothing and the first send creates one row.

### B — density and expansion

Changes: 6.1. Evidence: one-line rows, global Recents while expanded, five/ten/five counts, disclosure ARIA, mobile drawer.

### C — project home

Changes: 6.2 and 6.4. Evidence: store and route tests, page tests for 25/30 paging and the composer, missing-project state, 390px fit.

### D — documentation and closure

Changes: architecture docs, this plan's status, registry and roadmaps, closure record, screenshots, full gates.

## 8. Failure, cancellation, and concurrency semantics

- `localStorage` is not involved; expansion state is session-only and resets on reload.
- A project expanded while its chats change keeps its limit; the list re-derives from the loaded conversations, so a deleted chat disappears and the count stays valid.
- The 3-second generating poll can replace `conversations`; the expansion derives from the array, so it stays consistent.
- Project home paging discards a response that arrives after the project changed, and never appends a duplicate page.
- A short page marks the list exhausted; a failed page keeps what is loaded and shows the error with a retry.
- Starting a chat without a model is a no-op with a visible hint; the composer never posts a conversation without a message.
- Deleting a project while its home is open navigates back to `/chat`.

## 9. Compatibility and migration

- No database migration, schema change, export-format change, event/part change, provider-context change, or CSP change.
- The only server change is the optional `folder_id` filter on the existing conversations list route; clients that omit it are unaffected.
- Every existing route keeps working; `/project` without an id resolves to the empty chat.
- Existing `eggui.*` keys are untouched. Project expansion state is intentionally not persisted.
- The first-slice 100-conversation cap remains for Recents; the project home pages beyond it because it queries the server.

## 10. Required tests

Focused:

- Routes: parse and round-trip `/project/<id>`, missing id, encoded id.
- App state: New chat creates nothing, New chat in project stages the folder, first send creates with the folder, project-home paging (first page, append, short page, duplicate, error, stale response, no id), expansion limits, project delete clears expansion and leaves the page.
- Store: folder listing order, paging, archived exclusion, unfiled exclusion, missing folder.
- Server: the list route with `folder_id` returns only that project's chats; a missing project returns an empty list.

Broad:

- Rust, `svelte-check`, Vitest, production build, and the Chromium suite; `foundation.spec.ts` updated for the removed chip and the one-line row; a new `navigation.spec.ts`.

## 11. Required verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

## 12. Documentation updates

- `architecture/chat-flow.md`: no filter chip, one-line rows, inline expansion, project home, deferred creation.
- `architecture/supported-features.md`: navigation and project rows.
- `architecture/conversation-storage.md`: the `folder_id` filter.
- `plans/registry.md`, `plans/subsystems/chat-roadmap.md`, `plans/002-long-term-roadmap.md`: register and close M008.
- A note in the M006 closure that its project filter and project meta line were superseded.
- New closure record only.

## 13. Acceptance criteria

The owner can click New chat repeatedly without growing the sidebar, open a project to see its last five chats inline with More/Less while Recents stays global, and open Project home to page through a long project history and start a new chat from its composer. Rows are one line at every width, the project page fits 390px, and every control is keyboard reachable with an accessible name.

No schema, export, event, part, provider, or CSP contract changes. The only server change is the optional `folder_id` filter.

## 14. Stop conditions

- A project home needs a new route path rather than the existing list query; stop and re-plan.
- Deferred creation requires changing the run API or the blank-composer path; stop.
- Inline expansion cannot share state between the sidebar and the drawer without a store change; stop.
- The one-line row hides a state the owner still needs; stop and ask rather than adding a second line back.

## 15. Closure evidence required

`plans/closure/chat/008-status.md` with the implementation commit, a requirements-to-evidence matrix for 6.1–6.4, screenshots of the one-line Recents, a five-chat expansion, the expanded state after More, the project home first page, the project home after Load more, the project composer result, and the 390px page; the exact Rust/web/Playwright counts; and the untested list.

## 16. Handoff notes

This milestone removes UI that Chat M006 and M007 shipped. Do not reintroduce a project filter, a project label on Recents rows, or eager conversation creation. The project home is the long-history surface; the sidebar expansion is a shortcut over the loaded 100 conversations and must not page on its own.
