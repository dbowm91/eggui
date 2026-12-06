# Space M003 - Living pages

Status: **closed** (2026-12-06) - schema 66, on top of [M002](002-agent-authorship-and-page-chat.md), which closed first. Evidence and deviations: [closure record](../../closure/space/003-status.md); the browser gate named in that record passed on 2026-12-06 (all three refresh gates green on Chromium).

Repository baseline: `5462508` for the planning baseline; implementation starts from the M002 closure commit at schema 65. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Applicable ADRs: [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md), [ADR-0040](../../adrs/ADR-0040-space-pages-and-the-library-home.md).

Primary class: capability.

## 1. Objective

A page can declare where its content comes from and be refreshed without the owner retyping it. The owner declares sources (a Library file, an approved MCP tool, or a URL), optionally schedules a refresh, and a scheduled run produces a *proposal*: a full candidate revision tied to the base revision it read, with the diff and a one-line rationale. The owner applies or rejects it. A page with explicitly declared sources may auto-apply a bounded diff; anything larger stays pending. A proposal whose base moved is superseded, never rebased.

This milestone covers sources, the proposal object, the refresh run, approval and auto-apply, the switches and the review UI. It does not add comments, sharing, bot-authored pages outside refresh, slide or sheet generation, or export of automation configuration.

## 2. Readiness and dependencies

HARD: Space M002 closed (schema 65, the page tool family, the page-scoped conversation, the conflict result). INTERFACE: the scheduled-task store and scheduler (`crates/eggui-store/migrations/0019_scheduled_tasks.sql`, `architecture/scheduled-tasks.md`); the run instruction snapshot; the tool catalog surface mask; `attachment_documents`/`attachment_chunks` for the source bundle; the approved MCP client; the page view and diff from M002; `app_settings`. OPERATIONAL: a scheduled run on a real server with a real provider; a fixture Library PDF and CSV; one approved MCP tool; a restart during a refresh.

Manual 'Refresh now' is allowed for a page with sources and is not gated by the global switch, because it is an explicit owner action. Scheduled refresh is gated by the global switch and the task's own existence.

## 3. Inspected current-state evidence

- Scheduled tasks are durable owner-editable rows with a bounded recurrence, a local scheduler and per-run history (`crates/eggui-store/migrations/0019_scheduled_tasks.sql`, `architecture/scheduled-tasks.md`); the scheduler runs only while the server runs. A page refresh is a task run, not a second scheduler.
- Notifications already deduplicate per event. A failed refresh must use that path; a new notification type would create a second dedupe rule.
- Tools are gated by `SurfaceMask` and the catalog (`crates/eggui-server/src/tools/mod.rs`). M002's page write tools are `CHAT` only; the refresh run is `SCHEDULED`, so it needs a read surface and a proposal tool rather than a widened write tool.
- The file tools are branch-scoped by ADR-0014: `read_attachment` reads attachments referenced by the selected branch. A page source is not in the branch, so the refresh run must receive a bounded server-assembled source bundle (the same grounding pattern) rather than a widened file tool.
- `attachment_documents` and `attachment_chunks` already hold extracted text and page-anchored chunks for a Library file; the source bundle can be assembled from them with the existing caps.
- The run instruction snapshot (migration `0007_run_instructions_snapshot.sql`) records what the run was told. The page block and the source bundle must be visible there, or a proposal cannot be audited.
- M002's revision list and diff render a revision pair client-side. A proposal is the same shape plus a status, so the review UI reuses that diff.
- ADR-0040 records that sources and proposals are instance-local automation configuration and are not exported. This plan keeps portable format 13 unchanged and states the limit.

## 4. Invariants and non-goals

