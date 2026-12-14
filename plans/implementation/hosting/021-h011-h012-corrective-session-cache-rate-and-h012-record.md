# Hosting H021 — H011/H012 corrective: session-cache outage, one rate charge, and H012 closure truth

Status: **closed** (2026-12-14, with a [closure record](../../closure/hosting/021-status.md)). Corrective to [H011](011-shared-control-plane-and-distributed-limits.md)
and [H012](012-account-placement-routing-and-node-lifecycle.md), drafted from the
2026-12-14 audit of `1255777` against H011–H017. The session cache fails cached sessions
after at most five seconds of control-plane outage instead of serving them until their
30-second TTL; a request through the router consumes two account rate-limit tokens
because both the router and the node check the same bucket; and H012's closure record
says all seven acceptance items are proved while its own table marks three partly
proved and lists its router trust token as not implemented.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`,
clean tree on 2026-12-14 apart from the owner's untracked closure screenshots).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (shared sessions and limits),
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md)
(router, trust model, routing and drain), and
[ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) (session
revocation bound). No new ADR unless the owner decides the router trust token requires
a deployment-contract change beyond ADR-0045.

Primary class: authentication/session availability, distributed rate accounting and
closure-record reconciliation.

## 1. Objective

H011 promised that a node losing Postgres keeps serving existing sessions from its
cache until the cache expires, and makes revocation bounded by the cache TTL. The cache
does refresh the shared epoch every five seconds, but a failed epoch read is propagated
with `?` before the cached row is consulted, so a control outage breaks every cached
session request within five seconds. The plan and the acceptance record both describe
the fail-open-for-existing-sessions behaviour, and no gate exercises an outage.

H011 and H012 also moved the account rate-limit check into the router while leaving the
same check on the node's session gate. Every proxied request consumes two tokens from
one account bucket, halving the configured budget; the cross-process shared-limit proof
calls the limiter directly and never goes through the router. H012's closure record
simultaneously claims all seven acceptance items are proved and admits items 3, 4 and 6
are only partly proved, its router trust token was not written and its drain reports
accounts rather than moving them. The record must match its evidence and the missing
proofs must be made.

## 2. Readiness and dependencies

- **HARD:** Hosting H011 closed (session cache, shared limits, control plane); H012
  closed (router, placement, node agent, move, drain). H013–H014 closed for the
  placement/move prerequisites; H017 closed for the backup/export wording that must
  not change.
- **INTERFACE:** `SessionCache::lookup` and constants in
  `crates/eggui-server/src/session_cache.rs`; `SharedLimits::{check_account_request,
  check_address_request}` in `crates/eggui-server/src/rate_limit.rs`;
  `proxy_request`/`forward_request` in `crates/eggui-server/src/router.rs`;
  `require_session` in `crates/eggui-server/src/auth.rs`; `NodeAgent::drain` in
  `node_agent.rs`; `crates/eggui-server/src/two_node.rs` gate; `Llm` request routes
  and the run cancellation path.
- **OPERATIONAL:** none for the session-cache unit gates; a real loopback node/router
  fixture for the rate and H012 gates (the `two_node.rs` harness already does this).

## 3. Inspected current-state evidence

Every item below is read from `1255777`.

**F1 — Session cache fails cached sessions during a control outage.**
`SESSION_CACHE_TTL_MS` is 30,000 ms and `SESSION_EPOCH_POLL_MS` is 5,000 ms
(`session_cache.rs:15-18`). `SessionCache::lookup` (`session_cache.rs:80-104`) checks
whether the epoch refresh is due; when it is, it calls
`self.control.session_epoch().await?` (`:94`). The `?` propagates the control error
immediately, before the cached-row lookup at `:105-115`. A request with a live cached
session therefore fails with a control error after at most five seconds of control
outage rather than continuing until the 30-second cache TTL. H011 plan §4 states the
invariant: "If the control plane is unreachable, new logins fail closed, existing
sessions continue from the cache until it expires"
(`plans/implementation/hosting/011-shared-control-plane-and-distributed-limits.md:68`),
and §7 repeats that a node that loses Postgres keeps serving authenticated requests
from its session cache until TTL. The existing cache tests cover TTL expiry,
invalidation and the bound, not an epoch/session read failure.

**F2 — The router and the node both charge the account budget.** `proxy_request`
(`router.rs:285-384`) checks the address budget (`:305`) and then the account budget
(`:313`, `check_account_request(&account_id)`), and on success forwards to the owning
node (`:384`). The node's `require_session` (`auth.rs:328-352`) calls
`state.shared_limits.check_account_request(&account.id)` (`:352`) for the same
session request. One proxied request therefore consumes two account tokens; with a
burst of N the effective budget is floor(N/2), and the refusal can happen at the
router before the node sees it. The address check exists only at the router
(`rate_limit.rs:287,465`; no node-side address call in `auth.rs`), so only the account
bucket is double-charged. H011's shared-limit proof (`cross_process.rs:715`) calls
`shared.check_account_request(&account_id)` directly, and the router tests do not use
a low account budget, so the duplicate was never observed.

**F3 — H012's closure record contradicts its own evidence.** The H012 record opens
"Status: **closed**, 2026-12-12, at control schema 7. All seven acceptance items are
proved" (`plans/closure/hosting/012-status.md:3-4`). Its acceptance table marks item 3
(SSE stream/cancellation through the router) "partly proved" because a full SSE run
through the router was not exercised end to end, item 4 "proved for the conversation"
only because the gate asserts no attachment, memory or bot state, and item 6 "proved
for the placement half" because the gate does not run a long job across the drain.
Divergence 4 says the router trust token (work package 1) was not implemented and
describes the intended 0600-file/`x-eggui-router-token` design; divergence 5 says the
drain does not move bytes. The `two_node.rs` gate checks conversation after a move and
placement refusal after a drain, but has no SSE client disconnect, memory/bot/attachment
assertions or long-job drain test (`two_node.rs:633-669`); `NodeAgent::drain`
(`node_agent.rs:218-223`) only marks the node `draining`. No router-token code exists
(the forwarded headers are only `x-eggui-placement-generation` and `x-eggui-node-id`,
`router.rs:481-482`). Planning process §5 requires a closure recommendation from
`closed | conditionally closed | blocked | corrective pass required` and evidence for
each item; a record may not claim all proved while its own table says otherwise.

## 4. Why H011/H012's gates missed these defects

- The session-cache tests advance a fake clock through TTL and revocation with a
  healthy control store; no test makes `session_epoch` or `session_by_token_hash` fail
  while a cached positive entry is live.
- The shared-limit proof calls `SharedLimits` directly from two processes and never
  routes through the router; the router's own test exercises placement, headers and
  streaming, not token accounting.
- H012's gate was written to prove the new two-node routing and placement transitions;
  its move step only asserts the conversation, its drain step only asserts a new
  placement refusal, and no gate drives an SSE cancellation through the router. The
  closure record recorded those gaps honestly in its table but the status line still
  said closed/all proved.
- The router trust token was explicitly deferred in the divergence list, so no test
  expects it.

## 5. Invariants and non-goals

- **Fail closed for new identity, fail open for existing cached sessions until TTL.**
  During a control-plane outage a cached unexpired session keeps authenticating; once
  its cache entry expires the request fails (or is unauthenticated) rather than serving
  stale state; a new login fails closed.
- **Revocation remains bounded by the 30-second cache TTL.** The epoch poll stays at
  five seconds when the control plane is healthy; a failed epoch read does not extend
  any entry past `fetched_at_ms + SESSION_CACHE_TTL_MS`.
- **One account token charged per request.** The account rate limit is enforced exactly
  once per authenticated request whether it arrives at the node directly or through
  the router; the address limit is enforced once at the router; both retain their
  shared control-plane buckets and per-process fallback.
- **H012 topology and one-writer rules do not move.** Placement, generation checks,
  quiesced move, node ownership refusal and drain's refusal of new placements are
  unchanged; the drain still reports accounts for the operator to move.
- **Non-goals:** changing session TTL or epoch poll constants, removing shared rate
  buckets, adding a circuit breaker beyond a bounded epoch retry, changing placement
  schema, changing the move/backup bundle format, or adding a new HTTP route.

## 6. Expected changes

### 6.1 Serve cached sessions through an epoch read failure

Add an epoch retry deadline to `CacheState` (for example
`epoch_retry_at_ms` with a `SESSION_EPOCH_RETRY_MS` of about one second) and change
`SessionCache::lookup`: when the epoch read is due, try `session_epoch`; on success
update `epoch_checked_at_ms` and clear entries only if the epoch changed; on error set
`epoch_retry_at_ms = now + retry`, keep the entries and epoch, and continue to the
cached lookup instead of returning the error. An unexpired positive cached entry is
returned as `Ok(Some(session))`; a cached negative entry still yields `Ok(None)`; an
expired cache entry falls through to `session_by_token_hash`, and if that also fails
the error is returned (fail closed). A request with no cached entry still fails closed
when the control plane cannot be read. Bound the retry so a long outage does not make
every request hammer the control plane, and ensure the epoch refresh lock does not
serialize requests behind a slow failing call longer than the retry interval.

### 6.2 Enforce the account budget exactly once

Remove the `check_account_request` call from the router's `proxy_request`
(`router.rs:310-318`) and rely on the owning node's `require_session` (`auth.rs:352`),
which stays the single account-limit enforcement point for proxied and direct requests.
Keep the router's address check (`router.rs:305`) as the single address-limit check.
Inspect any router-served route that never reaches a node (none of the proxied API
routes should; login is resolved by the node) and give it an explicit single check
only if such a route exists. Update comments/docs to state the ownership. Do not
implement a client-settable skip header; without a trusted router token a header
would be spoofable.

### 6.3 Close H012's missing proofs

Extend the two-node gate (or add focused gates using the same harness) to prove:

- **SSE and cancellation through the router.** Open an SSE run through the router,
  observe streamed chunks before the run finishes, disconnect the client mid-stream,
  and assert the node observes cancellation and the run reaches its cancelled state
  and releases its lease. A buffered/non-cancelled proxy fails the gate.
- **Move preserves attachments, memory and bots.** Seed a conversation, a local
  attachment (registered and stored), a memory row and a bot on node one, run the
  quiesced export/import/place move, and assert all four are present on node two and
  readable through the router.
- **Drain finishes in-flight work.** Start a long-running run/request on node one,
  mark the node draining, assert the in-flight run completes and releases its lease
  while a new placement on the drained node is refused; record that the drain reports
  accounts and does not move bytes (operator move remains the runbook step).
- **Router trust token decision.** Implement the H012 WP1 design: router and node read
  a shared 0600 token file (for example `EGGUI_ROUTER_TOKEN_FILE`), the router sends
  `x-eggui-router-token` on forwarded requests, and the node requires a matching token
  whenever a request carries `x-eggui-placement-generation`, refusing a missing or
  wrong token with a named error and logging no token. If the owner decides the token
  is out of scope, record that decision explicitly in the H012 record as an accepted
  divergence and scope the status recommendation accordingly; the record may not
  merely say "not implemented".

### 6.4 Reconcile the closure records

H012's status line, acceptance table and divergence list must agree after the gates:
mark each item proved only by the gate that exercises it; record the drain's
report-only behaviour as the accepted design (the plan's API wording was not
implemented because moving bytes in an HTTP call violates one-writer); and state the
trust-token outcome. H011's record should note the session-cache outage defect fixed by
H021 (its fail-open invariant was not met before H021) and the through-router
double-charge fixed by H021; its other acceptance items stand. The recommendations use
the planning vocabulary and point at H021.

## 7. Work packages

1. **Session cache outage behaviour.** Owner:
   `crates/eggui-server/src/session_cache.rs` and its tests. Add the retry deadline and
   serve unexpired cached rows through epoch/session read failures. Tests: cache a
   session, make the control reads fail (drop `session_epoch` and `sessions` in the
   fixture's SQLite control database on a second connection, or use a test-only epoch
   reader if the store's connection handling prevents a deterministic failure), advance
   the clock past `SESSION_EPOCH_POLL_MS` and assert `Ok(Some(session))`; advance past
   `SESSION_CACHE_TTL_MS` and assert an error (no stale session); a new uncached token
   fails closed; recovery with a changed epoch clears the cache; normal TTL and
   revocation tests stay green.
2. **One rate charge.** Owner: `crates/eggui-server/src/router.rs`, `auth.rs`,
   `rate_limit.rs` and the router/two-node tests. Remove the router account check and
   add a through-router rate gate with a low account budget: N requests through the
   router succeed and N+1 is refused, and the control bucket records N consumed tokens
   (not 2N); a direct node request also consumes one. Keep the address limit test
   unchanged.
3. **H012 proofs.** Owner: `two_node.rs` (or adjacent integration test files) and
   `node_agent.rs`/run cancellation. Add the SSE disconnect/cancellation gate, the
   move-content (attachment, memory, bot) gate, and the drain long-job gate.
4. **Router trust token or owner decision.** Owner: router/node auth, deployment docs
   and tests; implement the 0600-token design with a refusal test, or record an
   explicit owner-scoped divergence. Update `docs/hosting-deployment.md` for whichever
   outcome is chosen.
5. **Negative proofs on `1255777`.** Run the outage cache test, the through-router rate
   test and any new SSE/move/drain assertions on the baseline; record the failures
   (cached lookup error after five seconds, second request refused / bucket drained by
   two per request, missing cancellation or state assertions).
6. **Record reconciliation and registry.** Update
   `plans/closure/hosting/012-status.md` so its recommendation matches its evidence
   (set `corrective pass required` until H021 closes, then `closed` or
   `conditionally closed` with the exact remaining divergence), update
   `plans/closure/hosting/011-status.md` with the H021 findings, update the registry
   and roadmap to list H021.

## 8. Crash, cancel and concurrency semantics

- **Control outage:** existing cached positive sessions serve until `fetched_at_ms +
  30 s`; negative cached sessions stay unauthenticated; uncached requests and expired
  entries fail closed. Epoch retry is rate-limited so request volume does not multiply
  control-plane load during an outage.
- **Revocation:** while healthy, the five-second epoch poll still clears the cache
  within the 30-second bound; a failed epoch read cannot extend a cached entry beyond
  its TTL; a revocation during an outage is seen after recovery and at latest when the
  entry expires.
- **Rate bucket:** a request charges the account bucket once, at the node's session
  gate; a router error before forwarding charges no account token beyond the address
  check; two nodes sharing a bucket still enforce the sum atomically.
- **SSE cancellation:** client disconnect through the router propagates cancellation to
  the node run and releases its lease; the router does not buffer the body.
- **Drain:** the node stops accepting new placements, in-flight runs finish or are
  bounded by the existing runtime rules, and the drain reports accounts to move.
- **Trust token (if implemented):** a missing or wrong token on a placement-generation
  request is refused before the account database opens; the token never appears in a
  log or response.

## 9. Migration and compatibility

No schema or migration change. The session cache keeps its in-memory shape plus a
retry deadline; no API changes. The rate change removes a duplicate charge, so an
account's configured budget becomes the actual allowance; no stored bucket is migrated.
The H012 proofs add tests and, if the trust token is implemented, one configuration
file/environment variable documented in the hosting guide; nodes without the token
file keep their existing admission unless the owner adopts the token as required, in
which case the guide and startup check must state the deployment step. Older control
databases continue to work; H018 owns cutover table coverage.

## 10. Tests and verification commands

Focused tests are WP1–WP4's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 session_cache
cargo test -p eggui-server --bin eggui -- --test-threads=4 router
cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node
cargo test -p eggui-server --bin eggui -- --test-threads=4 node_agent
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-control --lib
```

