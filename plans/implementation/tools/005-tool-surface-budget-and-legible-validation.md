# Tools M005 — A measured tool-surface budget, and validation that names its cause

Status: **closed** (2026-12-02): implemented and committed at `14bdef5`, with
[Tools M006](006-consolidate-tool-families.md) on the same commit because their files
overlap. No schema, no migration, no export change. Repository baseline `db51f89`
(schema 61). Evidence: [closure record](../../closure/tools/005-status.md), where
acceptance 1's live half and acceptance 3's activity test are recorded as gaps.

Companion plans: [Tools M006](006-consolidate-tool-families.md) (hard on this plan),
[Tools M007](007-progressive-tool-exposure.md) (hard on M006 and an ADR).
Companion research: [2026-12-02 tool-surface review](../../research/2026-12-02-tool-surface-budget-and-discovery.md).
Origin: the 2026-12-02 diagnosis of Eggbot, whose every turn ended at sequence 1 with
`invalid_connection` because its 35 provider-facing definitions exceeded a 32-tool
count guard, and the owner's direction that the ceiling is a goal rather than one
specific number.

Primary class: correctness and legibility.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable ADRs: [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog and
per-tool control this preserves), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(budgets whose semantics are unchanged).
Process: [planning process](../../003-planning-process.md) §2 and §5.

## 1. Objective

Two outcomes, one plan, because the second is how the first stays honest.

1. **No run may fail because of how many tools the catalog ships.** The provider guard
   stops counting definitions and starts measuring them: a soft budget that the default
   matrix must fit, and the existing request ceiling as the only hard stop.
2. **A request-shape failure names its cause.** `InvalidProfile` currently covers both
   "this connection profile is unusable" and "this request is malformed", so a schema
   problem is reported, classified and retried as a connection fault. The two are split.

The plan does not trim tools, merge tools or hide tools. It makes the surface
measurable and makes its failures legible.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** `validate_chat_request` and `ProviderError`
  (`crates/eggui-integrations/src/openai.rs:1009`, `:145`), the definition builder
  (`crates/eggui-server/src/main.rs:6434`), the plugin and MCP append
  (`:17084`, `:17093`), the wake retry table
  (`crates/eggui-store/src/bot_wake_retry.rs:12`), the newest-wake query
  (`crates/eggui-store/src/lib.rs:7047`), and the Tools page summary
  (`web/src/lib/components/settings/ToolsSettings.svelte:79-80`).
- **Operational:** the tree is committed before the closure record is written
  (`plans/003-planning-process.md` §5).

## 3. Inspected current-state evidence

- The guard: `if tools.is_empty() || tools.len() > 32` returns
  `ProviderError::InvalidProfile` (`openai.rs:1037`). It sits beside a 1 MiB body
  check (`:1059`, constant `:14`), a 2,048-byte description check (`:1047`) and
  per-tool/per-message checks (`:1039-1052`, `:1065`), all returning the same error.
- The measured failure: a bot resolves 36 ids including the `plugin` family, which is
  35 definitions; an ordinary chat resolves 20 ids, 19 definitions. 10 of 10 runs
  carrying an agent id failed, 171 ordinary runs completed. The failing run's only
  event is `{"type":"failed","code":"invalid_connection"}` at sequence 1.
- The cost is real but bounded: nine browser definitions cost 1,049 input tokens
  (5,323 to 4,274 on two otherwise identical conversations), about 117 each, re-sent
  on every round because `main.rs:17079` rebuilds `tools` per request.
- Owner-added definitions are appended after resolution and never counted:
  `plugin_tool_definitions` (`main.rs:17084`) and `mcp_tool_definitions`
  (`:17093`), at up to 64 per plugin (`crates/eggui-server/src/plugins.rs:50`),
  eight plugins (`:49`), and 64 per MCP server
  (`crates/eggui-server/src/mcp/config.rs:34`, refused above that at
  `mcp/mod.rs:485`). The per-source caps do not bound their sum.
- The one error surface: `ProviderError::InvalidProfile`
  (`openai.rs:145`) -> `invalid_connection` (`:159`) -> "Check the connection URL
  and settings." (`:174`); mapped to HTTP 400 at `main.rs:18865`. The wake policy
  retries it (`bot_wake_retry.rs:12`, `:55`) and the sidebar's newest-wake query
  does not consider it (`crates/eggui-store/src/lib.rs:7047`, called from
  `crates/eggui-server/src/bots/mod.rs:233`).
- The Tools page shows a count, not a cost: "N of M active for a new chat"
  (`ToolsSettings.svelte:79-80`).
- Context already uses the pattern this plan needs: a 900 KiB budget
  (`main.rs:92`), a preflight (`:17023`) and a recovery path behind
  `context_too_large`, rather than a count that aborts.

### Why the existing tests missed the defect