Invariants: a scheduled run never writes a page head; it writes a proposal. An archived page pauses its refresh tasks, and a run on it fails closed. A proposal carries the base revision, title and body it read. Applying requires the base to equal the current head and the status to be pending; otherwise the result is `409 page_proposal_stale` and the proposal is superseded. One pending proposal per page: a new one supersedes the old. Auto-apply only when the page opted in, the base matches, the changed text is at most 8 KiB, changed lines are at most max(20 percent of the base page's line count, 5), and no heading is removed; every other case stays pending. A source bundle is at most 3 files, 8 KiB each and 24 KiB total, with every cut disclosed. The global switch gates scheduled refresh only. A refresh run consumes the normal token budget and is visible in task history. A failed refresh notifies once. No new network path: URL sources use the existing `fetch`, MCP sources use approved tools and their existing consent. Proposals are not exported. No secret, token or raw provider payload enters a proposal, a log or a screenshot.

Non-goals: a second scheduler; background refresh while the server is stopped; bot or delegated-agent refresh; auto-apply of an unbounded rewrite; a merge or rebase of a stale proposal; source types beyond a Library file, a URL and an approved MCP tool; webhook or event-triggered refresh; exporting sources or proposals; comments or approval by another person.

## 5. Expected changes

### 5.1 Storage (schema 66)

```sql
CREATE TABLE page_sources (
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('library_asset','mcp_tool','url')),
  ref TEXT NOT NULL CHECK(length(ref) BETWEEN 1 AND 2048),
  label TEXT CHECK(label IS NULL OR length(label) <= 160),
  added_at_ms INTEGER NOT NULL,
  PRIMARY KEY(page_id, kind, ref)
);

CREATE TABLE page_proposals (
  id TEXT PRIMARY KEY,
  page_id TEXT NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
  base_revision INTEGER NOT NULL CHECK(base_revision >= 1),
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 160),
  body_md TEXT NOT NULL CHECK(length(body_md) <= 131072),
  rationale TEXT CHECK(rationale IS NULL OR length(rationale) <= 2048),
  created_by_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  status TEXT NOT NULL CHECK(status IN ('pending','applied','rejected','superseded')),
  created_at_ms INTEGER NOT NULL,
  decided_at_ms INTEGER
);
CREATE INDEX page_proposals_pending ON page_proposals(page_id, status, created_at_ms DESC);

ALTER TABLE pages ADD COLUMN auto_apply INTEGER NOT NULL DEFAULT 0 CHECK(auto_apply IN (0,1));
ALTER TABLE pages ADD COLUMN last_refresh_at_ms INTEGER;
ALTER TABLE scheduled_tasks ADD COLUMN page_id TEXT REFERENCES pages(id) ON DELETE SET NULL;
PRAGMA user_version=66;
```

Pages are archived, not deleted, in this line, so the `SET NULL` link is defensive. Archiving a page pauses its refresh tasks in the same transaction and restoring resumes them; a scheduled run that finds its page archived writes no proposal and records `page_archived`.

`ref` is validated in code by kind: an attachment id, a server-qualified tool name from the approved MCP set, or an http(s) URL under the existing fetch policy. Rows are additive; no existing row changes meaning.

### 5.2 Refresh run and proposal tool

`page_read` and `page_search` widen to `CHAT | SCHEDULED`; the M002 write tools stay `CHAT`. A new catalog entry `page_propose_revision` is category `Documents`, capability `Write`, surface `SCHEDULED`, with a 16 KiB body cap and a 4-call-per-run cap. It requires the run's `page_id` scope and a base revision, inserts a `page_proposals` row, marks older pending proposals superseded, and returns the proposal id and status. It cannot write `pages`.

A refresh run is a scheduled task with `page_id` set. Its instruction template names the page and says the only write available is a proposal. Context: the page block (as M002) plus a bounded source bundle assembled by the server from `attachment_documents`/`attachment_chunks` for Library sources, the URL list for URL sources, and the tool manifest for MCP sources. The bundle and the block are recorded in the run instruction snapshot.

Manual `POST /api/v1/pages/{id}/refresh` enqueues one one-shot run on the `SCHEDULED` surface without creating a task, so the proposal tool is available and the head-write tools are not. Scheduled refresh requires the task and the global switch.

### 5.3 Approval, auto-apply and switches

`GET /api/v1/pages/{id}/proposals?status=pending`; `POST /api/v1/pages/{id}/proposals/{pid}/apply` with `{expected_revision}`; `POST /api/v1/pages/{id}/proposals/{pid}/reject`. Apply re-checks inside one transaction: proposal pending, base equals the current head, then inserts a revision with `author_kind = agent`, `source_run_id` and the proposal body, updates the head, prunes retention, marks the proposal applied. A stale proposal is marked superseded and returns `409 page_proposal_stale`.

Auto-apply runs at proposal creation under the same transaction and the bounds above, including the short-page floor; it writes an applied proposal and a revision. The changed-text measure is a line diff: removed lines plus added lines, with headings compared by their text. A removal of any heading refuses auto-apply.

Switches: `app_settings` key `space_refresh_enabled` (default 0) gates scheduled refresh; `pages.auto_apply` gates auto-apply; deleting the task or the page stops the next run. A refresh with no body change records the run and sets `last_refresh_at_ms` but writes no proposal.

### 5.4 Web

The page view gains a Sources panel (add/remove a Library file, a URL, an approved MCP tool), a Refresh control with 'Refresh now' and 'Schedule refresh', and a Proposals inbox with the diff, the rationale, the run link, Apply and Reject. The header shows last refreshed and the last outcome. A pending proposal on a page the owner is editing shows a notice, not a silent reload.

### 5.5 Export and docs

Portable format stays 13: sources and proposals are not exported, as ADR-0040 records. On import, a page arrives without sources and with `auto_apply = 0`. Document the limit in `architecture/space.md` and `architecture/scheduled-tasks.md`; add the source and proposal terms to `plans/001-terminology-and-domain-model.md` on acceptance.

## 6. Ordered work packages

### A - Schema 66 and the proposal store

Add the tables and columns, the source CRUD, the proposal create/apply/reject/supersede calls and the auto-apply bounds. Tests: stale apply, heading removal refusal, one pending proposal, retention unaffected, `foreign_key_check` clean.

### B - Source bundle and the proposal tool

Widen the read tools to `SCHEDULED`, add `page_propose_revision`, assemble the bounded source bundle and record it in the instruction snapshot. Tests: a scheduled run cannot write the head; the bundle caps and cut disclosure; an unapproved MCP tool is absent; a URL outside policy is refused before the run.

### C - Scheduled scope and switches

Add `scheduled_tasks.page_id`, the refresh template, manual refresh, the archive pause/resume, the global switch, last-refreshed state and the one-notification failure path. Tests: the switch blocks scheduled refresh and not manual refresh; a restart mid-refresh leaves no partial proposal; a repeated failure notifies once; a deleted page stops the task.

### D - Review UI

Add the Sources panel, the refresh controls, the proposals inbox and the diff. Tests: apply is disabled on a stale proposal; reject removes it from the inbox; the run link opens the run; the notice appears instead of a reload.

### E - Docs and the live gate

Update the architecture documents and run a live refresh on a page with a Library PDF, a URL and one MCP tool: a proposal is produced, applied, and a second refresh with no change records no proposal; a manual edit between proposal and apply produces `409`. Capture the evidence.

## 7. Concurrency, crash, cancel and error semantics

Proposal creation and supersession are one transaction. Apply and a concurrent owner save serialize on the page row; exactly one wins and the other gets a conflict. A crash after the model turn but before the proposal insert leaves a run with no proposal and no page change; a crash after apply leaves the revision and the applied status together. A cancelled run writes nothing. A superseded proposal stays readable for audit. A failed source read is recorded in the proposal rationale as a gap, not silently dropped. A notification failure never fails the refresh.

## 8. Migration and compatibility

Schema 66 is additive; `foreign_key_check` must pass; existing scheduled tasks keep `page_id = NULL` and behave exactly as before. `app_settings` gains one key with a default that preserves today's behaviour (no scheduled refresh). Portable format 13 is unchanged, and an import sets `auto_apply = 0`. No event or message shape changes.

## 9. Tests and verification commands

Focused: `a_stale_proposal_is_superseded_and_never_applied`, `auto_apply_refuses_a_heading_removal`, `auto_apply_refuses_a_rewrite_over_twenty_percent`, `a_refresh_run_cannot_write_the_page_head`, `a_refresh_with_no_change_records_no_proposal`, `the_global_switch_blocks_scheduled_refresh_but_not_manual_refresh`, `a_source_bundle_is_bounded_and_discloses_every_cut`, `a_failed_refresh_notifies_once`, `archiving_a_page_pauses_its_refresh_task`, `proposals_are_not_exported`.

Commands to run at implementation (not yet executed):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store
cargo test -p eggui-server
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
npm --prefix web run test:e2e -- space-m003.spec.ts
```

## 10. Acceptance

- A page with a Library PDF, a URL and one MCP tool produces a proposal on a scheduled run and on 'Refresh now'.
- Applying a current proposal writes one attributed revision; applying a stale one returns `409` and supersedes it.
- Auto-apply refuses a heading removal, a rewrite over 20 percent and a change over 8 KiB; each stays pending.
- A scheduled run has no tool that can write the head; the evidence is the resolved tool set recorded in the run.
- A repeated failure produces exactly one notification; a no-change refresh produces no proposal and updates last refreshed.
- A restart during a refresh leaves no partial revision or proposal.

## 11. Stop conditions

Stop and re-plan if a scheduled run can write the head; if a proposal can apply without a base check; if the source bundle is unbounded or reads bytes outside the declared sources; if auto-apply can remove a heading or rewrite a large fraction; if the line requires exporting automation configuration; or if a second scheduler or a webhook appears.

## 12. Closure evidence and handoff

A closure record at `plans/closure/space/003-status.md` with commits, the live refresh transcript, the resolved tool sets, the apply/reject/stale evidence, the notification count, the restart evidence, the screenshots, known limits and a recommendation. On closure, update the roadmap and registry. Any later deck view or bot authorship is a new plan and, for bot authorship, a new grant decision.