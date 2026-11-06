# Chat Milestone 003 — Chat-first workspace

Status: closed. See `plans/closure/chat/003-status.md`.

Repository baseline: `e3a850ef809dff913ca542f5d8d28d90ee643550` on `main`, plus the uncommitted model-discovery URL described in Provider M002. This milestone restyles the shell. It does not revert that provider diff.

Source roadmap: `plans/subsystems/chat-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: polish

Companion plan: `plans/implementation/provider/002-opencode-go-chat-completions.md` (soft). The shell is acceptable against the existing mock provider. A live OpenCode Go conversation is that plan's operational evidence, not a gate for this one.

## 1. Objective

Open EggUI onto a working chat. The first screen is a conversation workspace: history, transcript, and composer. Provider setup is a secondary screen. The existing explicit Eggsearch control stays available inside that workspace and is absent when Eggsearch is not configured.

## 2. Readiness and dependencies

HARD: Chat M001 and Chat M002 are closed. Persistence M002, Attachments M001, and Integration M001 are closed. Their browser behavior is in `web/src/App.svelte` and `web/e2e/foundation.spec.ts`.

INTERFACE: conversation, run, branch, draft, attachment, and web-evidence HTTP APIs stay as they are. Provider M002's `models_url` field is already on the connection DTO in the worktree. If `send_opencode_session` lands first, the Connections form gains that checkbox. This milestone must not drop either field.

SOFT: Provider M002. Layout work may proceed against the mock. Do not block the shell on a Go API key.

No new hard dependency. No schema change.

## 3. Current implementation evidence

Inspected at the baseline above.

- `web/src/App.svelte` initializes `view` to `'connections'`. The default screen is the hero "Bring your model home" and the connection form. Chat is a header button.
- An empty chat renders "What would you like to explore?" inside `.chat-welcome`.
- `.chat-workspace` is a centered card: `height: min(820px, calc(100svh - 150px))`, `min-height: 560px`, 16px radius, not the page itself.
- The sidebar leads with archived toggle, history search, index rebuild, folder create, and JSON import/export before the conversation list.
- The composer already has connection and model selects, manual model id, attachments, drafts, Enter to send, Shift+Enter for a newline, and Stop.
- Web evidence is an explicit form, "Search web for this conversation", rendered only when `GET /api/v1/integrations/eggsearch` reports `enabled`. The user searches, fetches, and checks Include. Selected ids go out on the next run. The model is not offered tools. With Eggsearch unset, the form is hidden and chat still loads.
- `web/e2e/foundation.spec.ts` asserts the landing heading `/bring your model home/i` on `/` and on a client-side route, at desktop and at 390px. Those assertions describe the current landing page. This milestone replaces them. They are not a product invariant.
- `architecture/chat-flow.md` is stale. It still says drafts are not preserved across reload and that math is source text. The UI persists drafts and renders sanitized Markdown, code, and KaTeX. `architecture/supported-features.md` still says attachments are not implemented. The attachments milestone is closed and the composer uploads files. Correct those documents in this milestone. Do not treat the stale sentences as the target behavior.

## 4. Invariants that must not regress

Sent messages stay server-owned. Drafts still survive reload. Stop is still explicit and idempotent. Interrupted, failed, and cancelled runs are not labeled complete. Streaming still coalesces to animation frames. Enter sends and Shift+Enter inserts a newline. Sanitized Markdown, code copy, math, edit, regenerate, and branch selection still work. Attachment limits and the vision-model gate stay in place. Eggsearch stays optional: no search request on ordinary send, and a disabled integration does not block the composer. Provider keys are still entered only on the connections screen, only from localhost or HTTPS, and are still write-only. The 900 KiB context warning stays. Narrow viewports do not gain horizontal page overflow.

## 5. Scope

IN:

- Default view is chat for `/` and for unknown client routes.
- The workspace fills the viewport under the top bar.
- Empty state is operational: new chat, pick a connection and model, or open Connections if none exist.
- Sidebar order puts New chat and the conversation list first. Search, folders, pin/archive, and import/export remain reachable in a secondary disclosure.
- Connections keep the current form, including the optional model-discovery URL and, if Provider M002 has landed, the OpenCode session checkbox.
- The existing Eggsearch strip stays on the open conversation when the integration is enabled, and is omitted when it is not.
- Playwright coverage and screenshots updated to the new first screen.
- Doc corrections listed in section 3.

OUT:

- A model-invoked tool loop, generic MCP tools, or automatic web search during send. Integration M001's rule stands: Eggsearch runs only after an explicit search action, and included excerpts are untrusted context.
- Embedding the Eggsearch process in the EggUI binary.
- Open WebUI visual or feature parity. No clones of its assets, plugin list, multi-user shell, or knowledge bases.
- New conversation APIs, a new event version, or a change to run admission.
- Removing branches, attachments, local FTS, folders, or export. They move out of the first glance; they stay functional.
- Responses or Anthropic providers. That is Provider M002's non-goal and stays there.
- Accounts, remote bind, or a new design system.

## 6. Required production changes

`web/src/App.svelte` and `web/src/style.css` are the production surface. `web/e2e/foundation.spec.ts` must expect the chat workspace on first load.

Layout:

- Initial `view` is `'chat'`.
- The header keeps Chat and Connections. Chat is current on load. Brand and the local-server status stay.
- `.chat-workspace` becomes the page body: `flex: 1`, `min-height: 0`, height filling `100svh` minus the top bar and footer. Drop the centered max-height card as the primary frame.
- The transcript is the largest region. The composer stays pinned to the bottom of the chat column.
- Empty selection copy is short and functional. It offers New chat. If `connections.length === 0`, it points at Connections. It does not use a marketing headline.
- Below 820px, keep a single column: conversation list first, then the open transcript. The composer remains reachable without horizontal overflow at 390px.

Sidebar:

- First region: New chat and the conversation list, including the current pin marker and folder name.
- Second region, collapsed by default: local message search, rebuild index, folders, archive toggle, and JSON export/import. Opening it does not navigate away from the selected conversation.
- Rename, pin, archive, and branch picker stay on the open conversation, not in the landing hero.

Connections:

- The existing form moves unchanged in behavior. Required fields, write-only key, environment-variable alternative, test and discover, default, and favorite remain.
- Preserve the model-discovery URL input from the worktree.
- Preserve `send_opencode_session` if Provider M002 added it. If this milestone lands first, leave a clear slot rather than inventing the flag.

Eggsearch:

- When `eggsearch.enabled` is true, the current query, result cards, fetch, and Include controls render in the open conversation, above the transcript, and scroll inside a bounded region so they cannot push the composer off screen.
- When it is false or the status request fails, render nothing for search and do not surface a blocking error. Ordinary send is unchanged.
- Include still submits `evidence_ids` on the existing run API. This milestone does not add a tools array.

No Rust change is required for the shell. If a compile fails because the worktree's `models_url` DTO and the UI diverged, fix the UI to match the server DTO. Do not remove the server field.

## 7. Ordered work packages

### Work package A — chat is the first screen

Required changes: Switch the default view, replace the hero empty state, and make the workspace fill the viewport. Update the foundation browser test that currently requires "Bring your model home" on load. Connections remain one activation away.

Acceptance evidence: Loading `/` shows the chat workspace and does not show the connections hero. Activating Connections shows the form. Reloading returns to chat. Desktop and 390px screenshots show the transcript as the main region and no horizontal overflow.

### Work package B — sidebar and composer hierarchy

Required changes: Reorder the sidebar as specified. Keep search, folders, and portability working inside the disclosure, including the existing archive and import flows. Composer behavior is unchanged: model picks, manual id warning, attachments, draft persistence, Enter/Shift+Enter, Stop, and retry.

Acceptance evidence: Keyboard-only path creates a chat and sends to the mock provider without opening Connections, once a connection exists. With zero connections, the empty state sends the user to Connections and does not pretend a model is selected. A draft typed during a stream is still there after reload. Organization actions still rename, pin, archive, file, export, and import.

### Work package C — explicit web evidence in the workspace

Required changes: Place the existing Eggsearch controls in the chat column under the rules in section 6. Do not call search from send. Do not show the strip when the integration is disabled.

Acceptance evidence: With the integration reported enabled, a search still lists sources and Include still attaches them to the next run. With it disabled, the strip is absent and a normal mock chat completes. A fetched excerpt remains labeled untrusted. No new tool-call UI appears.

## 8. Failure, cancellation, restart and contention semantics

This milestone does not change run states. Browser disconnect still replays from the persisted cursor. Stop still cancels. Provider 401, 429, and malformed streams still render as failures rather than completed answers. Search failure still stays on the evidence strip and does not fail an unrelated model run. Two views share one in-memory selection; leaving Connections and returning to Chat shows the same conversation. A restart of the server still reloads history from SQLite.

## 9. Compatibility and migration

No database migration. No API version change. `localStorage` keys `eggui.defaultModel` and `eggui.favoriteModels` stay. On load, if the saved default refers to a connection that still exists, preselect that connection and model in the composer. If it does not, leave the picker empty and do not delete the stored value until the user chooses a new default.

Existing Playwright tests that assert the connections hero on first paint are updated in the same change. Do not leave them failing as known debt.

## 10. Required tests

Update `web/e2e/foundation.spec.ts` and any sibling spec that opens `/` and expects the connections hero.

Required browser flows, desktop and 390px:

- First paint is the chat workspace. No connections hero.
- Zero connections: empty state routes to the form. Adding a mock connection and returning to Chat allows a send.
- One mock connection: new chat, select model, send, see streamed text, stop a slow stream, reload mid-stream, and see the partial output without a duplicate user message.
- Draft survives reload.
- Enter sends. Shift+Enter does not.
- Sidebar disclosure still searches, and import/export still validates.
- Eggsearch enabled: the strip is visible and Include still affects the run body. Eggsearch disabled: the strip is absent and send works.
- User-supplied HTML in a message still does not inject an element. The existing sanitizer stays.
- No horizontal overflow at 390px. The composer is reachable.

Rust tests stay green. This milestone should not need new server tests unless a DTO field was dropped and a compile failure forced a fix.

## 11. Required verification commands

These are planned commands, not results.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

Playwright uses the existing mock provider. Do not point end-to-end tests at OpenCode Go.

## 12. Documentation updates

Rewrite `architecture/chat-flow.md` so it matches the shipped chat path and this shell: chat is the default surface, connections are secondary, drafts persist, Markdown and math render through the sanitizer, and web evidence is an explicit opt-in strip. Correct the attachments row in `architecture/supported-features.md`. Update `README.md` only where it still tells a new reader that the product opens on provider setup. Add closure screenshots under `plans/closure/chat/003/` when the milestone is verified. Do not claim Open WebUI parity in any of these files.

## 13. Acceptance criteria

A local owner opens EggUI and is in a chat workspace. They can start a conversation, pick a model, send, read a stream, and stop, without first sitting through a landing page. Connections are still complete enough to add an OpenAI-compatible endpoint, including a separate model-discovery URL. Eggsearch, when configured, is a visible explicit action on that conversation. When it is not configured, chat is unchanged. Desktop and mobile browser tests cover the flows in section 10.

## 14. Stop conditions

Stop if the restyle needs a new run state, a second history stored only in the browser, or a tools array on the provider request.

Stop if making the first screen look like a chat requires deleting branch, attachment, or export behavior instead of moving it.

Stop if the work starts embedding Eggsearch, calling it on every send, or executing model-written tool calls. That needs a new ADR. The integration roadmap currently forbids it.

Stop if provider secrets are copied into `localStorage`, the empty state, or screenshots.

Stop on scope that reproduces an Open WebUI surface beyond chat, connections, and the existing explicit search strip.

## 15. Closure evidence required

Implementation commits. Updated Playwright output. Desktop and 390px screenshots of the empty chat workspace, a streamed mock conversation, and the connections screen. A note that Eggsearch-disabled chat sends normally, and that enabled search is still explicit. Confirmation that `architecture/chat-flow.md` no longer describes the pre-M002 renderer. Recommendation `closed` when those browser flows pass. A missing live Go smoke does not block this milestone; it blocks full closure of Provider M002 only.

## 16. Handoff notes

Preferred order: finish Provider M002's catalog fields first, then restyle, so the connections form moves once. The reverse is allowed if the form fields are preserved.

This milestone is the user-visible half of the localhost chat goal. Provider M002 is the OpenCode Go half. Together they are the next executable slice. They do not authorize a built-in tool loop. After both close, a later plan may propose model-called `web_search` and `web_fetch` through Eggsearch only, with a superseding ADR, user-visible tool activity, and no generic MCP executor.
