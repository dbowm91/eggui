# Memory M029 — Episode retention class, agent folder scope, and the plain-chat retrieval count

> **2026-12-24 reconciliation:** superseded in part by [Bots M032](../bots/032-autonomous-memory-correctness.md). B1 fixes the agent folder fallback and B2 carries `retention_class` through the portable export/import with fail-closed legacy/checksum handling. The plain-chat 5-result slice is **withdrawn**: current `memory_search` defaults to 8 and the handler uses it; no 5-result change is authorized. No schema migration or portable format bump was added by M032; the current portable format ladder is 11–13 (Space M002 raised it to 13). See [Bots M032 closure](../../closure/bots/032-status.md). The historical planning text below is retained for reference and its status, schema and format statements describe the 2026-12-03 tree.

Historical status: **ready** (2026-12-03), planning only; not implemented as a
standalone plan and superseded in part on 2026-12-24 by Bots M032 (see the
reconciliation note above). The historical plan assumed no new migration, no
API/event/export-format bump, and repository baseline `56e0bab` plus the
uncommitted Memory M028 working tree (schema 61, migration
`0061_memory_episode_fts.sql`).

Companion plan: [Memory M028](028-episode-retrieval.md).
Companion research: [2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F6).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), findings 2, 4 and 5.

Primary class: correctness — a retention label, a scope fallback and a retrieval count
that each changed while M028 was being delivered.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(the retention classes this plan preserves),
[ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md) and
[ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md) (the portable format whose
reader contract is unchanged).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

M028 made episodes retrievable. Three things around that feature are wrong, and each
was introduced or exposed by M028 itself:

1. **The portable export drops the retention class.** An exported episode returns as
   `warm` whatever it was, so a bundle round trip turns a cold episode warm and an
   archived episode — which is deliberately out of model retrieval — into a searchable
   one. The bundle is supposed to carry the memory hierarchy faithfully.
2. **The agent folder fallback join can never match.** A persistent agent with no
   folder of its own, attached to a bot, resolves to no episode scope at all, so the
   episodes that qualify are unreachable. It fails closed, so nothing leaks; it just
   silently stops finding.
3. **An ordinary chat now gets five memory hits where it used to get every hit the
   8 KiB budget allowed.** The limit was written for the episode case and now applies
   to chats that have no episodes at all.

## 2. Readiness and dependencies

- **Hard:** none. Memory M028 is implemented and closed.
- **Interface:** the `retention_class` column and its check constraint
  (`crates/eggui-store/migrations/0048_bot_wake_episodes_and_retention.sql:22-23`);
  the episode FTS table and its triggers (migration 0061); the existing
  `search_episodes` store function.
- **Operational:** the tree is committed. `plans/003-planning-process.md` §5 wants
  implementation commits in a closure record, so this milestone's implementer commits
  the tree and cites that commit in the record.

## 3. Inspected current-state evidence

- `PortableMemoryEpisode` (`crates/eggui-store/src/portable.rs:151-165`) has no
  `retention_class` field. The bundle's episode query (`:234`) selects
  `id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms`
  and omits the column. The import's episode insert (`:1229`, inside the
  `format_version >= 9` branch) omits it too, so the row lands on the column default
  `'warm'`.
- The default is the column default, not a rounding: the migration adds
  `retention_class TEXT NOT NULL DEFAULT 'warm' CHECK(retention_class IN ('hot','warm','cold','archive'))`.
- The archive class is excluded from model retrieval by design
  (`crates/eggui-store/src/agent_memory.rs:425`, asserted by
  `episode_search_reads_hot_warm_cold_excludes_archive_and_changes_no_class`, `:1340`).
  An exported archive episode therefore comes back searchable.
- The round-trip test `episode_search_survives_portable_export_and_import_without_exporting_the_index`
  (`crates/eggui-store/src/lib.rs:32935`) seeds the episode with `'warm'`
  (`:32949`), which is exactly the value the export drops it to. The test cannot
  detect the defect.
- `memory_limit` (`crates/eggui-server/src/main.rs:8323-8326`) is
  `if has_episode_scope && episodes.is_empty() { 8 } else { 5 }`, with
  `MEMORY_SEARCH_MEMORY_LIMIT = 5` (`:8231`) and
  `MEMORY_SEARCH_RESULT_LIMIT = 8` (`:8233`). An ordinary owner chat has no
  episode scope, so it takes the 5 branch. Before M028 the renderer emitted every
  retrieved memory under the 8 KiB byte break, with no count limit.
