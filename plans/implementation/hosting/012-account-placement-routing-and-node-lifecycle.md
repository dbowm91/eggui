# H012 — Account placement, routing and node lifecycle

Status: **ready** (2026-12-12; H011 closed). ADR-0045 was accepted by owner
decision, so the placement decision is made; H011 closed on 2026-12-12, which was this
plan's only block. Planning only; no code,
schema or deployment change is implemented. Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: a new ADR is required because it chooses a multi-node topology, a router
trust model and a data-movement procedure. ADR-0042's proxy-terminated TLS and
ADR-0043's directory boundary are unchanged.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: deployment topology and concurrency.

## 1. Objective

Let several content nodes serve disjoint sets of accounts behind one public endpoint,
with exactly one writer per account. Add a node registry, an account-placement table,
a stateless router that resolves the session and proxies by account, a node-side
ownership check, and a quiesced, verified account-move procedure.

## 2. Readiness and dependencies

- **Hard:** H011 closed (shared sessions, limits and leases); an accepted placement ADR
  (ADR-0045).
- **Soft:** H006 capacity metrics; H009 due-work leases; H010 asset headers.
- **Blocks:** H013 (worker affinity), H014 (per-account blob metadata), H015 (failover
  semantics).
- **Operational:** node-local disks; a private network between router and nodes; one
  shared Postgres; per-account backups.

## 3. Inspected current-state evidence

- One process owns one data directory through a lock file; a second process on the same
  directory exits ([hosting deployment](../../../docs/hosting-deployment.md), ADR-0043).
- Account content is a directory: `accounts/<id>/eggui.sqlite3` plus files
  (`accounts/paths.rs:32-60`). Nothing in the code assumes a shared filesystem.
- Sessions are opaque control rows resolved by the auth middleware
  (`auth.rs:55-77`); after H011 they are shared, so any node can authenticate any
  account.
- The account registry is per process with a 32-runtime LRU
  (`accounts/registry.rs:20`); there is no notion of a node.
- `readyz` is per process (`main.rs:6910-6938`); there is no cluster readiness.
- The hosting roadmap explicitly keeps "a multi-node cluster" out of H001–H005.

## 4. Invariants and non-goals

- **One writer per account.** An account directory is writable by exactly one node at a
  time; placement plus a node-side check enforce it. The database is never on shared
  storage.
- **The router reads no content.** It resolves identity, reads placement and proxies; it
  never opens `eggui.sqlite3` or an attachment.
- **Sticky by account.** Every request for an account, including SSE, goes to its node;
  no request is served from a replica.
- **Moves are quiesced and verified.** No run is in flight when bytes move; every file
  is hashed before placement changes; a failed verification leaves the account on the
  source.
- **Generation-checked placement.** A stale router cannot route to the old node after a
  move.
- **Failure is restore, not magic.** A node whose disk is gone is restored from the last
  per-account backup; automatic failover is H015's decision, not this plan's.
- **Non-goals:** multi-region, active-active, automatic failover, shared storage,
  Kubernetes operators, and content replication.

## 5. Expected changes

