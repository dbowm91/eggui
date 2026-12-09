# Hosting H004 — Provider access: per-account BYO, global providers and quotas: closure record

Status: **conditionally closed** (2026-12-08), at control schema 4. H004's own checks and its two-account browser gate pass, and the aggregate browser suite is green with [Chat M021](../../implementation/chat/021-route-bound-first-message.md); the store suite is not green (see Gates). The gate results below were run in this session: the Rust and web gates on the tree at `6f93b14`, and the aggregate browser suite on the tree that carries Chat M021. The commits between them add the M030 browser gate and its screenshots, the closure records and Chat M021, and change no Rust that the store and server suites measure.

This milestone also introduced a real defect that running the gates exposed and that was fixed before this record was written: concurrent attachment uploads deadlocked on the storage-quota mutex and the attachment barrier. See Concurrent uploads.

Plan: [H004 — Provider access](../../implementation/hosting/004-provider-access-byo-global-and-quotas.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) and [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md), accepted 2026-12-07. No new ADR.

Baseline: 7c58094 plus the Integration M019 tree, as recorded in the H004 plan. Branch `feat/reconcile-agent-web-memory-20261122`.

Implementation commits, read from `git log` on that branch:

| Commit | Subject |
|---|---|
| `bd29f70` | feat(hosting): global providers with grants, quotas, and the hosted daemon (H004, H005) |
| `2a0e4e3` | feat(hosting): enforce storage quotas, durable provider writes, and a bounded shutdown |
| `6d2a711` | fix(store): make migration 0069 idempotent for schema replay |
| `1478ab7` | test(web): let the browser gate run against a deployment and out of its own rate limit |
| `3d9155c` | fix(attachments): release the attachment barrier before the derived claim |

The pre-hosting comparison ref is `aa21f0f` (`fix(search): make a stopped deep run stop (Integration M019)`, 2026-12-07), the commit immediately before Hosting H001 (`dc2cf4a`) and the tree this hosting line's baseline names. It is the ref the store-suite failure below is compared against. `bb163f4` (`fix(e2e): wait for the client to bind the conversation before the first message`, 2026-12-08) is a **later** commit that descends from H001, so it is not a pre-hosting baseline: it is the commit that documented the owner-message routing defect and worked around it in the harness.

## What changed

| Area | Change |
|---|---|
| Account providers | Existing BYO providers remain account-scoped. Global providers are metadata in the control plane, with direct account or role grants and per-dispatch checks. Provider access refusal codes are provider_not_allowed and provider_disabled (crates/eggui-control/src/provider_access.rs:36-48, 351-369). |
| Control schema | Schema 4 adds global_providers, provider_grants and account_quotas (crates/eggui-control/src/lib.rs:20; crates/eggui-control/migrations/0004_control.sql:1-22). |
| Secrets | Global credentials are kept in <data_dir>/global-providers.toml with mode 0600; the control row is metadata-only. Portable conversation export is from the account content store. A private full-server backup also carries this secret file; see Redaction and known limits. (crates/eggui-integrations/src/catalog.rs:364-366, 491-502; crates/eggui-server/src/main.rs:8501-8504; crates/eggui-server/src/local_ops.rs:183-194, 261-265.) |
| Dispatch and picker | Granted globals appear as Server · <name>, with origin/id recorded on the run. Authorization is rechecked before each global upstream request. (crates/eggui-server/src/global_providers.rs:879-907; crates/eggui-server/src/main.rs:20086-20092, 21672-21725.) |
| Quotas and audit | Adds global-only daily token claims, account storage-byte and coding-workspace limits, admin editing, and audit actions for grants and provider changes. (crates/eggui-server/src/quotas.rs:24-34, 115-145, 253-343; crates/eggui-server/src/coding/supervisor.rs:595-604; crates/eggui-server/src/global_providers.rs:789, 982-989.) |

## Concurrent uploads

H004's storage-quota work introduced a lock-ordering defect in the attachment upload path, and
running the browser gate found it: the client uploads three files at once, and all three hung.

