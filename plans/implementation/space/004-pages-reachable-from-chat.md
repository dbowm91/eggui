# Space M004 - Pages reachable from chat

Status: **closed** (2026-12-06). Corrective to [M002](002-agent-authorship-and-page-chat.md): the page tools work and a model asked directly will use them, but an ordinary "turn this into a page" request did not reach Pages at all. Implemented at `98e6c78`, `9fe4b0f` and `4147f31`; see the [closure record](../../closure/space/004-status.md). Promoted from `proposed` after an evidence review the same day corrected the page-entry count (seven, not six), two line references, and the channel the hint belongs in; both hard dependencies are closed.

Repository baseline: `dee154c` (branch `feat/reconcile-agent-web-memory-20261122`, clean tree on 2026-12-06). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Applicable ADRs: [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md) (pages), [ADR-0038](../../adrs/ADR-0038-progressive-tool-exposure.md) (progressive tool exposure; decisions 2 and 6 are load-bearing here), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog and per-tool control).

Primary class: usability and correctness of tool selection, plus one deterministic owner path. No schema, no migration and no tier change.

## 1. Objective

A request to turn written work into a page produces a page. Today it produces an in-chat chart or widget instead, because the page tools are discoverable-only and nothing in the run tells the model that Pages exist. The fix has two halves: tell the model, when it is allowed to use them, that Pages exist and how to load them; and give the owner a deterministic action that turns a message into a page without asking a model at all.

This milestone does not change the tool tiers. ADR-0038 decision 2 makes core membership a property of the run protocol, not of popularity, and moving `page_create` into round 1 would contradict it. The hint and the button make the existing tier reachable.

## 2. Readiness and dependencies

HARD: Space M002 closed (the page tool family, the revision protocol, the page-scoped conversation) and Space M003 closed (schema 66). INTERFACE: the resolved `ToolSet` and its `core_wires` advertisement (`crates/eggui-server/src/tools/mod.rs:243-253`); the conditional system-fragment channel already used for charts (`model_ui_system_prompt`, `crates/eggui-server/src/main.rs:147`, pushed at `main.rs:10290-10292`); `messageCopyText` (`web/src/lib/markdown-segments.ts:159`); `POST /api/v1/pages` (`main.rs:1250`) taking `CreatePageInput { parent_id, title, body_md }`; `page_path_tool_json` (`main.rs:3702`) and `PAGE_MAX_DEPTH = 5` (`crates/eggui-store/src/lib.rs:12368`); `PAGE_MAX_TITLE_CHARS = 160` (`eggui-store/src/lib.rs:12370`); `SpacePage.svelte` and the chat message action bar. OPERATIONAL: one live provider run per acceptance case, and a Chromium browser gate.

## 3. Inspected current-state evidence