Catalog completeness asserts that every entry yields exactly one definition with the
same name (`main.rs:39289`); it asserts shape, never size. Availability tests assert
which tools are on for a given fact set, never how many or how large the result is. The
wake tests inject `invalid_connection` as a literal (`bots/dream.rs:1141`, `:1173`)
and therefore can never fail on the validation that produces it. No test starts a run
with the maximum default surface.

## 4. Invariants and non-goals

**Invariants.**

- The default matrix — every hard fact true, no owner override, no plugin and no MCP
  definition — fits the soft budget, and a test proves it.
- A surface that is over the soft budget still runs. The soft budget is a goal, not a
  gate.
- The request body ceiling stays the only hard size stop, and it is derived from the
  existing `MAX_CHAT_REQUEST_BYTES`, not invented.
- A profile that genuinely fails `connection.validate()` or endpoint resolution is
  still `invalid_connection`.
- A request-shape failure carries its own code and names the offending definition or
  the measured size.
- The security model is untouched: surface masks, hard requirements, capability
  grants, MCP approval and per-tool settings.
- Nothing is silently dropped from a run's schema by this plan.

**Non-goals.** Consolidating tools (M006) or exposing them progressively (M007).
Raising, lowering or removing `MAX_CHAT_REQUEST_BYTES`. Changing any tool description,
schema or catalog entry. Changing provider support or connection settings. Changing the
wake schedule.

## 5. Expected changes

### Code

- `crates/eggui-integrations/src/openai.rs`
  - `ProviderError` gains request-shape variants beside the untouched
    `InvalidProfile`: `InvalidModel`, `InvalidMessages`, `InvalidToolDefinition`
    (carrying the offending tool name), `ToolSurfaceTooLarge` (carrying the measured
    bytes and the hard ceiling) and `RequestTooLarge`. `code()` and `user_message()`
    give each one a distinct string.
  - `validate_chat_request` returns them instead of `InvalidProfile`; the count check
    is deleted.
  - A hard ceiling on the serialized `tools` array alone, derived as a share of
    `MAX_CHAT_REQUEST_BYTES`, returns `ToolSurfaceTooLarge`.
- `crates/eggui-server/src/main.rs`
  - The round measures the serialized definitions once, after the plugin and MCP
    append, and passes the measurement to the run state.
  - An over-soft-budget run appends one `tool_activity` event for the run, naming the
    count, the bytes and the budget. The phase string is free-form
    (`eggui_core/src/lib.rs:94`), so no contract change is needed.
  - The provider-error status map (`:18865`) gains the new variants.
- `crates/eggui-store/src/bot_wake_retry.rs`
  - `tool_surface_too_large`, `invalid_tool_definition`, `request_too_large`,
    `invalid_model` and `invalid_messages` are terminal (`Some(false)`).
- `crates/eggui-store/src/lib.rs:7047`
  - The newest-wake query also reports `tool_surface_too_large` so a bot whose binding
    cannot produce a valid request is visible in the sidebar rather than retried into
    silence.
- `crates/eggui-server/src/tools/routes.rs`
  - `page_payload` measures the preview surface once (the same builder and serializer the
    round uses) and `payload` gains one `surface` object carrying `definition_bytes`,
    `soft_bytes` and `hard_bytes`. No new route and no new fetch.
- `web/src/lib/components/settings/ToolsSettings.svelte`
  - The existing summary line gains the measured size against the soft budget for a new
    chat, and an over-budget state. No new route, no new fetch: the page payload already
    carries the catalog (`/api/v1/tools`).

### Storage, protocol, security

No database schema, no migration, no export change. New error codes are free strings
(`ApiError.code: String`, `crates/eggui-core/src/lib.rs:16`), and neither
`schema/client-api.schema.json` nor `web/src/lib/client-api.generated.ts` enumerates
them, so the codes alone change no contract. The Tools page's measurement does:
`ToolList` gains one additive `surface` object, so the checked-in schema and the
generated types are regenerated with `cargo run -p eggui-core --bin client-api-schema`
and `npm --prefix web run generate:client-api-types`, and
`npm --prefix web run check:client-api-types` fails until they match. No route, bind or
capability changes.

## 6. Ordered work packages

**WP1 — Split the error.** Add the variants, codes and messages; convert every
`validate_chat_request` and `validate_chat_message` return; delete the count check.
Deliverable: each malformed-request class has its own code and a test.

**WP2 — Measure the surface and set the budget.** In a test, construct the maximum
default surface (every hard fact true, default settings, no plugin or MCP definitions),
serialize it, and record the byte count. Set the soft budget to at least twice that,
and the hard array ceiling as a fraction of `MAX_CHAT_REQUEST_BYTES`. Deliverable: the
two constants, their derivation in a comment, and the measured number in the closure.