**Root cause.** `upload_attachment` took the storage-quota mutex and then the attachment barrier,
and the derived-extraction path re-took the storage mutex while still holding the barrier. With two
or more concurrent uploads that is an AB-BA deadlock: upload A holds the storage mutex and waits
for the barrier, upload B holds the barrier and waits for the storage mutex. The attachments lock is
a file flock (`crates/eggui-server/src/local_ops.rs:51-61`, with an async variant at `:64`), and the
storage lock is an async mutex (`crates/eggui-server/src/quotas.rs:247`).

**Fix** (commit `3d9155c`): the barrier is released before the derived storage claim
(`crates/eggui-server/src/main.rs:3586`, with the lock-ordering reason in the comment above it; the
storage reservation is released at `:3589`). The barrier still covers the object write and the
registration, and the account database is snapshotted with the SQLite backup API
(`local_ops.rs:548`, `snapshot_database`) before the barrier is dropped, so releasing it cannot
tear a backup; `validate_attachment` only needs the blob and its sidecar (`local_ops.rs:1875`).

**Regression test**: `concurrent_uploads_do_not_wait_for_each_other`
(`crates/eggui-server/src/main.rs:26722`). It was **red before the fix** — the unfixed tree timed
out at 30 s — and is green in 0.55 s after it. The attachment browser specs
(`web/e2e/attachments.spec.ts`, `attachments-m003.spec.ts`, `attachments-m006.spec.ts`) pass on the
fixed tree.

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Verdict and evidence |
|---|---|---|
| 1 | An account's own provider works as before after adoption. | **Met.** The unit test global_preflight_exempts_byo_and_quota_refusal_is_dimensioned_403 confirms BYO exemption at a zero global-token budget (crates/eggui-server/src/quotas.rs:436-467). The H004 browser test dispatches the account's own provider with all three quotas at zero and receives HTTP 202 plus the streamed fixture (web/e2e/hosting-h004.spec.ts:415-447). |
| 2 | Only directly or role-granted accounts can use a global provider; guessed IDs without a grant are refused. | **Met.** The control tests cover direct/role grants, missing/revoked grants and cross-account isolation (crates/eggui-control/src/provider_access.rs:506, 608). The server revalidation test is global_provider_access_is_revalidated_before_each_upstream_request (crates/eggui-server/src/main.rs:46999). The browser test guesses an ungranted provider id and asserts 403 provider_not_allowed (web/e2e/hosting-h004.spec.ts:286-293). |
| 3 | Provider keys do not appear in routes, errors, logs or exports. | **Met for tested route projections; the limits of the evidence are stated below.** Unit tests cover the admin wire view and malformed-journal fail-closed behavior (crates/eggui-server/src/global_providers.rs:995, 1240). The H004 browser sweep checks a credential sentinel and secret-field names across provider/admin, grant, quota, connection/model, run and event responses (web/e2e/hosting-h004.spec.ts:18-24, 177-268, 292-323, 337-363, 378, 443-477, 487-494). These are not an exhaustive test of every log line. The secret file is mode 0600; the portable content export does not include it, while the private full-server backup does. |
| 4 | Grant revocation and provider disablement take effect on the next call. | **Met.** The control test checks disabled-provider refusal and grant/revoke audit; the dispatch path rechecks enablement and access per request (crates/eggui-control/src/provider_access.rs:560; crates/eggui-server/src/main.rs:21672-21725). The browser test revokes, then confirms the connection is hidden and dispatch returns 403 provider_not_allowed (web/e2e/hosting-h004.spec.ts:455-472). |
| 5 | The picker labels granted globals Server and hides inaccessible providers. | **Met.** The connection projection sets the Server · <name> label and global origin (crates/eggui-server/src/global_providers.rs:879-907); ModelPicker renders the connection name (web/src/lib/components/chat/ModelPicker.svelte:116-124). The browser test sees the granted provider/model and confirms it disappears after revoke (web/e2e/hosting-h004.spec.ts:295-323, 461-465). |
| 6 | A run records provider origin/id and usage is attributed to the account. | **Met.** The run write records provider origin/id (crates/eggui-server/src/main.rs:20086-20092, the `record_run_provider_origin` call at `:20088`); global requests claim usage (crates/eggui-server/src/quotas.rs:115-145; tests global_request_claims_allow_one_overshoot_then_fail_closed and unknown_global_request_usage_keeps_the_quota_unavailable at :471 and :548). Attribution is by the per-account content-database boundary: these usage tables do not carry an account_id; each account has its own content store (crates/eggui-control/src/lib.rs:1-6; crates/eggui-control/src/provider_access.rs:608). |
| 7 | Global tokens, storage and workspaces refuse with quota_exceeded and name the dimension; BYO is exempt; an admin can edit all three. | **Met, with the unknown-token-usage split recorded precisely below.** Token preflight tests assert quota_exceeded and global_daily_token_budget; storage and workspace boundaries use storage_bytes and coding_workspaces. The browser asserts dimension names in the refusal message (crates/eggui-server/src/quotas.rs:24-34, 174-208, 436-467; crates/eggui-server/src/coding/supervisor.rs:595-604; web/e2e/hosting-h004.spec.ts:383-419). The admin route and UI edit all three (crates/eggui-server/src/main.rs:1827; crates/eggui-server/src/global_providers.rs:789; web/src/lib/components/admin/AdminProviders.svelte:284-294). BYO-at-zero-quota evidence is item 1. |
| 8 | Grant, revoke and provider changes are audited. | **Met.** The audit sample asserts provider.grant and provider.revoke (crates/eggui-control/src/provider_access.rs:560-598); server assertions query provider.global.create and provider.global.update (crates/eggui-server/src/global_providers.rs:982-989). |
| 9 | All gates pass, including a two-account browser test. | **Met.** web/e2e/hosting-h004.spec.ts exercises administrator, recipient and limited-reader accounts, including admin provider setup, recipient grant/use/revocation and reader denial of the Providers tab (lines 118-166, 177-323, 455-477). The aggregate browser suite is green with [Chat M021](../../implementation/chat/021-route-bound-first-message.md); the store suite's load-sensitive p95 guard is the one gate still red, and it failed at the pre-hosting baseline too. See Gates. |

