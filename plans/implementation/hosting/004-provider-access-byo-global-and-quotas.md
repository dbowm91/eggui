# H004 — Provider access: per-account BYO, global providers and quotas

Status: **conditionally closed** (2026-12-08). Implemented at control schema 4, and the content store is also migrated by 0068 and 0069, contrary to this plan's §8 statement that the content schema is untouched; the store suite's load-sensitive p95 guard failed, as it also did at the pre-hosting baseline `aa21f0f`. A concurrent-upload deadlock that this milestone's storage-quota work introduced was found by running the gates and fixed, with a regression test. Closure record: [closure record](../../closure/hosting/004-status.md).

Baseline `7c58094` plus the uncommitted Integration M019 tree; preserve it.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted 2026-12-07), [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted 2026-12-07).
Research: [2026-12-07 hosted readiness](../../research/2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).

Primary class: capability access and secret handling.

## 1. Objective

Keep every account BYO-model, as today, while letting an administrator register
global providers whose use is granted to selected accounts or roles. Enforce the
grant at dispatch, keep keys out of every response and export, attribute usage
to the account. Bound only what the administrator is exposed to: a daily token
cap over granted global-provider use, plus admin-settable storage and
coding-workspace limits. A BYO provider is never limited by the application.

## 2. Readiness and dependencies

- **Hard:** H002 closed (per-account data roots and `AccountRuntime`).
- **Interface:** H003's `providers.global.*` permissions and admin console;
  H001's account context; the existing provider manager and model-picker
  contract.
- **Operational:** a live provider smoke is not required to close the plan's
  enforcement gates, but the existing provider tests must stay green.

## 3. Inspected current-state evidence

- Startup opens one manager from `<config_dir>/providers.toml`
  (`crates/eggui-server/src/main.rs:984`). The README documents that saved keys
  are write-only, stored unencrypted with private file permissions, and excluded
  from API responses, exports and backups.
- `AppState` holds one `providers` field (`main.rs:650`); there is no
  per-account manager and no catalogue shared by accounts.
- A run records a model connection and model id in the run row; there is no
  provider origin (`own` or `global`) and no per-account usage dimension.
- Bot budgets are per bot and per day; there is no account-level token or
  storage quota.
- The Connections page is a single-owner surface; there is no admin provider
  view and no grant table.
- H002 defines `accounts/<uuid>/providers.toml` in the layout but does not
  define its semantics; this plan does.

## 4. Invariants and non-goals

- A provider key is never returned by any route, never written to the content
  database, never copied into an export or audit, and never logged.
- A global provider is usable only while it is enabled and the account holds a
  direct or role grant; revocation is effective on the next dispatch.
- The model picker shows a permitted global provider; it never shows a provider
  the account cannot use. Hiding is not the enforcement; dispatch refuses too.
- A run records where its model came from, so usage can be attributed.
- A quota fails closed before the work starts and names its dimension. Only
  three exist: global-provider daily tokens, storage bytes and coding-workspace
  count. A call that resolves to the account's own provider is never counted and
  never refused.
- **Non-goals:** billing or prices, provider-level model allowlists beyond the
  existing model list, automatic failover across providers, shared API keys
  handed to accounts, and a public provider marketplace.

## 5. Expected changes

**Per-account BYO:** the account runtime owns `providers.toml` at its data root.
H002's adoption copies the legacy file into the bootstrap account's root; the
Connections page becomes account-scoped with no visible change to its owner.

**Global providers, control schema 4:**

```sql
CREATE TABLE global_providers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,
  base_url TEXT NOT NULL,
  discovery_url TEXT,
  enabled INTEGER NOT NULL DEFAULT 1,
  created_by TEXT REFERENCES accounts(id),
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE TABLE provider_grants (
  id TEXT PRIMARY KEY,
  provider_id TEXT NOT NULL REFERENCES global_providers(id) ON DELETE CASCADE,
  subject_type TEXT NOT NULL CHECK(subject_type IN ('account','role')),
  subject_id TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  UNIQUE(provider_id, subject_type, subject_id)
);
CREATE TABLE account_quotas (
  account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  global_daily_token_budget INTEGER,
  storage_bytes INTEGER,
  coding_workspaces INTEGER,
  updated_at_ms INTEGER NOT NULL
);
```

`global_daily_token_budget` counts only calls that resolve to a global provider,
and `NULL` in any column means no limit. `max_concurrent_runs` is deliberately
absent: the owner named only global-model, storage and per-user VM limits, and
run concurrency stays the existing technical bound rather than an account quota.

**Secrets:** global keys live in `<data_dir>/global-providers.toml`, mode 0600,
keyed by provider id, written atomically. The control row holds metadata only.
The file is excluded from portable export and from the web bundle; a backup
carries it only inside the private server archive.

**Resolution:** `resolve_connection(account, connection_ref)` returns an own or
global provider. A global ref is the id; dispatch checks account state, provider
state, grant (direct or via role), and quota, then uses the global manager. A
refused call returns `provider_not_allowed` or `provider_disabled` and writes no
provider request. The run records `provider_origin` and the provider id.

