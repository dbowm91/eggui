# Chat M018 — The context dial's browser contract: assert the dial where the context exists

Status: **implemented and closed** (2026-12-02, [closure record](../../closure/chat/018-status.md)).
Chat M017's closure record is amended by this milestone. The spec change is committed
with this milestone, on the owner's instruction; the commit hash is cited by the
follow-up citation commit.

The owner's instruction on 2026-12-02: *"Run the full browser suite and resolve the
failing foundation.spec.ts context-dial assertion."*

Primary class: corrective. The failure is in a test, not in the product — but the
reason it survived is a real defect in the suite's own coverage, and that is what
this plan closes.

Source roadmap: [chat-roadmap](../../subsystems/chat-roadmap.md).
Repository baseline: branch `feat/reconcile-agent-web-memory-20261122`, base `31a4501`,
schema 61, no upstream.
Predecessor: [Chat M017](../../implementation/chat/017-chat-workspace-density-and-token-dial.md)
and its [closure record](../../closure/chat/017-status.md), which recorded this
failure as a known limit.
Applicable ADR: [ADR-0003](../../adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md)
(the accessible-name rule the dial has to satisfy).
Process: [planning process](../../003-planning-process.md) §2, §5.

## 1. Objective

Chat M017 converted the context dial from KiB to tokens, and its closure record named
one failure it did not fix: `foundation.spec.ts` still expected a context dial in a
brand-new chat, and the dial is not there — by design, and by the product's own
pinned contract.

That expectation cannot be met. The server reports a conversation's context as
`source: "unavailable"` until a run has measured it, and
`composer-context.test.ts` already asserts that the composer shows **no** context UI
in that state:

```ts
it('hides context UI until the server has a measurement', () => {
  app.effectiveContext = context('unavailable');
  const { container } = render(Composer);
  expect(container.querySelector('.context-orb')).toBeNull();
});
```

So the browser suite and the unit suite had **two different contracts** for the same
control, and nothing in the gates compared the two surfaces. The browser test lost,
and it lost for the right reason: it asserted a state the product deliberately does
not have.

This plan resolves the failure by making the browser test assert the contract the
product already pins — the dial must be **absent** before a run has measured the
context and must **speak tokens** once one has — and by recording the full browser
suite's real failure set, which M017 could not report because it never ran it.

## 2. Readiness and dependencies

- Hard dependencies: none. Chat M017 is closed and its implementation commit is
  `f1f9e32`.
- The product contract this plan asserts is already pinned by
  `web/src/lib/components/chat/composer-context.test.ts`; no product change is
  needed or proposed.
- The full browser suite is the evidence this milestone exists to produce, so it is
  run on **fresh ports** — the fixture provider carries module-level counters between
  runs, and a reused mock provider moves the failure set.

## 3. Inspected current-state evidence

- `web/src/lib/components/chat/composer-context.test.ts` — "hides context UI until
  the server has a measurement" asserts `.context-orb` is absent when the context
  source is `unavailable`.
- `web/src/lib/app-state.svelte.ts` — `get contextKnown()` is
  `this.effectiveContext?.source === 'last_run'`, and the composer's orb renders
  under `{#if app.selectedConversationId && app.contextKnown}`.
- `GET /api/v1/conversations/{id}/context` on a conversation with no run returns
  `{"source": "unavailable", "bytes": 0, "cap_bytes": 921600}`; after a run it
  returns `{"source": "last_run", "bytes": 3293, ...}` and the orb renders.
- `web/e2e/foundation.spec.ts` asserted `getByRole('button', { name: /Context
  usage:/ })` was visible in a brand-new chat, which fails with "element(s) not
  found".
- The same test also reached for the Settings export control with
  `page.getByRole('button', { name: 'Export JSON' })` while the Settings page was on
  its default **General** tab. M012 moved the export and import block into the
  **Data & schedule** tab (`SettingsPage.svelte`, `{#if tab === 'data'}`), so the
  button is not in the DOM at that point. Playwright's action timeout is disabled,
  so the click waited for the element until the test's budget ran out and the
  reported error was the `page.waitForEvent('download')` that shared the promise —
  which is why this defect read as a timeout and not as a missing control.

### Why the original tests missed it

