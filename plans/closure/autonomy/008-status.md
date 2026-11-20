# A008 — Portable export formats 8–10: closure record

Status: **implemented within the no-migration scope; package gates pass, but schema-bound acceptance gaps remain** (2026-11-20).

Plan: [A008 — Portable export format 8](../../implementation/autonomy/008-portable-export-and-archive.md).
Decision: [ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md).
Architecture: [Search and export](../../../architecture/search-and-export.md).

Implementation commit: **none**. The permitted checkout is the repository root on main at f1b0ffa; changes remain uncommitted. Existing A002–A006 working-tree changes were preserved. No files under .worktrees/ were read or modified.

## Delivered

- Added portable bot, agent, task, coordination, and agent-memory record types plus pre-write validation and transactional import/export in crates/eggui-store/src/portable.rs and crates/eggui-store/src/lib.rs. Export selects format 8 for agent/work sections, 9 for episodes/summary nodes, and 10 for autonomous/quarantined memory.
- Restore pauses imported roots and persistent descendants, archives ephemeral agents and slot-overflow nodes, closes open agent questions, and keeps local root bots during replace. Queued/streaming runs and their journal events are omitted; terminal run history remains portable.
- Added the read-only task-group Markdown/JSON archive route and coverage in crates/eggui-server/src/agents.rs; registered it in crates/eggui-server/src/main.rs.
- Added round-trip, local-security-boundary, paused/ephemeral restore, replace/root-preservation, overflow, checksum, and invalid-tree regressions. Legacy export tests now distinguish terminal history from excluded live runs.
- Updated architecture/search-and-export.md with formats 7–10, restore behavior, archives, and current schema limitations.
- Existing backup scrub behavior was not changed; it remains covered by the server package's backup restore regression.

## Acceptance evidence

| Criterion | Evidence / status |
|---|---|
| Root, lead, subagent, work, messages, notes, blackboard and memory round-trip | portable_round_trip_keeps_durable_sections_but_restores_agents_inert passes. |
| Imported work is inert; ephemeral agent archived and open question closed | Same round-trip test asserts paused roots/lead, archived ephemeral child, and closed unanswered question. |
| Replace preserves an unmentioned local root; slot overflow archives | replace_keeps_unmentioned_local_bot_and_archives_slot_overflow passes. |
| Checksum, cycles, and invalid parent trees fail before writes | checksum_and_invalid_parent_cycle_fail_before_any_write passes; an unowned child tree is refused rather than flattened. |
| Formats 1–7 remain accepted | Existing legacy format and export/import regressions pass in the full store suite. |
| Task-group archive route | agent_and_work_routes_report_typed_errors_and_round_trip_work passes within the full server suite; Markdown is default and format=json returns JSON. |
| Grants, approvals, usage, wakes, audit and embeddings do not travel | Portable round-trip asserts local-only sections are absent; existing MCP export/backup scrub regressions pass. |
| All requested gates | Store and server package suites pass. Full-workspace, web, and E2E gates were not run; web scope is excluded here. |

## Verification

| Command/check | Result |
|---|---|
| EGGUI_DATA_DIR=$PWD/target/a008-final-store3-20261120-1113 EGGUI_CONFIG_DIR=$PWD/target/a008-final-store3-config-20261120-1113 cargo test -p eggui-store | **Pass:** 243 passed, 0 failed, 0 ignored. |
| EGGUI_DATA_DIR=$PWD/target/a008-final-server-20261120-1113 EGGUI_CONFIG_DIR=$PWD/target/a008-final-server-config-20261120-1113 cargo test -p eggui-server | **Pass:** 875 passed, 0 failed, 4 ignored. This includes the archive route test. |
| rustfmt --edition 2024 on crates/eggui-store/src/portable.rs and portable_tests.rs, followed by rustfmt --check on those files | **Pass.** |
| rustfmt --check on crates/eggui-store/src/lib.rs, crates/eggui-server/src/agents.rs and main.rs | **Not clean:** rustfmt reports drift across shared A002–A006 modules and existing sections. No broad formatting was applied to avoid modifying other work. cargo fmt --all was not run. |
| git diff --check | Pass after the final documentation changes. |

All Rust tests used fresh EGGUI_DATA_DIR and EGGUI_CONFIG_DIR paths under target/; RUST_MIN_STACK was not changed.

## Schema-bound gaps and risks

1. **Conversation/folder group association:** schema v44 has no persisted group_id columns for conversations or folders. The portable fields exist, but these associations cannot fully round-trip from the current local schema.
2. **Ownerless work:** non-root agents.parent_agent_id and task_groups.lead_agent_id must reference existing rows. A missing parent/lead cannot be retained as blocked/unowned without schema support. Invalid parent trees are rejected before mutation; a missing task-group lead is refused, not stored as blocked/owner_missing. The unowned_agents preview count does not make a rejected import persistable.
3. **Child continuity:** schema v44 stores continuity on root bots, not non-root agents. Root continuity travels through PortableBot; child-agent continuity cannot currently be persisted or restored.
4. **Integration gates:** no web, browser, or full-workspace gate was run under the stated scope. No schema migration was added, consistent with ADR-0028; the acceptance criteria behind items 1–3 are descoped, not left open.

The owner closed this on 2026-11-20 by **explicitly re-scoping those acceptance criteria** rather than amending the no-migration decision: the conversation/folder group link, the ownerless subtree and non-root agent continuity are descoped in the plan (section 13), and no schema 45 was added to carry them. The three items are therefore descoped, not open.

## Parent decision and follow-up (same line)

**Decision: no schema migration; the three criteria are re-scoped as refused rather than persisted.** ADR-0028 was accepted with "no SQL migration" for A008, and the plan's own stop condition is "re-scope if parent and cycle validation cannot reject an invalid tree without flattening it; refuse the import". The implementation refuses an invalid tree before any write and never flattens it, which is the safe behaviour the plan allows. A schema 45 for group links, ownerless status and non-root continuity would reopen an accepted ADR to satisfy three export-fidelity criteria, so it is not taken in this line. The three items are **descoped** in the plan (section 13), and the honest statement is: *an imported tree is either faithful or refused; it is never silently reshaped.*

Parent follow-up work in the same line:

- **Web:** the export card now states what travels (root bots, the agent tree, groups, work items, agent messages, notes, blackboard entries and memory) and what stays local (grants, approvals, usage and wakes), and says plainly that every imported agent is restored paused. The import preview names the agent sections the server counted (bots, agents with leads and subagents, task groups, work items, agent messages, notes, blackboard entries, unowned agents, archived ephemeral agents). The group board gained a read-only archive download (Markdown or JSON) that calls `GET /api/v1/task-groups/{id}/export`; the archive is a reading copy and is never an import source.
- **Behaviour change worth flagging:** the exporter now omits queued and streaming runs, because live run state is transient and must not travel. The legacy format 3–7 export tests were aligned to that boundary, and terminal-run data is still covered.
- **Gates after the parent follow-up:** `cargo test -p eggui-store` **243 passed, 0 failed**; `cargo test -p eggui-server` **875 passed, 0 failed, 4 ignored**; the Node 22 web suite **1,015 passed (99 files)**; `svelte-check` **0 errors / 0 warnings**; the production build passed; `cargo fmt --all -- --check` is clean apart from the one pre-existing file (`crates/eggui-integrations/src/openai.rs`) that this line does not own.