**Model picker:** the existing connection list unions own connections with
granted global providers, labelled `Server · <name>`; a global provider with
no granted model is hidden. The picker never returns a key or base URL beyond
what the existing own-connection contract already returns.

**Quotas:** the token cap is checked before each call that resolves to a global
provider, through the existing budget check path; a call to the account's own
provider is neither counted nor refused. Storage is checked on attachment,
library, space and coding writes, and the coding-workspace count is checked when
a workspace is created. The error is the existing versioned `ApiError` with
`quota_exceeded` and the dimension. An absent value means no limit, so a single
self-hosted account has none until an administrator sets one.

**Admin UI:** a Providers tab under `#/admin` (H003) lists global providers,
creates/edits/disables them, and grants or revokes by account or role. A user's
Connections page stays the BYO surface, plus a read-only "Server providers"
section for granted entries.

## 6. Work packages

1. **Per-account provider file and manager.** Move the legacy file during
   adoption, open a manager per runtime, and keep the existing key-write rules
   (0600, write-only, no response echo).
2. **Control schema 4 and secret file.** Global provider metadata, grants and
   quotas; `global-providers.toml` atomic 0600 writes; a redaction unit test.
3. **Resolution and dispatch enforcement.** The own/global ref, the grant and
   state checks, the stable refusal codes, and the run's origin/id record.
4. **Model picker union.** The account-scoped connection list, the `Server`
   label, hidden ungranted entries, and the contract test that no key or secret
   field appears.
5. **Grants API and admin UI.** Providers tab, create/edit/disable, grant and
   revoke by account or role, with `providers.global.*` permissions and audit
   entries.
6. **Quotas.** Account rows with the three dimensions, the global-only pre-call
   token check, storage and workspace checks, admin editing and the
   `quota_exceeded` contract. No concurrency quota.
7. **Tests and docs.** Cross-account isolation, revocation immediacy, key
   redaction, quota boundaries, a provider smoke against the existing test
   double, and the local-operations update.

## 7. Crash, cancel and concurrency semantics

A global provider write and its secret-file write are ordered so a crash leaves
either the old pair or the new pair; a metadata row without a secret is treated
as disabled and named in `doctor`. A grant revocation is a single row delete
and takes effect on the next dispatch; an in-flight call continues to its
terminal event, because cancelling a provider stream is the run's cancel path,
not the grant's. Quota checks are atomic per call claim; two concurrent
calls cannot both pass the same remaining global-token allowance beyond the
existing one-call overshoot bound. A global provider used by two accounts has two usage
attributions, never one shared counter.

## 8. Migration and compatibility

The content schema is untouched; control schema moves 3 to 4. The legacy
`providers.toml` is copied into the bootstrap account root and the original is
left in place as part of the H002 rollback. An install with no global providers
behaves exactly as today for its single account. A control database at v4 is
refused by an older binary.

## 9. Tests and verification

Focused: grant resolution matrix (account, role, none, disabled, revoked);
secret redaction across every provider route and the model picker; quota
boundaries for global tokens, storage and coding workspaces, including the case
where every cap is reached and a BYO call still proceeds; origin attribution on a run; admin
grant audit. Browser: create a global provider, grant it, see it in a second
account's picker, revoke it and see `provider_not_allowed`; a user without
`providers.global.write` cannot open the Providers tab.

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 provider
cargo test -p eggui-server --bin eggui -- --test-threads=4 quota
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. An account's own provider works exactly as today after adoption.
2. A global provider is usable only by a directly or role-granted account; an
   ungranted account gets `provider_not_allowed` at dispatch even if it guesses
   the id.
3. No route, error, log line or export contains a provider key; a redaction test
   enumerates the provider routes.
4. Revoking a grant takes effect on the next call; disabling a provider does the
   same.
5. The model picker shows granted globals labelled `Server` and hides others.
6. A run records its provider origin and id, and usage is attributed to the
   account.
7. A global-provider token cap, a storage limit and a coding-workspace limit
   each refuse with `quota_exceeded` and the dimension; a BYO call is never
   refused by a quota even when every cap is reached; an admin can edit all
   three.
8. Grant, revoke and provider changes appear in the audit.
9. All gates pass, including a two-account browser test.

## 11. Stop conditions

Stop and re-scope if: a key can be returned by any route; a global provider can
be used without a grant; quota enforcement cannot be made atomic with the
provider call; the secret file cannot be kept out of export and logs; or the admin
provider UI becomes a way to read another account's usage detail beyond
aggregate counters.

## 12. Closure evidence and handoff

The closure record must list the grant matrix, the redaction sweep, the quota
boundaries, the two-account browser result and the audit sample. It must state
that billing, open registration and a provider marketplace are not delivered.
H005 needs the quota and provider state checks for a public host; Bots M029
shares the permission vocabulary but not this storage.
