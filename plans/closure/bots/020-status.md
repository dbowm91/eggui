# Bots M020 — closure record

Status: **conditionally closed** with the live-database residue and rehearsal limits recorded.

Implementation commits: `0c5d773` (ADR-0034/0035 and unblock), `0a68c10` (boundary ownership and repair), and `f27aae7` (realignment fix), on branch `feat/reconcile-agent-web-memory-20261122`. Schema remains **56**; no migration was added.

Plan: [Bots M020](../../implementation/bots/020-archive-boundary-ownership-and-repair.md).

## Implementation scope

- The store names two summary writers: `SummaryWriter::Compaction` and `SummaryWriter::Seed`; the former `upsert_conversation_summary` writer was retired, and its 10 former call sites were tests moved to one of these paths. Compaction alone installs a watermark and archives the prefix in the same transaction. A seed installs text only on an unclaimed row, does not rotate `previous_summary`, and a seed on a claimed row returns `SummaryUpdate::Claimed` before the cadence check (`crates/eggui-store/src/lib.rs:2236-2245, 8154-8190, 8243-8321, 8288-8292`).
- `Store::realign_covered_prefix` commits the archive marker and boundary together. It changes no summary text or version, and a no-archive realignment requires the new boundary to already be an archived message of that branch (`crates/eggui-store/src/lib.rs:8434-8495`). The archive operation updates `archived_at_ms` on stored rows; it does not delete or rewrite messages (`crates/eggui-store/src/lib.rs:8337-8369`).
- The maintenance pass sweeps branches with an unarchived claimed prefix; `compact_branch_inner` holds the existing per-branch lock and closes that prefix before measuring the tail against the thresholds (`crates/eggui-server/src/bots/compaction.rs:108, 174, 321-322`). The existing keep-tail remains 8 visible turns / 64 KiB (`compaction.rs:21-28`). The repair mirrors the aligned boundary to the conversation memory summary node in the same transaction (`crates/eggui-store/src/lib.rs:8484-8493`; `crates/eggui-store/src/agent_memory.rs:746-777`).
- The extraction worker test asserts that its summary write leaves `through_message_id` unset (`crates/eggui-server/src/memory_worker.rs:1322-1375`). The first compaction digest carries seeded prose (`crates/eggui-server/src/bots/compaction.rs:1550`), and an all-brief branch leaves its marker untouched until a visible turn exists (`compaction.rs:2042-2098`).

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | The store refuses to move the watermark from a non-archiving writer, and a test proves it. | The seed writer is refused on a claimed row; the test checks `Claimed` and unchanged summary, boundary and version (`crates/eggui-store/src/lib.rs:8243-8245, 29642-29694`). |
| 2 | A maintenance pass closes a covered-but-unarchived prefix without crossing either threshold, and a test proves it. | `a_claimed_prefix_is_closed_below_the_threshold` checks the sub-threshold legacy shape, an 8-message live keep-tail, and an archived prefix (`crates/eggui-server/src/bots/compaction.rs:1310-1387`). |
| 3 | The summary text is not rewritten by the repair. | The store test checks summary and version unchanged and a second close archives nothing; the server test also checks the text is unchanged (`crates/eggui-store/src/lib.rs:29700-29774`; `compaction.rs:1361-1363`). |
| 4 | The live database has a non-zero archived count and the `twentyracoons` live read is bounded by the keep-tail, not 351 rows / 1.91 MB. | **NOT MET on the live database.** The parent-recorded live pass closed nothing; the one archived row predates this repair, and the 351-message branch no longer exists live. The code-path test demonstrates the repair on a fixture, not live acceptance (`crates/eggui-server/src/bots/compaction.rs:1310-1387`). Live and rehearsal measurements are stated below. |
| 5 | Archived messages remain present, exportable and searchable; format-11 export carries the summary and markers together. | The compaction module states archived rows are retained, exportable and searchable; the store marks the existing rows rather than deleting them (`crates/eggui-server/src/bots/compaction.rs:1-5`; `crates/eggui-store/src/lib.rs:8337-8369`). The parent-recorded format-11 export shapes for live and rehearsal are below. |
| 6 | No owner message is deleted or rewritten; the row count is unchanged. | The archive path only updates the archive timestamp on the ancestor prefix (`crates/eggui-store/src/lib.rs:8337-8369`). The rehearsal branch retained 50 total rows as 28 archived plus 22 live; live totals remained 1 archived plus 339 live. |
| 7 | The full gate set is green, with exact commands and results in the closure record. | The parent recorded final-tree results below; this task did not rerun gates. The acceptance item is at `plans/implementation/bots/020-archive-boundary-ownership-and-repair.md:312-313`. |