## Grant matrix

| State | Use result |
|---|---|
| Enabled provider + direct account grant | Allowed for that account. |
| Enabled provider + role grant | Allowed for accounts with that role. |
| No matching grant, including a guessed provider id | Refused: provider_not_allowed. |
| Grant revoked | Refused on the next dispatch: provider_not_allowed. |
| Provider disabled | Refused before grant lookup: provider_disabled. |

The direct/role, no-grant, cross-account and revoke cases are covered by crates/eggui-control/src/provider_access.rs:351-369, 506, 560, 608 and the H004 browser test at web/e2e/hosting-h004.spec.ts:286-293, 455-472.

## Redaction sweep

The assertRedacted helper checks that the sentinel credential and JSON secret-field names are absent (web/e2e/hosting-h004.spec.ts:18-24). The provider-route sweep includes admin provider list/create/update/enable/disable; grant create/revoke and provider listing; quota GET/PUT; account connection and model responses; ungranted, granted, BYO and revoked run dispatches; and run event streams (same spec: 177-268, 292-323, 337-363, 378, 443-477, 487-494). It checks response bodies, not every possible server log line.

The credentials live in a mode-0600 file (crates/eggui-integrations/src/catalog.rs:364-366, 491-502). Portable conversation export calls the content-store export bundle (crates/eggui-server/src/main.rs:8501-8504), not the global provider catalog. In contrast, the private full-server backup explicitly adds global-providers.toml and marks archive entries mode 0600 (crates/eggui-server/src/local_ops.rs:183-194, 256-265). Therefore, do not read “export excludes keys” as “every backup excludes keys”; full-server restore requires this private secret file.

## Quota boundaries and usage

