# Chat M026 — An incognito chat must not carry a disclaimer

Status: **closed**. Turning incognito on raised a notice at the top of the page that explained
what incognito does, in three lines, over the conversation: *"Incognito is on. Future responses
will not use or create memory; this chat stays saved and searchable."* On a desktop the toast
region sits at `y = 72` and the notice measured **83 pixels**; on a phone the same notice is
fixed to the **bottom** of the window, over the composer. The same explanation appeared twice
more: as a paragraph in the Details panel, and in the toggle's tooltip. All three are gone. The
toggle's own pressed state — the accent tint and `aria-pressed` — carries the state, and the
Details panel still reads `Off (incognito)`. Nothing else on the chat surface explains
incognito, and the Settings page keeps the one line that documents the behaviour.

Owner instruction (2026-12-09): *'remove the disclaimer at the top of the page for incognito
chat. it's over-verbose and we need to avoid that, users know what incognito means and doesn't
need explaining, wastes precious vertical space.'*

Plan: [the M026 plan](../../implementation/chat/026-incognito-copy.md).

Implementation commit: `3b68ff6` (`fix(web): drop the incognito disclaimer from the chat
surface (M026)`), on branch `feat/reconcile-agent-web-memory-20261122` (base `c4aa0c0`). The
branch has no upstream, so nothing was pushed.

## What changed

Three source files and one browser gate. The server, the store, the schema, the API, the events
and the export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/app-state.svelte.ts` | The success toast after the toggle is gone; the guard toast for a conversation that is still generating stays. |
| 2 | `web/src/lib/components/chat/ChatWorkspace.svelte` | The tooltip names the action and nothing more. |
| 3 | `web/src/lib/components/chat/ContextPanel.svelte` | The incognito paragraph is gone; the `Memory` row stays. |
| 4 | `web/e2e/chat-incognito-copy.spec.ts` | New browser gate: no notice may rise over the page, and nothing on the chat surface may explain incognito. |

## The defect

### 1. The notice over the page

`setConversationMemoryEnabled` raised a success toast after every toggle
(`web/src/lib/app-state.svelte.ts:2381`). Measured in a real Chromium against the live
instance, on a chat with incognito turned on:

| Width | The notice | Measured |
|---|---|---|
| 1440 | the toast region at the top of the page | the region sits at `y = 72`, the notice is **83 pixels** tall and **three lines** |
| 390 | the same toast, fixed to the bottom of the window | it sits over the composer's row: measured at `y = 747` in an 844-pixel viewport, 366 by 83 pixels |

The copy was: *"Incognito is on. Future responses will not use or create memory; this chat stays
saved and searchable."*

The owner reads the toggle. Its pressed state is already visible — the accent tint at 14% and
`aria-pressed="true"` — so the notice explained a state the owner had just set, in the one
place on the screen where the notice cost vertical space.

### 2. The Details panel's paragraph

`ContextPanel.svelte` closed with a paragraph of its own: *"Incognito is on: nothing is
retrieved from memory and nothing new is saved. Tools, attachments, deep research, search, and
export keep working."* The panel's `Memory` row already read `Off (incognito)`
(`web/src/lib/components/chat/ContextPanel.svelte:460`), so the paragraph was the same
sentence twice.

### 3. The toggle's tooltip

The tooltip read *"Turn on incognito: memory is off for this chat; tools, attachments, and deep
research keep working."* It now reads `Turn on incognito` or `Turn off incognito`
(`web/src/lib/components/chat/ChatWorkspace.svelte:209`).

## Why the original tests missed it

No gate looked for prose on the chat surface. The memory gate (`web/e2e/memory.spec.ts`) checks
that incognito turns memory off and that the chat stays in the history, the project row and the
search; it never looks at what the toggle says, and the notice it raises is transient, so a
bounding box or an accessibility scan sees nothing.

The same applies to the panel's paragraph and the tooltip: the state was already carried by
`aria-pressed` and by the `Memory: Off (incognito)` row, so the prose was redundant rather than
wrong.

The new gate has to watch for the notice rather than ask once. A toast lands a moment after the
click, so `expect(page.locator('.toast')).toHaveCount(0)` reads the page before the toast
exists and passes. The gate installs a `MutationObserver` over the body before the click and
asserts that no toast appeared in the two and a half seconds that follow
(`web/e2e/chat-incognito-copy.spec.ts:29`).

## Requirements and evidence

| Requirement | Evidence | Status |
|---|---|---|
| Turning incognito on raises no notice over the page | The gate watches the body with a `MutationObserver` and asserts that no toast appeared, at 1440 and 390 pixels (`web/e2e/chat-incognito-copy.spec.ts:50`). | Implemented |
| A chat that is already incognito opens without a notice | The gate opens a chat patched to `memory_enabled: false` and asserts the same (`:84`). | Implemented |
| The chat surface carries no explanation of incognito | The gate matches the whole workspace's text against the removed sentences and the tooltip's old wording (`:19`). | Implemented |
| The toggle still shows that incognito is on | The gate asserts `aria-pressed="true"` and that the toggle's background colour changed (`:71`). | Implemented |
| The Details panel states the memory mode without explaining it | The gate asserts `Off (incognito)` and that the panel carries none of the removed prose (`:103`). | Implemented |
| The Settings page keeps the documentation | The one line under Settings → Memory is unchanged; it is the place where the behaviour is documented. | Unchanged |
| The new gate fails without the correction | With the three source files reverted and the bundle rebuilt, **2 of the 3 cases fail** — the notice case and the Details-panel case; the case that opens an already-incognito chat passes either way — `target/e2e-m026-nofix.log`. | Proven |
| The web unit gates pass | `npm run check` reports 0 errors and 0 warnings; `npm run test` reports 131 files and 1205 tests passed; `npm run build` exits 0. | Passed |
| The browser suites pass | The M026 gate with the M027 gate and the three corrected Space gates: **16 tests, 16 passed** (38.0s). The broad set — the M026 and M027 gates, the Space suites, settings, tasks, sidebar, milestones, foundation, scheduled, library and memory: **94 passed** (4.7m), 0 failed. | Passed |

## Exact commands and results

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH

# The web unit gates.
npm run check
npm run test
npm run build

# The M026 gate, with the correction and without it.
EGGUI_E2E_PORT=4720 EGGUI_MOCK_PROVIDER_PORT=4721 EGGUI_WIDGET_PORT=4722 \
EGGUI_FIXTURE_PLUGIN_PORT=4723 EGGUI_E2E_DATA_DIR=target/e2e-data-m027b \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-m027b \
npx playwright test chat-incognito-copy.spec.ts space-phone-pages.spec.ts mobile-styling.spec.ts \
  space-phone-order.spec.ts space-reading-order.spec.ts space-m001.spec.ts --reporter=list

# The copy as it was, measured on the live instance.
node target/probe-incognito-final.mjs
```

