# Chat M018 — closure record

Status: **closed.** The full browser suite has been run and its real result is
recorded, and the failing `foundation.spec.ts` context-dial assertion is resolved.
The browser suite and the unit suite now agree about the dial.

The owner's instruction on 2026-12-02: *"Run the full browser suite and resolve the
failing foundation.spec.ts context-dial assertion."*

Plan: [Chat M018](../../implementation/chat/018-context-dial-browser-contract.md).

**No product file changed.** No schema, no API, no event, no export change, no
migration. The deliverable is `web/e2e/foundation.spec.ts` plus these records. The
branch is `feat/reconcile-agent-web-memory-20261122` at `31a4501`; it has no
upstream, so nothing was pushed. The spec change is **committed** with this milestone,
on the owner's instruction; the commit hash is cited by the follow-up citation commit.

## What was actually wrong

Two defects, both in the test, and both stale expectations rather than product
defects. The second one was invisible until the first one stopped the test early.

**1 — the dial assertion asserted a state the product deliberately does not have.**
`foundation.spec.ts` expected a visible `Context usage:` button in a brand-new chat.
The server reports a conversation's context as `source: "unavailable"` until a run
has measured it, and `app.contextKnown` is `effectiveContext?.source ===
'last_run'`, so the composer renders no dial at all in that state. The unit suite
already pinned that:

```ts
it('hides context UI until the server has a measurement', () => {
  app.effectiveContext = context('unavailable');
  const { container } = render(Composer);
  expect(container.querySelector('.context-orb')).toBeNull();
});
```

Two suites, two contracts for the same control, and no gate compared them. The
browser test was wrong. The fix splits the block into the two states the product
actually has: **no dial before a measurement**, and a **token dial after one**. Every
guard the original block held is kept — the `/Context usage:/` name, a tooltip that
says tokens, a tooltip that does not say KiB — they move to the state where the dial
exists, and a new assertion takes their place in the state where it does not.

**2 — a stale Settings-tab locator that the M012 tab split left behind.** With the
dial block fixed, the test ran on and stopped at the export step. `Export JSON` and
the import form live in the **Data & schedule** tab (`SettingsPage.svelte`,
`{#if tab === 'data'}`), but the test looked for them while the Settings page was
on its default **General** tab, where they are not in the DOM at all. Playwright's
action timeout is disabled, so the click waited for the element until the test's
budget ran out and the reported error was the `page.waitForEvent('download')` that
shared the promise — which is why it read as a timeout rather than as a missing
control. The step now opens the tab that owns the control.

## The four changes to `web/e2e/foundation.spec.ts`

| # | Change | Why |
|---|---|---|
| 1 | The pre-run dial block now waits for **this conversation's own** context fetch, asserts the server answered `source: "unavailable"`, and then asserts the dial is absent — twice, once after the fetch and once after a 500 ms settle — so the absence cannot pass vacuously | The dial does not exist before a measurement; the old assertion demanded it |
| 2 | A post-run block asserts the dial's visible state: its accessible name matches `/^Context usage: [0-9.]+[kM]? \/ [0-9.]+[kM]? tokens$/`, the name contains no `KiB`, the name contains the visible centre text, and the tooltip contains `/tokens/` and not `/KiB/` | The guards the original block held, moved to where the dial exists |
| 3 | The "Jump to latest" affordance is clicked with `dispatchEvent('click')` | Playwright's own scroll-into-view flips `showJumpToLatest` (`distance > 120`) and re-mounts the button, so a real click waits for a hit target that keeps moving. The file already uses `dispatchEvent` for the model picker for the same geometry reason. The assertions are unchanged: present before the click, gone after it |
| 4 | The export step opens the **Data & schedule** tab before it looks for "Export JSON" and the import form | The M012 tab split moved them there |

