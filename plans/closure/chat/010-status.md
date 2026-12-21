# Chat M010 — closure records

> **Reconciliation note:** the two merged branches each closed a different Chat M010 plan. The Space-branch record is the conversation-continuity closure; the six-plan record is the interface-polish and production-UX closure. Both are preserved below; their plan links identify each.

> **Reconciliation gate note (2026-12-21):** on the merged tree (Space memory/agents line, six-plan audit line and the production-readiness commit), the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed**. The 12-failure counts below record the browser gate at this milestone's own closure; the merged tree supersedes them.

## Chat M010 — closure record (conversation continuity — Space branch)

Status: **closed.**

Implementation commit `e287668` on branch
`feat/reconcile-agent-web-memory-20261122`. No schema of its own; it consumes Bots M016's `archived_at_ms`.

Plan: [Chat M010](../../implementation/chat/010-conversation-continuity.md).

### Implementation scope

- `branch_messages_for_provider` consumes an installed summary as one labeled
  system message and sends only the live messages after the watermark. Without a
  summary the assembled bytes are unchanged.
- Ordinary, lead and subagent conversations compact on the existing maintenance
  cadence. `branches_needing_compaction` selects only branches whose live tail
  crossed the byte or message threshold, so the pass never loads every
  transcript. The pass is deterministic and spends no owner tokens.
- Summary install plus prefix archive is one transaction (Bots M016). A refused
  summary leaves the branch live and records the refusal.
- Archived messages are not deleted: the chat shows a `N earlier turns summarized`
  marker and a read-only transcript, FTS keeps them searchable and export keeps
  them, and editing or regenerating one is refused.
- The composer uses the server measure and no longer shows the 230,400-token
  warning or blocks a send.

### Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | A ≥2 MB conversation sends a bounded prompt and does not fail with context_too_large | `tests::a_compacted_ordinary_conversation_assembles_a_bounded_prompt`: 2.7 MB stored, summary installed, assembled prompt under the 900 KiB guard |
| 2 | The prompt carries the summary plus the live tail; no archived row is sent | Same test: at most 8 full bodies and fewer than 20 messages |
| 3 | The archived transcript is inspectable, searchable and exportable; editing is refused | `bots::compaction::tests::archived_messages_stay_exportable_and_searchable_but_not_live`; archived-transcript route test; `edit_message` / `regenerate_message` guards |
| 4 | Compaction is deterministic, idempotent across restart and spends no owner tokens | M016 compaction tests; no provider call in the pass |
| 5 | Full gate set and browser evidence | Gates below |

### Gates

The same gate set as Bots M015: core 23, store 298, server 936 passed with 5
ignored, Clippy clean, rustfmt clean, web check/build/test green, and the browser
gate (17 passed in 3.9 min; `bots.spec.ts` includes the ordinary-chat and context
surface cases).

### Known limits

- The deterministic digest is the only ordinary-chat summary. A model-assisted
  summary remains an explicit future action, opt-in and metered.
