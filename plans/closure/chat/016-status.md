
# Chat M016 — closure record

> **Reconciliation note (2026-12-21):** the merged Space memory line adds Memory M014's **Memory health** row to the Memory tab, so the merged authored inventory is **2 / 6 / 6 / 11 / 2 / 5 / 7 = 39** (11 Memory rows). The 38-row figures below record this milestone at its own closure; the rendered-count formula and every ID-ownership rule are unchanged.

Status: **closed.** The Tools & extensions panel measures **644 pixels** at 1280×800
against the 2,400-pixel ceiling. The three extension blocks that carried M014's
114-pixel residual — the Browser card, the Plugins card and the MCP server manager —
are now behind one list with live summaries, and every control of all three is still
attached to the DOM.

Implemented on 2026-12-04 and committed at `242aaba`. No schema, no API, no event, no
export change.

Plan: [Chat M016](../../implementation/chat/016-tools-tab-extension-blocks.md).
Predecessor: [Chat M014](../../implementation/chat/014-tools-extensions-tab-presentation.md)
and its [closure record](../../closure/chat/014-status.md);
[Chat M012](../../implementation/chat/012-settings-as-tabbed-sections.md) and its
[closure record](../../closure/chat/012-status.md).

Implementation commit: `242aaba`, on branch `feat/reconcile-agent-web-memory-20261122`,
base `56e0bab`, schema 61.

## Implementation scope

- **`web/src/lib/components/settings/ToolsExtensions.svelte` is new.** It owns the
  three extension blocks and renders one list above them: a bare
  `ul.tools-extensions-list` with three
  `button.tools-extension-button[data-extension="browser|plugins|mcp"]`, each
  carrying `aria-expanded`, `aria-controls="tools-extension-<id>"` and a live
  `.tools-extension-summary`. Below it are the three
  `section.card.settings-section.tools-extension` blocks, each `hidden` unless it
  is the selected one.
- **The three children are moved, not rewritten.**
  `McpServersSection` moves out of `ToolsSettings.svelte`;
  `BrowserSettings` and `PluginSettings` move out of `SettingsPage.svelte`.
  Their internals, their props, their `data-testid`s and their test ids are
  unchanged; each block keeps its own `h2` heading and its `aria-labelledby`
  region — "Browser", "Plugins", "MCP servers" — so no landmark name collides with
  the catalog's "Browser tools" or "MCP".
- **The catalog card is untouched.** M014's filter-first shape, its category list, its
  deferred groups and its effective-set summary stay exactly as they are.
  `ToolsSettings.svelte` loses only `section.tools-group.tools-mcp` and its
  `.tools-mcp` rule; `SettingsPage.svelte` loses the two cards and gains
  `<ToolsExtensions />` after the attachment file-tools row.
- **Deferred, not removed.** A closed block stays mounted with `hidden`: its
  heading, rows, inputs, buttons and badges remain attached while it contributes no
  height and leaves the accessibility tree.
- **No new fetch.** The summaries read state that is already loaded: the browser and
  plugin settings arrive with the app's own payload, the MCP server list is loaded by
  the manager's own `onMount`, and the tool list says whether this build carries MCP
  at all.
- **The extensions list is not a settings row.** It carries no `.settings-row` class,
  so the tools tab still renders its six authored rows.
- `web/src/lib/components/settings/tools-extensions.test.ts` — **6 unit tests**, new.
- `web/e2e/tools-m016.spec.ts` — **8 browser tests**, new.
- `web/e2e/tools-m014.spec.ts` — the Tools ceiling returns to **2,400** (it had been
  widened to 2,560), a `waitForExtensions()` helper was added so the measurement
  waits for the summaries as well as the catalog, and the below-the-fold capture's
  comment now says what the M016 tab shows.