**`test.setTimeout` is unchanged at 180,000 ms.** During this work it was raised to
300,000 and then to 600,000 on the reading that the test had outgrown its budget.
That reading was wrong, and the measurement is the proof: the test now completes in
**17.2 seconds** inside the aggregate suite and **17.5 seconds** in isolation. The
budget had not been spent running the test; it had been spent waiting for the export
button that the tab split had moved. The original 180 seconds was never too small.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | The full browser suite runs on fresh ports and its result is recorded in full, with every failure named | PASS | [The full browser suite](#the-full-browser-suite) below: **197 passed, 5 failed, 1 skipped** of 203 tests in 20.1 minutes, on ports 4360-4363 with a fresh `target/e2e-config-m018-suite` and `target/e2e-data-m018-suite`. All five failures are named, triaged and reproduced in isolation where it mattered |
| 2 | The dial assertion passes, and it now asserts the contract the unit suite pins | PASS | `foundation.spec.ts` "chat streams durable events, reports provider errors, and explicitly stops upstream work" is **test 75 of the aggregate run — passed in 17.2 s** — and **passed in 17.5 s** in the focused re-run on ports 4400-4403. The test now asserts: no dial before a measurement (twice, non-vacuously), a token-named dial after one, the visible text inside the accessible name, and a tooltip that says tokens and not KiB |
| 3 | No product file changes, and the unit suite and the browser suite agree about the context dial | PASS | `git status` shows no file under `web/src` changed. The unit suite is **109 files, 1,081 passed**, and `composer-context.test.ts`'s "hides context UI until the server has a measurement" is the assertion the browser test is now aligned with |
| 4 | The foundation test runs to the end rather than stopping at its first stale locator | PASS | The test reaches the export, the import round trip, the project, the archive, the provider-error runs, the stopped response and the delete. It failed before this change at the export step with a 180-second timeout |
| 5 | M017's closure record no longer leaves the failure open | PASS | [M017's closure record](./017-status.md) — the Known Limits entry that named this failure is amended, and its three axe failures are recorded as fixed |

## The full browser suite

