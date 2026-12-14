# H021 — implementation status: session-cache outage, one rate charge, and H012 closure truth

Status: **closed** (2026-12-14). Corrective to [H011](011-status.md) and
[H012](012-status.md), drafted from the 2026-12-14 audit of `1255777`. No schema or
migration changed. The implementation is in the working tree on top of `1255777`
(uncommitted at the time of this record; no commit was made).

Related: [H021 plan](../../implementation/hosting/021-h011-h012-corrective-session-cache-rate-and-h012-record.md),
[H011 closure record](011-status.md), [H012 closure record](012-status.md),
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md),
[hosting guide](../../../docs/hosting-deployment.md).

## What landed

- **Session-cache outage behaviour** (`crates/eggui-server/src/session_cache.rs`)
  - Added `SESSION_EPOCH_RETRY_MS` and an `epoch_retry_at_ms` deadline, with a
    non-blocking epoch refresh so a slow or failing control call does not serialize
    cached lookups.
  - `SessionCache::lookup` tries the epoch refresh when due; on success it updates
    the check time and clears entries only when the epoch changed. On a failed epoch
    read it backs the next attempt off and continues to the cached row: an unexpired
    positive entry returns `Ok(Some(session))` until its 30-second TTL, a cached
    negative stays `Ok(None)`, and an expired or uncached token falls through to
    `session_by_token_hash` and fails closed if that also fails.
- **Single account rate charge** (`crates/eggui-server/src/router.rs`,
  `auth.rs`, `rate_limit.rs`)
  - The router keeps the source-address budget and removes its duplicate
    `check_account_request` call; the node's `require_session` gate charges the
    account budget exactly once for direct and proxied requests. A router error before
    forwarding charges no account token. Ownership is documented in both files and in
    the hosting guide.
- **Router trust token** (`crates/eggui-server/src/auth.rs`, `router.rs`,
  `docs/hosting-deployment.md`)
  - Added `EGGUI_ROUTER_TOKEN_FILE` / `x-eggui-router-token`: both router and node
    load an owner-only (`mode & 0o077 == 0`) regular file containing one visible-ASCII
    token (max 4096 bytes), with constant-time comparison and redacted `Debug`.
  - A configured router strips any client-supplied token, sends its own on forwarded
    requests and strips the header from upstream responses. A node with a configured
    token requires a matching header on every request carrying
    `x-eggui-placement-generation`, checked before path policy, session lookup or
    account database access. A missing or wrong token gets `403 router_token_refused`;
    an unusable configured token file gets `503 router_token_unavailable` on both
    roles. Tokens never appear in logs, errors or responses.
  - A node with no configured token keeps its existing admission for rolling
    compatibility; an unconfigured router never forwards a client-supplied token.
- **H012 proofs** (`crates/eggui-server/src/two_node.rs` only; no production code
  needed)
  - `two_node::a_streamed_run_cancels_through_the_router_and_releases_its_stream_lease`:
    starts a real run against a loopback streaming mock provider, reads the first
    delta through the router before completion, confirms the shared SSE lease is held,
    drops the client stream and observes the node release the stream lease while the
    run remains non-terminal, then reconnects, cancels through the router while the
    stream is open and asserts the terminal `Cancelled` event, `cancelled` status,
    retained partial text and released lease. Cancellation succeeds while the
    provider is still blocked, proving it reaches node dispatch.
  - `two_node::two_content_nodes_serve_disjoint_accounts_behind_one_router` now
    seeds a local attachment, a memory and a bot on node one before the quiesced
    export/import/place move and asserts all four (conversation, attachment bytes,
    memory, bot) through the router and directly in node two's runtime after the move.
  - `two_node::draining_a_node_finishes_in_flight_work_and_refuses_new_placements`:
    starts a long run on node one, drains node one through the admin route (asserting
    the report-only response and `accounts_needing_move`), asserts placement and
    bytes did not move, a new placement on the drained node is refused with
    `placement_node_not_ready`, the in-flight run later completes with both chunks
    and releases its stream lease, and the drained node still serves its existing
    account.
- **Documentation** (`docs/hosting-deployment.md`): added the trust-token deployment
  contract, the single-charge rate-limit ownership and the fail-closed token-file
  behavior.

## Requirements-to-evidence matrix