- The agent scope query joins `LEFT JOIN folders bf ON bf.id=b.id`
  (`crates/eggui-store/src/agent_memory.rs:403-406`) — a folder id against a bot id.
  Every sibling query uses the bot's folder: `bf.bot_id=a.bot_id` (`:209`, `:327`,
  `:943`) or `bf.bot_id=b.id` (`:627`, `:912`). The wrong join makes
  `COALESCE(a.folder_id, bf.id)` always NULL for a bot-attached agent with no folder
  of its own.

### Why the original tests missed each defect

- **Retention class.** The round-trip test seeded the one value the bug preserves, so
  the round trip was byte-identical and the test passed. A test that seeds a non-default
  class is what was missing.
- **Folder fallback.** The scope query is exercised by tests that give the agent its
  own `folder_id`, so `COALESCE` never reached the fallback. No test covered a
  bot-attached agent with a NULL folder.
- **Plain-chat count.** The M028 tests assert the split for the *episode* case
  (`memory_search_payload_splits_five_memories_and_three_episodes`,
  `crates/eggui-server/src/main.rs:39697`). No test asserted the ordinary-chat count
  against the pre-M028 behaviour, so the change from "every hit the budget allows" to
  "five" passed unnoticed.

## 4. Invariants and non-goals

**Invariants.** The retention class travels with the episode it belongs to. A bundle
round trip preserves hot, warm, cold and archive exactly. The archive class stays out
of model retrieval after an import, as it is before it. A persistent agent's episode
scope resolves the same way every sibling query resolves it. An ordinary chat's
retrieval is not smaller than it was before M028. Scope isolation is unchanged: a
chat still sees only its own scope, and a failure to resolve a scope resolves to
nothing rather than to something broader.

**Non-goals.** No new migration and no schema change — the column already exists.
No change to the retrieval ranking, the harness, the memory budget, the episode FTS
table or its rebuild. No change to the episode quota, the retention passes or the
`hot`/`warm`/`cold` transitions. No change to how many episodes a bot-scoped
search returns. No dense retrieval, and no change to the M014 gate.

## 5. Expected changes

### Store — portable bundle

- `crates/eggui-store/src/portable.rs`:
  - `PortableMemoryEpisode` gains a `retention_class: String` field with a serde
    default of `warm`, so a bundle written before this plan still imports.
  - The bundle's episode query (`:234`) selects the column.
  - The import's episode insert (`:1229`) writes the column.
  - The exported bundle's format version is **not** bumped: see §8.

### Store — episode scope

- `crates/eggui-store/src/agent_memory.rs:403-406`: the join becomes
  `LEFT JOIN folders bf ON bf.bot_id=b.id`, matching the sibling queries.

### Server — plain-chat retrieval

- `crates/eggui-server/src/main.rs:8323-8331`: an ordinary chat with no episode
  scope keeps the pre-M028 behaviour and renders every retrieved memory the 8 KiB
  byte break allows, as it did before M028. The episode-scoped branches keep their
  current split.

### Records

- `plans/closure/memory/028-status.md`: requirement 6's PASS is corrected. Its
  evidence, the round-trip test, seeded `warm` and therefore could not observe the
  dropped column. The corrected entry states what the test proves and what this plan
  adds.

## 6. Ordered work packages

**WP1 — The retention class travels.**
Struct, export query, import insert, serde default. Deliverable: a bundle round trip
preserves each class, and a pre-plan bundle still imports.

**WP2 — The agent folder fallback resolves.**
One join condition. Deliverable: a persistent agent with no folder of its own, attached
to a bot, resolves to that bot's folder, exactly as the sibling queries do.

**WP3 — The ordinary chat keeps its retrieval count.**
One branch in the limit selection. Deliverable: an ordinary chat renders every memory
the byte break allows; the episode-scoped split is unchanged.

**WP4 — The M028 record states what its test proved.**
Correct requirement 6 and name this plan. Deliverable: no sentence in the record
claims a round-trip fidelity the test did not establish.

Each package is independently verifiable; WP2 and WP3 change behaviour in different
surfaces and can land in any order after WP1.

## 7. Crash, cancel, error and concurrency semantics

- A bundle whose episode carries an unknown class is rejected by the column check
  constraint on import, as any other invalid value is; the import fails as one
  transaction and leaves no partial bundle.
- A bundle written before WP1 imports with `warm`, the column default. That is the
  same value the pre-plan importer produced, so no bundle regresses.
- The scope join change can only widen a scope from "no scope" to "the bot's folder".
  The bot's folder is the scope the sibling queries already use, so no chat gains
  another chat's episodes. A test asserts the widened case returns only the bot's own
  episodes.
- The retrieval-count change can only widen an ordinary chat's result. It changes no
  budget, no ranking and no policy gate.

