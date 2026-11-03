# Persistence M002 Closure — Search, organization and data portability

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. Persistence M001 and Chat M001/M002 are closed. Migration v3 adds local search, organization and server-side drafts without rewriting immutable message/branch history.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Search old messages and titles with branch location | FTS5 migration `0003_search_organization_drafts.sql`, insert/delete/title triggers, escaped AND-token queries, BM25/snippets, and a rebuild route. Store tests cover punctuation/unicode, branch paths, title hits, deletion cleanup, archived filtering and rebuild. Playwright searches an edited branch and jumps to the exact result. |
| Bounded, stable search pagination | Search limit is clamped; regression test indexes 60 messages and checks the 50/10 pages have no duplicate IDs. |
| Organization and durable metadata | Pin/archive/folder APIs and UI; one folder per conversation. Store tests cover persistence/reopen and folder names. Manual titles are marked and never overwritten by inferred first-message titles. |
| Drafts and archive browsing | Server-side draft storage is bounded; browser E2E verifies draft restoration, archive visibility and unarchive. |
| Portable, validated data | Versioned JSON export includes folders, conversations, branches, messages, runs and events; checksum validation, structural reference checks, bounded size/record counts, dry-run preview, ID remapping on merge, and transactional replace. Browser E2E performs replace roundtrip and rejects a corrupt checksum. Imported active runs are marked interrupted; replace refuses while a generation is active. |
| Secret exclusion | Export omits provider configuration and drafts; E2E scans serialized export for the provider key canary. |
| Migration and recovery | v1 databases migrate through v2/v3 while preserving source messages; store migration and `PRAGMA integrity_check` tests pass. Search rebuild repairs the derived index without altering canonical messages. |
| Responsive and safe UI | Existing Chromium desktop/mobile and rich-content assertions continue to pass; Persistence captures are in `screenshots/` including rich desktop/mobile. |

## Verification

Final gates passed:

```text
rtk cargo test --workspace --all-features -- --test-threads=1  35 passed (7 suites)
rtk cargo clippy --workspace --all-targets --all-features -- -D warnings  passed
rtk npm --prefix web run check                            0 errors, 0 warnings
rtk npm --prefix web run test                             3 passed
rtk npm --prefix web run build                            passed
rtk npm --prefix web run test:e2e                         7 Chromium tests passed
rtk npm --prefix web audit --omit=dev                     0 vulnerabilities
```

## Migration, limitations and known risks

Migration v3 adds FTS and organization/draft structures and leaves immutable message paths intact. Portability currently uses bounded JSON only (32 MiB); ZIP, attachment bytes, live SQLite snapshots and hot backups belong to later contracts. Drafts are excluded from portable exports. Automatic titles are deterministic first-prompt inference, not model-generated titles. Full npm audit has three low-severity `deepmerge` findings in the development Svelte/Vite chain with no available fix; production audit is clean. Vite reports a 792 KiB minified (254 KiB gzip) main chunk above its 500 KiB warning threshold.

## Recommendation and handoff

**Closed.** Promote Attachments M001. Its dependencies are now satisfied, including the stable provider capability/part boundary; keep attached-byte portability deferred until Local Ops defines the consistent backup contract. Integration M001 and Local Ops M001 are also eligible for sequential promotion.