| Acceptance item | Evidence |
| --- | --- |
| 1. With control session and epoch reads failing, a cached positive session authenticates past the five-second epoch poll until the 30-second TTL, then fails closed; uncached/expired tokens fail closed; normal revocation within 30 s is unchanged; outage gate fails on `1255777`. | `session_cache::tests::a_cached_session_survives_an_epoch_read_failure_until_the_ttl`, `cached_negative_stays_none_and_an_uncached_token_fails_closed_during_an_outage`, `a_slow_epoch_refresh_does_not_block_cached_lookups`, `a_changed_epoch_after_recovery_clears_the_cached_session`, with the existing TTL/revocation tests. Negative proof below: baseline propagated `no such table: session_epoch` after the poll. |
| 2. A request through the router consumes exactly one account token; N requests succeed, N+1 is refused, the control bucket records N; direct requests consume one; the address limit is unchanged; through-router gate fails on `1255777`. | `router::tests::a_request_through_the_router_consumes_exactly_one_account_token`, `a_direct_node_request_consumes_exactly_one_account_token`, `the_router_still_enforces_the_source_address_budget_once`. Negative proof below: baseline bucket recorded about 2 tokens (`1994` vs `1000` milli-tokens). |
| 3. H012 gates prove SSE streaming and cancellation through the router, move preservation of conversation/attachment/memory/bot, and drain finishing an in-flight run while refusing new placements; router trust token implemented with a refusal gate or recorded as explicit owner-scoped divergence. | The three `two_node` gates above prove SSE, move content and drain. The trust token is implemented with `auth::tests::a_placement_generation_request_without_the_router_token_is_refused`, `a_node_with_an_unusable_router_token_file_refuses_placement_generation_requests`, `router_token_file_loading_enforces_private_permissions_and_rejects_malformed_files`, and router tests `the_router_sends_its_router_token_and_strips_client_supplied_tokens`, `a_configured_router_token_is_accepted_by_a_configured_node_and_a_mismatch_is_refused`, `an_unconfigured_router_does_not_forward_a_client_supplied_token` and `a_router_with_an_unusable_token_file_refuses_to_forward`. Negative proof: baseline accepted a placement-generation request without a token (200 instead of 403). |
| 4. H012 record status, acceptance table and divergence list agree with gates and use the planning vocabulary; H011 record notes H021 findings; registry and roadmap list H021; no schema, migration or new route; §10 gates pass. | H012 record reconciled with the new gate names and explicit trust-token/drain outcomes; H011 record notes the cache and double-charge findings; registry and roadmap updated; no schema/migration/route added. Gates below. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui` on the final integrated tree:

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | clean (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean (exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1485 passed, 0 failed, 10 ignored** (367.16 s) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 session_cache` | **7 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 router::tests` | **16 passed, 0 failed** (21 matched by the wider `router` filter, including placement tests) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 auth::tests` | **24 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 node_agent` | **7 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node` | **4 passed, 0 failed** (3 `two_node` gates plus the rate-limit two-node test matched by the filter; 6.38 s) |
| `cargo test -p eggui-control --lib` | **60 passed, 0 failed** |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | **60 passed, 0 failed** |
| `EGGUI_TEST_S3=1 EGGUI_TEST_S3_ENDPOINT=http://127.0.0.1:9000 cargo test -p eggui-server --bin eggui -- blob --test-threads=1` | **48 passed, 0 failed** |

## Negative proofs on baseline `1255777`

Phase 1 was implemented and proved in an isolated tree (HEAD plus the four owned
files at the time; the final integrated gates above then passed):

- **Cache outage** — `a_cached_session_survives_an_epoch_read_failure_until_the_ttl`
  failed on baseline at the epoch poll with `ControlError("... no such table:
  session_epoch")` after five seconds instead of serving the cached session to TTL.
- **Double rate charge** — `a_request_through_the_router_consumes_exactly_one_account_token`
  failed on baseline with the bucket recording about two tokens (`left: 1994, right:
  1000` milli-tokens).
- **Missing trust token accepted** — `a_placement_generation_request_without_the_router_token_is_refused`
  failed on baseline: the node returned `200`, expected `403`.

**H012 gates on baseline.** An isolated copy of `1255777` with the new `two_node`
tests (only adapting the two H020-only `import_account` calls to baseline's
three-argument signature) ran `cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node::`:
**3 passed; 0 failed** in 6.23 s. The SSE/cancellation, move-content and drain gates
therefore prove already-working behavior; the H012 gap was missing end-to-end
evidence rather than a functional defect, and no production change was needed for
them. The trust-token refusal gate does fail on baseline as recorded above.

## Migration impact

None for the control database or content schema. The session cache keeps its
in-memory shape plus the retry deadline. Removing the duplicate account charge makes
an account's configured burst and rate the actual allowance instead of roughly half
it; no stored rate bucket is migrated. The trust token adds one optional environment
variable and a shared 0600 file: unconfigured nodes and routers keep their previous
behavior, and a configured node or router fails closed with
`router_token_unavailable` if its file is unreadable, malformed or not private.

## Known risks

- **Trust token deployment.** The token is defense in depth for router-admitted
  placement traffic, not a replacement for keeping node ports private; operators must
  provision the same 0600 file on the router and every content node.
- **Rolling compatibility.** A node without `EGGUI_ROUTER_TOKEN_FILE` keeps existing
  admission. Adopting the token as mandatory across an installation is a deployment
  policy decision; the guide states the required step.
- **Outage window.** Cached sessions continue until the 30-second TTL during a
  control-plane outage; a revocation during the outage is seen after recovery and at
  latest at TTL expiry.
- **Baseline evidence for H012 gates.** The three new H012 gates pass on baseline;
  they close the evidence gap only. The substantive baseline failures for H021 are
  the cache outage, double rate charge and missing-token refusal.
- **SSE lease verification.** The gates observe the shared control-plane
  `stream_leases` slot and stream closure; the cancel route returns only after
  dispatch removes its cancellation entry, so dispatch termination is also proven.

## Recommendation

**closed.** All four acceptance items are proved by the integrated gates, the
negative proofs show the cache, rate and trust-token fixes fail on `1255777`, and
the H012 proofs and record reconciliation are complete with no schema or migration
change.
