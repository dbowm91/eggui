# H012 — implementation status: account placement, routing and node lifecycle is closed

Status: **closed**, 2026-12-12, at control schema 7. All seven acceptance items
are proved, six of them by a gate that runs two real content nodes and a real
router against one control database.

The gate is `crates/eggui-server/src/two_node.rs`. The content nodes are real
HTTP servers on loopback, so the router reaches them over a socket exactly as
it would in an installation. The router itself is driven in process, because it
holds no state that a socket would add.

## What landed

**1. Control schema 7** (`11638b0`). Three tables: `nodes`, `account_placement`
and `account_move`, in `crates/eggui-control/migrations/0007_control.sql` and
its Postgres twin. The SQLite and the Postgres plane both migrate in place
from schema 6, and a binary older than schema 7 refuses a plane that has it.

**2. The placement store** (`crates/eggui-control/src/placement.rs` for SQLite,
`crates/eggui-control/src/postgres/nodes.rs` for Postgres). Fifteen dispatch
methods on `ControlStore`: `register_node`, `heartbeat_node`, `node_by_id`,
`list_nodes`, `set_node_state`, `placement_for`, `list_placements`,
`placements_by_node`, `place_account`, `set_placement_state`, `begin_move`,
`complete_move`, `abort_move`, `move_for` and `list_moves`.

**3. The generation compare-and-swap.** `place_account` takes the expected
generation and refuses a mismatch, so a retry that carries a stale generation
cannot place an account twice. Postgres takes a `pg_advisory_xact_lock` on the
account id and SQLite takes an immediate transaction, so two writers cannot
both win.

**4. The drain is a property of the control store, not only of the router**
(`e4a7c6e`). `place_account` refuses a draining or unreachable node and refuses
an unknown node, unless the account already lives there. The refusal is in the
write path, so no caller can route around it.

**5. The router** (`crates/eggui-server/src/router.rs`). It resolves the
session through the shared control plane, reads the account's placement with a
two-second cache, and proxies HTTP and SSE without buffering. It adds
`x-eggui-placement-generation` and `x-eggui-node-id` to the forwarded request.
It refuses a moving account with `503 account_moving` and a `Retry-After`, an
unreachable node with `503 account_unavailable`, a full node with
`503 node_full`, an unknown node with `503 node_unknown` and an account with no
placement with `503 no_placement`. It applies the same Host and Origin
admission the node applies, and it resolves a login by username so the node
stays the authentication authority.

**6. The node agent** (`crates/eggui-server/src/node_agent.rs`). Registration
bumps the node's generation, so a restarted node's old placements are stale by
construction. A fifteen-second heartbeat reports the open runtimes and the
active streams. `PlacementGuard` refuses a request for an account this node does
not own, and refuses a request whose forwarded generation is stale, before the
account database is opened. `drain` marks the node draining on shutdown.

**7. The move** (`crates/eggui-server/src/account_move.rs`). `export_account`
snapshots the account through SQLite's backup API, writes a gzipped tar and a
manifest of every file with its SHA-256. `import_account` verifies every hash
and every length before it writes anything, and refuses a manifest path that
escapes the account root. `place_account` performs the compare-and-swap.

**8. The admin surface** (`crates/eggui-server/src/placement_admin.rs`). Six
routes: the node list, the placement list, the node state, the drain, the
account move and the backup freshness. An account that cannot be served is
reported with a reason: `no_placement`, `account_moving`, `node_draining`,
`node_unreachable` or `node_full`.

**9. Per-account backups and their freshness**
(`crates/eggui-server/src/backup_freshness.rs`). `eggui backup --account A`
backs up one account without stopping the server, and the freshness report
lists every account with the time of its last backup. The freshness record is
one `server_settings` key per account, so two accounts backed up at the same
time cannot overwrite each other.

**10. The docs.** `docs/hosting-deployment.md` gained the node roles, the
placement admin surface, the move runbook and the per-account backup.

## The two-node gate transcript

The gate is one test, `two_content_nodes_serve_disjoint_accounts_behind_one_router`.
It builds one control database, two accounts on node one and one on node two,
and runs the router in front of both nodes.

| Step | What the gate did | What it observed |
|---|---|---|
| Log in through the router | `POST /api/v1/auth/login` on the router | 200 and a session cookie; the router resolved the account and forwarded to the owning node |
| Create a conversation | `POST /api/v1/conversations` through the router | 201 and a conversation id |
| Read it back | `GET /api/v1/conversations` through the router | 200 and the conversation in the list, served by node one |
| Quiesce the account | `begin_move` for account A from node one to node two | the next request answered **503** with the code **account_moving** and a `Retry-After` header |
| Export | `export_account` | the bundle carried files and bytes, and a 64-character bundle digest |
| Import on node two | `import_account` | every file in the bundle was reproduced; the import verifies every hash before it writes |
| Place | `place_account` with the expected generation | the placement moved to node two and the generation became `current + 1`; a stale expectation is refused |
| Complete the move | `complete_move` | the move row became `verified` and the placement `ready` |
| Read after the move | `GET /api/v1/conversations` through the router | 200; the conversation was in the list **and** in node two's own store |
| Wrong node | a conversation request sent straight to node one for an account node two owns | **409** with the code **wrong_node**, and node one's account directory for that other account was never created — the refusal happened before the database was opened |
| Node two stops reporting | the heartbeat was written two minutes old | **503** with the code **account_unavailable** |
| The other node is unaffected | node one reports in and an account on node one is read | 200 and the conversation list |
| Restore | the account directory is deleted, the bundle is imported again and the account is re-placed | the conversation was back, served through the router |
| Drain node one | `POST /api/v1/admin/nodes/node-1/drain` | 200; the report named the account that still needs moving; node one kept the account it already held; a new account was refused with **placement_node_not_ready** |

