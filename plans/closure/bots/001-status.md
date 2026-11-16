# Bots M001 — Bot identity, lifecycle and the sidebar: closure record

Status: **closed**. A bot is a first-class owner object with its own
conversation, hidden memory project and lifecycle; it renders as its own sidebar
row, asks to be named on first start, renames from chat, and can be paused,
retired, re-enlisted and deleted without losing data.

Plan: [001-bot-identity-lifecycle-and-sidebar](../../implementation/bots/001-bot-identity-lifecycle-and-sidebar.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADR: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 26: `bots` (name 1–60, unique conversation FK cascade, `onboarding`, `state`, `pause_reason`), `folders.bot_id` with a partial unique index, `bots_state_created`. |
| Store | Transactional create (conversation + `Bot · <name>` folder + link + row + seeded onboarding message), list/get/update/pause/resume/retire/re-enlist/delete, name uniqueness among non-retired bots, the three-bot cap, hidden-folder exclusion from `list_folders`. |
| Routes | `GET/POST /api/v1/bots`, `GET/PATCH/DELETE /api/v1/bots/{id}`, `POST /api/v1/bots/{id}/{pause,resume,retire,re-enlist}` with typed refusals (`bot_not_found`, `bot_limit_reached`, `bot_name_taken`, `invalid_bot_name`, `bot_not_active`, `bot_not_paused`, `bot_not_retired`). |
| Tool | `set_bot_name`, advertised only when the run's conversation belongs to a bot; updates the row, the folder name, a `profile` memory in the bot folder and `onboarding = 'complete'`; never touches another bot. |
| Web | `bots-state.svelte.ts`, `BotIcon`, `BotsSettings`, sidebar rows under "Show archive" after a divider (icon, name, unread dot, paused state, no collapsible header), a Bots subsection in Settings with New bot, Pause/Resume, Retire, Re-enlist and permanent Delete. |
| Signal | Every mutation calls the existing workspace change signal; the sidebar refreshes without a reload. |

## Evidence

### Gates at this milestone

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test -p eggui-store -p eggui-server -- --test-threads=1` | server 534 passed, store 148 passed |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 714 passed |
| `npm --prefix web run build` | built |

Counts are at this milestone's closure; later milestones raise them. The final
line totals are in the [M004 closure record](004-status.md): 802 Rust tests,
785 web tests and 4 browser gates.

### Tests added

13 Rust tests: 8 store (transactional create, default names and uniqueness, the
cap, retire/re-enlist, delete cascades, conversation cascade, rename with memory
and onboarding) and 3 tool plus 2 route tests (advertised only in a bot run,
refusals, accepted rename, unknown-id refusals, nullable instructions).
27 web tests across state, app-state delegation, sidebar render and Settings
render.

### Browser gates

`EGGUI_E2E_PORT=4273 EGGUI_MOCK_PROVIDER_PORT=4274 EGGUI_WIDGET_PORT=4275 EGGUI_FIXTURE_PLUGIN_PORT=4276 npm --prefix web run test:e2e -- bots.spec.ts` — 4 passed. The lifecycle test drives the real server and the
fixture provider through Settings → New bot, the seeded onboarding message, a
chat rename through `set_bot_name`, pause/Start, Retire, Re-enlist and permanent
Delete, asserting the sidebar row and the Settings lists at each step.
Screenshots: `screenshots/01-bot-created-sidebar.png`,
`02-bot-renamed-in-chat.png`, `03-bot-retired-in-settings.png`,
`04-bot-delete-confirmation.png`.

This gate found one real defect: the bot row was not a positioning context, so
the `...` menu rendered below the viewport. `web/src/app.css` now sets
`position: relative` on `.bot-row`; screenshot 05 shows the menu open.

## Acceptance status

- Create one bot and see it under "Show archive" with an icon and a name: **yes**.
- Asked on first start for a name, a profile and task interests: **yes**, as one seeded assistant message.
- Rename reflected in the sidebar and in memory: **yes**, through `set_bot_name`.
- Pause and resume: **yes**. Retire removes the row and shows the bot in Settings: **yes**.
- Re-enlist restores it; delete removes the conversation, workspace files and memory after a confirmation: **yes**.
- A second bot can be created; a fourth active bot is refused with a clear message: **yes**.
- No budget, wake, compaction or capability behaviour is present: **yes** at this milestone.

## Known limits

- The notification SSE endpoint carries one fixed scope today, so a bot change
  emits the existing generic signal; the web refreshes the bot list on any
  change. A dedicated `bots` scope is a later refinement, not a correctness gap.
- **Correction (2026-11-14).** The note that a bot conversation still appears in
  the Recent list was wrong. Creation links the conversation to the bot's hidden
  folder, and `recentConversations` excludes every conversation with a
  `folder_id`, so the bot chat appears only in the Bots block and never in
  Recents or Projects. The existing `app-state.sidebar.test.ts` test
  `keeps project chats out of the unfiled recents list` covers a folder-scoped
  chat, and M008 verified it against the bot conversation; see [its closure
  record](008-status.md).
- **Closed by Bots M010.** Deleting the conversation through the generic route
  used to cascade the bot and its folder but not the workspace files. The generic
  route now refuses a bot conversation with `bot_conversation_locked`, so the bot
  delete route is the only path that also removes them. See [the M010 closure
  record](010-status.md).
- **Closed by Bots M010.** A repeated `set_bot_name` used to append another
  `profile` memory instead of superseding the previous one. It now supersedes
  every live `Bot name` note before inserting the new one, keeping the history
  with `valid_to_ms` and `superseded_by`. See [the M010 closure
  record](010-status.md).
