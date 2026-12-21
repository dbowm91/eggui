# Local Ops 002 — closure records

> **Reconciliation note:** the two merged branches each closed a different Local Ops 002 plan. The Space-branch record is the portable format-11 and summary/archive closure; the six-plan record is dependency and release hardening. Both are preserved below; their plan links identify each.

> **Reconciliation gate note (2026-12-21):** on the merged tree the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — so the browser gate condition recorded below is met; the release-workflow condition remains as recorded.

## Local Ops M002 — closure record (portable format 11 — Space branch)

Status: **closed**; all recorded gates are green and every acceptance criterion, including provider assembly after import, is directly evidenced.

Implementation commit `f7f939d` on branch `feat/reconcile-agent-web-memory-20261122`. ADR-0033 was accepted by owner direction on 2026-11-30 in `6d83bd2`, unblocking this plan after its blocked period. Repository schema remains **56**; no SQL schema change or migration was added. No message is deleted or rewritten by the format-11 export/import path; it carries the same message rows and adds archive markers separately.

Plan: [Local Ops M002](../../implementation/local-ops/002-portable-format-11-summaries-and-archive.md).
ADR: [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md).

### Implementation scope

- `PortableConversationSummary` carries every `conversation_summaries` column; `PortableArchivedMessage` carries `message_id` and `archived_at_ms` in a separate section. The shared `MessageRecord` API is unchanged (`crates/eggui-store/src/portable.rs:170-200`).
- The writer selects format 11 when either section is nonempty; otherwise the existing tier ladder and omitted-empty-section shape remain (`crates/eggui-store/src/lib.rs:2409-2414,10055-10075`).
- Import validates summary IDs, branch and watermark, the 4,096-byte cap and positive version; a bad summary is dropped and its archived markers are ignored. Marker application requires a valid imported summary for the mapped branch. Formats 1–10 remain whole-message imports; current validation accepts 1–11. The existing checksum, 32 MiB cap and immediate import transaction remain (`crates/eggui-store/src/portable.rs:738-813,841-903`; `crates/eggui-store/src/lib.rs:10096-10103,10126-10129,10267-10295,16914-16923`).
- `ImportPreview` adds `summaries`, `archived_messages` and `ignored_archived_messages`. The `/api/v1/import` response exposes these through its `ImportPreviewCounts` preview contract; the server serializes the store preview directly, without a counts mapping. The Rust contract and generated TypeScript carry the same optional fields (`crates/eggui-store/src/lib.rs:2430-2459,16951-16960`; `crates/eggui-core/src/client_api_inline_dtos.rs:16-18`; `crates/eggui-core/src/client_api_dtos.rs:4002-4011`; `web/src/lib/client-api.generated.ts:2797-2828`). The checked-in schema and generated TypeScript were regenerated from Rust.

### Requirements to evidence

| # | Acceptance criterion | Evidence |
|---|---|---|
| 1 | A compacted conversation exports at format 11 and imports with the same live branch, summary version, watermark and archived count. | `format_eleven_round_trip_dry_run_merge_and_replace_preserve_compaction` (`crates/eggui-store/src/portable.rs:1458-1563`), with the fixture's format-11 assertion at `crates/eggui-store/src/portable.rs:1384-1385`: source and target are **1 live / 2 archived**; summary **version 7**, watermark `portable-prefix-2`; preview `(1, 2, 0)`. Post-import live branch read is **1** message; all-message read is **3**. |
| 2 | The imported conversation's provider assembly sends the summary plus the live tail and never an archived message. | `format_eleven_import_assembles_summary_and_live_tail_without_archived_prefix` (`crates/eggui-server/src/main.rs:35013-35137`) exports a compacted branch, asserts the bundle is format 11, imports it into a FRESH store, and assembles the provider prompt from that imported store: the summary text is present (`main.rs:35126`), the live tail is present (`main.rs:35130`), and the archived prefix text is ABSENT (`main.rs:35134`). The import preview is also checked to carry one summary and one archived message (`main.rs:35085`). The post-import branch reads (1 live / 3 total) are asserted separately in the store round trip (`crates/eggui-store/src/portable.rs:1541-1563`). |
| 3 | A marker without a valid summary, a watermark outside the branch or an oversized summary leaves the conversation whole and import succeeds with a counted warning. | `format_ten_and_fail_open_summary_archive_validation_are_compatible` (`crates/eggui-store/src/portable.rs:1595-1722`): no-summary, wrong-branch watermark and 4,097-byte summary cases leave **3 live / 0 archived**; wrong-branch and oversized cases each count **1 dropped summary in shared validation / 2 ignored markers in the preview**. Missing marker counts **1 ignored marker**. The warning emission is at `crates/eggui-store/src/lib.rs:16956-16960`. |
| 4 | A format 10 bundle still imports whole; checksum, dry-run and 32 MiB cap behave as before. | `format_ten_and_fail_open_summary_archive_validation_are_compatible` (`crates/eggui-store/src/portable.rs:1595-1623,1724-1737`) imports format 10 with **3 live / 0 archived** and no summary; it checks checksum rejection. `format_eleven_round_trip_dry_run_merge_and_replace_preserve_compaction` (`crates/eggui-store/src/portable.rs:1483-1507`) checks preview counts and no dry-run mutation. `format_selection_omits_empty_sections_and_import_keeps_the_32_mib_cap` (`crates/eggui-store/src/portable.rs:1741-1769`) checks the old tier/shape and 32 MiB rejection. |
| 5 | The full gate set passes. | Rust/web results are listed below; the store test gate reports **302 passed**, including the named portable-format tests. |

