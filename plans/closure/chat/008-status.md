# Chat M008 Closure — Sidebar density and project home

Status: **closed**

Plan: [Chat M008](../../implementation/chat/008-sidebar-density-and-project-home.md)

ADRs: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md) for the CSP and accessible primitives; [ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md) for project identity and instructions, which this milestone does not change.

Baseline: `4091bc7` on `main` (2026-11-09), schema 15, export format 6. Implementation commit: `ea69ca1`.

This milestone removes UI that Chat M006 and M007 shipped: the `All chats` chip, the sidebar project filter, the project name on Recents rows, and eager conversation creation. The M006 closure record carries a supersession note; memory isolation, project instructions, the run snapshots, export format 6, and project deletion semantics are unchanged.

## Implementation summary

- **Density**: the `All chats` chip, `selectedFolderId`, and `openFolderFilter` are gone; `activeConversations` filters only archived chats. A conversation row is one line — title, optional spinner, pin, menu — with no project name, pinned marker, or date.
- **Inline expansion**: `AppState.projectChatLimits` is session-only state mapping a project to its visible chat count. Clicking a project name opens five chats (`toggleProjectChats`), More adds ten (`showMoreProjectChats`), Less returns to five (`showLessProjectChats`), and clicking the name again collapses. The block renders under the row in both the Pinned and Projects sections, in the sidebar and the drawer, with `aria-expanded`/`aria-controls`, a rotating chevron, an empty state that links to Project home, and buttons that open the chat.
- **Project home**: a new `/project/<id>` route renders `ProjectHome.svelte`: back button, project icon and name, a recency-ordered list of title plus absolute timestamp, 25 chats per page appended by offset, a `Load more` button, and an IntersectionObserver sentinel with a 240px margin. The composer has the existing model picker, disables Start chat until a model and text exist, and calls `startProjectChat`. A missing project explains itself and links back.
- **Paging state**: `openProjectHome` resets the list and request token; `loadMoreProjectChats` guards on loading/exhausted, discards a response that arrives after the project changed, de-duplicates by id, marks the list exhausted on a short page, and keeps the loaded list when a page fails.
- **Deferred creation**: `newConversation()` and `newConversationInFolder(id)` clear the workspace, record `draftFolderId`, and navigate to `/chat` without any API call. The blank composer shows "New chat in <project>". `sendMessage` creates the conversation with the pending folder, clears the draft folder, inserts the row, and then starts the run. `startProjectChat(folderId, text)` stages the text and sends.
- **Server**: `list_conversations_in_folder(folder_id, limit, offset)` returns a project's non-archived chats ordered by `updated_at_ms DESC, id`. `GET /api/v1/conversations` accepts an optional `folder_id` and uses that query when present; a missing project returns an empty list. No new route path.
- **Project lifecycle**: deleting a project clears its expansion and draft state and leaves its project home page for `/chat`. The project menu gained `Project home` as its first item.

## Requirements to evidence

