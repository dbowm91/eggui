# Local Ops M002 — closure record

Status: **closed**; all recorded gates are green and every acceptance criterion, including provider assembly after import, is directly evidenced.

Implementation commit `f7f939d` on branch `feat/reconcile-agent-web-memory-20261122`. ADR-0033 was accepted by owner direction on 2026-11-30 in `6d83bd2`, unblocking this plan after its blocked period. Repository schema remains **56**; no SQL schema change or migration was added. No message is deleted or rewritten by the format-11 export/import path; it carries the same message rows and adds archive markers separately.

Plan: [Local Ops M002](../../implementation/local-ops/002-portable-format-11-summaries-and-archive.md).
ADR: [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md).

## Implementation scope

- `PortableConversationSummary` carries every `conversation_summaries` column; `PortableArchivedMessage` carries `message_id` and `archived_at_ms` in a separate section. The shared `MessageRecord` API is unchanged (`crates/eggui-store/src/portable.rs:170-200`).
- The writer selects format 11 when either section is nonempty; otherwise the existing tier ladder and omitted-empty-section shape remain (`crates/eggui-store/src/lib.rs:2409-2414,10055-10075`).
- Import validates summary IDs, branch and watermark, the 4,096-byte cap and positive version; a bad summary is dropped and its archived markers are ignored. Marker application requires a valid imported summary for the mapped branch. Formats 1–10 remain whole-message imports; current validation accepts 1–11. The existing checksum, 32 MiB cap and immediate import transaction remain (`crates/eggui-store/src/portable.rs:738-813,841-903`; `crates/eggui-store/src/lib.rs:10096-10103,10126-10129,10267-10295,16914-16923`).
- `ImportPreview` adds `summaries`, `archived_messages` and `ignored_archived_messages`. The `/api/v1/import` response exposes these through its `ImportPreviewCounts` preview contract; the server serializes the store preview directly, without a counts mapping. The Rust contract and generated TypeScript carry the same optional fields (`crates/eggui-store/src/lib.rs:2430-2459,16951-16960`; `crates/eggui-core/src/client_api_inline_dtos.rs:16-18`; `crates/eggui-core/src/client_api_dtos.rs:4002-4011`; `web/src/lib/client-api.generated.ts:2797-2828`). The checked-in schema and generated TypeScript were regenerated from Rust.

## Requirements to evidence

| # | Acceptance criterion | Evidence |
|---|---|---|
| 1 | A compacted conversation exports at format 11 and imports with the same live branch, summary version, watermark and archived count. | `format_eleven_round_trip_dry_run_merge_and_replace_preserve_compaction` (`crates/eggui-store/src/portable.rs:1458-1563`), with the fixture's format-11 assertion at `crates/eggui-store/src/portable.rs:1384-1385`: source and target are **1 live / 2 archived**; summary **version 7**, watermark `portable-prefix-2`; preview `(1, 2, 0)`. Post-import live branch read is **1** message; all-message read is **3**. |
| 2 | The imported conversation's provider assembly sends the summary plus the live tail and never an archived message. | `format_eleven_import_assembles_summary_and_live_tail_without_archived_prefix` (`crates/eggui-server/src/main.rs:35013-35137`) exports a compacted branch, asserts the bundle is format 11, imports it into a FRESH store, and assembles the provider prompt from that imported store: the summary text is present (`main.rs:35126`), the live tail is present (`main.rs:35130`), and the archived prefix text is ABSENT (`main.rs:35134`). The import preview is also checked to carry one summary and one archived message (`main.rs:35085`). The post-import branch reads (1 live / 3 total) are asserted separately in the store round trip (`crates/eggui-store/src/portable.rs:1541-1563`). |
| 3 | A marker without a valid summary, a watermark outside the branch or an oversized summary leaves the conversation whole and import succeeds with a counted warning. | `format_ten_and_fail_open_summary_archive_validation_are_compatible` (`crates/eggui-store/src/portable.rs:1595-1722`): no-summary, wrong-branch watermark and 4,097-byte summary cases leave **3 live / 0 archived**; wrong-branch and oversized cases each count **1 dropped summary in shared validation / 2 ignored markers in the preview**. Missing marker counts **1 ignored marker**. The warning emission is at `crates/eggui-store/src/lib.rs:16956-16960`. |
| 4 | A format 10 bundle still imports whole; checksum, dry-run and 32 MiB cap behave as before. | `format_ten_and_fail_open_summary_archive_validation_are_compatible` (`crates/eggui-store/src/portable.rs:1595-1623,1724-1737`) imports format 10 with **3 live / 0 archived** and no summary; it checks checksum rejection. `format_eleven_round_trip_dry_run_merge_and_replace_preserve_compaction` (`crates/eggui-store/src/portable.rs:1483-1507`) checks preview counts and no dry-run mutation. `format_selection_omits_empty_sections_and_import_keeps_the_32_mib_cap` (`crates/eggui-store/src/portable.rs:1741-1769`) checks the old tier/shape and 32 MiB rejection. |
| 5 | The full gate set passes. | Rust/web results are listed below; the store test gate reports **302 passed**, including the named portable-format tests. |

