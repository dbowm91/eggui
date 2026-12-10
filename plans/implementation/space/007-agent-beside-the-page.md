# Space M007 - The agent beside the page

Status: **closed** (2026-12-10) - no schema, no migration, no export change, no new route and no new tool entry. Hard dependency held: [Space M005](005-page-sections-folds-and-reordering.md) is closed, so a change can be scoped to one section. The page chat became a pane beside the page: the owner never leaves the page to ask for a change, the pane owns the app-state conversation selection and gives it back on close, `sendText` gives the pane a composer of its own, every agent write ends in a receipt with the author, the revision, a capped line diff and an undo, a four-second head poll picks up a concurrent write, a dirty draft takes only a provable append-only merge, and Ask for change reaches `page_propose_revision` through the new `page_chat` availability fact. Evidence and deviations: [closure record](../../closure/space/007-status.md); the browser gate named in that record passed on 2026-12-10 (all six cases green on Chromium).

Repository baseline: `ade97d4`, schema 69, portable format 13. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) decisions 3, 4 and 6, [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), the parity review findings F3, F4 and F6 and increment 2.

Primary class: capability (agent interaction) plus one conflict-handling change in the client.

## 1. Objective

From a page, the owner opens an agent pane without leaving the page, asks for a section to be added or changed, and sees what the agent did as a receipt: the author, the revision, the line diff and an undo. While the page is open and clean, an agent write lands as a visible new revision rather than a surprise on the next save. When the page is open and dirty, an append-only agent write is merged into the draft with a notice, and anything else keeps the existing conflict banner.

## 2. Readiness and dependencies

HARD: Space M005 closed (section keys and the draft-driven preview). INTERFACE: the page chat as an ordinary page-scoped conversation (`conversations.page_id`, architecture/space.md "Agent tools and page chat"); `createPageChat` (`SpacePage.svelte:218-226`); `app.selectConversation` (`web/src/lib/app-state.svelte.ts:2561`) and `app.sendMessage` (`:3542`); `GET /api/v1/pages/{id}` and `PATCH` (`crates/eggui-server/src/main.rs:1717-1719`); revisions and restore (`main.rs:1747-1751`); `pageLineDiff` (`web/src/lib/space-api.ts:189`); `page_proposals` (`0066_page_sources.sql`) and `page_propose_revision` (`catalog.rs:780-797`). OPERATIONAL: a Chromium gate that drives a real page-chat run against the fixture provider.

## 3. Inspected current-state evidence

- Asking an agent about a page today leaves the page: `askAboutPage` creates the conversation and navigates to `#/chat/<id>` (`SpacePage.svelte:218-226`), and the chat then shows the page as a card (`ChatWorkspace.svelte`, `currentPageDetail`). The page and the conversation are never on screen together.
- The page chat is not a second engine: it is an ordinary conversation carrying `page_id`, hidden from Recents, with the page injected as a bounded untrusted block per run (`architecture/space.md`, Page context boundary). Selecting it in app state is therefore the same operation the chat route performs.
- App state owns exactly one current conversation. `selectConversation` aborts monitors, clears the run, the live text, the evidence and the widget state for the previous conversation (`app-state.svelte.ts:2561-2600`), and `sendMessage` reads `this.messageDraft` and `this.selectedConversationId` (`:3542-3560`). A page pane must therefore own the selection while it is open and restore it on leave, and it should not depend on `messageDraft` being the owner's chat draft.
- The page never refreshes itself. There is no stream and no poll in the Space state or the Space API client (`space-state.svelte.ts`, `space-api.ts`), so a concurrent write is discovered on mount or on save (finding F3).
- The conflict policy is correct but final: a stale save returns 409 with the current revision and hash, the draft is preserved, and the only actions are Reload and Copy draft (`PageEditor.svelte` conflict block; `space-state.svelte.ts:309-317`). An agent append onto an unchanged draft is safe to merge, and nothing does (finding F4).
- A line diff already exists client-side and is used by the proposal inbox (`space-api.ts:189`; `PageProposalInbox.svelte:56-75`), so a receipt can reuse it rather than build a second diff.
- Undo already exists at the store level: a revision can be restored by `POST /api/v1/pages/{id}/revisions/{revision}/restore` (`main.rs:1749-1751`), and the UI exposes it in the page details.
- Pre-write proposals exist only for refresh: `page_propose_revision` is `SCHEDULED` with `Requirement::PageRefresh` (`catalog.rs:780-797`, evaluated at `catalog.rs:210` as `facts.scheduled && facts.page_refresh`). A page chat cannot propose today; it can only write.

