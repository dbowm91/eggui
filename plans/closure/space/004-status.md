# Space M004 - Pages reachable from chat: closure

Status: **closed** (2026-12-06). Recommendation: **closed**.

- Plan: [Space M004 - Pages reachable from chat](../../implementation/space/004-pages-reachable-from-chat.md)
- ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (pages), [ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md) (progressive tool exposure), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog and per-tool control)
- Repository baseline: `dee154c` on `feat/reconcile-agent-web-memory-20261122`; implementation lands at `98e6c78`, `9fe4b0f` and `4147f31`. No schema, no migration and no tool tier changed.
- Source subsystem: [space-roadmap](../../subsystems/space-roadmap.md)

## Result

An ordinary chat can now reach Pages. Before this milestone a request to turn written work into a page produced a chart fence and a widget and no page at all, because all seven page entries are discoverable-only and no run text named Pages. The milestone lands three changes: a bounded capability fragment beside the chart fragment, gated on the **resolved** tool set and never on the `model_ui` setting; a deterministic **Save as page** message action that posts the existing route with no model call; and `path` plus `url` on the `page_create` result.

The live acceptance run on 2026-12-06 is the proof that the defect is closed. The same natural request that produced `events: []` on the pre-change build now discovers the page wire and writes a page. A second run of the same request found that page and pointed the owner at it, so the wire is reachable in both directions of the flow.

## What changed

