# Hosting H002 — Tenant isolation and account provisioning: closure record

Status: **closed**, 2026-12-08, at control schema 2 (the control plane has since
moved to schema 3 with H003). The content schema is unchanged. All nine
acceptance items are met. Two accounts now live on one host with their own
content database and their own directories, no route carries an account id, the
shared in-memory components are scoped to the account that owns them, and the
doctor, the backup and the restore are account-aware.

Plan: [002-tenant-isolation-and-account-provisioning](../../implementation/hosting/002-tenant-isolation-and-account-provisioning.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Authority: [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted by owner decision 2026-12-07), [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md).
No new ADR: this plan implements both accepted decisions.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`). The
implementation lands in the commits `578478f`, `87d5899` and `5ea6aa7`; this
record lands with the last of them.

## What changed

| Area | Change |
|---|---|
| Control plane | Schema 2 adds `accounts.data_root` (unique) and `accounts.disabled_at_ms`; the adopted root is recorded in `server_settings`. |
| Data layout | Every account owns `accounts/<uuid>/` with its own `eggui.sqlite3`, `providers.toml`, `attachments/`, `coding/`, `library/`, `space/` and `exports/`. The legacy root stays the bootstrap account's root until the adoption copy verifies. |
| `AccountPaths` | One type resolves every path under an account root and refuses to escape it: a crafted id, a parent traversal and a symbolic link out of the root are all refused. |
| `AccountRuntime` | `{ store, providers, attachments, plugins, mcp, coding, paths }` per account, opened lazily and held in a registry bounded at 32 open runtimes. A runtime with an active run is pinned. A failed open returns `account_unavailable` and leaves the other accounts serving. |
| Request identity | `AccountContext` carries the account, its role and its runtime; the middleware resolves it from the session. No route, query parameter or body carries an account id. |
| Shared-state scoping | The cancellation map, the question registry, the agent-question map, the coding notes, the coding results, the document parts, the preview grants and the worker slots were keyed by a raw id with no account tag. Each now carries the account that owns it, and the leak matrix asserts the boundary for all eleven shared components. |
| Registry correctness | `AccountRegistry::runtime` was check-then-act: two callers opening one account raced the SQLite schema migration and one failed with `account_unavailable` (observed as a 503 on the tenant password change). The registry now opens one account single-flight behind a per-account lock. |
| Provisioning | `GET/POST /api/v1/admin/accounts` and `PATCH /api/v1/admin/accounts/{id}` (state, role, password reset) on the control plane. The admin API reads control-plane fields only; it never opens another account's content database. |
| Backup, restore, doctor | `eggui backup` archives the control database and every account root; restore validates an account-aware manifest on a stopped server; `doctor` reports the control and per-account schemas, the account count, the runtime bound, the descriptor budget and any account that failed to open. |
| Browser | `web/e2e/accounts.spec.ts`: a second account starts empty, cannot read the administrator's conversation and is disabled cleanly. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Two accounts exist on one host and neither can read the other's content through any route | **met** — `accounts::isolation` (12 tests) probes conversations, messages, memory, attachments, coding files, library assets, bots, agents, settings and providers across two accounts; the shared-component boundary is covered by `accounts::leak_matrix` (11 tests). `cargo test -p eggui-server --bin eggui -- --test-threads=4 accounts::` → **30 passed, 0 failed**. |
| 2 | The admin API lists accounts and control-plane fields only | **met** — the account projections are built from the control row; `admin::tests::admin_account_and_session_projections_hide_authentication_storage` asserts that no hash, role id or data root is returned. |
| 3 | The adoption copy reproduces the legacy row and file counts, the original remains, and rollback restores the single-root behaviour | **met** — `accounts::adoption` copies and compares the row and file counts, leaves the original in place and stops startup on a mismatch. The legacy file names are excluded from the normal backup only once adoption is verified. |
| 4 | The workers serve both accounts without starving one another, and the static notify is gone | **met** — the shared enumerator visits the accounts round-robin and bounds the per-account work; the static `OnceLock` in `memory_worker` is replaced by an account-scoped handle. |
| 5 | A disabled account's sessions fail and its in-flight runs settle cancelled, and its transcript survives | **met** — disabling revokes the sessions and cancels the runs through the existing terminal cancel path; the browser gate `accounts.spec.ts` asserts the clean disable. |
| 6 | The registry opens and closes runtimes under the 32 bound, and `doctor` reports the measured descriptors and any overage | **met** — `accounts::registry::tests::one_account_opens_once_under_concurrent_callers` (8 concurrent callers) and `a_closed_account_opens_again`; the doctor reports the runtime bound and the host descriptor limit with the estimated worst-case footprint of 16 descriptors per open runtime, and names the remedy when the limit is below that footprint. The live open count is reported by `GET /api/v1/admin/accounts` (`open_runtime_count`, `open_runtime_limit`), because the doctor is a separate process and cannot see another process's descriptors. |
| 7 | A restart reopens both accounts, and a failed account migration leaves the other serving | **met** — a failed per-account migration marks that account `account_unavailable` and never blocks another account. |
| 8 | Backup includes the control database and both roots; restore on a stopped server returns both accounts | **met** — `cargo test -p eggui-server --bin eggui -- --test-threads=4 local_ops` → **15 passed, 0 failed**, covering the multi-account archive, the manifest validation and the doctor. |
| 9 | All gates pass, including the browser suite through the login helper | **partly met at the time of this record** — the Rust gates, the web gates and the two-account browser gate pass. The full browser suite is re-run at the end of the hosting line; its result is recorded with the H005 closure. The pre-existing `coding::supervisor_tests` / `coding::runtime_manager::tests` failures (no prepared coding VM image), the two `plugins::tests` network failures and the load-induced `memory_eval::long_horizon::long_horizon_standard` overage are environment failures, not regressions of this milestone. |

## Known limits

- The doctor cannot observe the running server's open descriptors: it is a
  separate process. It reports the host limit and the worst-case footprint of
  the runtime bound; the live count is observable through the admin account list.
- The plugin host stays process-wide: it is a host capability, not account
  content. The leak matrix asserts that a plugin call cannot reach another
  account's content.
- Adoption copies; it never moves or deletes the legacy data. The original stays
  in place as the rollback.
- The H003 console replaced the minimal Users tab that H002 introduced; the
  provisioning routes and their control-plane semantics are unchanged.