| Requirement | Evidence |
| --- | --- |
| 6.1 `All chats` gone, Recents global | `navigation.spec.ts` asserts a filed and an unfiled chat both appear in Recents; expanding the project keeps both rows and only adds the nested list. `foundation.spec.ts` asserts a new project appears as a row, not a chip |
| 6.1 one-line rows | `navigation.spec.ts` asserts no `conversation-meta`/`conversation-project`, one direct child span per link, and a row height under 44px |
| 6.1 expansion 5 / +10 / 5 | `navigation.spec.ts` seeds seven chats: five rows with the newest first, More appears, More yields seven and removes More, Less returns to five, and clicking the name collapses. Unit tests cover the same counters |
| 6.1 shared expansion state | The limit map lives on `AppState`, so the sidebar and drawer render the same expansion; ids are scoped per instance |
| 6.2 project route | `router.test.ts` parses `/project/<id>`, falls back to the empty chat without an id, and round-trips an encoded id |
| 6.2 project home paging | `app-state.project-home.test.ts` covers first page, append, short-page exhaustion, duplicate suppression, error retention, stale-response discard, and no id. `navigation.spec.ts` loads 25 of 30 chat rows, clicks Load more for 30, and asserts the newest is first and an outside chat is absent |
| 6.2 composer starts a project chat | `navigation.spec.ts` picks a model, types in `#project-home-draft`, clicks Start chat, lands on `#/chat/<id>`, and verifies the conversation's `folder_id` through the API |
| 6.2 missing project | `navigation.spec.ts` opens `/project/missing-project`, sees the explanation, and returns to `/chat` |
| 6.2 390px | A dedicated 390px test asserts three rows, a visible composer, and no horizontal overflow |
| 6.3 New chat persists nothing | `navigation.spec.ts` clicks New chat five times: the URL is `#/chat`, the Recents list has zero rows, and the API list is empty. After one send, exactly one row and one conversation exist |
| 6.3 draft project on send | `projects.spec.ts` starts a chat from a project row, asserts the draft hint and that the conversation count did not grow, sends, and verifies the new chat's `folder_id`. Unit tests cover the draft state and the create-on-send path |
| 6.4 server folder listing | Store test asserts recency order, paging, archived exclusion, other-project exclusion, unfiled exclusion, and an empty result for a missing folder. The route test asserts the same through HTTP and an empty list for an unknown project |
| Project delete leaves the page | `app-state.projects.test.ts` asserts the expansion map is cleared; `deleteProject` navigates to `/chat` when its project route is open |

## Screenshots

`plans/closure/chat/008/screenshots/`:

- `new-chat-not-persisted.png` — five New chat clicks, an empty sidebar, and the blank composer.
- `recents-one-line.png` — a filed and an unfiled chat as one-line rows.
- `project-expanded-five.png` — five chats under the project name with More.
- `project-expanded-more.png` — all seven chats after More.
- `project-home.png` — the project page with its first 25 chats.
- `project-home-composer.png` — the chat created from the project composer.
- `project-home-390.png` — the project page at 390px.

## Validation

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 229 passed; eggui-store 70 passed
  335 passed, 0 failed (334 before this milestone)

npm --prefix web run check
  svelte-check: 0 errors, 0 warnings

npm --prefix web run test
  39 files passed, 458 tests passed (446 before this milestone)

npm --prefix web run build
  passed; JS 1,439.64 kB (438.05 kB gzip), CSS 136.09 kB (24.45 kB gzip)

EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  64 passed, 0 failed (58 before this milestone)
```

The bundle grew by about 10 kB of JS and 3.4 kB of CSS for the project route, page, expansion, and draft-composer state. No CSP directive changed; the new page authors no inline styles, and the expansion and composer are ordinary buttons and form controls.

Existing specs that asserted the removed UI were updated deliberately: `foundation.spec.ts` no longer expects `All chats` or a project name in a pinned row, and its delete-the-open-chat step now creates a throwaway conversation through the API because New chat no longer creates one. The shared `newChat` helpers in `foundation`, `memory`, `plugins`, and `ui-milestones` click New chat and then materialize a fixture conversation through the API, because those tests need a conversation id before sending; `navigation.spec.ts` covers the real draft path.

## Known limits

- Chromium only.
- Recents still reflects the first 100 loaded conversations; only the project home pages beyond that.
- The sidebar expansion reads the loaded list, so a project chat outside those 100 appears on project home but not in the inline expansion. The empty state links to the project home instead of fetching.
- Project home paging is append-only; a chat created or deleted elsewhere while the page is open appears on the next visit or reload.
- Real touch scrolling through several project-home pages is untested; the 390px layout and the Load more button are covered.
- No live provider smoke was run for the project composer; the fixture provider proves the created chat and its message.

## Recommendation

`closed`. The four owner-visible changes — no `All chats`, one-line global Recents, inline five-chat expansion with More/Less, and a lazy-loaded project home with a working composer — plus the no-persist-until-send rule are covered by the browser suite, with the store and route filter under it.