- Live run A, 2026-12-06 (conversation `70b949c8-aa56-4f0c-9152-f6ef33b86971`, run `fc0d9903-0957-4015-b096-88ea2d629131`, model `muse-spark-1.3-contributor`): the request was "Here are three facts about my cat ... Turn this into a page for me." The run completed with `events: []` - **no tool call at all** - and the assistant reply carried a `chart` fence and a structurally valid `ui` fence. The `pages` table stayed at one row, so no page was created. This is the reported defect, reproduced end to end.
- Live run B, same day (conversation `a3ef075a-1c5b-4a1d-835d-2ee1c551d59d`, run `ad7e7a36-2415-4295-bda7-4387c81c86ed`): when told to call `tool_search` and then `page`, the run recorded `loaded page` (phase `discovery`) and `page_create - page created` (phase `tool`), and wrote page `12c040fa-6514-433e-809d-3c06eca3f3bc` at revision 1 with a 159-byte body. The mechanism is sound; selection is the defect.
- All **seven** page entries are `ToolTier::Discoverable` with `core_on: SurfaceMask::NONE` (`crates/eggui-server/src/tools/catalog.rs:743-874`: `page_search`, `page_read`, `page_propose_revision`, `page_create`, `page_append`, `page_replace_section`, `page_attach`). `ToolSet::core_wires` advertises only entries where `is_core_on` holds (`tools/mod.rs:243-253`), and ADR-0038 decision 6 says the advertised set resets per run, so even after a successful discovery the next turn starts from the core set again. `page_create` is `SurfaceMask::CHAT` plus `Requirement::OwnerChat` (`catalog.rs:800-816`), so the resolved set already refuses it outside an owner chat; the hint needs no rule of its own beyond the resolved set.
- ADR-0038 consequences say a model that never sees the remaining tools "is told they exist". Today the only telling is the generic `tool_search` description (`crates/eggui-server/src/tools/discovery.rs:231`) and the `tool_not_advertised` refusal (`discovery.rs:258`), which only fires after a call. No run text names Pages, Markdown pages, or the `page` wire. The model cannot ask for a category it has never heard of.
- The run already teaches one artifact capability and no other. When `model_ui` is on, `MODEL_UI_SYSTEM_PROMPT` (`main.rs:107`) is pushed as a system message (`main.rs:10290-10292`) telling the model that "optional in-chat charts and native widgets" exist and how to use them. Nothing in that channel mentions Pages. The model was not inventing an answer when it produced a `chart` and a `ui` fence for "turn this into a page": it reached for the only artifact capability the run had taught it. This is the mechanism the fix reuses rather than a new one it introduces.
- `page_create` returns `{untrusted, tool, page_id, title, revision}` (`crates/eggui-server/src/main.rs:3984`). It carries no path and no link, so a model that creates a page correctly cannot point the owner at it.
- The Space UI already owns New page and New subpage (`web/src/lib/components/space/SpacePage.svelte:283-284`), and the chat header shows a page chip only for a conversation that is page-scoped (`web/src/lib/components/chat/ChatWorkspace.svelte:129-135`). Nothing in an ordinary chat turns one message into a page.
- The failing conversation had `conversations.instructions` NULL and `runs.instructions_snapshot` NULL, and its bot instructions contain no page or widget text, so no owner-authored text is the source of the choice. The chart and `ui` fences are the artifact capabilities the run itself advertised, which is the most economical explanation for the answer and the reason the fix is the fragment that was missing rather than a different model or a stronger instruction to the owner.

## 4. Invariants and non-goals

Invariants: no tier change and no core-set change, so ADR-0038 decisions 2 and 6 stand. The advertised set still resets on every run. A hint may name a tool only when the run resolved it as enabled: `bots/brief.rs:45-48` already states that a brief must not name a tool the run may not hold, and the same rule applies here. Page text never enters a system prompt (ADR-0040). Save as page is a deterministic owner action with no model call and no provider request. Every page write still goes through the revision-checked store, and the action is disabled while a page tree is loading.

Non-goals: moving `page_*` into the core set; persisting or resuming a discovered set across runs; creating a page automatically for every assistant answer; bot-authored pages outside a refresh run; changing any page cap; a second page store, route or editor.

## 5. Expected changes

### 5.1 A capability fragment beside the chart fragment

When the resolved set holds the `page` wire, the request carries one more bounded fragment, pushed at the same site and in the same shape as `model_ui_system_prompt` (`main.rs:10290-10292`): one sentence naming the capability and the exact discovery call, for example "Pages are Markdown documents owned by this workspace. The `page` tool is not loaded yet; call `tool_search` with `{"ids":["page"]}` to load it, or with no arguments to list everything else." It is conditional on the **resolved set** and never on the `model_ui` setting, because charts and pages are different capabilities: a run with widgets off still carries the pages sentence, and a run without the page wire carries nothing. It is a constant string capped at 200 bytes, which keeps a stable prefix for prompt caching, and it names no tool the run does not hold (§4).

### 5.2 Save as page on a message

An assistant message gains a Save as page action. It builds the body with `messageCopyText`, which returns the source unchanged when the message holds no chart or `ui` segment and otherwise replaces each fence with its summary instead of raw JSON, then posts `CreatePageInput { title, body_md }` to `POST /api/v1/pages` (`main.rs:4873`) and shows the created title, revision and a `#/space/pages/<id>` link with a notice that the page is in Pages. The title defaults to the conversation title, truncated to `PAGE_MAX_TITLE_CHARS` (160) before it is sent because the store refuses a longer one, and falls back to the first line of the body when the conversation has no title. The action is disabled while pending, refuses an empty body, and reports a typed failure without replacing the message. The server builds the page id and path; the client never sends one.