| Area | Change |
|---|---|
| The capability fragment | `PAGES_SYSTEM_PROMPT` at `crates/eggui-server/src/main.rs:104`, 187 bytes, pushed as one system message at `main.rs:10522-10529`. It names the `page` capability and the exact discovery call `tool_search` with `{"ids":["page"]}`. It is gated on `tool_set.is_enabled("page_create")`, captured at `main.rs:19329` **after** every `restrict_to` filter and before `tool_set` moves into `ToolRunState`, so it can never name a tool the run does not hold. |
| Where the fragment lives | `branch_messages_for_provider` (`main.rs:10437`), which is the owner-chat path only. It sits outside the `if model_ui` block, so a run with widgets off and pages on still carries it, and it increments `leading_system_messages` so the trusted-context insert stays after the leading system block. The bot-owner path (`bot_owner_messages_for_provider`) and the scheduled path are untouched: `Requirement::OwnerChat` resolves `page_create` in exactly the surface the defect was reproduced in. |
| The create result | `page_create` at `main.rs:3997-4013` now returns `path` (the ancestor chain through `page_path_tool_json`, `main.rs:3702`) and `url` (`#/space/pages/<id>`). Both are additive; the existing fields are unchanged. The id is percent-encoded by `page_route_segment` (`main.rs:3709`), which encodes every byte outside `A-Z a-z 0-9 - . _ ~` as `%XX` with uppercase hex. The server emits a route, never an absolute origin. |
| Save as page | `MessageItem.svelte` gains a **Save as page** action in the assistant message action bar, a notice block that shows the created title, revision and a `#/space/pages/<id>` link, and a typed failure toast that leaves the message intact. The pure logic lives in `web/src/lib/components/chat/save-as-page.ts`: Unicode-safe 160-character title truncation, a first-body-line title fallback, an empty-body refusal, pending-call serialization and the route helper. |
| The race the plan names | The action is disabled while a create is in flight **and** while the page tree is loading (`saveAsPageBlocked`, `save-as-page.ts`, read from `spaceState.loading`), so a tree that arrives after the create cannot miss the new page. |
| Browser gate | `web/e2e/space-m004.spec.ts` covers the Save as page flow and the create payload. `web/e2e/mock-provider.mjs` gains a `page-create-model` fixture that creates a page through the merged page wire, so the gate can read the payload the model actually received. |

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
|---|---|---|---|
| 1 | On the live provider, the natural request that failed on 2026-12-06 either creates a page or the owner can create it with one action; the closure record states which of the two happened, with the run id. | Live run `b8c86ffc-bc09-4b74-9c29-8b3097c877a2` (conversation `fa393523-5dc9-4a23-9159-abaf808ac717`, connection `ocg`, model `muse-spark-1.3-contributor`) recorded `tool_search` with `{"ids":["page"]}` (phase `discovery`, label `loaded page`), then `page_create - page created`, then `page_append - page appended`. Page `d38f9ec3-2335-41e2-b3d6-9fd06aede16b` was written at revision 1 and appended to revision 2. **The model created the page**, and the owner action remains as the fallback. A second live run of the same request, `f1b8e3e5-1ca7-4763-9ba1-8466a69e9744`, again reached the page wire unprompted and used `page_search` and `page_read` to find that page and point the owner at it instead of writing a duplicate. | pass |
| 2 | The hint appears only when the page wire is authorized and is independent of the `model_ui` setting; the tests prove both the negative case and the widgets-off case. | `a_page_capable_chat_carries_the_pages_hint` (`main.rs:30813`) runs with widgets **off** and asserts the fragment is present; `a_run_without_the_page_wire_carries_no_hint` (`main.rs:30847`) restricts the resolved set and asserts it is absent; `a_disabled_page_create_carries_no_hint` (`main.rs:30881`) disables `page_create` through `ToolSettings` and asserts it is absent. `main.rs:30910` asserts the 200-byte cap. | pass |
| 3 | A created page is reachable from the message that produced it in at most one click. | Browser test `Space M004 saves a mock-provider response as a reachable page` (`web/e2e/space-m004.spec.ts:66`) clicks **Save as page**, asserts the notice carries the created title and `Revision 1`, asserts the link href is `#/space/pages/<created id>`, asserts the stored page round-trips through `GET /api/v1/pages/<id>`, clicks the link and asserts the Space surface opens with the created title and body in the editor. Unit test `save_as_page_summarizes_fences` proves the body carries fence summaries and never raw JSON. | pass |
| 4 | `page_create` returns a path and a URL that open the page. | `page_create_returns_a_bounded_path_and_url` (`main.rs:26972`) creates a five-level chain of 160-character titles, asserts a five-row path, the exact URL, a serialized payload under 2 KiB, and that `page_route_segment("not/a/uuid ?#\"")` yields exactly one path segment. Browser test `Space M004 page_create returns a path and a URL that opens the page` (`web/e2e/space-m004.spec.ts:129`) reads the payload the model received, asserts `path` and `url` are present and the URL holds one segment, then navigates to that URL and asserts the page opens with the created title and body. | pass |
| 5 | No tier, core-set or schema change; the full gates pass. | The seven page entries are untouched in `crates/eggui-server/src/tools/catalog.rs:743-874`; `git diff` over the milestone touches no catalog line, no migration and no schema version. `cargo fmt --all -- --check` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; `cargo test -p eggui-server` 1118 passed / 1 failed (the load-sensitive timing test, passing alone); `npm --prefix web run check` 0 errors / 0 warnings; `npm --prefix web run test` 1176 passed; `npm --prefix web run build` exit 0. | pass |

## Browser evidence

Executed command:

    cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m004 EGGUI_E2E_DATA_DIR=target/e2e-data-m004 npx playwright test e2e/space-m004.spec.ts e2e/ui-m008.spec.ts --reporter=line

| Test title | Result |
|---|---|
| Space M004 saves a mock-provider response as a reachable page | passed |
| Space M004 page_create returns a path and a URL that opens the page | passed |
| UI M008 widget failure legibility at 1440 pixels | passed |
| UI M008 widget failure legibility at 390 pixels | passed |

Evidence directory: `plans/closure/space/004/screenshots`.

Screenshot files:
- `space-m004-save-as-page-*.png`
- `space-m004-page-create-opened-*.png`

Only Chromium was run. Firefox and WebKit were NOT run.

