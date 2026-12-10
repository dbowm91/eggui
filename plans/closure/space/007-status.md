# Space M007 - The agent beside the page: closure

Status: **closed** (2026-12-10). Recommendation: **closed**.

- Plan: [Space M007 - The agent beside the page](../../implementation/space/007-agent-beside-the-page.md)
- ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (pages and the page chat), [ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md) (the merged page wire the pane's model discovers)
- Repository baseline: `4576bf7` on `feat/reconcile-agent-web-memory-20261122`; schema 71, portable format 13. Implementation commit: `2f2cf08`.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

The page chat became a pane beside the page. The owner never leaves the page to ask for a change: the route stays `#/space/pages/<id>`, the pane owns the app-state conversation selection and gives it back on close, the composer keeps its own text and sends through one shared path, and every agent write ends in a receipt that names the author, the revision and a capped line diff and offers an undo. While the page is open, a four-second head poll picks up a concurrent write: a clean draft reloads with a one-line notice, a dirty draft takes a provable append-only merge and keeps the caret, and anything else keeps the existing conflict notice with the draft untouched. The server half is one catalog change: a `page_chat` availability fact and `page_propose_revision` on `CHAT` for a page-scoped conversation, with the refresh path unchanged. M007 adds no column, no table, no migration and no new route.

## What changed

| Area | Change |
|---|---|
| Selection ownership | `app-state.svelte.ts` holds a `conversationLease`: `leaseConversation` selects the page chat while the chat draft is held aside, `releaseConversationLease` gives the selection back, and `clearConversation` refuses to take a leased selection away. |
| One send path | `sendText(text)` is extracted from `sendMessage`; the chat composer reads the draft and calls it, and the pane calls it with its own text. The pane never reads, writes or clears the chat draft. |
| The pane | `PageAgentPane.svelte` opens or creates the page chat, writes the change rule into the chat's instructions once, keeps its own draft, and releases the lease when it closes. `PageComposer.svelte` is the compact composer with the shared model picker. |
| The receipt | `page-receipt.ts` builds the receipt from the head before the run and the head after it, with the same `pageLineDiff` the proposal inbox uses, and the pane renders the author, the revision, the diff and an undo through `POST /api/v1/pages/{id}/revisions/{n}/restore`. |
| Live refresh | `space-state.svelte.ts` polls the page head every four seconds and on `visibilitychange`, and settles three outcomes: reload, prefix-only merge, or the existing conflict shape. `page-merge.ts` is the pure merge rule with its own unit tests. |
| Ask for change | `PageSectionMenu.svelte` gains an "Ask for change" item that names the section; `SpacePage.svelte` opens the pane with a prefilled instruction, and `catalog.rs` gains the `page_chat` fact so `page_propose_revision` resolves on `CHAT` for a page-scoped conversation. |
| The server | `main.rs` resolves the page id from the page-scoped conversation when there is no scheduled run, keeps auto-apply on the refresh path only, and holds a chat proposal pending even when the page has auto-apply on. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | From a page, the owner asks for a change and never leaves the page; the route stays `#/space/pages/<id>`. | `PageAgentPane.svelte` never navigates; the browser test `Space M007 keeps the page on screen, shows the receipt, and undoes the agent write` asserts `page.url()` still holds `#/space/pages/<id>` after the run, and the proposal test asserts the same after an "Ask for change" request. | pass |
| 2 | Every agent write made while the pane is open ends in a receipt naming the author, the revision and a bounded line diff, with a working Undo. | `page-receipt.ts` builds the receipt from the head before and after the run with the shared `pageLineDiff`; `page-agent-pane.test.ts` covers the receipt, the diff and the undo. The browser test asserts "wrote revision 2, from revision 1", the appended line in the diff, and that Undo puts the stored body back without the appended lines. The no-change case is covered by "The agent answered without changing the page" in the browser and in the component test. | pass |
| 3 | A clean page picks up an agent write within one poll interval and says who wrote it. | `space-state.svelte.ts` `pollHead` reloads a clean draft and sets the notice; the browser test asserts the editor holds the appended text and that `.space-head-notice` says "wrote revision 2" within the poll interval. | pass |
| 4 | A dirty page receives an append-only agent write as an appended draft with a notice, and every other shape keeps the conflict notice and the untouched draft. | `page-merge.ts` merges only a provable prefix append and refuses everything else; its five unit tests cover the refusal cases. The browser tests `Space M007 merges an append-only agent write into a dirty draft` (the notice says "appended to your draft", the draft keeps the owner's line and the caret stays at its offset) and `Space M007 keeps the dirty draft and the conflict notice when the write is not an append` (the conflict notice appears and the draft keeps the owner's line without the agent's). | pass |
| 5 | Closing the pane restores the conversation that was selected before, and an ordinary chat opened afterwards is not left in a cleared state. | `app-state.svelte.ts` leases the selection and releases it on close, and `clearConversation` refuses to clear a leased selection. `page-agent-pane.test.ts` covers the release, the held chat draft and the guard. The browser test selects an ordinary chat, opens the pane, closes it and asserts the sidebar row is current again. | pass |
| 6 | A page-scoped chat can propose a revision that appears in the page's proposal inbox and applies through the existing flow; if the model writes instead, the receipt and Undo are present and the run is recorded as a direct write. | `catalog.rs` adds the `page_chat` fact and widens `page_propose_revision` to `CHAT`; the server tests `a_page_chat_proposal_stays_pending_when_auto_apply_is_enabled`, `an_ordinary_chat_cannot_propose_a_page_revision` and `a_refresh_proposal_still_auto_applies_when_enabled` cover both paths. The browser test `Space M007 asks for a change on a section and lands the proposal in the inbox` prefills the composer from the section handle, asserts the proposal in the inbox with its diff against the base revision, and applies it through the existing Apply action. The direct-write path is the receipt and Undo in item 2. | pass |
| 7 | The pane, receipt and composer pass the accessibility scan at 1440, 900 and 390, and the phone sheet restores focus to its trigger. | The browser test `Space M007 passes the accessibility scan at three widths` runs an axe scan over `.space-page` with the pane open at 1440, 900 and 390 with no violation, and `Space M007 opens the pane as a phone sheet and gives the focus back` asserts the sheet covers the viewport and that the focus returns to the Pages-bar control. | pass |

## Browser evidence

The Chromium command on 2026-12-10, from `web` with Node 22 on PATH:

    npx playwright test space-agent-pane.spec.ts --reporter=list

Six cases passed in 32.0 seconds against the fixture provider (`web/e2e/mock-provider.mjs`, model `page-agent-model`) and a server built with `--features test-fixtures`:

| Test | Result |
|---|---|
| Space M007 keeps the page on screen, shows the receipt, and undoes the agent write | passed |
| Space M007 merges an append-only agent write into a dirty draft | passed |
| Space M007 keeps the dirty draft and the conflict notice when the write is not an append | passed |
| Space M007 asks for a change on a section and lands the proposal in the inbox | passed |
| Space M007 opens the pane as a phone sheet and gives the focus back | passed |
| Space M007 passes the accessibility scan at three widths | passed |

Screenshots in `plans/closure/space/007/screenshots/`:
- `space-m007-pane-receipt-1440.png` — the pane, the receipt with the diff and the undo, and the head notice
- `space-m007-merged-draft-1440.png` — a dirty draft with the agent's append merged in and the caret kept
- `space-m007-conflict-1440.png` — the conflict notice with the draft untouched
- `space-m007-proposal-inbox-1440.png` — the prefilled change request, the "answered without changing the page" receipt and the proposal in the inbox
- `space-m007-phone-sheet-390.png` — the phone sheet from the Pages bar
- `space-m007-accessibility-1440.png` and `space-m007-accessibility-390.png` — the scanned widths

Only Chromium was run. Firefox and WebKit were NOT run.

## Commands and results

Gates on 2026-12-10:

| Command | Result |
|---|---|
| `cd web && npm run check` | 0 errors and 0 warnings |
| `cd web && npm run test` | 141 files; 1308 tests passed |
| `cd web && npm run build` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy -p eggui-server --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-server page -- --test-threads=1` | 47 passed; 0 failed; 1 ignored |
| `cargo build -p eggui-server --features test-fixtures` | exit 0 |
| `cd web && npx playwright test space-agent-pane.spec.ts --reporter=list` | 6 passed (32.0 s) |
| `cd web && npx playwright test space-phone-list.spec.ts --reporter=list` | 7 passed (17.3 s) |
| `cargo test -p eggui-server` | 1299 passed; 3 failed; 10 ignored (508 s). The three failures are the load-sensitive set the M011 closure record names: `memory_eval::long_horizon::long_horizon_standard` (375 s against its 120 s limit), `deep_research::tests::a_read_timeout_keeps_the_timeout_wording` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Each asserts on wall-clock time or a 5-second wait that fires under the load of a 1,300-test suite; all three pass in isolation (40.28 s, 1.48 s, 1.01 s). |
| `cargo test -p eggui-store` | 418 passed; 1 failed (236 s). The failure is `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`, the host-noise p95 guard the Hosting H004 closure record already records as failing at its own baseline; it passes in isolation (6.49 s). |

The full server and store suites were run for M007 on 2026-12-10. The server's three failures and the store's one are the load-sensitive set the M011 closure record already names; each passes in isolation, so the tree carries no M007 failure.

## Deviations and interpretations

- The catalog shape was the implementer's call, as the plan says. A new `Requirement::PageProposalScope` ORs the refresh fact with the new `page_chat` fact instead of an OR inside the old requirement, so the refresh path reads unchanged.
- A chat proposal stays pending even when the page has auto-apply on: the store's proposal API honours the page-level setting for every caller, so the handler suppresses the setting under the storage guard and restores it afterwards. Auto-apply itself stays on the refresh path only.
- The change rule is written into the page chat's instructions once and is also shown in the pane, so a model that writes instead of proposing costs the owner nothing: the sentence they can read is the sentence the model read.
- The pending-proposal notice in the editor no longer says "refresh proposal", because a page chat can now leave a proposal in the same inbox. The singular and plural forms were corrected with it.
- The page chat the pane opens is listed in the details column: the pane reloads the page's chats after it opens one.
- The "Open page chat" link and the details column's "Ask about this page" keep their old behaviour and still navigate to the full chat. The pane is the new way to stay on the page.

## Known risks and limits

- Model compliance on proposals is not guaranteed. The receipt and the undo are the fallback, and a direct write is recorded as a direct write; the gate proves the proposal path with a fixture that follows the rule.
- The poll cadence is four seconds, so a write is visible on a clean page within about four seconds. A second tab merges the same way, and the next save is still guarded by the revision check.
- The merge rule is deliberately narrow: only a body that provably extends the base the draft was built from is merged. Anything else keeps the conflict notice, and the owner reloads by hand.
- The caret and the scroll of the editor are kept across a change that did not come from the owner's typing. The place is remembered as the owner works, so a merge under the cursor does not move it.
- The `page_chat` fact and the widened proposal tool are bounded to a page-scoped owner conversation. An ordinary chat still cannot propose a revision, and the refresh path is unchanged.
- The browser evidence is Chromium only; Firefox and WebKit were not run.