- `web/e2e/mcp.spec.ts` — one `openExtension()` helper and **three** call sites.
  `web/e2e/plugins.spec.ts` — the same helper and **one** call site.
  **No assertion was weakened**: the diff adds a helper and its call sites, as M014
  did for `tools-m001.spec.ts`.
- `web/src/lib/components/settings/tools-settings.test.ts` — the MCP-unavailable-hint
  test moved to the new file, because the section it asserted on moved.

### The three summaries the plan names, and the two it did not

| Block | Summary |
|---|---|
| Browser settings | `{installed ?? 'no browser found'} · browser tools on|off · {n} allowed hosts` |
| Plugins settings | `{n} configured · {m} enabled`, `no plugins configured`, or `loading` |
| MCP servers | `{n} configured`, `no servers configured`, or `loading` |

Two more honest strings were added, and the plan's §7 required them: a block that
**fails to load** must not read as a complete, empty one, so a failed load reads
`unavailable`, and a build that **carries no MCP** reads
`not available in this build` rather than staying on "loading" forever. The
browser summary keeps the plan's literal `{n} allowed hosts` wording rather than
being pluralized.

## Requirements to evidence

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | The owner has approved the shape recorded in §5 | PASS | Approved 2026-12-04 and recorded in the plan's status line and in WP0. The implementation matches §5 as written: the list, the three moved blocks, the live summaries, the deferred mounting. No card or heading named "Extensions" was added, because §5 specifies only the list and the three blocks |
| 2 | The Tools & extensions panel measures at most 2,400 pixels at 1280×800, measured after the catalog and the extension lists have settled | PASS | **644 pixels.** Measured by `tools-m016.spec.ts` "the Tools & extensions panel fits the ceiling after everything settles", which waits for the catalog *and* for all three summaries to leave "loading" before it reads the panel's `scrollHeight`. The figure is written to [016/panel-heights.json](016/panel-heights.json) by the gate itself. It was 2,514 under M014 and 9,396 before M014 |
| 3 | Each of the three extension blocks is reachable within one interaction, and no control, heading or badge is removed from the DOM | PASS | `tools-m016.spec.ts` "every extension block is closed by default and one interaction away" opens each of the three by its own control, asserts that block's own content is visible and the other two are hidden, and closes it again with the same control. "the extension list opens and closes from the keyboard" proves the same round trip without a pointer: focus the control, `Enter` opens its block while the other two stay hidden, `Enter` closes it, and `Space` opens and closes the next control the same way. "a deferred block keeps every control attached" asserts, with all three closed, that the Browser block's five rows, checkbox and `h3`, the Plugins block's `#plugin-add-title`, three inputs and one button, and the MCP block's kill switch, its "New server" button and its `h3` are all still attached |
| 4 | The live summaries are derived from state that is already loaded, and no new fetch is added | PASS | The summaries are derived over `app.browserInstalled/browserEnabled/browserAllowedHosts`, `app.plugins/pluginsLoaded/pluginsError`, `mcpServersState.servers/loaded` and `toolsState.loaded/mcpAvailable`. The plugin list still loads from the app's own bootstrap and the MCP list from the manager's own `onMount`. The unit test "the summaries follow the state they are derived from" changes the underlying state and asserts the summaries follow; the browser test "the summaries are live and honest" toggles the browser master switch and asserts the summary follows, and asserts that any claimed count equals the rows the block holds |
| 5 | The 38-row inventory holds, every control id has exactly one owner, and no setting changes its meaning, default, range or validation | PASS | `tools-m016.spec.ts` "the extensions list adds no settings row and the authored inventory holds" asserts the authored arithmetic 2/6/6/10/2/5/7 = 38, the tools tab's six rendered `.settings-row` elements, that the extensions list adds none, and that every element id on every tab is unique and owned by exactly one tab. The three children are moved whole, so no handler and no stored field changed |
| 6 | The per-tab axe report on the panel has no violation, and the per-tab screenshots are captured at 1280×800 and 390×844 | PASS | The Tools tab is scanned with tags `wcag2a, wcag2aa, wcag21a, wcag21aa, wcag22aa`, filtered to critical and serious: no violation. It is scanned **closed and with each of the three blocks open**, at **both** widths, because a deferred block's controls are not in the tree while it is closed. Five screenshots are captured — see [Screenshots](#screenshots) |
| 7 | The web check, unit, build and browser gates pass, and M012's acceptance item 4 and M014's acceptance item 2 are met | PASS, with the aggregate suite's known failures recorded | Check: 0 errors, 0 warnings. Unit: 109 files, 1,080 passed. Build: ok. This milestone's browser gate: **17 passed**. The aggregate suite is **not** green — 189 passed, 7 failed, 1 skipped — and every one of the seven failures is triaged below against base `56e0bab` and none is caused by this milestone. M012's acceptance item 4 and M014's acceptance item 2 are both met by the 644-pixel measurement |