The Postgres control row is needed only if rate or session SQL changes; the rate fix
is at the server call site and the session fix is in the cache, so the SQLite server
suite is the primary gate. No MinIO suite is needed unless the move-content test adds
an S3 attachment case; H020 owns S3 imports.

## 11. Acceptance

1. With control-plane session and epoch reads failing, a cached positive session still
   authenticates past the five-second epoch poll and until the 30-second cache TTL,
   then fails closed; an uncached or expired token fails closed; normal revocation
   within 30 seconds is unchanged; the outage gate fails on `1255777` (negative proof
   recorded).
2. A request through the router consumes exactly one account rate token; N requests
   with a burst of N succeed and N+1 is refused, and the control bucket shows N
   consumed; direct node requests also consume one; the address limit is unchanged;
   the through-router gate fails on `1255777`.
3. The H012 gates prove SSE streaming and cancellation through the router, move
   preservation of conversation, attachment, memory and bot state, and drain finishing
   an in-flight run while refusing new placements; the router trust token is either
   implemented with a refusal gate or recorded as an explicit owner-scoped divergence.
4. The H012 closure record's status, acceptance table and divergence list agree with
   the gates and use the planning vocabulary; H011's record notes the H021 findings;
   the registry and roadmap list H021; no schema, migration or new route is added;
   the gates in §10 pass.

## 12. Stop conditions

Stop and re-scope if: serving cached sessions through a control outage would exceed the
30-second TTL or hide a revocation past the documented bound; the router cannot remove
its account check without leaving a router-served route unenforced; the H012 SSE or
drain test cannot be built without a new runtime API; the trust token needs an owner
decision that changes the deployment contract and the owner has not given it; or a gate
needs a schema change or a new route.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/021-status.md`, with a requirements-to-evidence
matrix for the cache outage, single rate charge, H012 proofs and trust-token decision,
exact commands and results, the negative proofs on `1255777`, the migration impact
(none), known risks and a `closed | conditionally closed | blocked | corrective pass
required` recommendation.

Handoff: H021 restores H011's fail-open-for-existing-sessions invariant, makes the
shared account budget honour a single charge through the router, and makes H012's record
match the evidence its gates produce. H018 fixes control cutover coverage, H019 work
lease renewal/readiness and H020 attachment lifecycle/restore verification; none of
those is started here.
