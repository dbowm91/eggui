# Chat M021 — The owner's first message must reach the conversation the route names

Status: **implemented and closed** (2026-12-08,
[closure record](../../closure/chat/021-status.md)). Corrective plan. The implementation is
committed at `87e7eb9` and `5938d84` on `feat/reconcile-agent-web-memory-20261122` (base
`e86c3c5`). No schema, no API, no event, no export change.
Baseline: `aa21f0f` (2026-12-07), the commit immediately before Hosting H001 — the tree the
hosting line and every plan on this branch preserve.

Predecessors: [Chat M018](018-context-dial-browser-contract.md) (the browser-contract corrective
milestone whose suite exposed the aggregate failures) and Hosting
[H004](../hosting/004-provider-access-byo-global-and-quotas.md) /
[H005](../hosting/005-hosted-daemon-and-remote-access.md), whose closure records name the
defect this plan corrects as the sole cause of 14 of the 15 aggregate browser-suite failures.
Process: [planning process](../../003-planning-process.md) §2, §5.

Primary class: correctness of the first message in a conversation.

## 1. Objective

When the owner sends a message before the app has applied the `#/chat/<id>` route, the message
does not reach the conversation the route names. The composer creates a **second** conversation
for itself and sends the message there.

The consequence is not cosmetic. When the routed conversation is a bot's own conversation, the
bot never receives the message, so it never adopts the run's model binding
(`set_bot_model_binding`, `crates/eggui-server/src/main.rs:9344`), and every wake the bot
schedules is skipped with `no_model` — "This bot has no model binding yet. Send it a message
first." (`skip_due_bot_wakes_without_model`, `crates/eggui-store/src/lib.rs:7404`). The owner
types into their bot's chat, the reply comes from a stranger's new conversation, and the bot is
permanently mute.

This plan fixes the product so a first message can never leave the conversation the route names.

## 2. Readiness and dependencies

- Hard dependencies: none. The change is two edits in the web app and two tests.
- Soft: none. This plan does not touch the hosting line, the bot line, the store or the server.
- The owner authorised this plan on 2026-12-08 as the corrective work for the defect the H004,
  H005 and Bots M030 closure records name.

## 3. Inspected current-state evidence

Every line reference in this section is at branch baseline `e86c3c5`, before this plan's changes.

**The defect, in the code.** `sendMessage` opens with:

```ts
if (!this.selectedConversationId) {
  const draft = this.messageDraft;
  const created = await createConversation(this.draftFolderId ?? undefined, this.mcpConsent);
  …
```

(`web/src/lib/app-state.svelte.ts:3558`.) It reads **only** the selected conversation. The
route — which is what names the conversation the owner is looking at — is never consulted. An
empty selection is read as "the owner wants a new chat", which is only true when the route
names no conversation.

**The window in which that is reachable.** The route is applied by one effect, in
`web/src/App.svelte:66-70`:

```svelte
$effect(() => {
  const route = router.route;
  if (app.booting || !app.online || !app.session) return;
  untrack(() => void app.onRouteChange(route));
});
```

`app.booting` is cleared in the `finally` of `loadWorkspace`
(`web/src/lib/app-state.svelte.ts:1290`), and `loadWorkspace` awaits **every** workspace load
in one `Promise.all` (`:1277-1289`): connections, the conversation list, folders, plugins, bots,
the search status and the app settings. The composer, meanwhile, becomes usable as soon as
`loadConnections()` resolves — it is one of those parallel loads, so it resolves *before*
`booting` is cleared. The model picker is therefore populated while the route is still
unapplied, and a send in that window creates the second conversation.

**The route is not published synchronously.** `Router.navigate` sets `window.location.hash` and
waits for the `hashchange` event before it updates `this.route`
(`web/src/lib/router.svelte.ts:24-32`). Between the two, `router.route` still names the
**previous** route, so a caller that reads it straight after navigating sees the old route. That
is the second half of the same race: the app can be asked to leave a conversation it has not yet
left.

**The defect predates the hosting line.** At the pre-hosting baseline `aa21f0f` the shell
rendered `<ChatWorkspace />` unconditionally and the route effect was gated only on
`app.booting || !app.online`; `booting` was cleared at the end of the same workspace load. The
composer was usable while the route was unapplied, so the window existed before H001 changed the
gate to add `!app.session`. The hosting line did not create the defect.

**Why the original tests missed it.** The symptom was already known and was fixed in the
**harness**, not in the product. Commit `bb163f4` — *"fix(e2e): wait for the client to bind the
conversation before the first message"* — records it verbatim:

> "The client applies the route asynchronously, so a message sent straight after the navigation
> landed in a second conversation the client made for itself, and the test then queried a
> conversation that never received it."

> "The wait is a bound on the harness, not on the product: no product assertion was weakened."

That commit added a `.chat-header` wait to eighteen specs' `newChat` helper, so those specs
stopped failing. The product was not changed, so the defect survived, and the specs that never
had that helper — the bots, pets and M019 specs — still fail:

| File | Failing lines | Count |
|---|---|---|
| `web/e2e/bots.spec.ts` | 195, 269, 304, 349, 381, 425, 452, 565, 639, 733 | 10 |
| `web/e2e/pets.spec.ts` | 273, 363, 490 | 3 |
| `web/e2e/m018-context-bound.spec.ts` | 213 | 1 |

The bots spec's `bindModel` helper (`web/e2e/bots.spec.ts:100-106`) is exactly the shape
`bb163f4` fixed elsewhere: it navigates to the bot's conversation and sends immediately.

**The server-side half is unchanged.** The bot's model binding and the wake skip live in the
server and the store, and neither the run handler's binding adoption nor `bots/wakes.rs` differs
between `aa21f0f` and HEAD. The defect is entirely client-side.

## 4. Invariants and non-goals

Invariants:

- The conversation named by the route receives the owner's first message. No second
  conversation is created for the same send.
- A genuine new chat — the route `#/chat`, naming no conversation — still creates the
  conversation on first send, and its draft folder, pending attachments and stored draft behave
  exactly as before.
- The route stays the authority on which conversation the owner is looking at. Nothing in this
  plan lets a send choose a conversation the route does not name.
- The server, the store, the schema, the API, the events and the export format are untouched.
- The eighteen specs that `bb163f4` gave a `.chat-header` wait keep passing.

Non-goals:

- No change to the bot's model binding, the wake scheduler, the bot budgets or the server. The
  defect is in the client; the server behaves correctly when it is handed the right conversation.
- No change to the composer, its density, the token dial or the draft rules.
- No change to the router's URL grammar, the route table or the legacy Library redirect.
- No removal of the eighteen harness waits. Those waits assert that the *view* has caught up,
  which is a separate concern from the product writing to the wrong conversation, and removing
  them would destabilise eighteen specs for no gain in coverage.
- No change to the hosting line, the store's retrieval path, or the rate limits.

## 5. Expected changes

**5.1 The router publishes the route synchronously.** `Router.navigate` sets the hash and then
calls `this.sync()` immediately, instead of waiting for the `hashchange` event. The event still
fires and `sync()` is idempotent, so nothing changes for a reader that waits; a reader that
asks immediately now sees the route it asked for.

**5.2 The boot order does not change.** `start()` is untouched: the session resolves, the shell
renders, the workspace loads, and the route effect applies the route when `booting` clears. The
conversation the page was opened at is bound by that existing route effect, exactly as before
this plan. The window in which the composer is live and the route has not been applied yet is
closed by the send itself — see 5.3.

An earlier implementation of this plan also bound the conversation during the boot, before the
workspace had loaded. **That was removed.** Binding a conversation before the plugin catalogue
has loaded renders the conversation's widgets against an empty catalogue, and the widget host
latches "this widget belongs to a plugin that is not configured": `PluginWidget.setup()` reads
`app.findPlugin()` after an `await`, so the fallback is not re-evaluated when the catalogue
arrives. It also broke `hosting-h004.spec.ts`, `plugins.spec.ts` and `ui-milestones.spec.ts`,
which pass without it.

**5.3 The send binds the routed conversation.** `sendMessage` consults the route when no
conversation is selected. If the route names one, it is bound and the message goes to it. If the
route names none, the existing create-a-conversation path runs unchanged. Pending attachments
made before the first message follow the message into the routed conversation, exactly as they
follow a newly created one. This is what closes the boot window: a send that arrives before the
route effect has applied the route still lands in the conversation the route names.

## 6. Ordered work packages

**WP1 — This plan.**

**WP2 — The router publishes synchronously.** One call in `web/src/lib/router.svelte.ts`.

**WP3 — The route is applied by the route effect; `start()` is untouched.** An earlier
implementation bound the conversation during the boot, before the workspace had loaded; §5.2
records why that was removed.

**WP4 — The send binds the routed conversation.** The `sendMessage` branch in
`web/src/lib/app-state.svelte.ts`.