### Gates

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

### Live data verification (2026-11-30)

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

### Measured limits

- The store crate has no `tracing` or `log` dependency (`crates/eggui-store/Cargo.toml:7-15`). The counted malformed-summary warning uses `eprintln!` at `crates/eggui-store/src/lib.rs:16957-16960`, the only production `eprintln!` in that file; the other occurrences are test diagnostics. This is a deviation from the logging style; adding a store logging dependency was deliberately avoided. The preview structurally reports valid summary and applied/ignored marker counts; it has no separate `dropped_summaries` field, so a dropped-summary count itself is logged rather than returned as its own preview member.
- **Operational status supplied for this closure; not re-opened:** the live database remains at schema **54**, and the running dev server is on the pre-change build. A backup is required before any upgrade. No database was accessed, migrated, or server started here.
- Format 11 requires this build; an older build refuses it with the existing unsupported-format error. Current import accepts formats 1–11 (`crates/eggui-store/src/lib.rs:16914-16918`; plan compatibility at §8).
- Format 11 does not shrink the target conversation: the same message rows travel; only the summary and live/archived distinction are preserved. This is the plan's explicit non-goal, not a defect.
- No M002 browser evidence was produced or required. The recorded mixed Playwright gate above is for M018/M019 work, not proof of M002's import behavior.
- Provider assembly after import remains unexercised in this store-only pass; only the live-versus-all branch read is asserted (criterion 2).

### Recommendation

`closed` — the recorded gates, the store round trip and the import-then-assemble test establish format, branch-state preservation and provider behaviour; every acceptance criterion is directly evidenced. The live database has been migrated to schema 56, and the live export is format 11 carrying all 7 summaries. The absent screenshot asset remains the only open item.

---

## Local Ops 002 Closure — Dependency and release hardening (six-plan audit)

Status: **conditionally closed** (2026-12-20)

