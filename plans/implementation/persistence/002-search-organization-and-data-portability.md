# Persistence Milestone 002 — Local chat search, organization and portability

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (Foundation, Provider, Persistence M001 and Chat M001/M002 implementations are present in the uncommitted worktree).

Source roadmap: `plans/subsystems/persistence-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Make chat history easy to retrieve, organize and preserve: fast full-text search, titles, pin/archive/folders, usable browsing at scale, and safe local export/import without credential leakage.

## 2. Readiness and dependencies

HARD: Persistence M001 and Chat M001 are closed. INTERFACE: Chat M002 branch semantics are now closed; index immutable message IDs and preserve branch location in results.

## 3. Current implementation evidence

Persistence M001 provides SQLite schema v2 and Chat M002 provides immutable branch paths. SQLite FTS5 can provide deterministic local text search without a model or vector index. Backups that include files and live SQLite are reserved to Local Ops M001.

## 4. Invariants that must not regress

Search always local and limited to user's local DB; immutable message content/branches unaffected by title/folder changes; exports exclude provider keys and private configuration by default; import verifies schema/version/bounds before mutation; no hidden/archived data deletion.

## 5. Scope

IN: FTS5 index, incremental updates and rebuild path, title/manual override/optional automatic inference, pin/archive/folders, bounded pagination/filtering, client-side sort, JSON/Markdown export and JSON import with dry-run. OUT: vector search, cloud sync, multi-user sharing, live encrypted remote backup, generalized Open WebUI import.

## 6. Required production changes

Add SQLite FTS5 index over visible message text and metadata with explicit branch/search semantics; index message version IDs and show location in results. Add organization tables/fields with migrations, title update priority, pinned/archive UI. Implement versioned JSON export with file hash manifest and optional attachments metadata, but avoid provider secret material. Add validated import staging transaction with duplicate ID remapping and explicit merge/replace option; reject zip bombs and huge imports. Define source retention/trash semantics (no irreversible batch deletes by default).

## 7. Ordered work packages

### Work package A — search index

Required changes: FTS5 schema/trigger/update or explicit index owner, query syntax escaping, rebuild, ranking, highlighted snippets, pagination.

Acceptance evidence: Search finds old messages after restart; editing one branch does not cause duplicates or stale orphan hits.

### Work package B — organize and drafts

Required changes: Titles, pin/archive/folder operations and optional automatic title only after user has a model; persist drafts with scoped metadata if Chat M002 is ready.

Acceptance evidence: Manual title never overwritten by later model-generated suggestion; search/sidebar scale and remain keyboard accessible.

### Work package C — portability

Required changes: Versioned export/import, preflight validation, bounded transaction, checksum and conflict path. Separate hot backup authority remains Local Ops.

Acceptance evidence: Export/import roundtrip retains conversations, runs and versions without secrets; corrupt archive leaves existing DB untouched.

## 8. Failure, cancellation, restart and contention semantics

FTS corruption is reportable with explicit rebuild action, not silent loss of canonical messages. Import must be atomic: validation failure rolls back; duplicate IDs do not overwrite existing conversations; unsupported future schema versions reject. Automatic title failures leave manual default.

## 9. Compatibility and migration

Migration creates FTS and organization fields without rebuilding source messages incorrectly. Test from real M001 database fixtures; no destruction. Export v1 immutable schema, add future versions rather than changing meanings.

## 10. Required tests

FTS indexing under edits/branches, punctuation/unicode queries, orphan cleanup, large pagination, manual title precedence, folder moves, archive, export/import roundtrip with duplicates and corrupt/oversize payload, secret canary scan.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
# browser E2E search/organize/export/import
```

## 12. Documentation updates

architecture/search-and-export.md, import/export version rules, user data portability guide and registry.

## 13. Acceptance criteria

Owner can find a phrase in a past chat, jump to the correct message version, pin/archive/file chats, export all text, re-import into a fresh instance, and see no secrets in the export.

## 14. Stop conditions

If export cannot preserve branch graph or safely map IDs, block release and narrow the export scope explicitly rather than silently flattening messages.

## 15. Closure evidence required

FTS migration evidence, search/browser usability tests, round-trip diff of canonical conversation content, canary key absence and exact test results.

## 16. Handoff notes

FTS/search is not RAG: do not add embeddings or vector infrastructure in this milestone.

Closure evidence: `plans/closure/persistence/002-status.md`. Migration, verification results and remaining format limits are recorded there.