## Panel heights

Measured on the rendered panel (the `tabpanel` role, which is also
`#settings-panel`), after the tab's content has settled.

### At 1280×800

| Tab | Height | Against 2,400 |
|---|---|---|
| General | 715 | ok |
| Search & research | 1,920 | ok |
| Tools & extensions | **644** | ok |
| Memory | 2,020 | exempt — measured and recorded |
| Bots | 1,317 | ok |
| Coding | 1,216 | ok |
| Data & schedule | 1,277 | ok |

The Tools figure is **644 pixels**, against 2,514 under M014 and 9,396 before it. The
machine-readable figures are in
[014/panel-heights.json](014/panel-heights.json) and
[016/panel-heights.json](016/panel-heights.json); they are written by the browser gate
itself, so the tables cannot drift from the runs. **The M014 file now holds the
post-M016 numbers** — it is regenerated by every run of `tools-m014.spec.ts` — so
M014's own measurement of 2,514 is recorded in
[M014's closure record](../../closure/chat/014-status.md), not in that file.

**Memory is exempt, and its figure moves.** Chat M012's acceptance item 4 measures
Memory and records it without a ceiling, because its height is the owner's own memory
rows: 2,020 pixels on an empty data directory, 1,986 in an earlier run of the same
gate, 2,439 and 2,310 in aggregate runs where other specs write memories before this
one runs. The Tools figure is the stable one; Memory's is the owner's data.

### At 390×844

The 2,400-pixel ceiling is defined at 1280×800. The narrow width is recorded, not
gated; the figures are in [014/panel-heights-390.json](014/panel-heights-390.json).

| Tab | Height |
|---|---|
| General | 860 |
| Search & research | 2,915 |
| Tools & extensions | **1,310** |
| Memory | 3,063 |
| Bots | 1,725 |
| Coding | 2,290 |
| Data & schedule | 2,355 |

### Where the height went

M014 measured the tab as four children — the Tool catalog card 667, the attachment
file-tools row 100, the Browser card 909 and the Plugins card 790 — inside a panel of
2,514, with the MCP server manager's 285 inside the catalog card. The three extension
blocks now sit behind one list of three summary rows, so the tab carries the catalog
card, the attachment row and the list instead of three full cards. The measured
result, 644 pixels, is 1,870 pixels below where M014 left the tab and 1,756 below the
ceiling.

## Gates

- `npm --prefix web run check` — 0 errors, 0 warnings.
- `npm --prefix web run test` — **109 files, 1,080 passed**.
- `npm --prefix web run build` — ok.
- `cargo build -p eggui-server --features test-fixtures` — ok.
- `npx playwright test e2e/tools-m016.spec.ts e2e/tools-m014.spec.ts e2e/tools-m001.spec.ts`
  — **17 passed** (28.4 s): 8 in the new M016 spec, 8 in the M014 spec, 1 in the M001
  spec.
- `npx playwright test e2e/mcp.spec.ts e2e/plugins.spec.ts e2e/attachments-m004.spec.ts e2e/foundation.spec.ts`
  — **43 passed, 4 failed** (2.0 m). The four failures are the pre-existing
  `foundation.spec.ts` ones, reproduced identically at base; see the table below.
  `mcp.spec.ts`, `plugins.spec.ts` and `attachments-m004.spec.ts` are green.
- `npx playwright test` (the aggregate suite) — **189 passed, 7 failed, 1 skipped**
  in 19.7 minutes, on fresh ports (4343–4346). The one skipped test is
  `live-eggsearch.spec.ts`, which needs `EGGUI_LIVE_EGGSEARCH_URL` pointing at a
  live Eggsearch 0.4.5.

### How the failures were triaged

The plan asks for every failure to be triaged against base commit `56e0bab` rather
than assumed pre-existing. The base was reproduced in a **detached worktree at
`56e0bab`** (`/tmp/eggui-base-m016b`): the base web UI was built there, the base
server was built there with `--features test-fixtures` into a separate target
directory, and the same specs were run against a fresh data directory.

| Spec | Cause | Status |
|---|---|---|
| `agents-delegation-cycle` A004 | The lead child is never created, so its 90s predicate times out | **Pre-existing**: reproduced identically on base `56e0bab` (Chat M012's record) |
| `agents-queue-actions` A007 | The child never reports waiting | **Pre-existing**: same reproduction on `56e0bab` (Chat M012's record) |
| `foundation.spec.ts` "chat streams durable events, reports provider errors, and explicitly stops upstream work" | Expects a button named "Context usage:"; the composer renders "Assembled context:". The composer is untouched by this work | **Pre-existing**: reproduced identically at base `56e0bab` — the same `label-content-name-mismatch` violation on the context-orb button |
| `foundation.spec.ts` "model-authored charts render natively with a table, toggle, and safe failure" | The `label-content-name-mismatch` axe violation on the context-orb button (`aria-label="Assembled context: 5 KiB / 900 KiB"`) | **Pre-existing**: reproduced identically at base `56e0bab` (Chat M012's record lists the same three chart tests) |
| `foundation.spec.ts` "native widget catalog renders surfaces, forms, actions, and safe failures" | The same `label-content-name-mismatch` violation | **Pre-existing**: reproduced identically at base `56e0bab` |
| `foundation.spec.ts` "query charts compute from a CSV attachment and reload from the snapshot" | The same `label-content-name-mismatch` violation | **Pre-existing**: reproduced identically at base `56e0bab` |
| `pets.spec.ts` "the chat window shows the history of the bot and scrolls through it" | Six provider round-trips; the composer's Send button stays disabled and the 300s test timeout expires | **Pre-existing**: reproduced at base `56e0bab` — this is the exact test [Bots M025](../../implementation/bots/025-pets-spec-base-triage.md) names as its untriaged risk, and the base run answers it: the failure is in the base tree too, so M024's widened-run-budget hypothesis is ruled out for it |

All seven were reproduced at base in one dedicated run of the four specs that hold
them: `agents-delegation-cycle`, `agents-queue-actions`, `foundation` and `pets` at
base `56e0bab` gave **38 passed, 8 failed**. The eighth base failure is
`foundation.spec.ts` "deep research survives one failed perspective search", which
passes in this tree — base is worse there, not the other way round.

### The failure set moves between runs, and the cause is the mock provider

An earlier aggregate run of this same tree reported **181 passed, 13 failed, 1
skipped** — six more failures, in `bots.spec.ts`, `eggsearch-surface.spec.ts` and
`m018-context-bound.spec.ts`. Those six are not deterministic defects, and the
cause was found rather than assumed:

- `web/playwright.config.ts` sets `reuseExistingServer: !process.env.CI` on the
  mock provider and the fixture plugin, so a server already listening on the
  configured port is **reused across runs**.
- `web/e2e/mock-provider.mjs` holds module-level mutable state — `cancellations`,
  `retryAttempts`, `dreamNotes`, `seenToolNames`, `fileToolsAdvertised` (lines
  3–29). Only `/__test/reset` clears it, and not every spec calls it.
- The six extra failures are all the same symptom: **the bot never answers**
  ("Noted." never renders) or **the tool loop never completes**. That is the
  family those counters drive.
- The same three specs in isolation on fresh ports: **19 passed, 1 failed**, and
  the one failure was a *different* test in `eggsearch-surface.spec.ts` with the
  same symptom.
- The same three specs at base `56e0bab` on fresh ports: **20 passed, 0 failed**.
- `eggsearch-surface.spec.ts` run three times on each tree: **12 passed** on the
  tree and **12 passed** at base. The spec and the mock provider are
  byte-identical between the two trees (equal `shasum` for both files).
- The whole suite on fresh ports: **189 passed, 7 failed, 1 skipped**, and the six
  provider-family failures are gone.

So the aggregate's failure *set* depends on whether the mock provider was
inherited from an earlier run. The seven that remain are the ones reproduced at
base. None of them is on M016's path: M016 touches the Settings → Tools tab, and
no failing test reaches it.

## Screenshots

[`screenshots/`](016/screenshots/) holds five captures:

| File | What it shows |
|---|---|
| `tab-tools-extensions-1280x800.png` | The whole Tools tab with all three blocks closed: the catalog card, the attachment file-tools row, and the extensions list with its three live summaries |
| `tab-tools-browser-open-1280x800.png` | The Browser block open, scrolled to it |
| `tab-tools-plugins-open-1280x800.png` | The Plugins block open, with its add-plugin form |
| `tab-tools-mcp-open-1280x800.png` | The MCP servers block open, with the manager's kill switch, "New server" button and empty state |
| `tab-tools-extensions-390x844.png` | The extensions list at 390×844 |

The captures are scrolled to the block they show. That is the pattern Chat M014
established with its below-the-fold capture: the settings panel scrolls inside the
page, so a capture taken at the top of the page does not show the extensions list,
and a scroll left in place changes the layout the next capture or scan is taken in.
The axe scan and the capture are therefore separate tests.

## Keyboard evidence

The planning process's §5 asks for browser visual **and keyboard** evidence for UI
work. The captures above are the visual half. The keyboard half is
`tools-m016.spec.ts` "the extension list opens and closes from the keyboard": the
Browser control takes focus, `Enter` opens its block while the other two stay
hidden, `Enter` closes it again, and `Space` opens and closes the Plugins control
the same way. The house pattern for a keyboard-driven disclosure is
`sidebar.spec.ts`'s.

## Deviations and out-of-plan fixes

- **Two summary strings beyond the plan's three.** `unavailable` for a failed load
  and `not available in this build` for a build with no MCP. The plan's §7 says a
  block that fails to load must not read as a complete, empty one, and a summary that
  stays on "loading" forever would claim a state it does not have.
- **The list is a bare list.** It has no card, no heading and no visible word
  "Extensions"; §5 specifies only the list and the three moved blocks, and the three
  blocks keep their original `h2` headings and their landmark names.
- **`.tools-extension[hidden] { display: none; }` is explicit**, because the
  `card` class carries a layout that could otherwise paint a hidden block.
- **The deferred-block assertions use DOM locators, not roles.** `getByRole` does
  not match a control inside a `hidden` section, because a hidden section leaves the
  accessibility tree. Role-based assertions are used only after a block is opened.
  This was found in the browser gate; the assertion was the test's, and the product
  was right.
- **The row-inventory assertion is the authored arithmetic.** The rendered count
  follows the live-data formula and was 36 in the fixture state, not the authored 38.
  The test therefore asserts the authored sum 2/6/6/10/2/5/7 = 38 as the arithmetic it
  is, plus the tools tab's six rendered rows and the uniqueness of every element id.
- **The axe scan now runs at 390×844 as well**, because the plan's §9 asks for the
  report at both widths and the narrow layout is a different one.

## Known limits

- **Chat M013's own height gate has still not landed.** This milestone's measurement
  is this plan's own instrument, and it is the one M013 will take over. The tab now
  fits the 2,400-pixel ceiling by 1,756 pixels, so M013's gate should clear on the
  Tools tab — but that gate has to land and run before anyone says it does.
- **The aggregate browser suite is not green.** Seven failures, each triaged above
  against base `56e0bab` and reproduced there, none caused by this milestone. They
  are not closed by it. The suite's failure *set* also moves between runs, because
  the mock provider is reused across runs and carries counters; the figure above
  is the fresh-port run.
- **The browser summary can read `no browser found` for the first paint.** The app awaits
  `appSettings()` inside its boot promise, so the Settings page can render before that
  payload lands; until it does, the summary shows the empty defaults -
  `no browser found · browser tools off · 0 allowed hosts` - even on a machine that has a
  browser installed. On the live dev instance the summary settles on
  `Google Chrome · browser tools on · 0 allowed hosts` once the payload lands, and the browser
  gate waits for that. §7 gives the browser summary no loading state, so this is the plan's
  wording rather than a deviation from it.
- **The tab selection is not remembered across visits**, by Chat M012's stop condition.
- **A managed tool's "managed by" link still points at `#/settings`** rather than
  the owning feature. Chat M013 owns that fix; this milestone did not touch it.
- **There is no per-tab settings fetch**; every panel reads the one settings payload.

## Recommendation

**`closed`.** All seven acceptance items pass with recorded evidence. The Tools &
extensions tab went from **2,514 pixels** under M014 to **644**, against the
**2,400-pixel** ceiling — 1,756 pixels of headroom, where M014 had 114 pixels of
overage. Every control of all three extension blocks is still attached to the DOM,
every summary is derived from state that is already loaded, the 38-row arithmetic and
the id ownership hold, and the per-tab axe report is clean closed and with each
block open, at both widths.

The two items this milestone was written to satisfy are met: **M014's acceptance
item 2** and **M012's acceptance item 4**. Both move from conditionally closed to
closed, with the limits recorded above carried forward.

The aggregate suite's seven failures are recorded as they stand. None is caused by
this milestone; each was triaged against base `56e0bab`, and all seven were
reproduced there in one dedicated run.

## Handoff

- **Chat M013's honest height gate** now measures a Tools tab that fits. It lands
  against a 2,400-pixel ceiling with 644 pixels of content. Its red result on the
  Tools tab clears because the tab changed, not because an assertion was weakened —
  the M014 gate's 2,560 bound was replaced by the plan's 2,400 in this milestone's
  own change to `tools-m014.spec.ts`.
- **Chat M014's acceptance item 2** and **Chat M012's acceptance item 4** are met.
  Their closure records carry the new measurement.
- **Chat M015** is untouched by this work and stays ready.
- **The dev instance was reinstalled and restarted** after this milestone's gates:
  `npm --prefix web run build`, then `cargo build -p eggui-server` with no
  `test-fixtures` feature, then a stop and restart of
  `./target/debug/eggui serve --bind 127.0.0.1:4173` from the repository root. The live
  database moved from schema 60 to 61 (migration `0061_memory_episode_fts.sql`); the
  byte-exact pre-migration copy is
  `~/.local/share/eggui/backups/eggui-20261202-161213-pre-schema61.sqlite3`, and
  `eggui doctor` reports all checks passed after the restart.
- **[Bots M025](../../implementation/bots/025-pets-spec-base-triage.md)** asks for
  one untriaged browser failure — `pets.spec.ts:400` — to be run at base. This
  milestone ran the bots and pets specs at base `56e0bab`: that test fails there
  too, with the same symptom, so the failure is pre-existing and M024's widened
  run-budget hypothesis is ruled out for it. M025 can close on that recorded
  evidence.