### 5.3 The create result carries the location

`page_create` adds `path` and `url` to its existing payload (`main.rs:3984`, which today returns `{untrusted, tool, page_id, title, revision}`). `path` reuses `page_path_tool_json` (`main.rs:3702`), whose rows are `{id, title}` and are bounded by `PAGE_MAX_DEPTH = 5`; `url` is the hash route `#/space/pages/<id>` built from the same id, with the id percent-encoded. A five-level path of 160-character titles stays far inside the existing tool payload bound, so no new cap is needed and no new tool, action or argument is added. The server emits a route, never an absolute origin: the app is local-first and its port is not fixed.

### 5.4 Documentation

Update `architecture/space.md` to describe how a chat reaches Pages, and `docs/local-operations.md` if the hint changes a troubleshooting section. Record the measured hint size and the discovery round it costs in the closure record.

## 6. Ordered work packages

### A - The conditional hint

Add the fragment behind the resolved-set check at the `model_ui_system_prompt` push site. Unit tests over four shapes: an owner chat that authorizes the page wire carries it; a run whose set omits the wire carries nothing; a disabled `page_create` carries nothing; and `model_ui` off with the page wire on still carries it. Assert the 200-byte cap. Existing tests pin the system-message sequence by index (for example `main.rs:30683`), so update them deliberately for the new fragment rather than widening them to accept any order.

### B - Save as page

Add the message action, the client call and the result notice. Tests: fences are summarized rather than copied; a failed call leaves the message intact; a double click posts once; the link resolves to the created id.

### C - The create result

Add `path` and `url`, with a test that the payload stays bounded for a five-level path and that an invalid id cannot be injected into the URL.

### D - Live and browser evidence

Re-run the natural request on the live provider and record whether the model now discovers and creates. Run the Chromium gate for Save as page at desktop and mobile widths.

## 7. Concurrency, crash, cancel and error semantics

Save as page is one request; a crash before it lands creates nothing and the message is unchanged. Two clicks serialize on the disabled state and a duplicate creates at most one extra page, never a corrupt one. The hint adds no state and cannot fail a run. A model that ignores the hint still behaves exactly as today: the fallback is the owner action, not an error.

## 8. Migration and compatibility

No schema, no migration, no export-format change: the page tool is unchanged apart from two additive result fields, and the hint is per-run text that nothing stores. The client contract does not change. The route already exists.

## 9. Tests and verification commands

Focused: `a_page_capable_chat_carries_the_pages_hint`, `a_run_without_the_page_wire_carries_no_hint`, `save_as_page_summarizes_fences`, `save_as_page_refuses_an_empty_body`, `page_create_returns_a_bounded_path_and_url`.

Commands at implementation (not yet executed):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npx playwright test e2e/space-m004.spec.ts --reporter=line
```

## 10. Acceptance

- On the live provider, the natural request that failed on 2026-12-06 either creates a page or the owner can create it with one action; the closure record states which of the two happened, with the run id.
- The hint appears only when the page wire is authorized and is independent of the `model_ui` setting; the tests prove both the negative case and the widgets-off case.
- A created page is reachable from the message that produced it in at most one click.
- `page_create` returns a path and a URL that open the page.
- No tier, core-set or schema change; the full gates pass.

## 11. Stop conditions

Stop and re-plan if the hint can name a tool the run does not hold; if it needs the tier model changed; if page text, page bodies or conversation content enters the prompt (a capability sentence naming a tool is not page text, and is the one thing this plan does add); if it changes the number of provider rounds; if Save as page would need a new route or a provider call; or if the only way to reach Pages is another model round.

## 12. Closure evidence and handoff

A closure record at `plans/closure/space/004-status.md` with the live run ids, the resolved tool sets for the hinted and unhinted shapes, the measured hint size, the browser captures, known limits and a recommendation. On closure, update the roadmap and the registry. If the live model still ignores the hint, the closure says so and the owner action is the delivered path.