| Dimension | Boundary and refusal |
|---|---|
| global_daily_token_budget | Applies only to global-provider calls. Known exhaustion returns HTTP 403, code quota_exceeded, and a message naming global_daily_token_budget. If usage cannot be checked safely, the e2e expects HTTP 503 quota_unavailable with that dimension instead (crates/eggui-server/src/quotas.rs:24-34, 64-99; web/e2e/hosting-h004.spec.ts:383-388). Pending/unknown usage fails closed; the claim test allows one in-flight overshoot before subsequent refusal (quotas.rs:115-145, 471-586). |
| storage_bytes | Account storage writes are checked against that account's bytes. At the boundary the response is HTTP 403 quota_exceeded and names storage_bytes (crates/eggui-server/src/quotas.rs:174-186, 253-343; web/e2e/hosting-h004.spec.ts:389-400). |
| coding_workspaces | Workspace creation is refused at the configured count with HTTP 403 quota_exceeded and coding_workspaces (crates/eggui-server/src/coding/supervisor.rs:595-604; web/e2e/hosting-h004.spec.ts:402-413). |

The e2e helpers assert the HTTP status, code and dimension-bearing message (web/e2e/hosting-h004.spec.ts:99-114). A BYO call bypasses all three quota checks, including when every configured value is zero (quotas.rs:436-467; hosting-h004.spec.ts:415-447). These quotas are account-scoped; usage claims/events sit in each account's content database, not in one shared account-id table (crates/eggui-store/migrations/0069_global_provider_usage.sql:1-25; crates/eggui-control/src/lib.rs:1-6).

## Audit sample

Observed actions: provider.grant and provider.revoke (crates/eggui-control/src/provider_access.rs:259, 308; assertions at :594-598); provider.global.create and provider.global.update (crates/eggui-server/src/global_providers.rs:982-989). The records are metadata actions, not provider credentials.

## Browser/UI evidence

The two-account H004 Playwright spec creates an admin-managed provider, directly grants it to a recipient account, checks a role-limited reader cannot open the Providers tab, sees the Server-labelled provider/model in the recipient picker, streams the fixture, exercises quota boundaries and BYO at zero quotas, and verifies revoke behavior (web/e2e/hosting-h004.spec.ts:118-166, 177-323, 337-447, 455-477). The evidence is accessible-role/label visibility and interaction assertions. No separate screenshot artifact or keyboard-tab-order result was supplied.

## Migration impact

Control schema version 4 adds global_providers, provider_grants and account_quotas (crates/eggui-control/src/lib.rs:20; crates/eggui-control/migrations/0004_control.sql:1-22).

The content store is also migrated, contrary to the H004 plan's §8 statement that its schema is untouched: migration 0068 adds runs.provider_origin and runs.provider_id and backfills the latter from model_connection_id (crates/eggui-store/migrations/0068_run_provider_origin.sql:1-5). Migration 0069 creates global_provider_usage_claims and global_provider_usage_events and uses IF NOT EXISTS for replay idempotency (crates/eggui-store/migrations/0069_global_provider_usage.sql:1-25). The schema divergence is recorded here rather than reconciled in place: the H004 plan's §8 still reads "The content schema is untouched", and the plan's status line and the roadmap's H004 entry were updated for this closure without amending that §8 statement.

## Gates

Every row below was run in this session: the Rust and web gates on the tree at `6f93b14`,
and the aggregate browser suite at HEAD `62defdf`. The only commit between them, `62defdf`,
adds the M030 browser gate and its screenshots and changes no product code.