## 4. Invariants and non-goals

Invariants: the page remains the primary surface and the pane never navigates the route; a chat turn still runs through the ordinary run path with the ordinary budgets; the page block stays untrusted data in a user-role position and never enters a system prompt; no write is ever silent - every agent write produced while the owner watches ends in a receipt naming the author, revision and diff; a merge only happens when the new head provably extends the base the draft was built from, and it is announced; a 409 still preserves the draft; leaving the page restores the conversation that was selected before.

Non-goals: a second chat engine, a new run route, streaming token-by-token into the page, real-time co-editing, presence, comments, multi-agent panes, and automatic acceptance of a proposal. Pre-write proposals for chat edits are implemented only in the bounded form in WP E; if that form fails its gate, the receipt plus undo is the shipped review moment and the plan says so.

## 5. Expected changes

### 5.1 The pane

`PageAgentPane.svelte` sits in the Space page. At 1200 px and wider it is a fourth column of the content grid (the details column moves below or is collapsed); between 1000 and 1200 it shares the space with the editor; at 640 px and below it opens as a full-height sheet from the Pages bar, with the same focus rules as the page list sheet. It contains: a compact composer, the last N turns (the existing `MessageList`), the receipt strip, and a close button.

Opening the pane creates the page chat on first use and calls `app.selectConversation(pageChatId)`. Closing it restores the previously selected conversation id, or none. Route leave restores it too. The page's own `Open page chat` link keeps working and lands on the full chat.

### 5.2 A composer that does not steal the chat draft

Extract one `sendText(text: string)` from `sendMessage` (`app-state.svelte.ts:3542`) so a caller can send a string without going through `messageDraft`; `sendMessage` becomes a thin wrapper that reads the draft and calls it. `PageComposer.svelte` uses `sendText`, keeps its own draft string, disables while `app.isGenerating`, and offers the model picker in a compact form (or reports the selected model read-only if the picker cannot be compacted without a new component).

### 5.3 The receipt

After every run the pane settles, it reads the page head. If the revision moved, the strip shows: author kind and name (agent, or the bot when M009 lands), the new revision, a `pageLineDiff` against the head the run started from (capped at 2,000 changed lines, as the inbox does), and an **Undo** that restores the previous revision through the existing route. If the revision did not move, the strip says the agent answered without changing the page. The strip is per run and survives until the next run.

### 5.4 Live refresh and the merge

While the page is visible, poll `GET /api/v1/pages/{id}` every 4 seconds and on `visibilitychange` to visible. Three outcomes:

- Clean draft and a new head: reload the page and show a one-line notice naming the author and revision.
- Dirty draft and the new head's body starts with the base body the draft was built from (a pure append): append the remainder to the draft, keep the caret and the scroll position, and show the same notice with the words "appended to your draft". The merge is refused if the remainder is empty, if the base is not a prefix, or if the draft was already reloaded.
- Dirty draft and anything else: do not touch the draft; show the existing conflict notice with Reload and Copy draft.

The prefix rule is a pure function (`mergeAppendedDraft(base, head, draft)`) with its own unit tests, because it is the one place where a client change touches the owner's text.

### 5.5 Ask for change on a section