**Control schema 7** (after H011's 6):

`text
nodes(node_id TEXT PRIMARY KEY, endpoint TEXT NOT NULL,
  capacity_runtimes INTEGER NOT NULL, capacity_streams INTEGER NOT NULL,
  state TEXT NOT NULL, heartbeat_at_ms INTEGER NOT NULL, release TEXT NOT NULL)
account_placement(account_id TEXT PRIMARY KEY, node_id TEXT NOT NULL,
  generation INTEGER NOT NULL, state TEXT NOT NULL, updated_at_ms INTEGER NOT NULL)
account_move(account_id TEXT PRIMARY KEY, from_node TEXT, to_node TEXT,
  state TEXT NOT NULL, started_at_ms INTEGER, verified_at_ms INTEGER)
`

Placement states: `ready`, `moving`, `unreachable`. Node states: `ready`,
`draining`, `unreachable`.

**Roles.** `eggui serve --role content --node-id n1` runs today's server on a private
endpoint. `eggui serve --role router` serves the public endpoint, terminates the
session resolution against the control plane (H011 cache), looks up placement and
proxies HTTP and SSE without buffering. Single-host mode keeps both roles in one
process, so the default install is unchanged.

**Ownership check.** A content node refuses a request for an account not placed on it
with `wrong_node`; this is defense in depth, not the primary boundary.

**Heartbeat and capacity.** A node writes `heartbeat_at_ms` every 15 seconds and
reports open runtimes and active streams. The router excludes a node after 60 seconds
of silence or when capacity is exhausted; the admin API lists nodes, placement and the
reason an account is unplaceable.

**Placement API.** Administrator-only: list nodes, set a node's state, drain a node
(move its accounts elsewhere), and move one account. A drained node accepts no new
accounts and finishes its runs.

**Move procedure.** Three explicit steps, no hidden transport:
1. `eggui account export --account A --out bundle` on the source. The move row goes
   to `moving`, new runs for A are refused, in-flight runs get up to 60 seconds, then
   the account is snapshotted with SQLite's backup API and a manifest of every file with
   its SHA-256.
2. The operator transfers the bundle to the target node.
3. `eggui account import --bundle` on the target verifies every hash, opens the store
   (migration check) and reports readiness; `eggui account place --account A --node n2`
   then bumps `generation` and sets `ready`. The router returns 503
   `account_moving` with `Retry-After` while the state is `moving`.

**Readiness.** `readyz` on a node reports its node id, placement count and heartbeat;
the router reports per-node state. A cluster overview is an admin page, not a new
public route.

**Backups.** `eggui backup --account A` emits one account bundle; a scheduled job
records the last successful backup time per account, and the admin surface lists
accounts with no recent backup.

**Docs.** `docs/hosting-deployment.md` gains the router and node roles, ports, trust
token, placement and the move runbook; `docs/local-operations.md` gains the
per-account backup command.

## 6. Work packages

1. **ADR and topology.** Accepted ADR; role flags, private endpoints, router trust
   token from a private file.
2. **Schema 7 and stores.** Nodes, placement, move rows; generation checks; unit tests.
3. **Router.** Session resolution through the control plane, placement lookup with a
   short cache, HTTP and SSE proxying with stream cancellation, 503 semantics for
   moving/unreachable/capacity.
4. **Node agent.** Heartbeat, capacity report, ownership refusal, drain on SIGTERM.
5. **Move.** Export, import, verify, place; the state machine; the failure path that
   leaves the account on the source.
6. **Backups.** Per-account bundle and the freshness report.
7. **Admin surface.** Nodes, placement, drain, move, unplaceable reasons.
8. **Two-node gate.** The test topology described in §9.

## 7. Crash, cancel and concurrency semantics

A router crash is invisible to content nodes; a second router can run because the router
holds no content state. A content-node crash marks it `unreachable` after 60 seconds;
its accounts return 503 until restored and re-placed, and their in-flight runs recover
as interrupted on the next open. A crash during a move leaves `moving`; the move is
resumable only from the source snapshot, and the operator either completes or aborts it
explicitly — never both. A stale generation is refused by the control write. A request
that reaches the wrong node is refused before it opens a database.

## 8. Migration and compatibility

Existing installations are one content node with every account placed on it; the
migration inserts that node and one placement row per account in a single transaction.
Single-host mode keeps the current URL, cookie and SSE behaviour. Account bundles use a
new local archive format that carries the database, attachments, providers and a
manifest; portable export (format 13) is unchanged and still per account. An older
binary refuses `--role` and a control database at schema 7.

## 9. Tests and verification

Focused: placement generation; ownership refusal; router 503 for moving, unreachable
and full; heartbeat expiry; export/import hash verification; a failed import leaves the
source placement unchanged. Integration: two content nodes and one router on loopback
ports against one control database — log in through the router, create a conversation
on account A, move A to the second node, read the conversation through the router, kill
the second node and observe 503, restore from the bundle and read it again.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 placement
cargo test -p eggui-server --bin eggui -- --test-threads=4 router
cargo test -p eggui-server --bin eggui -- --test-threads=1 two_node
`@

## 10. Acceptance

1. Two content nodes serve disjoint accounts behind one router; a request for an
   account on the other node is refused by the node and never opens its database.
2. Logging in through the router works on either node with the same session.
3. An SSE stream through the router survives a long run and closes cleanly on
   disconnect; cancellation reaches the run.
4. An account moves from node 1 to node 2 with every file hash verified, and its
   conversations, attachments, memory and bots are intact afterward.
5. Killing node 2 returns 503 `account_unavailable` for its accounts and leaves node
   1 unaffected; restoring the bundle and re-placing returns the account.
6. A drained node accepts no new accounts and finishes its runs.
7. A stale generation is refused; no sequence of retries can place an account on two
   nodes.

## 11. Stop conditions

Stop and re-scope if: an account can be writable on two nodes; the router needs to read
content; a move can complete without hash verification; SSE cannot be proxied without
buffering; the control plane cannot answer placement within the request budget; or
single-host mode regresses.

## 12. Closure evidence and handoff

The closure record names the ADR, schema 7, the two-node topology, the move transcript
with hashes, the kill-and-restore evidence, the router 503s and the full gate output.
It states the backup interval and the resulting RPO, and that automatic failover is not
delivered. H013 pins worker claims to a placement node; H015 replaces the
restore-only RPO with a chosen replication model.