## Fallback matrix

- If the claimed prefix is within the keep-tail, nothing is archived. When there is an archived prefix, the boundary is realigned to its end; if the branch has never been compacted, its existing claim is left in place. The stolen-boundary test confirms realignment without new archives or summary rewrite (`crates/eggui-server/src/bots/compaction.rs:174, 1394-1449`; `crates/eggui-store/src/lib.rs:8434-8495`).
- If part of the claimed prefix precedes the keep-tail, the store closes only that prefix; a second pass archives nothing (`crates/eggui-server/src/bots/compaction.rs:1310-1387`).
- A watermark that is not a message on its branch is skipped and logged; one malformed row does not stop the maintenance sweep (`crates/eggui-server/src/bots/compaction.rs:174`).
- An all-brief branch remains a no-op until a visible turn exists (`crates/eggui-server/src/bots/compaction.rs:2042-2098`).

## Gates

Results recorded by the parent on the final tree at `f27aae7`; none were rerun for this closure record.

| Command | Recorded result |
|---|---|
| `cargo test --offline -p eggui-core -- --test-threads=1` | 23 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-store -- --test-threads=1` | 305 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-server --bin eggui -- --test-threads=1` | 971 passed; 0 failed; 5 ignored. |
| `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` | Clean. |
| `cargo fmt --all -- --check` | Clean. |
| `npm --prefix web run check` | Svelte check: 0 errors, 0 warnings. |
| `npm --prefix web run build` | Built in 5.71 s. |
| `npm --prefix web run test` | 104 files / 1,054 tests passed (14.16 s). |

## Browser evidence

None. A browser gate was not required because this plan changes no client surface.

## Measured limits

- **Live acceptance is not met.** The live database is `~/.local/share/eggui/eggui.sqlite3`, schema 56. Before the repair it had 1 archived row, 339 live messages and 6 summary rows; five rows claimed messages that were not archived. The new binary's maintenance pass on the live server at `127.0.0.1:4173` ran at 17:06:34. For each of those five branches it logged “the covered prefix is inside the keep tail and the branch has no archived prefix.” Each claimed prefix had 2 to 5 messages, all inside the M018 keep-tail, so the repair closed nothing. The database remained at 1 archived row, 339 live messages and 6 summaries. That archived row came from an earlier compaction, not this repair.
- The acceptance requirement also called for the `twentyracoons` live read to be bounded instead of 351 rows / 1.91 MB. Conversation `8b14f656` no longer exists in the live database; it survives only in the owner's preserved pre-schema-56 backup. Therefore there was no live read of that branch after this repair.
- The repair was rehearsed on a copy of that preserved backup at `target/m020-rehearsal/data/eggui.sqlite3`, migrated to schema 56 on open and served on `127.0.0.1:4273` with an isolated config directory and no provider reachable. At 17:08:59 the maintenance pass closed the 50-message branch `a2634c05`: 28 rows were archived, the live read fell to 22 messages, the boundary moved to the end of the archived prefix, and the summary version stayed 1. This is evidence that the repair closes a claimed prefix on the backup copy, not evidence that the live-database item was met.
- The 351-message branch was also present in the rehearsal copy but was not closed. Its 9 visible owner/assistant turns sit at the root; the other 342 rows are wake briefs. M018's prefix-based keep-tail keeps every row after the oldest kept visible turn live. This is the recorded keep-tail policy, not a defect in this repair.
- The format-11 rehearsal export had 694 messages, 28 archived markers and 7 summaries, all 7 with a watermark. The live export had 340 messages, 1 archived marker and 6 summaries. The parent reports that both exports carry summaries and archive markers together.
- A pre-repair backup was taken first: `backups/eggui-20261130-165933-pre-M020.sqlite3` (SQLite copy) and `backups/eggui-20261130-165933-pre-M020.tar.gz` (CLI archive). Restoring either returns the database to its unrepaired state; the repair is re-runnable. No schema change or migration was made.
- Known risks: the memory worker and compaction still share one summary row; ADR-0035 / M021 address that separately. The coverage read of the watermark now tracks the archive boundary exactly, so a claim inside the keep-tail remains visible in the store. Realignment refuses to clear a boundary, so a branch never compacted keeps a claim its summary already covers.

## Recommendation

**conditionally closed** — implementation and the recorded gates are complete. The live residue and the unfulfilled live-database acceptance item are explicitly recorded; the repair's closing effect was demonstrated on a copy of the owner's preserved backup. The live `twentyracoons` result remains unverified because that branch no longer exists in the live database.
