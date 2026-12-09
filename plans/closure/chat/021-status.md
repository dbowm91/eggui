# Chat M021 — The owner's first message must reach the conversation the route names: closure status

Status: **closed**. The owner sent a message before the app had applied the `#/chat/<id>` route and
the composer made a conversation for itself, so the message never reached the conversation the route
named. The router now publishes a route synchronously and a send follows the route, so the first
message always reaches the conversation the route names. The unit gate and the browser gate pass,
the browser gate fails without the change, and it fails at the pre-hosting baseline `aa21f0f`, where
the defect reproduces. The thirty browser specs that carried the defect now pass with no harness
wait added.

Owner instruction (2026-12-08): the questionnaire's second answer — file and fix Chat M021 as the
corrective work for the defect the H004, H005 and Bots M030 closure records name. The first answer,
keeping H005's forwarded-proxy trust loopback-only, is recorded in H005's closure record, the hosting
roadmap and the H005 plan.

Plan: [the M021 plan](../../implementation/chat/021-route-bound-first-message.md).

Implementation commits: `87e7eb9` (`fix(chat): send the owner's first message to the conversation the
route names (M021)`) and `5938d84` (`fix(chat): drop the boot-time route binding from the M021 fix
(M021)`), on branch `feat/reconcile-agent-web-memory-20261122` (base `e86c3c5`). The second commit
removes the boot-time binding described below, so the fix that ships is the two edits in the table.
The branch has no upstream, so nothing was pushed.

## What changed

Two edits, both in the web app. The server, the store, the schema, the API, the events and the
export format are untouched.

| # | File | Change |
|---|---|---|
| 1 | `web/src/lib/router.svelte.ts` | `navigate()` calls `this.sync()` right after it sets the hash, so `router.route` names the route the caller asked for the moment `navigate()` returns. The `hashchange` event still fires and `sync()` is idempotent, so a reader that waits sees the same route. |
| 2 | `web/src/lib/app-state.svelte.ts` | `sendMessage()` consults the route when no conversation is selected. A routed conversation is bound and the message goes to it; a route that names none takes the existing create-a-conversation path unchanged. A folder draft is an explicit "new chat" and always creates a conversation. |

Edit 1 is load-bearing, not cosmetic. `newConversation()` clears the conversation and then navigates
to `/chat`; without the synchronous publish the router would still name the outgoing conversation, and
the routed branch in edit 2 would have sent the new chat's first message into the conversation the
owner had just left.

The boot order is unchanged. `start()` is as it was: the session resolves, the shell renders, the
workspace loads, and the route effect in `web/src/App.svelte` applies the route when `booting`
clears. The window in which the composer is live and the route has not been applied yet is closed by
edit 2: a send that arrives in that window binds the conversation the route names.

### The boot-time binding that was removed

The first implementation of this milestone also bound the conversation during the boot, before the
workspace had loaded (`applyInitialRoute()`, called from `start()`). **That was removed**, because
it regressed three specs that pass without it:

- `web/e2e/hosting-h004.spec.ts:118` — the two-account H004 gate.
- `web/e2e/plugins.spec.ts:94` — the fixture plugin widget.
- `web/e2e/ui-milestones.spec.ts:211` — the M005 widget surface gate.

The mechanism is the order of the boot. Binding a conversation before the workspace has loaded renders
the conversation's widgets against an empty plugin catalogue: `PluginWidget.setup()` reads
`app.findPlugin()` **after an `await`**, so the fallback it latches — "This widget belongs to a plugin
that is not configured" — is never re-evaluated when the catalogue arrives. The page snapshot taken at
that failure reads "Plugin Widget unavailable" beside the widget's own text, which is the fingerprint
of a catalogue that had not been loaded yet.

That the boot binding was the cause is measured, not assumed: with both source files at the pre-fix
commit `e86c3c5` the three specs pass (`target/e2e-m021-nofix.log`); with the boot binding in place
they fail (`target/e2e-m021-focus.log`); with it removed they pass again
(`target/e2e-m021-corrected.log`, 21 passed, exit 0, with the M021 gate itself at 3 passed). The
removal is commit `5938d84`.

## The defect, and why the original tests missed it

`sendMessage()` read only `selectedConversationId`. An empty selection was read as "the owner wants a
new chat", which is true only when the route names no conversation. The route is applied by one effect
in `web/src/App.svelte`, gated on `app.booting`, and `booting` clears at the end of the workspace load,
which awaits every workspace load in one `Promise.all`. The composer became usable as soon as the
connections had loaded — one of those parallel loads — so a send in that window created a second
conversation and the message never reached the routed one.