- The exported archived distinction is local (M016's limit).
- The pass runs on the five-minute maintenance cadence, so a single message that
  alone exceeds 900 KiB still fails the non-bot guard. That is a pathological
  single turn, not accumulated history. Follow-up: the admission bound and the
  over-cap preflight are owned by [Bots M018](../../implementation/bots/018-visible-archive-boundary-and-admission.md);
  see [the remediation note](../../research/2026-11-30-known-limit-remediation.md).

### Recommendation

`closed`.

---

## Chat M010 Closure — Interface polish and production UX (six-plan audit)

Status: **conditionally closed** (2026-12-20)

Plan: [Chat M010 — Interface polish and production UX](../../implementation/chat/010-interface-polish-and-production-ux.md)
Roadmap: [Chat roadmap](../../subsystems/chat-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No schema, API, export, SSE or backend feature change was introduced.

### Requirements and evidence

| Work package | Evidence | Result |
|---|---|---|
| WP1 — Library page layout (P0) | `web/src/lib/components/library/LibraryPage.svelte` and `web/src/app.css` place Library scrolling in `.library-scroll`/`.page-scroll` instead of the shared tab-page selector; the `tab-scroll` selector now measures `.library-scroll`. The isolated `library.spec.ts` + `tab-scroll.spec.ts` run passed 5/5, including the full-page Library actions/focus test and `.library-scroll` overflow test. The full isolated Chromium run also passed the tab-scroll test. | Passed |
| WP2 — Settings mobile overflow (P0) | `SettingsPage.svelte` uses `minmax(0, 1fr)`, `min-width: 0`, `min(460px, 100%)`, wrapping number/image rows and `overflow-wrap: anywhere` for the digest. `responsive-a11y.spec.ts` opens every Settings `<details>` at 390 px and checks page overflow, header clearance and controls; it also scans 768 and 1440 px. | Passed |
| WP3 — 12 px visible text floor and sidebar semantics | App/component CSS raises visible 11 px text to at least 12 px, with spacing adjusted. `SidebarContent.svelte` marks Agents only for agents/groups, Owner queue only for queue, and adds `aria-current="page"` to Library, Scheduled and Settings. The responsive spec scans visible text at 390 and 1440 and asserts the unique current nav entry per route. | Passed |
| WP4 — Settings entry, section index and first-run onboarding | Sidebar has a visible Settings button and route state; Settings derives an accessible section index from its headings and scrolls/focuses the target without writing the hash, preserving `#/settings/tools`. Empty chat renders accessible no-connection, no-model and ready states. The isolated fresh-config responsive test guides connection, model selection and ready chat without hiding conversations; `#/settings/tools` and section navigation preserve the route. | Passed |
| WP5 — Offline detection, retry and route focus | App registers online/offline listeners with cleanup, shows a non-blocking offline/server-unavailable banner, consumes the health endpoint including 503, and exposes a single-flight Retry that preserves drafts. Structural route changes focus main/heading after overlays close; dialogs keep their focus trap. The responsive spec covers offline draft preservation, retry, section-navigation hash preservation and route focus. | Passed |
| WP6 — Route-level code splitting and bundle measurement | `App.svelte` lazy-loads non-chat route pages with an accessible load-error alert and Retry; Connections, Settings, Library, Scheduled, Agents, GroupBoard, OwnerQueue and ProjectHome are separate chunks. The build output records separate route chunks (Settings 190.01 kB/56.39 kB gzip, Agents 52.95/16.29, Library 27.03/8.99, Scheduled 26.31/8.57, and others). **Initial JS gzip is 488.93 kB**, down from the ~581 kB baseline: about **15.9%**, short of the 20% target (~465 kB). | Partially met; follow-up proposal below |
| WP7 — Responsive, accessibility, offline and cross-browser gates | New `web/e2e/responsive-a11y.spec.ts` and Playwright Firefox/WebKit projects cover Library, Settings (Advanced open), all routes, 390/768/1440 viewports, overflow, header clearance, 12 px visible type, nav semantics, axe, offline/retry, route focus and fresh-config onboarding. Chromium/Firefox/WebKit run: 7 passed, 2 skipped (the two Chromium-only fresh-server onboarding tests skip under Firefox/WebKit). | Passed for the targeted cross-browser suite |

### Visual and keyboard evidence

Screenshots are under `plans/closure/chat/010/screenshots/` (19 PNG files: the two existing question-card captures plus 17 new captures; no old closure directory was rewritten).

New captures cover Chromium Library 1440/768, Chromium Settings Advanced 1440/768, Firefox Library 1440/768/390, Firefox Settings Advanced 1440/768/390, WebKit Library 1440/768/390, WebKit Settings Advanced 1440/768/390, and Chromium fresh-config onboarding. Representative files:

- [Chromium Library 1440](010/screenshots/chromium-library-1440.png)
- [Chromium Library 768](010/screenshots/chromium-library-768.png)
- [Firefox Library 390](010/screenshots/firefox-library-390.png)
- [WebKit Settings Advanced 390](010/screenshots/webkit-settings-advanced-390.png)
- [Chromium fresh onboarding ready](010/screenshots/chromium-fresh-onboarding-ready.png)
- [Existing question card](010/screenshots/01-question-card-desktop.png) and [answered question](010/screenshots/02-question-answered-desktop.png)

The browser tests include keyboard/focus checks for the Settings section index, route focus, Library detail focus trap/Escape, and the skip link; axe scans are included in the responsive spec.

### Verification

Web commands used Node 22.23.5 via `/opt/homebrew/opt/node@22/bin`.

```text
npm --prefix web run check
  svelte-check found 0 errors and 0 warnings.

npm --prefix web run test
  102 files / 1,054 tests passed.

npm --prefix web run build
  passed; index-DabLp7G5.js 1,630.41 kB (488.93 kB gzip);
  index-Cl8JrD4W.css 176.11 kB (30.64 kB gzip); dist 6.4 MB.
  Separate route chunks: Settings 190.01 kB (56.39 gzip), Agents 52.95
  (16.29), Library 27.03 (8.99), Scheduled 26.31 (8.57), Connections 11.94
  (4.43), OwnerQueue 12.48 (4.08), GroupBoard 8.46 (3.29), ProjectHome 5.07
  (2.24); shared app-bridge 240.41 kB (62.35 gzip).

npx playwright test --project=chromium e2e/library.spec.ts e2e/tab-scroll.spec.ts
  isolated temp config/data on ports 45881–45884: 5 passed (21.9s).

npx playwright test e2e/responsive-a11y.spec.ts
  isolated temp config/data on ports 45981–45984, Chromium/Firefox/WebKit:
  7 passed, 2 skipped (1.7m).

npx playwright test --project=chromium --reporter=line
  fresh default fixture directories moved under /tmp on ports 45781–45784:
  156 passed, 12 failed (12.6m). The Library/tab-scroll test passed.
```

The post-fix full Chromium run failed these 12 tests, none of which is the Library/tab-scroll defect fixed here:

- `agents-console.spec.ts`, `agents-lifecycle.spec.ts` and `agents.spec.ts`: strict-mode duplicate heading `Agents` (page `h1` plus team `h3`).
- `memory.spec.ts` (two tests): strict-mode duplicate heading `Memory` (`h2#memory-title` plus bot-memory `h4`).
- `pets.spec.ts` (three tests): duplicate `.pet-chat-row--user` / bubble rows.
- `agents-queue-actions.spec.ts`: waiver state stays `review` instead of `done` (also fails in isolation).
- `bots.spec.ts`: expected 1 bot, found 3 (suite-order/shared-fixture pollution; passes alone in the earlier isolated run).
- `foundation.spec.ts` (two tests): `/api/v1/import` dry-run preflight returns 400 and the advertised tool list now includes `memory_open`. Both also fail alone and exist at HEAD outside this plan's diff.

### Known limits and follow-up

- **Bundle target not met.** The required 20% initial-JS gzip reduction is not reached: 488.93 kB gzip is a 15.9% reduction from the ~581 kB baseline, about 24 kB above the ~465 kB target. The build still reports the 1.63 MB initial chunk above Vite's 500 kB warning threshold.
- **Full Chromium suite not green.** The 12 failures above are unrelated to M010 but keep the repo-wide browser gate red. They are recorded rather than claimed fixed; the targeted M010 responsive and Library/tab-scroll gates pass.
- **Cross-browser scope:** Firefox/WebKit run only the responsive/a11y spec; the fresh-server onboarding flow is exercised in Chromium, and the other two onboarding assertions skip in Firefox/WebKit by design.
- **Initial-network assertion:** the build proves separate route chunks and the lazy imports keep non-chat pages out of the eager graph, but no dedicated Playwright request-log assertion was captured for the initial `#/chat` network. Add one in the follow-up.
- **Question-card captures:** the two pre-existing question-card PNGs were modified by the M010/mock flow and retained as M010 visual evidence; no other closure screenshots are part of this change.

#### Follow-up proposal (new plan, not M010 scope)

Open a small bundle-budget plan to split the remaining shared weight from the initial chunk — specifically measure `app-bridge` (240 kB / 62 kB gzip) and heavy markdown/math/highlight/widget modules, lazy-load only what `#/chat` does not need at first paint, and add a Playwright network assertion that `#/chat` requests only the chat entry and its dependencies. Re-measure the baseline and target at least a 20% reduction in initial JS gzip (≤ ~465 kB) before closing. Do not weaken route availability or offline embedded serving.

**Conditionally closed.** The two P0 layout defects, text floor/nav semantics, Settings discoverability, onboarding, offline/retry/focus, route chunks and targeted responsive/cross-browser tests are implemented and verified. Unconditional closure remains blocked on the missed 20% bundle target and the repo-wide Chromium failures.