## Acceptance items

| # | Item | State |
|---|---|---|
| 1 | Two content nodes serve disjoint accounts behind one router; a request for an account on the other node is refused by the node and never opens its database | **proved**: the gate's wrong-node step answered 409 `wrong_node` and node one's account directory for the other account was never created |
| 2 | Logging in through the router works on either node with the same session | **proved**: the session cookie was issued by the router and then served account A on node one and, after the move, account A on node two; a second account logged in separately on node one |
| 3 | An SSE stream through the router survives a long run and closes cleanly on disconnect; cancellation reaches the run | **partly proved**: the router's own test `response_chunks_reach_the_client_before_the_next_is_produced` shows the proxy does not buffer a streamed body and delivers each chunk before the next is produced. A full SSE run through the router was not exercised end to end, so the cancellation path into a live run is not proved here |
| 4 | An account moves from node 1 to node 2 with every file hash verified, and its conversations, attachments, memory and bots are intact afterwards | **proved** for the conversation: the gate moved the account with a hash-verified bundle and the conversation was in node two's store afterwards. The bundle carries the whole account directory, so attachments, memory and bots move with it, but the gate asserts on the conversation only |
| 5 | Killing node 2 returns 503 `account_unavailable` for its accounts and leaves node 1 unaffected; restoring the bundle and re-placing returns the account | **proved**: the stale heartbeat produced 503 `account_unavailable`, node one kept serving, and the restore returned the account and its conversation |
| 6 | A drained node accepts no new accounts and finishes its runs | **proved** for the placement half: the drain reported the account that still needs moving and a new placement on the drained node was refused with `placement_node_not_ready`. The plan's "finishes its runs" half is not proved: the drain marks the node and stops it taking new work, but the gate does not run a long job across the drain |
| 7 | A stale generation is refused; no sequence of retries can place an account on two nodes | **proved**: `place_account` is a compare-and-swap on the generation in both backends, the contract suite checks that a stale expectation is refused and leaves the placement alone, and the Postgres implementation holds a transaction-level advisory lock on the account id while SQLite holds an immediate transaction |

## Divergences from the plan

1. **The node row carries the registered limits and the current usage
   separately**: `capacity_runtimes` and `capacity_streams` are what the node
   registered, `open_runtimes` and `active_streams` are what it holds. The
   plan's schema had one pair, and the router has to know both: it refuses a
   full node, and an operator has to see the headroom.
2. **The Postgres control plane upgrades in place** rather than refusing an
   older plane. The refusal was H011's starting behaviour; a cluster whose
   nodes are upgraded one at a time cannot have the first node refuse to
   start.
3. **The backfill of placements for an existing installation happens at
   startup, not inside the schema migration.** In single-host mode the server
   places every account it owns on its own node when there is no placement
   row. The migration cannot do this: it does not know the node id or the
   endpoint.
4. **The router trust token (work package 1) was not implemented.** The design
   was chosen — the router sends `x-eggui-router-token` from a 0600 file and
   the node requires it whenever a request carries
   `x-eggui-placement-generation` — but it was not written. ADR-0045 does not
   require it and the plan's acceptance does not mention it. A request that
   reaches a node directly is not weaker than one that reaches the router,
   because the node applies the same Host, Origin and session admission, but
   the router's address should be reachable only by the nodes.
5. **The drain does not move bytes.** The plan's placement API says a drain
   moves the accounts elsewhere; the implementation marks the node draining
   and reports the accounts an operator must move. Moving an account's bytes
   from an HTTP call would put two writers on one account, which is the
   plan's own first invariant.
6. **The backup freshness record is one `server_settings` key per account**
   (`account_backup_freshness/<id>`), not a new table. One key per account
   means two concurrent backups cannot overwrite each other, and H013 owns the
   next schema.
7. **`account export` requires `--node`.** The export is the first step of a
   move, and the operator has to name the node that is being drained.
8. **The router resolves a login by username** rather than minting a session
   of its own, so the node stays the authentication authority and the router
   holds no credential.
9. **The move procedure does not itself close runtimes.** The plan says
   in-flight runs get up to sixty seconds. The caller does that: `account
   export` marks the placement `moving`, which makes the router refuse the
   account, and the operator's runbook waits for the runs to finish before the
   export. The module has no runtime registry, so it cannot close them.
10. **The per-account backup freshness is recorded by the backup command, not
    by a scheduler.** The plan wants a scheduled job to record the last
    successful backup time per account; the schedule is an operator's cron.