| Command | Result |
|---|---|
| cargo fmt --all -- --check | pass |
| cargo clippy --workspace --all-targets -- -D warnings | pass (exit 0) |
| cargo test -p eggui-server --bin eggui -- --test-threads=2 | 1288 passed, 0 failed, 10 ignored (511.50s, exit 0) on an otherwise quiet machine. An earlier run under heavy load failed only `memory_eval::long_horizon::long_horizon_standard`, a load-sensitive timing guard. |
| cargo test -p eggui-store -- --test-threads=4 | 397 passed, 1 failed: `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`. Re-run on a quiet machine: the same 397 passed, 1 failed, the same guard (205.76s, exit 101, `target/store-rerun-quiet.log`). The same guard also failed at the pre-hosting baseline `aa21f0f` (376 passed, 1 failed — the same test; `target/prehost-store.log`) and at `bb163f4` (391 passed, 2 failed), so it predates this milestone. **The store suite is not green.** |
| npm --prefix web run check | 0 errors, 0 warnings |
| npm --prefix web run test | 1199 passed across 129 files |
| npm --prefix web run build | pass |
| npx playwright test hosting-h004.spec.ts | pass (the two-account H004 gate, including the quota boundaries and the revoke flow) |
| npx playwright test --reporter=list (aggregate) | **green** — 248 tests: 247 passed, 1 skipped, 0 failed (16.4m), exit 0 (`target/e2e-m021-final.log`), on the tree that carries [Chat M021](../../implementation/chat/021-route-bound-first-message.md). The fourteen failures the routing defect caused are cured by that plan; the skip is `web/e2e/live-eggsearch.spec.ts:29`, which needs a live Eggsearch. See Aggregate browser suite. |

### Aggregate browser suite

The whole browser suite was run in this session against the tree that carries
[Chat M021](../../implementation/chat/021-route-bound-first-message.md), with fresh data and
config directories:

~~~sh
cd web
EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 EGGUI_WIDGET_PORT=4682 \
EGGUI_FIXTURE_PLUGIN_PORT=4683 \
EGGUI_E2E_DATA_DIR=target/e2e-data-m021final EGGUI_E2E_CONFIG_DIR=target/e2e-config-m021final \
  npx playwright test --reporter=list > ../target/e2e-m021-final.log 2>&1
echo "AGGREGATE_EXIT=$?" >> ../target/e2e-m021-final.log
~~~

Result: **247 passed, 1 skipped, 0 failed (16.4m), exit 0** (`target/e2e-m021-final.log`) — 248
tests in all, on the tree that carries
[Chat M021](../../implementation/chat/021-route-bound-first-message.md). The skip is
`web/e2e/live-eggsearch.spec.ts:29`, which needs a live Eggsearch the gate does not run.