The unit suite pinned the contract; the browser suite contradicted it; and no gate
compared them. The failure was first written down in
[Chat M016's closure record](../../closure/chat/016-status.md) as *"expects a button
named 'Context usage:'; the composer renders 'Assembled context:'"* — a name mismatch,
because before M017 the orb's accessible name was built from the context *measure*.
M017 fixed the name, and that exposed the deeper fact: in a brand-new chat there is
no orb at all to name.

## 4. Invariants and non-goals

Invariants:

- The product's contract does not change: **no context UI before the server has
  measured the context.** The dial is not made to appear earlier, and no
  unmeasured value is displayed.
- The dial's accessible name, its visible centre and its tooltip keep the token
  contract M017 established, and the visible text stays inside the accessible name.
- The browser test keeps every assertion that was written to guard the dial: the
  `/Context usage:/` name, a tooltip that says tokens, a tooltip that does not say
  KiB. None of them is weakened or deleted; they move to the state where the dial
  exists, and a new assertion takes their place in the state where it does not.

Explicit non-goals:

- Not a product change. Nothing in `web/src` is edited for this milestone.
- Not a re-write of the foundation test. Four things change — two dial blocks,
  the "Jump to latest" click and the Settings tab the export step opens. The rest
  of the test keeps its order and its assertions.
- Not a change to what the foundation test asserts. Every guard the original dial
  block held is still held. The two harness calibrations below remove races that
  were never the subject of the test.
- Not a suite-wide re-baseline. The full suite's other failures are recorded and
  triaged, not fixed here.

## 5. Expected changes

- `web/e2e/foundation.spec.ts` — in "chat streams durable events, reports provider
  errors, and explicitly stops upstream work":
  - the pre-run block waits for **this conversation's own** context fetch, asserts the
    server answered `source: "unavailable"`, and then asserts the dial is absent —
    `await expect(page.getByRole('button', { name: /Context usage:/ })).toHaveCount(0);`
    — twice: once after the fetch, once after a short settle, so the absence cannot pass
    vacuously and a stale reading from another conversation cannot slip through;
  - after the first completed run, a new block asserts the dial's visible state: its
    accessible name matches `/^Context usage: [0-9.]+[kM]? \/ [0-9.]+[kM]? tokens$/`, the
    name contains no `KiB`, the name contains the visible centre text, the tooltip
    contains `/tokens/` and not `/KiB/`.
  - the "Jump to latest" affordance is clicked with `dispatchEvent('click')`
    instead of `click()`. Playwright's own scroll-into-view flips the composer's
    `showJumpToLatest` flag (`distance > 120`) and re-mounts the button, so a real
    click waits for a hit target that keeps moving. The file already uses
    `dispatchEvent` for the model picker for the same geometry reason. The
    assertions are unchanged: the button is present before the click and gone
    after it.
  - the Settings export step opens the **Data & schedule** tab before it looks for
    "Export JSON" and the import form, because that is where the tab split put
    them.
  - `test.setTimeout` stays at its original 180,000 ms. The test completes in about
    18 seconds against the fixture provider. The earlier reading — that the
    budget was too small — was wrong: the budget was being spent waiting for the
    export button that the tab split had moved.
- `plans/closure/chat/017-status.md` — the Known Limits entry that named this
  failure is amended to record its resolution and to point here.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md` — M018 is added.

**Code, storage, protocol, security** — none. No product file, no migration, no API,
no event, no export change.

## 6. Ordered work packages

- **WP1 — the full browser suite.** Run every spec on fresh ports and record the
  real result: how many passed, failed and skipped, and which failures are
  pre-existing. M017 could not report this because it never ran the aggregate.
- **WP2 — the assertion.** Replace the pre-run dial block with the absence
  assertion and add the post-run token assertions, keeping every guard the original
  block held.
- **WP3 — the two harness corrections.** Use `dispatchEvent('click')` for the
  "Jump to latest" affordance and open the **Data & schedule** tab before the
  export step. Neither changes an assertion.
- **WP4 — the records.** Amend M017's closure record, write this milestone's
  closure record with the suite's result, and update the roadmap and registry.

## 7. Crash, cancel, error and concurrency semantics

Unchanged. No product path is touched. The foundation test's run, stop, provider
error and durable-event steps keep their order and their assertions, and the new
block is read-only: it looks at the dial and hovers it.

## 8. Migration and compatibility

None. No schema change (still 61), no data change, no API change.

## 9. Focused tests

- `web/e2e/foundation.spec.ts` — "chat streams durable events, reports provider
  errors, and explicitly stops upstream work" carries the two dial blocks.
- `web/src/lib/components/chat/composer-context.test.ts` — unchanged, and it is
  what the browser test is now aligned with. It is the reason the browser test's
  original expectation was impossible.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
cd web && EGGUI_E2E_PORT=4360 EGGUI_MOCK_PROVIDER_PORT=4361 EGGUI_WIDGET_PORT=4362 \
  EGGUI_FIXTURE_PLUGIN_PORT=4363 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018-suite \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m018-suite npx playwright test
```

The focused gate for this milestone alone:

```sh
cd web && EGGUI_E2E_PORT=4400 EGGUI_MOCK_PROVIDER_PORT=4401 EGGUI_WIDGET_PORT=4402 \
  EGGUI_FIXTURE_PLUGIN_PORT=4403 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018c \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m018c npx playwright test foundation.spec.ts \
  -g "chat streams durable events"
```

Every browser run gets **fresh ports and a fresh config and data directory**. The
shared `target/e2e-config` accumulates one connection per run, and each of them points
at the mock provider port of the run that created it, so a later run's model discovery
requests reach a dead port. That is an environment defect, not a product one, but it
changes the failure set, so it is named here.

## 11. Docs

- [Chat M018's closure record](../../closure/chat/018-status.md).
- [Chat M017's closure record](../../closure/chat/017-status.md), amended.
- `plans/subsystems/chat-roadmap.md` and `plans/registry.md`.

## 12. Acceptance

1. The full browser suite runs on fresh ports and its result is recorded in full,
   with every failure named.
2. `foundation.spec.ts`'s dial assertion passes, and it now asserts the contract
   the unit suite pins: no dial before a measurement, a token dial after one, and
   the visible text inside the accessible name.
3. No product file changes, and the unit suite and the browser suite agree about
   the context dial.
4. The foundation test runs to the end rather than stopping at its first stale
   locator: the export step opens the tab that owns the control.
5. M017's closure record no longer leaves the failure open.

## 13. Stop conditions

Stop and report if: the dial turns out to be renderable before a measurement and the
unit suite is the wrong one; the post-run assertions cannot hold in the foundation
test's own flow (a reload, a panel open, or a second model); the full suite's
failure set turns out to be caused by M017 rather than pre-existing; the aggregate
run cannot be reproduced on fresh ports; or the foundation test only reaches the
end by weakening an assertion rather than by fixing a stale locator.

## 14. Closure evidence and handoff

See the [closure record](../../closure/chat/018-status.md).