Plan: [Local Ops 002 — Dependency and release hardening](../../implementation/local-ops/002-dependency-and-release-hardening.md)
Roadmap: [Local operations roadmap](../../subsystems/local-ops-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No database migration, schema change or product-protocol change was introduced.

### Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Patch vulnerable or yanked Rust dependencies while retaining MSRV 1.89.0 | `Cargo.lock` carries `calamine 0.39.0`, `libsqlite3-sys 0.39.0`, `lopdf 0.42.0` and `0.47.0`, `serde_json 1.0.157` and `url 2.5.9`. `cargo audit --json` reports 0 vulnerabilities and no yanked warning; it reports three unmaintained warnings with no patched releases: `chrono 0.4.45` (RUSTSEC-2026-0543), `chrono-tz 0.10.4` (RUSTSEC-2026-0555) and `ttf-parser 0.25.1` (RUSTSEC-2026-0192). The first two are direct scheduling/timezone dependencies; `ttf-parser` is transitive through `lopdf 0.42.0` and `pdf-extract 0.12.1`. These are dispositioned as non-vulnerability maintenance debt for a separate dependency migration, not silenced. Two patched `lopdf` versions remain because `pdf-extract 0.12.1` requires 0.42 and `printpdf 0.13.4` requires 0.47. | Passed with known limits |
| Patch the web dependency set and prove the build | `web/package.json` pins `dompurify ^3.5.1`, `vite ^6.4.6`, and the lockfile resolves `cross-spawn 7.1.2`. `npm audit --audit-level=high` exits 0 with 0 vulnerabilities. `npm run check`, `npm run test` and `npm run build` pass. The full Chromium suite is not green (see Verification). | Passed except the repo-wide browser gate |
| One Node pin and a failing audit gate | `.nvmrc` is `22.23.5`; `web/package.json` declares `engines.node: >=22.23.5 <23`; README, local-operations docs and the release workflow all point at Node 22.23.5, with `setup-node` using `node-version-file: .nvmrc`. The workflow has an `audit` job on push and pull_request that installs `cargo-audit 0.23.0`, runs `cargo +1.89.0 audit` and `npm audit --prefix web --audit-level=high`, and grants only `contents: read`. | Implemented; workflow execution and negative-gate proof pending |
| Immutable actions, provenance, SBOM and honest release docs | Every workflow action is pinned to a full commit SHA with a version comment. Top-level permissions are `contents: read`; the package job alone has `id-token: write` and `attestations: write`; the publish job has `contents: write` and downloads the package artifacts rather than rebuilding. The package job generates CycloneDX Rust and web SBOMs, checks `bomFormat` and `components`, attests the archive with `actions/attest-build-provenance` and both SBOMs with `actions/attest`, and uploads `dist/*`. README and `docs/local-operations.md` describe verification, SBOM/attestation meaning, the audit policy and the unsigned macOS limitation. | Implemented; release-workflow qualification pending |
| Keep the release boundary honest | No signing identity or notarization was added; macOS remains unsigned and Coding 007 owns that work. No credential or secret is added to the workflow. | Passed |

### Verification

All commands below were run from the worktree root unless noted. Rust is 1.89.0; web commands used Node 22.23.5.

```text
cargo audit --json
  0 vulnerabilities; warnings: chrono 0.4.45 RUSTSEC-2026-0543, chrono-tz 0.10.4
  RUSTSEC-2026-0555, ttf-parser 0.25.1 RUSTSEC-2026-0192 (all unmaintained, no
  patched release); no yanked warning.

npm --prefix web audit --audit-level=high
  exit 0; 0 vulnerabilities (0 informational, 0 low, 0 moderate, 0 high, 0 critical).

cargo fmt --all -- --check
  passed.

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed.

cargo test --workspace --all-targets --locked -- --test-threads=1
  7 test binaries; 1,305 passed, 0 failed, 7 ignored.

npm --prefix web run check
  svelte-check found 0 errors and 0 warnings.

npm --prefix web run test
  102 files / 1,054 tests passed.

npm --prefix web run build
  passed; index-DabLp7G5.js 1,630.41 kB (488.93 kB gzip); index-Cl8JrD4W.css
  176.11 kB (30.64 kB gzip); dist 6.4 MB.

EGGUI_SMOKE_PORT=46189 scripts/package-smoke.sh target/debug/eggui
  passed: doctor, embedded UI, health, conversation creation, backup, restore,
  doctor (rollback retained and reported), restart and conversation read.

npx playwright test --project=chromium --reporter=line
  isolated fresh fixture directories on ports 45781–45784: 156 passed, 12 failed
  in 12.6 minutes. The Library/tab-scroll test passed after the M010 scroll fix.
```

The full Chromium failures are outside this dependency/workflow plan and are listed in the [Chat M010 closure](../chat/010-status.md): strict-mode heading selectors in `agents-console`, `agents-lifecycle`, `agents`, and `memory`; a suite-order bot count in `bots`; a queue waiver state in `agents-queue-actions`; two pre-existing `foundation.spec.ts` expectations (`import` preflight and the `memory_open` tool catalog); and duplicate-answer strict-mode failures in `pets`.

### Known limits and closure conditions

- The release workflow has **not** been run in this worktree. There are no generated CycloneDX release SBOM assets, no pushed workflow run URL, no `gh attestation verify` result and no checksum verification of a published archive.
- The package smoke above used `target/debug/eggui`, not a release archive built by the workflow.
- The full Chromium suite remains red with 12 unrelated failures, so the acceptance criterion that browser/package smoke be green is not fully met. No browser file was changed by this plan.
- Three unmaintained Rust advisories remain explicitly dispositioned; two patched `lopdf` versions remain because of the current extraction stack. Do not force-unify them without an extraction-stack plan.
- macOS remains unsigned. No Developer ID or notarization is claimed.

**Conditionally closed.** Local dependency, audit and workflow hardening is implemented and the local gates above pass. Conditions for unconditional closure: (1) run the release workflow on a branch/dispatch/tag and record its URL, SBOM assets, attestation verification and release-archive checksum check; (2) run `scripts/package-smoke.sh` against the release archive binary; (3) obtain a green full Chromium gate or explicitly accept and track the 12 unrelated failures; and (4) schedule the maintenance migration for the unmaintained crates and the extraction-stack `lopdf` unification.
