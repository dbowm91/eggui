# Attachments M001 Closure — Bounded uploads and capability-gated images

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. Chat M001, Provider M001 and Persistence M001/M002 are closed. SQLite migration v4 adds attachment metadata and message-reference tables.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Confined, bounded object storage | Uploads are capped at 768 KiB/object and 256 objects/128 MiB total. The server sniffs PNG/JPEG/GIF/WebP/PDF/text, rejects false image types and active HTML/SVG types, checks image dimensions before decode (32 megapixels), sanitizes filenames and uses opaque UUID paths. Unix directory/object/metadata permissions are 0700/0600. Publication flushes a unique temporary file and renames atomically. E2E covers traversal-like filenames, false image MIME, non-UUID paths, integrity and safe download headers. Unit tests cover a symlink storage directory and startup cleanup of abandoned temp/unregistered files. |
| Persistent metadata and references | `0004_attachments.sql` adds `attachments` and `message_attachments`. Store tests verify typed message parts and reference retention; E2E confirms deletion returns 409 while a message refers to the object. Removing a conversation releases its references. |
| Composer and retained display | File picker/drop, upload progress/errors, pending removal, eight-file limit, inline image previews and forced file downloads are implemented. Chromium E2E attaches a local file, checks it in message history and verifies desktop/mobile layout. Captures are in `screenshots/desktop.png` and `screenshots/mobile.png`. |
| Capability-gated image dispatch | Only exact `connection_id:model_id` entries in `EGGUI_VISION_MODELS` qualify; test builds alone accept a `*:` connection wildcard. Rust tests decode the generated data URL and reject a different connection reusing the model ID. Browser E2E verifies the qualified mock receives image bytes and an unqualified model is rejected before run admission. |
| Safe deletion and crash recovery | SQLite reference rows block object deletion while messages use the file. Startup reconciliation removes temporary files and objects that were published but never registered in SQLite. Import preflight rejects attachment references when the object metadata is absent and restores reference rows when local objects exist. |

## Verification

Final verification passed:

```text
rtk cargo test --workspace --all-features -- --test-threads=1  40 passed (7 suites)
rtk cargo clippy --workspace --all-targets --all-features -- -D warnings  passed
rtk npm --prefix web run check                            0 errors, 0 warnings
rtk npm --prefix web run test                             3 passed
rtk npm --prefix web run build                            passed
rtk npm --prefix web run test:e2e                         8 Chromium tests passed
rtk npm --prefix web audit --omit=dev                     0 vulnerabilities
```

## Limits and handoff

No PDF/OCR/Office extraction, remote file fetch, generic model file tools or off-device sync. JSON export records attachment references but omits bytes; import requires the object store to exist locally. Consistent SQLite-plus-object-store backup/restore belongs to Local Ops M001. The model allow-list is maintained manually because provider catalogs have no standardized vision capability contract.

**Closed.** Promote Integration M001. Local Ops M001 remains ready and owns consistent attachment backup/restore.