## Commands and results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test -p eggui-server` | 1116-1118 passed of 1129, with 1-3 load-sensitive failures that vary per run: `memory_eval::long_horizon::long_horizon_standard` (327-407s against its 120s limit) and, intermittently, `tests::a_call_before_its_discovery_is_refused_and_runs_no_handler` and `tests::a_plugin_run_advertises_namespaced_tools_only_when_opted_in`. Every one of these passes in isolation (41.31s, 1.72s and 2.39s) and the failing set changes between runs. **The same three failures reproduce at the baseline commit `dee154c` with none of this milestone's changes present** (1111 passed, 3 failed), so they are pre-existing and not caused by M004. The two async failures are the hard 5-second `wait_for_run` timeout at `main.rs:29061` firing under the load of a 1,129-test suite. |
| `npm --prefix web run check` | 0 errors, 0 warnings; the generated client-api types are unchanged |
| `npm --prefix web run test` | 123 files, 1176 passed, 0 failed |
| `npm --prefix web run build` | exit 0 |
| `npx playwright test e2e/space-m004.spec.ts e2e/ui-m008.spec.ts --reporter=line` | 4 passed |

## Deviations and interpretations

- **The hint is gated on `page_create`, not on the `page` wire.** The plan says the hint appears "when the resolved set holds the `page` wire". The seven page entries share one wire but resolve independently, and four of them carry `Requirement::OwnerChat` while `page_search` and `page_read` do not. Gating on `page_create` is the narrower and safer reading of the plan's own invariant that a hint "may name a tool only when the run resolved it as enabled": the fragment names `page`, and naming `page` is only honest when the create action, the one that makes a page reachable, is enabled. A run with only `page_search` enabled carries no fragment.
- **The fragment is a constant string, not a format.** The plan allows a constant capped at 200 bytes. It is 187 bytes, so the prefix is stable for prompt caching.
- **The fragment counts as a leading system message.** It is pushed inside the leading block and increments `leading_system_messages`, which is the counter the trusted-context insert uses to find its slot. The two index-pinned tests at the old `main.rs:30683` and `main.rs:35895` were updated deliberately for the new sequence rather than widened to accept any order, as the plan's work package A requires: the model-UI block stays at index 1, the pages fragment takes index 2, and the user message follows.
- **The Save as page action is a visible button beside Copy**, not an item in the Response-actions dropdown, so it is reachable in one click without a second menu interaction.
- **The body of the saved page is `messageCopyText` output, so a widget or chart fence becomes a summary.** This follows the plan and the existing Copy behavior, and it is what keeps raw model JSON out of a stored page.
- **The plan's `docs/local-operations.md` update was not needed.** That file documents connections, scheduled tasks, notifications and provider privacy; it has no troubleshooting section about page discovery, and the hint changes nothing an operator would look up there.
- **The browser gate runs the page-create payload through a new mock fixture.** The live `page_create` result is a provider-bound message and is not persisted as a database row, so the only way to assert the payload the model received end to end is through a provider that records it. The `page-create-model` fixture echoes the tool result into its answer, which the gate parses and then follows.

## Known risks and limits

- **The live model needed one discovery round.** The hint did not make the `page` wire core; the model still called `tool_search` before it could call `page`. The hint made the category nameable, and one extra provider round followed. A run whose model ignores the hint behaves exactly as it did before, so the owner action is the guaranteed path and the hint is the improved path.
- **The live model's choice between creating and reading a page is its own.** The first run created the page; the second run, finding that the page already existed, read it and pointed the owner at it instead of writing a duplicate. Both runs reached the page wire unprompted, which is what the hint is for; which action the model then takes is not bounded by this milestone.
- **The live run created a page with the title "Momo" and appended the body in a second call.** The model chose a short title rather than the conversation title; nothing in the milestone controls that, and the plan does not ask for it.
- **The Save as page notice does not refresh the Space tree.** The link opens the page directly by id, which the gate asserts, but the Pages tree in the sidebar is not reloaded by the action.
- **The full server suite still reports load-sensitive timing failures.** The `memory_eval::long_horizon::long_horizon_standard` flake is recorded in the M003 closure, and the two async failures are the same class. All three reproduce at the baseline commit `dee154c` with none of this milestone's changes present, so none of them is caused by M004; each passes in isolation. The underlying cause is a hard 5-second `wait_for_run` timeout against a suite that runs 1,129 tests at once, and that bound is a pre-existing test-harness limit, not a milestone defect.
- **Browser evidence is Chromium only**, at the default desktop viewport for Space M004 and at 1440 and 390 pixels for In-chat UI M008.