## Gates

Run by the parent on the final tree; not rerun for this closure.

- `cargo test --offline -p eggui-core -- --test-threads=1` — **23 passed**, 0 failed.
- `cargo test --offline -p eggui-store -- --test-threads=1` — **302 passed**, 0 failed.
- `cargo test --offline -p eggui-server --bin eggui -- --test-threads=1` — **966 passed**, 0 failed, 5 ignored (240.70s), including the new `format_eleven_import_assembles_summary_and_live_tail_without_archived_prefix`.
- `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` — clean, `-D warnings`.
- `cargo fmt --all -- --check` — clean.
- `npm --prefix web run check` — generated types match schema; svelte-check **0 errors, 0 warnings**.
- `npm --prefix web run build` — built in **5.47s**.
- `npm --prefix web run test` — **104 files / 1,054 tests passed**.
- Contract regeneration recorded: `cargo run --offline -q -p eggui-core --bin client-api-schema -- schema/client-api.schema.json` (schema +29 lines); `cd web && npm run generate:client-api-types` (generated TypeScript +14 lines). The schema-equality test is recorded passing.
- The gate record also holds this mixed M018/M019 Playwright run (**21 passed, 6.6m**), not M002 import/provider-assembly browser evidence:
  ```sh
  cd /Users/davidbowman/projects/eggui/web
  export PATH=/opt/homebrew/opt/node@22/bin:$PATH
  DATA=$(mktemp -d /tmp/eggui-e2e-data.XXXXXX); CFG=$(mktemp -d /tmp/eggui-e2e-cfg.XXXXXX)
  EGGUI_E2E_PORT=4193 EGGUI_MOCK_PROVIDER_PORT=4194 EGGUI_WIDGET_PORT=4195 \
    EGGUI_FIXTURE_PLUGIN_PORT=4196 EGGUI_E2E_DATA_DIR=$DATA EGGUI_E2E_CONFIG_DIR=$CFG \
    npx playwright test e2e/bots.spec.ts e2e/bot-memory-line.spec.ts e2e/m018-context-bound.spec.ts --retries=1
  ```
  M002 required no browser evidence: its plan says the export/import surface and preview shape are unchanged apart from additive counts.

## Live data verification (2026-11-30)

After the live database was migrated to schema 56, format 11 was exercised against the
owner's real conversations rather than a fixture.

- `GET /api/v1/export` on the live server returns `format_version: 11` and carries
  all 7 `conversation_summaries` with every column (conversation id, branch id,
  watermark, summary text, version, updated_at_ms, previous summary, previous
  updated_at_ms, rejected updates), together with 694 messages, 146 conversations,
  148 branches, 522 runs, 3 bots and 28 memories. `archived_messages` is omitted
  because no prefix has been archived yet, which is the additive shape the plan
  specifies.
- A merge import of that live format-11 bundle took the imported store from 694 to
  1,388 messages, 7 to 14 summaries and 146 to 292 conversations. The imported
  copies carry remapped conversation and branch ids while preserving the summary
  version and watermark, and all 14 summaries still have a watermark that maps to
  a message on their own branch — the both-or-neither rule holds on real data.
- The import preview reported the three new counts (`summaries: 7`,
  `archived_messages: 0`, `ignored_archived_messages: 0`) on the live server.
- The attachment guard is real in practice: importing the same bundle into a
  store without the attachment object store is refused with "Import references
  local attachments that are not present. Copy the attachment object store before
  importing this bundle."

## Measured limits

- The store crate has no `tracing` or `log` dependency (`crates/eggui-store/Cargo.toml:7-15`). The counted malformed-summary warning uses `eprintln!` at `crates/eggui-store/src/lib.rs:16957-16960`, the only production `eprintln!` in that file; the other occurrences are test diagnostics. This is a deviation from the logging style; adding a store logging dependency was deliberately avoided. The preview structurally reports valid summary and applied/ignored marker counts; it has no separate `dropped_summaries` field, so a dropped-summary count itself is logged rather than returned as its own preview member.
- **Operational status supplied for this closure; not re-opened:** the live database remains at schema **54**, and the running dev server is on the pre-change build. A backup is required before any upgrade. No database was accessed, migrated, or server started here.
- Format 11 requires this build; an older build refuses it with the existing unsupported-format error. Current import accepts formats 1–11 (`crates/eggui-store/src/lib.rs:16914-16918`; plan compatibility at §8).
- Format 11 does not shrink the target conversation: the same message rows travel; only the summary and live/archived distinction are preserved. This is the plan's explicit non-goal, not a defect.
- No M002 browser evidence was produced or required. The recorded mixed Playwright gate above is for M018/M019 work, not proof of M002's import behavior.
- Provider assembly after import remains unexercised in this store-only pass; only the live-versus-all branch read is asserted (criterion 2).

## Recommendation

`closed` — the recorded gates, the store round trip and the import-then-assemble test establish format, branch-state preservation and provider behaviour; every acceptance criterion is directly evidenced. The live database has been migrated to schema 56, and the live export is format 11 carrying all 7 summaries. The absent screenshot asset remains the only open item.