**WP5 — The unit gate.** `web/src/lib/app-state.route.test.ts` proves that a send with an
unapplied route lands in the routed conversation and creates nothing, and that a send with no
routed conversation still creates one.

**WP6 — The browser gate.** `web/e2e/chat-m021.spec.ts` opens a conversation, sends a message
with **no** wait for the route, and asserts the message is in that conversation and that no
second conversation was created.

**WP7 — The records.** This plan's closure record, the roadmap, the registry, and the three
closure records that name the defect.

## 7. Crash, cancel, error and concurrency semantics

- The routed send path runs inside `sendMessage`'s existing error handling. A conversation that
  cannot be loaded is reported through the app's ordinary failure path; the app then behaves as
  it does today for a stale hash, and the owner is not stranded.
- The routed send path awaits the conversation load before it starts the run. A load that fails
  surfaces as a run error against the routed conversation; it never silently falls back to
  creating a different conversation, because a second conversation is the defect this plan
  removes.
- `Router.navigate` remains idempotent: navigating to the current path still calls `sync()`
  once, and the later `hashchange` calls it again with the same result.
- The attachments moved into the routed conversation are persisted under that conversation's key
  and the draft key is cleared, so a reload does not resurrect them in the wrong place.

## 8. Migration and compatibility

None. No schema, no API, no event, no export, no stored setting. The change is client-side
behaviour: which conversation receives the first message.

## 9. Focused tests

- `web/src/lib/app-state.route.test.ts` — four cases: the send lands in the routed conversation
  and creates nothing; a send with no routed conversation still creates one; a folder draft
  still creates one; and the route is published as soon as `navigate` returns.

## 10. Broad tests and verification commands

```sh
cd web && npm run check
cd web && npm run test
cd web && npm run build
```

The browser gate, on a fresh port and a fresh configuration directory:

```sh
cd web && EGGUI_E2E_PORT=4600 EGGUI_MOCK_PROVIDER_PORT=4601 EGGUI_WIDGET_PORT=4602 \
EGGUI_FIXTURE_PLUGIN_PORT=4603 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m021 \
EGGUI_E2E_DATA_DIR=target/e2e-data-m021 npx playwright test chat-m021.spec.ts
```

The specs that carry the defect must pass with no harness wait added:

```sh
cd web && npx playwright test bots.spec.ts pets.spec.ts m018-context-bound.spec.ts
```

And the aggregate suite, which carries the record's claim:

```sh
cd web && EGGUI_E2E_PORT=4610 EGGUI_MOCK_PROVIDER_PORT=4611 EGGUI_WIDGET_PORT=4612 \
EGGUI_FIXTURE_PLUGIN_PORT=4613 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m021suite \
EGGUI_E2E_DATA_DIR=target/e2e-data-m021suite npx playwright test --reporter=list
```

## 11. Docs

No user-facing documentation change. The behaviour the owner sees is the behaviour the route
always promised.

## 12. Acceptance

1. A message sent before the route is applied lands in the conversation the route names, and no
   second conversation is created for that send.
2. The route stays the authority: a send that arrives before the route effect has applied the
   route still lands in the conversation the route names, and the boot order is unchanged.
3. `router.route` names the new route immediately after `navigate()` returns.
4. A genuine new chat (route `#/chat`) still creates the conversation on first send, and the
   draft folder, the stored draft and the pending attachments behave as before.
5. A send into a bot's conversation makes the bot adopt its model binding, so the bot's
   `model_connection_id` and `model_id` are set and its wakes are not skipped `no_model`.
6. The unit gate and the browser gate pass; the unit gate fails without the fix.
7. `npm run check`, `npm run test` and `npm run build` are green; the fourteen specs that
   carry the defect pass with no harness wait added; and the aggregate suite's result is
   recorded.
8. The closure record states the measured before and after numbers for every claim, and the
   three hosting and Bots closure records that name the defect are corrected.

## 13. Stop conditions

- If the boot order changes which model a conversation opens with, stop and report it. The
  boot order must stay model-neutral and unchanged.
- If the router's synchronous publish changes the legacy Library redirect or the history
  behaviour, stop and report it.
- If the routed send path can still create a second conversation, stop and report it.
- If the aggregate suite's failure set does not shrink by the fourteen the defect caused, stop
  and report it: the fix is not the one that was needed.
- If the browser gate passes vacuously — the message asserted in a conversation the harness
  created for it — stop and report it.

## 14. Closure evidence and handoff

The evidence is recorded in the [closure record](../../closure/chat/021-status.md).