The symptom was already known and was fixed in the harness, not in the product. Commit `bb163f4`
(*"fix(e2e): wait for the client to bind the conversation before the first message"*) records it
verbatim:

> "The client applies the route asynchronously, so a message sent straight after the navigation landed
> in a second conversation the client made for itself, and the test then queried a conversation that
> never received it."

> "The wait is a bound on the harness, not on the product: no product assertion was weakened."

That commit made eighteen specs wait for the chat header before they sent. The header appears once the
client has bound the conversation id, so the wait holds the send until the defect can no longer
happen. The specs that never had that helper — the bots, pets and M019 specs — kept failing: ten in
`web/e2e/bots.spec.ts`, three in `web/e2e/pets.spec.ts` and one in
`web/e2e/m018-context-bound.spec.ts`. That is 14 of the 15 aggregate browser-suite failures the H004,
H005 and Bots M030 closure records report.

The defect predates the hosting line. At the pre-hosting baseline `aa21f0f` the shell rendered
`<ChatWorkspace />` unconditionally and the route effect was gated only on `app.booting ||
!app.online`, so the same composer-usable-before-route-applied window existed. The Chat M021 browser
gate, run against that baseline's own tree and its own server build, fails there: the routed
conversation ends with no run and a second conversation the client made for itself sits beside it
(`target/e2e-prehost-browser.log`).

## Requirements-to-evidence matrix

| Requirement | Evidence | Result |
|---|---|---|
| A message sent before the route is applied lands in the conversation the route names, and no second conversation is created | The browser gate's first case holds the workspace load open so the route cannot be applied, sends with no wait for the chat header, and then requires the routed conversation to be the only conversation **and** to carry a completed run. Without the fix the poll reports `ids=[<routed> <second>] status=none`. | Implemented |
| The boot order is unchanged and the route stays the authority | `start()` is unchanged: the route effect applies the route once the workspace has loaded, and a send that arrives before that binds the conversation the route names. The browser gate sends while the workspace load is still held open, and the routed conversation still carries the completed run. | Implemented |
| `router.route` names the new route immediately after `navigate()` returns | `Router.navigate()` calls `this.sync()` after setting the hash. The unit gate's fourth case fails without the change with `conversationId: null`. | Implemented |
| A genuine new chat still creates the conversation on the first send | The browser gate's third case and the unit gate's second case. The third case passes at HEAD **and at the pre-hosting baseline**, so the behaviour is unchanged, not restored. | Preserved |
| A folder draft still creates a conversation | The unit gate's third case: a folder draft creates a conversation even when the route still names the conversation the owner came from. The web suite's `app-state.projects.test.ts` case "starts a project-home chat only when a model is ready" covers the same path. | Preserved |
| A send into a bot's conversation makes the bot adopt its model binding | The browser gate's second case requires the bot's `model_id` to be `bot-model` and no conversation of the client's own to exist. Without the fix the poll reports `ids=[<second>] model=none`. | Implemented |
| The gates fail without the fix | The unit gate reports `2 failed \| 2 passed (4)` with the change stashed — the two that fail are the routed send and the synchronous publish, and the two control cases still pass. The browser gate reports `2 failed \| 1 passed` with both source files at `e86c3c5` and `3 passed` with them (`target/e2e-m021-nofix.log`); the new-chat case passes either way, so the baseline's failure is the defect and not the gate. | Proven |
| The fourteen specs that carry the defect pass with no harness wait added | `npx playwright test bots.spec.ts pets.spec.ts m018-context-bound.spec.ts` → **30 passed (7.3m)**, exit 0. No `.chat-header` wait was added to any spec. | Passed |
| The aggregate suite's result is recorded | See the gate table. | Recorded |
| The three hosting and Bots closure records that name the defect are corrected | Their `bb163f4` attribution is replaced with the pre-hosting baseline `aa21f0f`, the store-suite measurements are separated per ref, and the aggregate numbers are restated from this run — the aggregate is green with this milestone. | Corrected |

## Gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=2` | 1288 passed, 0 failed, 10 ignored (511.50s, exit 0). Unchanged by this milestone: it changes no Rust, and the tree it ran against is the tree this branch still carries. |
| `cargo test -p eggui-store -- --test-threads=4` | **397 passed, 1 failed** — `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` (205.76s, exit 101, `target/store-rerun-quiet.log`). Unchanged by this milestone: it changes no Rust. The same guard also failed at the pre-hosting baseline `aa21f0f` (376 passed, 1 failed; `target/prehost-store.log`), so it is not this milestone's. |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 130 files, 1203 passed |
| `npm --prefix web run build` | pass (built in 6.41s, exit 0) |
| `npx vitest run src/lib/app-state.route.test.ts` | 4 passed. With the change stashed: **2 failed \| 2 passed (4)** — the routed send and the synchronous publish fail, the two control cases still pass. |
| `npx playwright test chat-m021.spec.ts` | **3 passed** (1.4s, 1.6s, 1.2s), exit 0 (`target/e2e-m021-corrected.log`). With both source files at the pre-fix commit `e86c3c5`: **2 failed \| 1 passed** (exit 1, `target/e2e-m021-nofix.log`) — the routed conversation got no run and the bot never adopted a model; the new-chat case passes either way. |
| the same browser gate at the pre-hosting baseline `aa21f0f` | **2 failed \| 1 passed** (2.1m), exit 1 (`target/e2e-prehost-browser.log`): `ids=[<routed> <second>] status=none` and `ids=[<second>] model=none`. The new-chat case passes there too, so the baseline's failure is the defect and not the harness. |
| `npx playwright test bots.spec.ts pets.spec.ts m018-context-bound.spec.ts` | **30 passed** (7.3m), exit 0 (`target/e2e-m021-specs.log`). No harness wait was added to any of them. |
| `npx playwright test --reporter=list` (aggregate) | **green** — 248 tests: 247 passed, 1 skipped, 0 failed (16.4m), exit 0 (`target/e2e-m021-final.log`). The skip is `web/e2e/live-eggsearch.spec.ts:29`, which needs a live Eggsearch the gate does not run. The exact command, with its ports and its fresh data and config directories, is recorded in the H005 closure record's Aggregate browser suite section. |

## Browser evidence

`web/e2e/chat-m021.spec.ts` writes three screenshots:

- `plans/closure/chat/021/screenshots/01-first-message-routed.png` — the routed conversation carries
  the owner's message and the assistant's reply, and **Recents holds one conversation**. The message
  is in the conversation the route named.
- `plans/closure/chat/021/screenshots/02-bot-first-message-routed.png` — the bot's own conversation
  carries the bot's onboarding message, the owner's message and the assistant's reply. The sidebar
  shows the bot row and "No conversations yet.", because the store hides bot and agent conversations
  from the conversation list; a message that had left the bot's conversation would have put a second
  one there.
- `plans/closure/chat/021/screenshots/03-new-chat-still-creates.png` — a genuine new chat still makes
  its own conversation on the first message.

A transient `EggUI could not connect to the provider.` toast overlaps the composer in all three
frames. The assistant's reply is present in each, so it does not affect what the gate asserts.

## Known limits and risks

- The eighteen `.chat-header` waits `bb163f4` added stay. They assert that the *view* caught up, which
  is a separate concern from the product writing to the wrong conversation, and removing them would
  destabilise eighteen specs for no coverage gain. Chat M021 adds a gate that sends with no wait
  instead.
- The routed branch trusts the route. If the route names a conversation the owner cannot open, the send
  fails against that conversation; it never silently falls back to creating a different one, because a
  second conversation is the defect this milestone removes.
- The route is applied by the route effect once the workspace has loaded, as it always was. A deep
  link therefore shows its conversation after the workspace load rather than before it, and the shell
  does not wait for the conversation: a send that arrives before the route is applied binds the
  conversation the route names instead of creating a second one. A conversation that cannot be loaded
  reports through the ordinary failure path — a toast — and the app is not stranded.
- The store suite's p95 guard is still red at HEAD (397 passed, 1 failed). It is a shared gate, not this
  milestone's, and it failed the same way at the pre-hosting baseline.
- No server, store, schema, API, event or export behaviour changed, so there is no migration impact and
  no compatibility surface for another client.

## Recommendation

**Closed.** Every requirement above is measured on the tree this milestone carries. The unit gate
and the browser gate pass, both fail without the change, the browser gate fails at the pre-hosting
baseline where the defect reproduces, the thirty specs that carried the defect pass with no harness
wait added, and the aggregate browser suite is green — **247 passed, 1 skipped, 0 failed** — which
it was not before this milestone (229 passed, 15 failed, 1 skipped). The one shared gate that is
still red, the store suite's load-sensitive p95 guard, is not this milestone's: the milestone
changes no Rust, and the same guard failed at the pre-hosting baseline `aa21f0f`.