## 8. Migration and compatibility

- **No migration.** The column exists; only the bundle's projection of it changes.
- **No format version bump.** The writer selects the bundle version by content
  (`crates/eggui-store/src/lib.rs:10416-10432`): 11 with conversation summaries or
  archived markers, 10 with autonomous memory, 9 with the memory hierarchy, and so on.
  Episodes alone are format 9, and the reader accepts 1 to 11 (`:17306`). The new
  field is additive and the reader contract for formats 1 to 11 is unchanged, so the
  writer keeps the version it would have written anyway.
- **Compatibility with older readers.** A build without this plan reads a bundle that
  carries `retention_class`: serde drops the unknown field, and the bundle checksum
  is computed over the serialized data (`:16853`) and verified on import
  (`:17311`), so the older build's recomputed digest does not match and it **refuses
  the bundle** with the existing checksum error. That is a deliberate fail-closed
  outcome, recorded here as a known consequence: a bundle written by this plan is not
  importable by a build that predates it.
- **If the owner wants old readers to keep importing**, that needs a bundle format
  bump to 12 and its own portable-format ADR. This plan does not do that, and does not
  authorize it.

## 9. Focused tests

- A bundle round trip preserves a `hot`, a `cold` and an `archive` episode's
  class; the imported archive episode is still out of model retrieval.
- A bundle written without the field still imports, with `warm`.
- The export query and the import insert both carry the column.
- A persistent agent with a NULL `folder_id` attached to a bot resolves that bot's
  folder as its episode scope, and its episode search returns only that scope's
  episodes.
- An ordinary chat renders every retrieved memory the byte break allows, and an
  episode-scoped search still splits five memories and three episodes.
- The existing suites stay green:
  `episode_search_survives_portable_export_and_import_without_exporting_the_index`
  (`crates/eggui-store/src/lib.rs:32935`),
  `episode_search_reads_hot_warm_cold_excludes_archive_and_changes_no_class`
  (`crates/eggui-store/src/agent_memory.rs:1340`),
  `memory_search_returns_the_bots_own_episode_with_retention_and_source`
  (`crates/eggui-server/src/main.rs:39497`),
  `memory_search_policy_gate_and_budget_cover_episodes_too` (`:39547`),
  `memory_search_payload_splits_five_memories_and_three_episodes` (`:39697`),
  `memory_search_payload_cut_is_disclosed_once` (`:39777`).

**Why the earlier suite missed these.** Each new test must seed a **non-default**
retention class, must exercise the **NULL-folder** agent path, and must assert the
**ordinary-chat** count against the pre-M028 behaviour. A test that reuses the
existing fixture state passes on the unfixed tree.

## 10. Broad tests and verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
```

No browser gate: the affected surfaces are the portable bundle and the model-facing
tool payload, not a rendered page. The M028 browser evidence stays valid.

## 11. Docs

- `architecture/memory.md`: the retention class's travel through the portable bundle,
  if the page states the bundle's contents and does not already say so.
- `plans/closure/memory/028-status.md`: the requirement 6 correction in WP4.
- `plans/subsystems/memory-roadmap.md` and `plans/registry.md`: M029's status when
  it closes.

## 12. Acceptance

1. A bundle round trip preserves every episode's retention class, and an archived
   episode is still out of model retrieval after the import.
2. A bundle written before this plan still imports.
3. A persistent agent with no folder of its own, attached to a bot, resolves that
   bot's folder as its episode scope and finds its qualifying episodes.
4. An ordinary chat's retrieval is not smaller than it was before M028.
5. The episode-scoped memory/episode split is unchanged, and the M014 gate is
   untouched.
6. `plans/closure/memory/028-status.md` requirement 6 is corrected, and no statement
   in that record claims a fidelity its cited test did not establish.
7. The full Rust gate passes.

## 13. Stop conditions

- Stop if carrying the retention class would require a schema change. It does not;
  the column exists and is populated.
- Stop if the folder-fallback change would let an agent see another scope's
  episodes. It must not; the sibling queries are the reference.
- Stop if the ordinary-chat count cannot be restored without raising the 8 KiB memory
  budget. The byte break is the limit; the count is not.
- Stop if the record correction would require changing a verdict on an M028 item this
  plan does not touch.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the exact
commands and their results, and the corrected record text in
`plans/closure/memory/029-status.md`. Update the memory roadmap and the registry.

Handoff: the portable bundle's reader contract is unchanged, so Local Ops M002's
export and import paths need no change. If the owner later wants bundles written by
this build to remain importable by older builds, that is a format-12 decision with its
own ADR; this plan records the fail-closed consequence and stops there.