### Baseline, before this milestone's changes

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
EGGUI_E2E_PORT=4310 EGGUI_MOCK_PROVIDER_PORT=4311 EGGUI_WIDGET_PORT=4312 \
EGGUI_FIXTURE_PLUGIN_PORT=4313 npx playwright test
```

**195 passed, 7 failed, 1 skipped** of 203 tests, in 15.3 minutes.

**This baseline is not a controlled A/B against the run below.** It carried no
`EGGUI_E2E_CONFIG_DIR` or `EGGUI_E2E_DATA_DIR`, so it ran against the shared
`target/e2e-config` and `target/e2e-data` — the directories that had been
accumulating one connection per run since earlier sessions, each pointing at the
mock-provider port of the run that created it. The run after this milestone's
changes used a fresh directory. The two counts are therefore *an observed change in
the failure set*, not a controlled experiment, and they are reported that way. The
controlled evidence for this milestone is the focused run: the same test, the same
fresh directory, failing before the change and passing after it.

### After this milestone's changes

```sh
cd /Users/davidbowman/projects/eggui/web && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
rm -rf ../target/e2e-config-m018-suite ../target/e2e-data-m018-suite
EGGUI_E2E_PORT=4360 EGGUI_MOCK_PROVIDER_PORT=4361 EGGUI_WIDGET_PORT=4362 \
EGGUI_FIXTURE_PLUGIN_PORT=4363 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018-suite \
EGGUI_E2E_DATA_DIR=target/e2e-data-m018-suite npx playwright test
```

**197 passed, 5 failed, 1 skipped** of 203 tests, in 20.1 minutes.

### The failure set

| # | Test | Baseline | After | Cause |
|---|---|---|---|---|
| 1 | `agents-delegation-cycle.spec.ts:331` — A004 delegates through a lead | **fail** | **fail** | Pre-existing. The lead agent never appears in the tree: `expect.poll` waits 90 seconds for a non-null lead id and gives up. The mock provider's delegation turn is the cause |
| 2 | `agents-queue-actions.spec.ts:168` — A007 owner resolves capability requests | **fail** | **fail** | Pre-existing. `provider.childIsWaiting()` never becomes true within 30 seconds after the root conversation fixture runs |
| 3 | `attachments.spec.ts:71` — picker stores documents and rejects active content | pass | **fail** | Order- and state-dependent. The `.attachment-chip` never appears within the test's 30 seconds. **It passes in isolation in 905 ms** on a fresh configuration directory |
| 4 | `bots.spec.ts:195` — a spent budget pauses the bot | pass | **fail** | Order- and state-dependent. The bot's `remaining_today` stays at 1000 instead of reaching 0 within 20 seconds. **It passes in isolation in 3.1 s** |
| 5 | `pets.spec.ts:400` — the chat window shows the bot's history | **fail** | **fail** | Pre-existing. A `locator.click` waits out the test's full 300-second budget |

### What the aggregate run fixed

| Test | Baseline | After |
|---|---|---|
| `foundation.spec.ts:378` — chat streams durable events (the dial assertion) | **fail** | **pass (17.2 s)** |
| `foundation.spec.ts:977` — deep research | **fail** | **pass** |
| `foundation.spec.ts:1007` — deep research | **fail** | **pass** |
| `bots.spec.ts:349` — a provider that reports no usage is an unmetered call | **fail** | **pass** |

### Evidence that failures 3 and 4 are not caused by this change

Both specs run **before** `foundation.spec.ts` in the suite's order — the picker is
test 22, the bot budget is test 35, and the first `foundation.spec.ts` test is test
73 — so the file this milestone changed had not run when they failed. Two further
facts confirm it:

- Re-running `attachments.spec.ts` and `bots.spec.ts` together on fresh ports
  4410-4413 and a fresh configuration directory gives **18 passed, 1 failed** — and
  the one failure is a *different* bots test, `bots.spec.ts:452`, which **passed** in
  the aggregate run. The bots spec's failure set moves between runs;
  `016-status.md` records the same thing: *"the failure set moves between runs, and
  the cause is the mock provider."*
- `bots.spec.ts:195` passes in isolation in 3.1 seconds and
  `attachments.spec.ts:71` passes in isolation in 905 milliseconds.

### The accessibility evidence M017 left open

M017's closure record said the three `foundation.spec.ts` failures attributed to the
orb's `label-content-name-mismatch` axe violation were not re-run. They are absent
from both the baseline and this run, and `foundation.spec.ts:1479` "primary routes
have no critical or serious accessibility violations" passes, along with the chart,
native-widget and query-chart tests. M017's fix — the visible text inside the
accessible name — is what closed them.

### Why every browser run needs fresh ports and a fresh configuration directory

The shared `target/e2e-config` accumulates one connection per run, and each of them
points at the mock provider port of the run that created it. A later run's model
discovery requests then reach a dead port and return 502, and because error toasts
are persistent (`defaultDuration.error = 0`) and pinned to the viewport bottom on
mobile, a toast covers the button underneath it and intercepts the click. That is an
environment defect, not a product one, but it changes the failure set, so it is
named here. Every run in this record except the baseline used a fresh directory —
the baseline is the exception, and that is why the two runs are not a controlled
pair.

## Gates

Every command below was run in this milestone's working tree.

```sh
cd /Users/davidbowman/projects/eggui && export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
cd web && EGGUI_E2E_PORT=4400 EGGUI_MOCK_PROVIDER_PORT=4401 EGGUI_WIDGET_PORT=4402 \
  EGGUI_FIXTURE_PLUGIN_PORT=4403 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018c \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m018c npx playwright test foundation.spec.ts \
  -g "chat streams durable events"
