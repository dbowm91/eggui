# Chat M026 — An incognito chat must not carry a disclaimer

Status: **implemented and closed** (2026-12-09,
[closure record](../../closure/chat/026-status.md)). Corrective plan, raised by the owner on
2026-12-09. The implementation is committed on `feat/reconcile-agent-web-memory-20261122`
at `3b68ff6`.
No schema, no API, no event, no export change.

Owner instruction (2026-12-09): *'remove the disclaimer at the top of the page for incognito
chat. it's over-verbose and we need to avoid that, users know what incognito means and doesn't
need explaining, wastes precious vertical space.'*

Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: the chat surface's copy and the vertical space it spends.

## 1. Objective

Turning incognito on raised a notice at the top of the page that explained what incognito
does, in three lines, over the conversation. The same explanation appeared twice more: as a
paragraph in the Details panel, and in the toggle's tooltip.

The correction drops the notice and the explanation. The toggle's own pressed state says it
all: incognito is on. Nothing else on the chat surface repeats it.

## 2. Where the copy was

Measured in a real Chromium against the live instance, on a chat with incognito turned on:

| Place | Copy | Measured |
|---|---|---|
| The notice over the page | "Incognito is on. Future responses will not use or create memory; this chat stays saved and searchable." | the toast region sits at `y = 72`, the notice **83 pixels** tall and three lines, over the top right of the conversation |
| The Details panel | "Incognito is on: nothing is retrieved from memory and nothing new is saved. Tools, attachments, deep research, search, and export keep working." | the panel's last paragraph |
| The toggle's tooltip | "Turn on incognito: memory is off for this chat; tools, attachments, and deep research keep working." | on hover |

On a phone the same notice is fixed to the bottom of the window, over the composer, where it
covers the send button's row instead of the conversation.

## 3. Why the original tests missed it

No gate looked for prose on the chat surface. The memory gate
(`web/e2e/memory.spec.ts`) checks that incognito turns memory off and that the chat stays
in the history, the project row and the search; it never looks at what the toggle says, and
the notice it raises is transient, so a bounding box or an accessibility scan sees nothing.

The same applies to the panel's paragraph and the tooltip: the state was already carried by
`aria-pressed` and by the `Memory: Off (incognito)` row, so the prose was redundant rather
than wrong.

## 4. The correction

Three changes, all copy:

1. `web/src/lib/app-state.svelte.ts` — the success toast after the toggle is gone. The
   guard toast for a conversation that is still generating stays: that one is an error, not
   an explanation.
2. `web/src/lib/components/chat/ContextPanel.svelte` — the incognito paragraph is gone.
   The panel's `Memory` row still reads `Off (incognito)`.
3. `web/src/lib/components/chat/ChatWorkspace.svelte` — the tooltip reads `Turn on
   incognito` or `Turn off incognito`.

The Settings page keeps its one line about what incognito chats do. That is the place where
the behaviour is documented, not the chat surface.

## 5. Files

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/app-state.svelte.ts` | The incognito toggle raises no notice. |
| 2 | `web/src/lib/components/chat/ChatWorkspace.svelte` | The tooltip names the action and nothing more. |
| 3 | `web/src/lib/components/chat/ContextPanel.svelte` | The incognito paragraph is gone; the `Memory` row stays. |
| 4 | `web/e2e/chat-incognito-copy.spec.ts` | New browser gate: no notice may rise over the page, and nothing on the chat surface may explain incognito. |

## 6. Work packages

1. Drop the notice after the toggle. Independently verifiable: no `.toast` appears within
   the window that follows the click, at 1440 and 390 pixels.
2. Drop the panel's paragraph and shorten the tooltip. Independently verifiable: the panel
   says `Off (incognito)` and no more.
3. Add the browser gate. Independently verifiable: it fails with the correction reverted.
4. Re-run the affected gates: `npm run check`, `npm run test`, `npm run build`, the memory
   suite and the chat suites.

## 7. Layout semantics

- The chat surface spends no vertical space on incognito copy: the notice is gone at every
  width.
- The toggle keeps its pressed state, its accent tint and `aria-pressed`, so the state is
  still legible and still announced.
- The Details panel keeps the `Memory` row.

## 8. Migration and compatibility

The correction is copy only. No schema, no migration, no API, no event and no export change.
The behaviour of incognito itself is untouched.

## 9. Tests

Focused: `web/e2e/chat-incognito-copy.spec.ts` — no notice over the page at 1440 and 390
pixels, no notice when a chat that is already incognito opens, and a Details panel that
states the memory mode without explaining it.

Broad: `npm run check`, `npm run test`, `npm run build`, and `web/e2e/memory.spec.ts`,
`web/e2e/foundation.spec.ts` and the chat suites.

## 10. Acceptance criteria

1. Turning incognito on raises no notice over the page, at any width.
2. A chat that is already incognito opens without a notice.
3. The chat surface contains no explanation of incognito.
4. The toggle shows that incognito is on, and says so to assistive technology.
5. The Details panel states the memory mode without explaining it.
6. The new browser gate fails without the correction.
7. `npm run check`, `npm run test` and `npm run build` pass, and the memory and chat suites
   pass.