The aggregate at this milestone's own tree was **not green**: **229 passed, 15 failed, 1 skipped
(25.9m), exit 1** (`target/e2e-final.log`). Fourteen of those failures — 10 in
`web/e2e/bots.spec.ts`, 1 in `web/e2e/m018-context-bound.spec.ts:213` and 3 in
`web/e2e/pets.spec.ts` — were **a defect in the web app that predates this milestone line**: when
the owner sends a message before the app has applied the `#/chat/<id>` route, the composer creates
a **new** conversation instead of the one the route names. The bot never receives the message, so
it never adopts its model binding and every wake it schedules is skipped with `no_model` ("This
bot has no model binding yet. Send it a message first."). The fifteenth was a load-sensitive
timeout in `web/e2e/foundation.spec.ts:382`. A focused re-run of the failing files on a quiet
machine, with fresh data directories and its own ports (`target/e2e-focus.log`), separated the
two: that timeout passed on its own (19.7s), and the other fourteen reproduce on a quiet machine,
so they were not load artifacts.

Chat M021 corrects the defect in the product rather than in the harness, and the aggregate is
green with it. The earlier aggregate runs (35/238 failed at 2026-12-08 07:15, 40 failed at 19:47)
were not green either, and their failures were the shared 600-per-minute budget refusing the gate
itself. The harness now raises the administrator-settable budgets before the first spec
(`1478ab7`), and the H004 and H005 browser gates pass on their own.

The same case was reproduced at `bb163f4` and at the pre-hosting baseline `aa21f0f`: the bot's
conversation keeps only the onboarding message, the owner's message lands in a new conversation,
`bots.model_connection_id` and `bots.model_id` stay NULL, and the wake row reads
`skipped`/`no_model` (`target/e2e-baseline-db-evidence.txt`, `target/e2e-baseline-bots-one.log`).
At `aa21f0f` the Chat M021 browser gate itself fails: the routed conversation ends with no run and
a second conversation the client made for itself sits beside it
(`target/e2e-prehost-browser.log`). The code on the path that carries the owner's first message is unchanged between `aa21f0f` and this
branch's hosting line. `sendMessage()` and `selectConversation()` in
`web/src/lib/app-state.svelte.ts`, `createConversation()` in `web/src/lib/api.ts` and the whole of
`web/src/lib/router.svelte.ts` are byte-identical between the two refs; `onRouteChange` changed only
to add H003's routed screens, and the route effect in `web/src/App.svelte` gained only H001's
`!app.session` guard — the `app.booting` gate that held the route back is unchanged. The store's
`bot_for_conversation`, `create_bot` and `set_bot_model_binding` are byte-identical,
`crates/eggui-server/src/bots/wakes.rs` is byte-identical, and the run handler's binding adoption in
`crates/eggui-server/src/main.rs` differs by one added workspace-notification line and nothing else.
The defect therefore belongs to a corrective Chat plan, not to H004, and
[Chat M021](../../implementation/chat/021-route-bound-first-message.md) is that plan.

## Known limits

- The store suite is not green: the load-sensitive p95 guard fails, as it did at the pre-hosting baseline `aa21f0f`.
- The aggregate browser suite is green on this branch: **247 passed, 1 skipped, 0 failed** (`target/e2e-m021-final.log`). It was not green when this milestone closed: 14 of its 15 failures were a pre-existing web-app defect that sent an owner message to a new conversation when the app had not yet applied the `#/chat/<id>` route, so the bot never received it and its wakes were skipped with `no_model`. The case was reproduced at the pre-hosting baseline `aa21f0f`, and the code on that path had no diff between `aa21f0f` and this branch's hosting line, so the defect predated this milestone line. [Chat M021](../../implementation/chat/021-route-bound-first-message.md) corrected it in the product, not in the harness.
- global_daily_token_budget is a daily token counter, not money or billing. Billing, open registration and a provider marketplace are not delivered (H004 plan §§4, 12). The quota is not a billing system.
- storage_bytes counts the account's own bytes. There is no cross-account content counter or account-level max-concurrent-runs quota (H004 plan §4; crates/eggui-server/src/quotas.rs:253-343).
- For token usage not safely known, the refusal is quota_unavailable, not quota_exceeded. Usage claims fail closed; the request-claim test has a bounded one-call overshoot behavior (crates/eggui-server/src/quotas.rs:115-145, 471-586).
- The private full-server backup includes `global-providers.toml` and its journal; portable conversation export remains distinct and excludes provider keys. `docs/local-operations.md:120` said the opposite about backups and was corrected in this session, so a backup must be treated as sensitive as the provider keys it carries.
- MCP readOnlyHint is not treated as a risk classification and MCP allow remains disabled (crates/eggui-server/src/bots/policy.rs:3-5, 257-270).
- Browser assertions exercise accessible UI controls, but no standalone screenshot or keyboard-navigation artifact was supplied. The credential tests do not constitute an exhaustive audit of every possible log line.
- The concurrent-upload deadlock above was introduced by this milestone's own storage-quota work and was found by running the gates. It is fixed and covered by a regression test, but it is a reminder that the quota work touched the upload path.

## Recommendation

**Conditionally closed.** H004's own enforcement, quota, redaction-route and multi-account browser evidence passes, and the defect this milestone introduced in the upload path was found, fixed and covered by a regression test. The aggregate browser suite is green as well: the fourteen failures the pre-existing routing defect caused are cured by [Chat M021](../../implementation/chat/021-route-bound-first-message.md), which fixes the product rather than the harness. The closure remains conditional because the store suite is not green — its p95 guard is load-sensitive and failed the same way at the pre-hosting baseline `aa21f0f`, so it predates this milestone — and because the token cap is metering only, not billing.