cd web && EGGUI_E2E_PORT=4360 EGGUI_MOCK_PROVIDER_PORT=4361 EGGUI_WIDGET_PORT=4362 \
  EGGUI_FIXTURE_PLUGIN_PORT=4363 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018-suite \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m018-suite npx playwright test
```

| Gate | Command | Result |
|---|---|---|
| Types and lint | `npm --prefix web run check` | **0 errors, 0 warnings** (the client-API type check also passed) |
| Unit | `npm --prefix web run test` | **109 files, 1,081 passed** — identical to M017's counts |
| Browser (this milestone, focused) | `npx playwright test foundation.spec.ts -g "chat streams durable events"` on ports 4400-4403 | **1 passed** in 17.5 s, with the original 180-second budget |
| Browser (aggregate) | `npx playwright test` on ports 4360-4363 | **197 passed, 5 failed, 1 skipped** of 203, in 20.1 m |
| Browser (isolation, the two new failures) | `npx playwright test attachments.spec.ts bots.spec.ts` on ports 4410-4413 | **18 passed, 1 failed** — the failure is `bots.spec.ts:452`, which passed in the aggregate run |

`web/e2e/` sits outside `web/tsconfig.json`'s `include`, so `npm --prefix web run
check` does not type-check the spec file; Playwright compiles specs with esbuild.
The spec file's types are therefore checked by the runs above, not by `check`.

## Evidence for the dial itself

This milestone changes no UI, so it carries no new visual or keyboard evidence of
its own — and it should not, because there is nothing new to see. The dial's
evidence is M017's and it still holds:

- M017's gate wrote [017/measurements.json](./017/measurements.json) and the
  aggregate run re-wrote it with **the same numbers** — band 55 at bottom 67 against
  a first nav row at 67 (0 overlap), "New chat" 215 × 32, search 32 × 32, composer
  78, textarea 30, toolbar 34, send 32 × 32, and the orb's accessible name
  **"Context usage: 829 / 230k tokens"** with the visible centre **"829"** and the
  tooltip **"Assembled context 829 / 230k tokens · 0%"**.
- The keyboard path is unchanged and still pinned by `chat-m017.spec.ts`: the band
  controls answer `Enter` and `Escape`, and the composer sends with `Enter`.
- The dial's own browser assertions now run on **every** suite execution, not only
  on M017's gate — which is the point of the milestone.

## Deviations and out-of-plan fixes

- **The `dispatchEvent('click')` change is a harness fix, not an assertion change.**
  The "Jump to latest" assertions are untouched: the button is present before the
  click and absent after it.
- **The timeout was raised and then restored.** The record keeps the restoration
  because the measurement is the evidence: 17.2 s, not 180 s of work.
- **The export-step fix was not in the original plan.** It was added when fixing the
  dial revealed it, and the plan was amended rather than the fix being slipped in.
  The plan's stop condition — *"the foundation test only reaches the end by
  weakening an assertion rather than by fixing a stale locator"* — was not tripped:
  no assertion was removed, loosened or re-pointed.
- **The browser gates re-capture other milestones' closure screenshots.** The
  aggregate run rewrote 175 images under `plans/closure/**/screenshots/` and two
  measurement files. That is how these gates work — each spec writes its own
  evidence — and the previous commit `242aaba` did the same. The measurements that
  the records quote are unchanged: M017's `measurements.json` is byte-identical
  after the run, and M014's Tools & extensions panel is still **644** pixels against
  the 2,400 ceiling. M014's Memory panel moved from 2,310 to 2,403 at 1280 × 800,
  which is the documented, ceiling-exempt tab — its height is the owner's own memory
  rows, and `tools-m014.spec.ts` says so in the gate's own comment.
- **`git status` also shows `plans/closure/chat/017/screenshots/sidebar-band.png`**
  re-captured by `chat-m017.spec.ts`. The other three M017 images are unchanged.

## Restart evidence

The browser suite's web server runs `cargo run -p eggui-server --features
test-fixtures -- serve`, so it overwrites `target/debug/eggui` with a fixtures build.
After the suite:

1. `npm --prefix web run build` — built in 5.50 s. This has to run **before** the
   Rust build, because `#[folder = "../../web/dist/"]` embeds the bundle.
