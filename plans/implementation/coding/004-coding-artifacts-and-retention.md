# Coding M004 — Coding artifacts, preview and retention

Status: **conditionally closed** — artifacts, preview and retention are implemented and gate-verified; the real-build transcript is blocked by the provider gateway. See [closure](../../closure/coding/004-status.md).

Repository baseline: planning at `ed12785` (schema 22). Implementation starts at the Coding M003 closure commit, which owns schema 24, the ACP loop and the `build_software` tool. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md), [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: capability.

## 1. Objective

Turn a completed coding build into something the owner can actually use in chat: a validated deliverable, saved automatically to the Library, rendered as an artifact card, previewable in an isolated browser origin for HTML, downloadable, reusable in another chat, and continuable in the same workspace. Workspaces remain manageable after the build; deleting a workspace does not delete the deliverable. Scheduled tasks gain the same artifact path.

This milestone also closes the backup reference gap for standalone generated Library assets, because a coding deliverable that is not attached to a user message must survive a local backup.

## 2. Readiness and dependencies

HARD: Coding M003 closed and its closure record recommends `closed`. M003's tool writes `.eggui/artifacts.json` and returns manifest entries; M004 validates and captures them.

INTERFACE: `AttachmentStore::put/get` and attachment metadata (`crates/eggui-server/src/main.rs:587-842`); `Store::register_attachment` and `register_library_asset`; `library::capture_generated_asset` (`crates/eggui-server/src/library.rs:317`); `LIBRARY_KINDS` (`crates/eggui-store/src/lib.rs:306`); `local_ops::referenced_ids` (`crates/eggui-server/src/local_ops.rs:525`); the second listener and its session model (`crates/eggui-server/src/sandbox.rs`); `generation-event-v1.md`; `SCHEMA_VERSION = 24`.

OPERATIONAL: a real coding build that produces a single-file HTML game; a browser gate that can run it in the sandbox origin.

SOFT: multi-file artifacts, dev-server previews and PDF preview are future.

## 3. Inspected current-state evidence

- `capture_generated_asset` is best-effort and returns `()` (`crates/eggui-server/src/library.rs:317-340`). It registers a `generated` Library asset from an existing attachment but does not return the asset row, so M004 needs a returning variant or a lookup after capture.
- Library kinds are `image`, `pdf`, `document`, `spreadsheet`, `presentation`, `text`, `other` (`crates/eggui-store/src/lib.rs:306`). HTML maps to `text`; an archive maps to `other`; images map to `image`; PDFs map to `pdf`. Adding a new kind would require a table rebuild and is not justified.
- `AttachmentStore` stores `{id}.blob` plus `{id}.json`, verifies sha256, rejects symlinks and publishes atomically (`crates/eggui-server/src/main.rs:587-842`). `read_attachment` serves images inline and other types as downloads. The private data directory and attachments are already the durability boundary.
- `local_ops::referenced_ids` selects only `message_attachments` (`crates/eggui-server/src/local_ops.rs:525-534`). A standalone generated Library asset—such as a research PDF that no message references—is therefore not included in a Local Ops backup. This is an existing gap that also affects coding deliverables; M004 fixes it by unioning `library_assets` and `coding_artifacts` references.
- The sandbox listener is a separate loopback origin with its own router, headers, five-minute sessions and no shared cookies (`crates/eggui-server/src/sandbox.rs`). It serves exactly three routes today — `/sandbox.html`, `/sandbox.js`, `/healthz` — and `start(addr, sessions)` already takes a `SandboxSessions` registry, so an additional registry is passed the same way rather than exposing a private one. Preview grants need a `PreviewRegistry` created in `main` and handed to both the app state and the listener.
- The app shell has no generic artifact card. `ResearchPaperCard.svelte` is the closest pattern: a generated download card inside a message. M004 adds a coding-specific card rather than overloading the research card.
- The event envelope is versioned in `architecture/generation-event-v1.md`; unknown event kinds must be tolerated by the web client. M004 adds `coding_artifact` as an additive event and a message part, not a breaking envelope change.
- Library deletion is two-stage: a trashed asset keeps bytes and a 30-day restore window; a purge removes the row and the attachment only when no message references remain. M004 must not make an artifact row block a purge or make a purge break a chat card.

## 4. Invariants and non-goals

Invariants:

- Every artifact path is relative, uses `/`, contains no `..`, no absolute prefix, no backslash, no NUL and no symlink; it resolves inside its workspace root. A path that fails any check is rejected with `invalid_artifact_path`.
- A manifest is untrusted. Unknown fields are ignored; unknown kinds and duplicate paths are rejected; at most 32 deliverables; at most 25 MiB per file; at most 100 MiB per run; at most one `entrypoint` HTML.
- Capture is idempotent for `(workspace_id, relative_path, sha256)`. A retry, a replayed event or a rebuilt identical file does not create a second attachment, Library asset or card.
- An artifact is a `generated` Library asset. The bytes live in the attachment store; there is no second blob store. The chat card downloads through the existing attachment route.
- Deleting a workspace or a workspace file never deletes a Library asset. Purging a Library asset sets the artifact's links to null and the card degrades to “Removed from Library”; it does not break the message.
- A preview grant is per artifact, unguessable, expires after one hour, is revoked on workspace delete or artifact removal, and serves only files under the artifact's parent directory. It never sets a cookie and never shares the app origin.
- The preview response is a static file with a strict CSP, `nosniff`, `no-referrer`, `no-store` and an exact `frame-ancestors` allow-list. There is no directory listing, no range abuse, no symlink follow and no 8 MiB-plus response.
- The iframe uses `sandbox="allow-scripts allow-pointer-lock"` without `allow-same-origin`, so generated code runs in an opaque origin and cannot read app cookies or storage.
- The card is rendered from persisted metadata and survives reload. A missing workspace root disables preview but not download or Library access.
- No artifact path, workspace path, provider key or raw CodeGG output appears in an event, card, log or export.
- Scheduled and ordinary runs use the same capture path; a scheduled notification may link to the conversation but does not embed the artifact bytes.

Non-goals:

- Multi-file directory artifacts. A single HTML file, image, PDF, generic file or agent-produced archive only.
- Multi-file applications that rely on `fetch()` or XHR for relative assets; a sandboxed opaque origin may block them. A single-file HTML deliverable with inline assets is the supported path in M004.
- Preview traffic to external origins. The preview CSP allows only its own origin plus `data:`/`blob:` assets; a game that needs a CDN must inline or bundle the asset.
- Dev-server previews, port publishing, WebSocket proxying or hot reload.
- In-app PDF preview, code editing, diff rendering, syntax-highlighted source view or a file tree editor.
- Artifact export in portable format 7; a future format is required.
- Public links, sharing, cloud storage or cross-device sync.
- Image generation or model-authored HTML outside the coding workspace. The existing CSP that forbids model HTML in assistant messages is unchanged; only the sandbox origin serves generated HTML.
- Granular coding tools in the general harness.

## 5. Expected changes

### Storage (schema 25)

`crates/eggui-store/migrations/0025_coding_artifacts.sql`:

```sql
CREATE TABLE coding_artifacts (
  id TEXT PRIMARY KEY,
  workspace_id TEXT REFERENCES coding_workspaces(id) ON DELETE SET NULL,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
  library_asset_id TEXT REFERENCES library_assets(id) ON DELETE SET NULL,
  attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
  relative_path TEXT NOT NULL,
  title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
  kind TEXT NOT NULL CHECK(kind IN ('html','image','pdf','file','archive')),
  entrypoint INTEGER NOT NULL DEFAULT 0 CHECK(entrypoint IN (0,1)),
  bytes INTEGER NOT NULL CHECK(bytes >= 0),
  sha256 TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  deleted_at_ms INTEGER
);
CREATE UNIQUE INDEX coding_artifacts_capture
  ON coding_artifacts(workspace_id, relative_path, sha256)
  WHERE deleted_at_ms IS NULL;
CREATE INDEX coding_artifacts_message
  ON coding_artifacts(conversation_id, created_at_ms DESC);
CREATE INDEX coding_artifacts_live
  ON coding_artifacts(deleted_at_ms, created_at_ms DESC);
PRAGMA user_version=25;
```

`SCHEMA_VERSION = 25`. Add `coding_artifacts` to `table_counts`. Add store methods: `insert_coding_artifact` (idempotent), `get_coding_artifact`, `list_coding_artifacts_for_conversation`, `list_coding_artifacts_for_workspace`, `soft_delete_coding_artifact`, `set_coding_artifact_library_asset`.

### Manifest contract

`.eggui/artifacts.json`:

```json
{
  "version": 1,
  "deliverables": [
    {
      "path": "index.html",
      "title": "Pizza Flappy Bird",
      "kind": "html",
      "entrypoint": true
    }
  ]
}
```

- `version` must be `1`; unknown fields are ignored.
- `path` is relative, 1–240 characters, POSIX separators, no `.`/`..` component, no symlink, regular file.
- `title` is 1–120 characters after trimming; display text only.
- `kind` is one of `html`, `image`, `pdf`, `file`, `archive`; it must agree with the sniffed media type for `html`, `image` and `pdf`.
- At most one `entrypoint`; it must be `html`. If none is declared and exactly one HTML deliverable exists, it becomes the entrypoint. If several HTML deliverables exist without a declaration, the first in manifest order becomes the entrypoint and a warning is returned.
- If the manifest is absent, fall back to `index.html` at the workspace root, then `dist/index.html`. If neither exists, no artifact is captured and the tool result says so.
- If the manifest is present but invalid, capture nothing for that run and return up to three validation errors as warnings; the files remain in the workspace and the owner can still open it.

### Capture pipeline

1. Parse and validate the manifest against the workspace root on the host side of the bind mount. Canonicalize the root once; reject a file whose canonical path is not a strict descendant.
2. Read bytes with a 25 MiB cap and compute sha256. Reject if the total for the run exceeds 100 MiB.
3. If a live artifact with the same `(workspace_id, relative_path, sha256)` exists, reuse its attachment and Library asset; do not duplicate.
4. `AttachmentStore::put` with a sanitized display name, `store.register_attachment`, then a returning Library capture helper that registers a `generated` asset with the mapped Library kind.
5. Insert `coding_artifacts` with the attachment, Library asset, run, conversation, path, title, kind, entrypoint, bytes and sha256.
6. Emit a `coding_artifact` event on the run:

```json
{
  "type": "coding_artifact",
  "artifact_id": "...",
  "attachment_id": "...",
  "library_asset_id": "...",
  "title": "Pizza Flappy Bird",
  "kind": "html",
  "bytes": 12345,
  "entrypoint": true,
  "previewable": true
}
```

7. If capture fails for one deliverable, record a warning, keep the workspace file and continue with the others. A capture failure never fails the coding turn.

The CodeGG brief in M003 is extended with the exact manifest schema and the instruction to write it at `.eggui/artifacts.json`. Existing sessions receive the instruction on their next prompt.

### In-chat card

`CodingArtifactCard.svelte` is rendered from the persisted `coding_artifact` event (projected as a message part). It shows title, kind, size, and actions:

- **Preview** (HTML only): lazy-loads the preview iframe on demand; a loading state, an error state and a “Open in new tab” action.
- **Download**: existing `/api/v1/attachments/{id}` route, forced download for non-images.
- **Open in Library**: `#/library?asset=<library_asset_id>`; Library adds a focus/selection query in this milestone.
- **Continue editing**: prefills the composer with “Continue editing <title> in its workspace: ” and leaves the owner to add the instruction. The next `build_software` call reuses the conversation workspace.
- **Open workspace**: opens the M002 manager at that workspace.
- **Remove from chat**: soft-deletes the artifact row and revokes previews; the Library asset remains.

The card is keyboard-operable, uses a labelled iframe, and does not autoplay or auto-run the preview. Images render through the attachment URL; PDFs and archives are download-only. A missing Library asset shows “Removed from Library”; a missing workspace root shows “Source unavailable; download still works”.

### Preview origin

Extend the sandbox listener with a shared `PreviewRegistry` created in `main` and passed to both the app router state and the sandbox state.

The app shell must also allow the preview origin in `frame-src`. Today `plugins::app_csp` emits `frame-src` only when a plugin origin is configured, so with no plugins a preview iframe would be blocked. The CSP builder gains the preview origin as a second allowed frame source, with a test for each of the three cases: no plugins and no preview, plugins only, and preview only.

- `POST /api/v1/coding/artifacts/{id}/preview` creates a 32-byte random token, valid for one hour, bound to the artifact, workspace and the artifact's parent directory. It returns `{ "url": "/preview/<token>/", "expires_at_ms": ... }` with a relative URL on the sandbox origin.
- `GET /preview/{token}` serves the artifact's entry file; `GET /preview/{token}/{path}` serves a sibling file under the parent directory. Only `GET` and `HEAD`.
- Path resolution is canonicalized under the parent, rejects symlinks and `..`, caps a response at 8 MiB and maps a known extension allow-list to content types (`html`, `js`, `mjs`, `css`, `json`, `png`, `jpg`, `jpeg`, `gif`, `webp`, `svg`, `wasm`, `wav`, `mp3`, `ogg`). Unknown extensions are `application/octet-stream` with `Content-Disposition: attachment`.
- Headers: `Content-Security-Policy: default-src <preview-origin> 'unsafe-inline' data: blob:; script-src <preview-origin> 'unsafe-inline' blob:; style-src <preview-origin> 'unsafe-inline'; img-src <preview-origin> data: blob:; media-src <preview-origin> data: blob:; connect-src <preview-origin>; frame-ancestors <app-origin>; base-uri 'none'; form-action 'none'`; `X-Content-Type-Options: nosniff`; `Referrer-Policy: no-referrer`; `Cache-Control: no-store`; `Cross-Origin-Resource-Policy: cross-origin`. The preview origin is written as its exact `http://127.0.0.1:<port>` value, not `'self'`, because the iframe is sandboxed to an opaque origin. `frame-ancestors` lists the exact app origin, and also `http://localhost:<port>` when the server accepts that host. No `Set-Cookie`.
- The iframe uses `sandbox="allow-scripts allow-pointer-lock"` and a `title`; it does not use `allow-same-origin`, `allow-top-navigation`, `allow-forms` or `allow-popups`.
- Grants are revoked when the artifact is soft-deleted, the workspace is deleted, or the server restarts. A revoked or expired token returns 404, not a redirect.

### Scheduled tasks

Artifact capture runs in the same dispatch path for scheduled runs. The scheduled notification body adds one line per captured artifact: title and “open the task chat to view”. The existing conversation link is the durable pointer; no notification schema change. A scheduled run that produces no artifact keeps today's body.

### Backup and restore

Extend `local_ops::referenced_ids` to union:

```sql
SELECT DISTINCT attachment_id FROM message_attachments
UNION
SELECT DISTINCT attachment_id FROM library_assets WHERE attachment_id IS NOT NULL
UNION
SELECT DISTINCT attachment_id FROM coding_artifacts WHERE attachment_id IS NOT NULL
```

This closes the existing standalone-Library-asset gap. A backup must include a generated research PDF that no message references and a coding artifact that only a tool event references. Restore keeps Library assets and artifact rows; workspace roots are absent, so `reconcile` marks the workspace `error`, preview is unavailable, and download/Library access still works.

Portable export format 7 is unchanged. Workspace and artifact metadata are not exported. A future format may add them; it must not silently change format 7.

## 6. Ordered work packages

### A — Schema 25 and artifact store

Add the migration, `SCHEMA_VERSION = 25`, the `CodingArtifact` type, idempotent insert, queries and `table_counts`. Test on a schema-24 replica: unique capture index, nullable links, `ON DELETE SET NULL` for a purged Library asset, soft delete and conversation deletion.

Acceptance: migration/store tests; a duplicate capture returns the existing row.

### B — Manifest validation and capture

Implement the parser, path guard, size caps, kind/media agreement, fallback detection, sha256 reuse, attachment registration, returning Library capture and event emission. The capture runs after the final prompt result and before the tool result is composed.

Acceptance: a table-driven validator suite; capture idempotency; a partial failure keeps the turn successful; a 26 MiB file is rejected without reading it all into memory.

### C — Preview registry and sandbox routes

Create the `PreviewRegistry`, the token route, the sandbox serving routes, the path guard and the headers. Extend the sandbox tests, and extend `plugins::app_csp` plus its tests so `frame-src` carries the preview origin even when no plugin is configured — the current policy does not allow it, so this is a required change rather than a conditional one.

Acceptance: token creation/expiry/revocation; traversal and symlink suite; MIME and CSP assertions; no cookie; a real HTML game loads and accepts keyboard input.

### D — Artifact card and Library focus

Add `CodingArtifactCard.svelte`, the message-part rendering, the preview toggle, download, Library link, continue editing, open workspace and remove. Add the Library `asset` query focus and highlight.

Acceptance: component tests for each state; Playwright builds a fixture game, opens the preview, plays one keyboard action, downloads, opens Library and continues editing.

### E — Scheduled artifacts

Capture in scheduled runs, add the notification line and verify the card renders in the task conversation after restart.

Acceptance: a scheduled fixture build produces one artifact and one notification line; no artifact bytes in the notification body.

### F — Backup reference closure

Extend `referenced_ids`, add a backup/restore test for a standalone generated Library asset and a coding artifact, and update the Local Ops and Library docs. Keep the 16 GiB archive cap and the existing manifest format.

Acceptance: backup contains both attachments; restore verifies sha256; a message-referenced attachment still appears once.

### G — Retention interactions

Ensure workspace soft delete, tombstone purge, artifact removal and Library purge compose correctly: no FK error, no broken card, no orphan preview grant.

Acceptance: a matrix test over workspace delete, artifact remove, Library trash, Library purge and backup restore.

## 7. Crash, cancel, error and concurrency semantics

- Capture is a post-turn step. A crash before capture leaves files in the workspace and no artifact row; the next identical build reuses the same sha256 and captures once.
- A crash after attachment registration but before the artifact row leaves an unreferenced attachment; the existing orphan GC reclaims it. The Library asset, if created, remains and is idempotent on the attachment.
- A cancelled turn emits no artifact event. Files written before cancellation remain in the workspace and are visible in the manager, but they are not silently promoted to the Library.
- Two concurrent captures for the same workspace serialize through the workspace mutex; the unique index is the final guard.
- A preview request for an artifact whose workspace was deleted returns 404; the card falls back to download.
- A Library purge during an active preview does not invalidate already-open bytes, but the next request returns 404; the card shows the removed state after reload.
- A backup that races a capture either includes the attachment (referenced before the snapshot) or does not; it never includes a half-written blob because attachment publication is atomic.

## 8. Migration and compatibility

Schema 25 is additive. Older binaries refuse the database. Existing Library rows, attachments, messages and runs are unchanged. The new event kind is additive; the web client must ignore unknown kinds so an older client does not break on a newer server. The artifact card is only rendered when the part is present. No existing research PDF, chart, widget or plugin card changes. Portable export stays format 7; a backup includes artifact bytes after the reference sweep. Preview grants are in-memory and intentionally do not survive restart; the card requests a new one.

## 9. Tests

Focused:

- Manifest: valid single/multiple; unknown field; bad version; absolute path; `..`; backslash; NUL; symlink; missing file; 26 MiB; 33 entries; duplicate path; two entrypoints; kind/media mismatch.
- Capture: idempotent re-run; same path different bytes creates a new artifact; partial failure; Library kind mapping.
- Preview: token entropy/expiry/revocation; wrong token; sibling escape; symlink; unknown extension; 8 MiB cap; CSP/frame-ancestors; no `Set-Cookie`; iframe sandbox attributes.
- Store: schema 25; unique index; nullable links; conversation/workspace deletion.
- Backup: standalone Library asset and artifact included; restore sha256; no duplicate.
- Events: additive kind ignored by an unknown-type client; replay renders the card.

Broad: the standard fmt/clippy/test/web/Playwright gates from M002, plus the real-runtime game transcript.

## 10. Documentation

- `architecture/coding-workspaces.md`: manifest, capture, artifact lifecycle, preview origin, retention interactions.
- `architecture/generation-event-v1.md`: the `coding_artifact` event and its additive status.
- `architecture/in-chat-ui.md`: the artifact card, iframe sandbox and preview actions.
- `architecture/library.md`: generated coding assets, Library focus and purge behaviour.
- `architecture/scheduled-tasks.md`: artifact capture and notification line.
- `architecture/search-and-export.md` and Local Ops: backup reference closure and export limits.
- `architecture/supported-features.md`: the final Coding capability and its limits.

## 11. Acceptance

1. A fresh chat builds a single-file HTML game, captures one artifact, renders the card and plays it in the sandbox preview with keyboard input.
2. The artifact appears in the Library as `generated`/`text`; download works from both the card and the Library after a server restart.
3. “Continue editing” reuses the same workspace and produces a second artifact; the first card remains downloadable.
4. Deleting the workspace keeps both Library assets and both downloads; the cards show “Source unavailable” for preview and remain otherwise usable.
5. Removing an artifact from chat soft-deletes the card row and revokes previews; the Library asset remains until the owner deletes it there.
6. Purging a Library asset makes the card show “Removed from Library” without a 500 or a broken message.
7. A scheduled task captures an artifact and its notification points to the conversation; the card survives restart.
8. A backup includes a standalone generated Library asset and a coding artifact; restore verifies bytes; portable export is unchanged.
9. The preview origin rejects traversal, symlinks, expired tokens and oversized files, sets no cookies and cannot frame anything except the app origin.
10. No path, key or raw CodeGG output appears in an event, card, log or export.

## 12. Stop conditions

Stop and re-scope if:

- The sandbox origin cannot serve generated HTML with the required CSP without weakening the app origin.
- A path guard can be bypassed through symlinks, hard links, case folding or a race between validation and read.
- A preview requires `allow-same-origin` or app cookies to function.
- Artifact capture cannot be made idempotent or leaves a purge blocked by a foreign key.
- Library purge or workspace deletion produces a broken card or a 500.
- Backup inclusion of Library assets pushes the archive cap or changes the format incompatibly.
- The artifact card would require allowing model HTML in the main app shell.

## 13. Closure evidence and handoff

The closure record must include: implementation commit; schema-25 migration transcript; validator and preview-security suites; a fresh-chat game transcript with card and preview screenshots; keyboard input evidence; Library before/after; workspace delete and Library purge matrix; scheduled artifact transcript; backup archive listing and restore verification; and the exact commands. This is the last planned milestone in the Coding line; the roadmap updates to closed or records the remaining known limits.