| Command | Result | Log |
|---|---|---|
| `npm run check` | 0 errors, 0 warnings, exit 0 | — |
| `npm run test` | 131 files, **1205 passed**, exit 0 | — |
| `npm run build` | exit 0 | — |
| The M026 and M027 gates with the three corrected Space gates | **16 passed** (38.0s), exit 0 | — |
| The M026 gate, **without** the correction | **2 failed**, 1 passed, exit 1 | `target/e2e-m026-nofix.log` |
| The broad browser set | **94 passed** (4.7m), 0 failed | `target/e2e-m027-broad.log` |

## Browser visual evidence

| Frame | What it shows |
|---|---|
| `plans/closure/chat/026/screenshots/incognito-1440.png` | A desktop chat with incognito on: no notice over the conversation, and the toggle carrying the pressed state. |
| `plans/closure/chat/026/screenshots/incognito-390.png` | The same chat at 390 pixels: the notice that used to sit over the composer is gone. |

## Migration impact

None. The correction is copy only: no schema, no migration, no API, no event and no export
change. The behaviour of incognito itself is untouched — the toggle still turns memory off for
the chat, and the chat still stays in the history and in the search.

## Known risks

- **The Settings page still explains incognito.** That is deliberate: it is the place where the
  behaviour is documented. The chat surface no longer repeats it.
- **The guard toast stays.** A conversation that is still generating cannot change its memory
  mode, and that refusal is an error the owner needs to see, not an explanation of incognito.
- **The claims are Chromium measurements.** Every number here comes from a real Chromium at a
  stated viewport. No Safari or WebKit run was made, and the in-app browser was not connected
  in this session.

## Recommendation

**closed**. The three copies of the explanation were measured before they were removed, removed
at their only source, and covered by a browser gate that fails without the correction. The web
unit gates pass and the broad browser set is green.