2. `touch crates/eggui-server/src/main.rs && cargo build -p eggui-server` — rebuilt
   **without** `--features test-fixtures`, in 5.37 s. The rebuilt binary contains no
   `EGGUI_TEST_PROVIDER_KEY` string, which is the fixture provider's key.
3. The old instance (PID 54073) was stopped and the server started again from the
   same directory with the same command — `./target/debug/eggui serve --bind
   127.0.0.1:4173`. It is now **PID 16952**.
4. `curl http://127.0.0.1:4173/api/v1/healthz` → `{"version":1,"status":"ok"}`, and a
   read-only `GET /api/v1/conversations` returns the owner's own conversations, so
   the instance is serving the real data directory rather than a test one.

No data was migrated, no schema moved (still 61), and no owner conversation was
touched: every check above was read-only.

## Known limits

- **The suite is not green, and no claim is made that it is.** 5 of 203 tests fail.
  Three of them failed in the baseline as well and are pre-existing; two are
  order-dependent and pass in isolation. None is caused by this milestone, and none
  is in M018's scope — the owner's ask was the dial assertion, not a green suite.
- **The failure set moves between runs.** This is recorded, not fixed: the same two
  specs fail on different tests from run to run. `016-status.md` records the same
  phenomenon and attributes it to the mock provider. Triaging it properly is a
  separate milestone.
- **The baseline and the final run are not a controlled pair**, for the reason given
  under [The full browser suite](#the-full-browser-suite): the baseline used the
  shared, accumulated configuration directory and the final run used a fresh one.
  The baseline's own seven failures may include some that the polluted directory
  caused, so "pre-existing" in this record means "also failed in the baseline run
  of the same tree", not "fails without this change".
- **No base reproduction was run.** The five failures were not reproduced against
  the pre-M018 tree in a detached worktree, so "pre-existing" here means "failed
  in the baseline aggregate run of the same tree before the change", which is
  weaker than "fails on `31a4501`" and is recorded as such.
- **The product contract is unchanged and deliberate.** A brand-new chat shows no
  dial until a run has measured the context. That is the app's own pinned contract,
  not a gap this milestone opened.
- **`web/e2e/` is outside the type-check.** `npm --prefix web run check` does not
  see the spec file. Its types are checked by Playwright's esbuild compile at run
  time and by no other gate.

## Recommendation

**closed.** The owner's ask is met: the full browser suite ran on fresh ports with a
fresh configuration and data directory, its real result is recorded here with every
failure named and triaged, and the `foundation.spec.ts` context-dial assertion
passes — in isolation in 17.5 s and as test 75 of the aggregate run in 17.2 s. The
browser suite and the unit suite now agree about the dial, and no product file
changed to get there. The suite is **not** green; the five remaining failures are
outside this milestone's scope, and the next milestone should not claim a green
aggregate until they are addressed.

## Handoff

- The change is **committed** on the owner's instruction, together with the Chat M019
  work. It is four edits to `web/e2e/foundation.spec.ts`, one new plan, one new
  closure record, the amended M017 closure record, and the roadmap and registry
  entries. The commit hash is cited by the follow-up citation commit.
- The branch `feat/reconcile-agent-web-memory-20261122` has no upstream, so nothing
  was pushed.
- The browser suite's web server overwrites `target/debug/eggui` with a
  `--features test-fixtures` build. The owner's binary is rebuilt without it and the
  instance is restarted; see [Restart evidence](#restart-evidence).
- The next person to touch the dial should re-run `web/e2e/chat-m017.spec.ts` (it
  writes its own measurements) and `web/e2e/foundation.spec.ts -g "chat streams
  durable events"` (it now owns the dial's browser contract).
