# Coding M004 Closure — Coding artifacts, preview and retention

Status: **conditionally closed** (2026-11-12) — artifacts, the sandboxed preview and retention are implemented and gate-verified; the only unverified item is an app-level transcript of a real generated game, which needs a chat model that calls tools and accepts CodeGG's request shape.

Plan: [Coding M004](../../implementation/coding/004-coding-artifacts-and-retention.md)

ADRs: [ADR-0010](../../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [ADR-0016](../../adrs/ADR-0016-local-asset-library.md), [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted M001–M003 line. Schema advances 24 → 25. No commit was made.

Dependency: [Coding M003](../../implementation/coding/003-codegg-acp-delegation.md), conditionally closed.

## Summary

A completed coding turn can now become a durable deliverable. The agent writes `.eggui/artifacts.json`; the server treats it as untrusted, validates it against the workspace root, copies the bytes into the existing attachment store, registers a `generated` Library asset and a `coding_artifacts` row, and emits a `coding_artifact` event plus a persisted message part. The card renders from that part, offers a lazy sandboxed HTML preview through a separate loopback origin with a one-hour token, download, Library focus, continue-editing, open-workspace and remove. Scheduled runs capture the same way and add one notification line. A Local Ops backup now includes standalone generated Library assets and coding artifacts, which closes a pre-existing reference gap.

## Requirements and evidence

| Requirement (plan §4, §5, §11) | Evidence |
|---|---|
| Schema 25, additive, idempotent capture | `migrations/0025_coding_artifacts.sql`, `SCHEMA_VERSION = 25`; schema-25-on-schema-24 replica test with `PRAGMA foreign_key_check` 0 and untouched legacy rows; duplicate capture returns the existing row; same path with different bytes creates a new row |
| Manifest is untrusted and fully bounded | `validate_manifest`: version 1, ≤32 deliverables, 25 MiB/file, 100 MiB/run, relative POSIX path 1–240 with no `.`/`..`/backslash/NUL/control, regular non-symlink file strictly inside the canonical root, title 1–120, kind/media agreement for html/image/pdf, duplicate paths, one HTML entrypoint, `index.html`/`dist/index.html` fallback, ≤3 path-free errors that abort capture and keep the files |
| Capture writes inert bytes and a generated Library asset | `AttachmentStore::put_artifact` stores `HTML` as `text/plain` so the attachment route can never execute it; Library kinds map `html→text`, `image→image`, `pdf→pdf`, `archive|file→other`; `capture_generated_asset_with_row` returns the row |
| One failure never fails the turn | Per-deliverable failures become warnings; the turn result is unchanged |
| Preview is unguessable, bounded and isolated | 32-byte token, one-hour TTL, one live grant per artifact, max 128; parent-bound path with a lexical then canonical guard; symlink and traversal rejected; 8 MiB cap (413); fixed extension allow-list; unknown → `application/octet-stream` + `Content-Disposition: attachment` |
| Preview headers and no cookie | Exact preview CSP with the literal origin, `frame-ancestors` the app origin, `nosniff`, `no-referrer`, `no-store`, `Cross-Origin-Resource-Policy: cross-origin`; no `Set-Cookie`; wrong/expired/revoked → 404, never a redirect |
| The app shell can frame the preview | `plugins::app_csp(widget_origin, preview_origin)` dedupes sources; tests cover no-plugin/no-preview, plugin-only, preview-only, both, and a shared origin |
| The iframe cannot reach the app | `sandbox="allow-scripts allow-pointer-lock"`, no `allow-same-origin`/top-navigation/forms/popups, created only after a click; Playwright asserts the attributes and that no request is made before the click |
| Card actions and degraded states | Title, kind, size, entry marker; preview, download, Library, continue editing, open workspace, remove; "Removed from Library", "Source unavailable; download still works", expired-grant retry; no `{@html}` anywhere |
| Library focus | `#/library?asset=<id>` selects the asset, switches out of trash when needed, loads pages until present, marks `data-focused`/`aria-current`; unknown id is a neutral status, never an error |
| Remove from chat is durable | `DELETE /api/v1/coding/artifacts/{id}` soft-deletes, revokes grants **and removes the persisted part** while preserving unrelated part types, so a reload does not resurrect the card; the Library asset remains |
| Scheduled artifacts | Same capture path; notification gains `Artifact: <title> — open the task chat to view it.` with no bytes or paths; the card survives a fresh store reopen |
| Backup closure | `referenced_ids` unions `message_attachments`, `library_assets`, `coding_artifacts`; a standalone generated asset and a coding artifact are archived once each; restore verifies bytes and sidecar sha256; format 7 and the 16 GiB cap unchanged |
| Retention composes | Matrix over workspace delete, tombstone purge, artifact remove, Library trash/restore, Library purge and conversation delete; `pragma_foreign_key_check = 0` throughout; a purged asset nulls the links and keeps the part readable |
| No path or key in a new payload | The `coding_artifact` event and part carry no host/relative path, no bytes and no key |

Commands actually run:

```sh
cargo test -p eggui-store -- --test-threads=1                            # 140 passed
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1      # 88 passed
cargo test -p eggui-server --bin eggui -- --test-threads=1               # 508 passed
cargo test --workspace --all-targets -- --test-threads=1                 # exit 0
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings
npm --prefix web run check                                              # 0 errors, 0 warnings
npm --prefix web run test                                               # 687 passed
npm --prefix web run build                                              # built
cd web && EGGUI_E2E_PORT=4290 npx playwright test coding-workspaces coding-delegation coding-artifacts
                                                                        # 7 passed
```

## Deviations from the plan, and why

- The preview response adds an `origin` field next to `url` and `expires_at_ms`. The plan's relative URL alone is not resolvable from the app shell, and the settings/status payload did not advertise the sandbox port; the grant now carries the exact origin instead of guessing one.
- Captured HTML is stored as `text/plain` and the preview serves it from the sandbox origin. This keeps the existing attachment route inert while the sandbox does the executing.
- `frame-ancestors` lists the exact app origin; a `localhost`-accepting deployment is supported by `frame_origins(app, true)`.

## What was not verified

1. **A real model-driven build producing a game.** M003 now proves a real CodeGG turn through the in-VM gateway relay (tools ran, `stopReason: end_turn`, a file was written), so the transport is no longer a blocker. What was not run is the same build through an app-level chat that chooses the tool, with a model that accepts CodeGG's request shape. The capture path is covered by a fake ACP build and the card by Playwright; the combined real build is recorded as unverified, not claimed.
2. **A literal HTTP download after a process restart.** Persistence is proven by reopening the store and by backup/restore, not by a second server process serving the attachment.
3. **Real keyboard input in a real generated game.** The Playwright spec plays a fixture page inside the real sandbox origin; the generated game itself was never produced (see 1).

## Recommendation

`conditionally closed`: every backend contract, security boundary and retention interaction is implemented and gate-verified, and the client is covered by component tests plus a browser spec against the real preview route. The single unverified acceptance item is the real build transcript, and it is blocked by an external provider gateway rather than by this milestone.