**WP3 — Enforce softly and refuse hard, legibly.** Over the soft budget, run and record
one activity event; over the hard ceiling, refuse before the spawn with
`tool_surface_too_large` naming the measured bytes, the ceiling and the three largest
definitions. Deliverable: both paths and their tests.

**WP4 — Make the failure visible.** Retry table, newest-wake query, and the Tools page
summary line. Deliverable: an exposure failure is terminal, visible in the sidebar, and
visible in Settings before it happens.

**WP5 — The regression test the old suite never had.** "The maximum default surface
starts a run": resolve the maximum default set, build its definitions, and assert the
request passes validation and the surface fits the soft budget. Deliverable: a test
that fails on the pre-M005 tree.

Each package is independently verifiable and lands in order; WP1 does not need WP2, but
WP3 needs both.

## 7. Crash, cancel, error and concurrency semantics

- The budget is computed from the round's resolved set, which is fixed at dispatch; a
  settings change during a run applies to the next run, as today.
- The over-budget activity is emitted once per run, guarded by run state, so a
  multi-round run does not repeat it per round.
- A hard-ceiling refusal happens before `stream_chat_task` spawns, so no partial
  stream, no partial message and no orphan wake exist.
- A wake whose run fails this way is settled `failed` with the new code; the retry
  table makes it terminal, so a misbinding cannot consume the entire daily allowance.
- Concurrent read-only tool execution, the handler table and the budget classes are
  untouched; the measurement is pure and takes no lock.

## 8. Migration and compatibility

No schema, no data migration, no export format change. Behavioural changes: a surface
that used to be refused at 33 definitions now runs; a body over 1 MiB reports
`request_too_large` instead of `invalid_connection`; a bot that failed with
`invalid_connection` and is re-run may now succeed. Older clients display the message
string, which stays human-readable.

## 9. Focused tests

- The maximum default surface resolves, fits the soft budget and passes
  `validate_chat_request`.
- 33, 35 and 64 definitions each pass validation (the count no longer matters).
- A tools array over the hard array ceiling returns `tool_surface_too_large`, and its
  message names the three largest definitions.
- A body over 1 MiB returns `request_too_large`, not `invalid_connection`.
- A tool with a non-object schema, a name over 128 bytes or a description over 2,048
  returns `invalid_tool_definition` naming that tool.
- A profile with an invalid base URL still returns `invalid_connection` (the guard
  that must not regress).
- The retry table maps every new code to `Some(false)` and keeps the existing
  classifications.
- The newest-wake query reports a `tool_surface_too_large` failure and still ignores
  an unrelated failure code.
- The Tools page payload carries the measured size and both budgets, the summary renders
  them, and the checked-in schema and generated types match the server's output.

## 10. Broad tests and verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-integrations -- --test-threads=1
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
cargo run -p eggui-core --bin client-api-schema
npm --prefix web run generate:client-api-types
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate for the Tools page change: the existing settings mobile spec plus one
capture at 1280 and 390 showing the summary line, because this plan touches a rendered
string. No live provider run is required for any acceptance item.

## 11. Docs

- `architecture/tools.md`: the budget rule — a soft goal the default matrix must fit, a
  hard ceiling derived from the request bound, and the rule that an exposure failure is
  never reported as a connection failure.
- `plans/subsystems/tools-roadmap.md` and `plans/registry.md`: M005's status on
  closure.
- `plans/research/2026-12-02-tool-surface-budget-and-discovery.md`: the measured
  numbers this plan produces, when they differ from the estimates.

## 12. Acceptance

1. A surface of 35 definitions — the one that broke Eggbot — starts a run and reaches
   the provider.
2. The maximum default surface fits the soft budget, proven by a test.
3. An over-budget surface runs; one `tool_activity` event records the count, bytes and
   budget.
4. An over-ceiling tools array or request body returns `tool_surface_too_large` or
   `request_too_large`, never `invalid_connection`.
5. Every new code is terminal in the wake retry table and visible in the newest-wake
   query.
6. The Tools page shows the measured size against the budget at 1280 and 390.
7. The full Rust and web gates pass, and the regenerated client contract is green.

## 13. Stop conditions

- Stop if the soft budget cannot be stated without a provider-specific tokenizer; the
  budget is bytes, and the plan does not guess tokens.
- Stop if measuring the surface requires a second full serialization per round and the
  cost is measurable in a latency test; cache it at definition-build time instead.
- Stop if the hard ceiling cannot be derived from `MAX_CHAT_REQUEST_BYTES` without
  changing that constant.
- Stop if any change would drop a tool from a run's schema; that is M006 or M007.
- Stop if the fix requires touching the security model — a merge or a budget must never
  widen a capability.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the exact
commands and results, the measured maximum default surface and the chosen constants with
their derivation, the browser captures, and the known risk that the soft budget is
advisory. Update the Tools roadmap and the registry. Handoff: M006 becomes ready when
this closes; M007 remains blocked on M006 and on an ADR.