Each section's handle menu gains **Ask for change**. It focuses the composer with a prefilled instruction naming the section, and the page chat's instruction says that a change request should produce a proposal, not a write. To make that possible the proposal tool must be reachable from a page chip: add a `page_chat` availability fact (the run's conversation carries `page_id`) and let `page_propose_revision` resolve on `CHAT` for a page-scoped chat while keeping `SCHEDULED` and `Requirement::PageRefresh` for refresh. The exact catalog shape - a new requirement variant or an OR inside the refresh requirement - is the implementer's call, tested on both paths. The proposal then appears in the existing inbox and the existing Apply/Reject flow, with no new UI.

If the model writes directly instead of proposing, the receipt and Undo are the fallback and the run is recorded as a direct write; the plan records that limit rather than claiming proposal compliance.

### 5.6 The page header and the details column

The header's `Open page chat` link stays. The details column keeps revisions, chats and assets; the pane owns only the live conversation. On the phone, the Pages bar gains an Agent control beside Pages while a page is open.

## 6. Ordered work packages

**A - Selection ownership.** Open and close the pane, create the page chat on first use, restore the previous selection on close and route leave, and prove no chat state leaks (a page chat opened from a chat route does not leave the chat route's conversation cleared).

**B - `sendText` and the compact composer.** The refactor with the chat composer unchanged, the pane composer, the generating state and the model display.

**C - The receipt.** Read the head after a run, render author, revision and diff, wire Undo through the restore route, and cover the no-change case.

**D - Live refresh and the merge.** The poll, the visibility hook, the prefix merge with its tests, the two notices, and the dirty non-append path.

**E - Ask for change and the proposal path.** The prefilled instruction, the `page_chat` fact and the catalog change, the page chat's instruction line, and the inbox round trip.

**F - Phone layout, accessibility and evidence.** The sheet, focus restore, the accessibility scan, three-width frames, the docs and the roadmap.

## 7. Crash, cancel, error and concurrency semantics

A run that fails shows the existing run error in the pane and leaves the page untouched. A cancelled run settles the same way with a cancelled receipt. Closing the pane during a run keeps the run alive (the run is server-side) and the page still shows the new revision when the poll sees it. Two tabs: each tab polls, both may merge, and the revision check on the next save prevents a lost write. A poll that fails does not clear the page; it retries on the next tick and records nothing in the owner's view. Restoring a conversation on leave must not run when the app is unloading.

## 8. Migration and compatibility

No schema. The one server change is the catalog/availability widening for `page_propose_revision`; it adds a capability to `CHAT` runs that are page-scoped and changes nothing for any other run. The portable format stays 13. The chat route, the page card and the existing `Open page chat` link keep working.

## 9. Tests

Focused: unit tests for `mergeAppendedDraft` (prefix append, prefix plus unrelated change, empty remainder, identical bodies), the receipt's diff cap, and the selection restore. Component tests for the pane open/close and the composer's disabled state. Server tests for the new availability fact (a page chat resolves the proposal tool; an ordinary chat does not; a refresh run still does). Broad: the existing chat and Space suites. Browser gate: on a page, open the pane, ask for a section, see it added, see the receipt, undo it; have the fixture append from a second run while the page is dirty and see the merged draft and the notice; have it change the middle of the page while dirty and see the conflict notice; close the pane and confirm the previous conversation is back; repeat on the phone through the sheet.

## 10. Verification commands

```sh
cd web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm run check && npm run test && npm run build
cd .. && cargo build -p eggui-server --features test-fixtures
cargo test -p eggui-server page -- --test-threads=1
cd web && npx playwright test space-agent-pane.spec.ts space-phone-list.spec.ts --reporter=list
```

## 11. Docs

`architecture/space.md`: the page chat is reachable beside the page; the pane owns a conversation selection and restores it; a receipt is the review moment; the merge rule and its refusal cases; the proposal path for a page chat. The roadmap records the milestone.

## 12. Acceptance

1. From a page, the owner asks for a change and never leaves the page; the route stays `#/space/pages/<id>`.
2. Every agent write made while the pane is open ends in a receipt naming the author, the revision and a bounded line diff, with a working Undo.
3. A clean page picks up an agent write within one poll interval and says who wrote it.
4. A dirty page receives an append-only agent write as an appended draft with a notice, and every other shape keeps the conflict notice and the untouched draft.
5. Closing the pane restores the conversation that was selected before, and an ordinary chat opened afterwards is not left in a cleared state.
6. A page-scoped chat can propose a revision that appears in the page's proposal inbox and applies through the existing flow; if the model writes instead, the receipt and Undo are present and the run is recorded as a direct write.
7. The pane, receipt and composer pass the accessibility scan at 1440, 900 and 390, and the phone sheet restores focus to its trigger.

## 13. Stop conditions

Stop and report if a page-side chat cannot own the app-state selection without breaking the chat route or losing a running chat; if the merge cannot be proven safe by the prefix rule; if the proposal widening requires a second run surface or a new route (that would be its own decision); or if `ChartView`'s page identity collides with message snapshot identity in the same page.

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/007-status.md`: commits, a matrix over the seven items, commands, frames (pane open, receipt, merged draft, conflict notice, phone sheet), migration impact (none), known risks (model compliance on proposals; poll cadence), and a disposition. Handoff: Space M008's checklist events and Space M009's bot participation both reuse the receipt and the `page_chat` fact.
