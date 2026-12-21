# Production-readiness and interface review — 2026-12-19

Status: research note (no closure record required; see [planning process](../003-planning-process.md)).
Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53,
`MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off. The review inspected this tree and the live
server at `http://127.0.0.1:4173` (PID 26933, loopback-only, isolated data directory
`target/live-data`, owner config at `~/.config/eggui` left untouched).
No product code, schema, roadmap default or test was changed by this review. Screenshots are in
[2026-12-19-production-readiness-review](2026-12-19-production-readiness-review/).

Method: static inspection of the server, store, frontend, release workflow and platform scripts;
`npm audit --json` and `cargo audit --json`; corrected Playwright captures at 1440×900,
768×1024 and 390×844 across `#/chat`, `#/connections`, `#/settings`, `#/scheduled`,
`#/library`, `#/agents` and `#/queue`; a DOM measurement pass for overflow and small text;
and axe-core 4.14.0 scans of pages, dialogs, themes and mobile Settings. The existing Rust, web
unit and browser suites were not rerun for this note; their latest results remain those recorded
in the M016/M017/Agents 005 closures at this baseline.

## 1. Scope and readiness verdict

The applicable production scope is the documented single-owner, loopback-only desktop/server
application under [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md) and
[ADR-0029](../adrs/ADR-0029-local-frontend-client-contract.md). It is not a multi-user, remote or
SaaS service, and nothing here recommends authentication, remote binding or a hosted control plane.

The safety core is strong: loopback-only binding, exact Host/Origin admission, no CORS, strict
CSP, request body limits, pinned public-only remote-asset fetching, consistent backup snapshots
with SHA-256 manifests, atomic migrations, newer-schema guards and a clean axe result. The
delivered line is usable by the owner in that local scope. It is **not yet production-complete**
because a valid near-quota backup can be refused on restore, the newer-schema guard mutates the
database before refusing, known vulnerable dependency versions remain in the lockfiles with no
audit gate, release integrity stops at a checksum in the same channel, runtime health and
logging hide failures, and two interface defects break layout at supported viewport sizes.

Severity below is reviewer assessment: **P0** breaks a primary surface at a supported size;
**High** can cause data loss, refusal of valid recovery data, or a security/release-integrity
gap; **Medium** degrades reliability, accessibility or operability; **Low** is cleanup.

## 2. Findings

### 2.1 Interface and accessibility

| ID | Severity | Finding and inspected evidence | Plan |
|---|---|---|---|
| UI-01 | P0 | **Library page loses its scroll wrapper and padding.** `LibraryPage.svelte:114` renders a `page-container library-page` div directly instead of inside `.page-scroll`. The shared padding lives on `.page-scroll` (`app.css:545-549`); `.library-page` only sets `position: relative` (`app.css:6896-6898`). At 1440×900 the `h1` sits at y=35 under a 48 px topbar, so the eyebrow, title and actions overlap the topbar and touch the viewport edge. At 390×844 the container and `h1` start at x=0 and the left edge is clipped. See [desktop 1440×900](2026-12-19-production-readiness-review/interface-library-desktop-1440.png) and [mobile 390×844](2026-12-19-production-readiness-review/interface-library-mobile-390.png). | Chat M010 WP1 |
| UI-02 | P0 | **Opening Settings → Coding → Advanced overflows mobile horizontally.** At 390×844, opening `details.coding-advanced` raises `.page-scroll` `scrollWidth` to 626 against `clientWidth` 390. `.coding-advanced-body` measures 553.9 px wide, the agent input is 460 px with right edge at 504, and `.coding-image-row` reaches 598. Root causes: grid containers without `minmax(0,1fr)`/`min-width:0` (`SettingsPage.svelte:1326-1330,1374-1378`), 460 px field maxima (`:1332-1334,1340-1342,1380-1382`), `.coding-number-row .field { min-width: 210px }` (`:1350-1353`) and the long image digest code in the coding image row (`:998-1013`, whose own rule at `:1384-1391` only sets margin/heading) contributing an unbreakable min-content width. See [mobile 390×844 Advanced open](2026-12-19-production-readiness-review/interface-settings-advanced-mobile-390.png). | Chat M010 WP2 |
| UI-03 | Medium | **Settings is a 16,418 px single mobile page with weak entry points; first-run chat has no onboarding.** The 390×844 Settings page measures 16,418 px tall over 13 stacked sections and the header nav offers only “Tools” (`SettingsPage.svelte:264-270`). Settings is reached only through the profile menu (`SidebarContent.svelte:529-570`). With no conversation selected, `ChatWorkspace` renders `MessageList` (which renders nothing without a `conversationDetail`, `MessageList.svelte:68-81`) and a composer (`ChatWorkspace.svelte:238-256`); on a fresh install with no provider connection there is no link to Connections or model selection. The live review config already had connections, so the fresh-install claim is from source, not from a fresh server capture. | Chat M010 WP4 |
| UI-04 | Medium | **Visible text below the 12 px design floor.** ADR-0003 sets a 12 px minimum for visible text. The mobile Settings DOM pass counted 12 visible text nodes at 11 px (theme descriptions and bot wake/check headings among them); `app.css` also contains 24 `font-size: 11px` rules, some for visible metadata. | Chat M010 WP3 |
| UI-05 | Low | **Sidebar navigation semantics disagree with styling.** On `#/queue` the Agents button and Owner queue button both set `aria-current="page"` and both highlight (`SidebarContent.svelte:375-395`). Library and Scheduled set `class:is-current` without `aria-current` (`:396-410`). | Chat M010 WP3 |
| UI-06 | Medium | **No offline transition listener, boot retry or route focus management.** `online` starts false (`app-state.svelte.ts:394`) and is set true only during boot (`:1139`); there are no `online`/`offline` event listeners. The boot-error banner is a static alert with no Retry action (`App.svelte:77-84`). The route effect calls `app.onRouteChange` (`App.svelte:53-57`) without moving focus to the new main heading or region. | Chat M010 WP5 |
| UI-07 | Medium | **The web bundle is monolithic and the browser gate is Chromium-only.** Built `web/dist` is 6.4 MB; the main `index-*.js` is 1,953,191 bytes (about 581 KB gzip) and CSS is 215 KB. `App.svelte:5-24` statically imports every page. `playwright.config.ts:19` defines one Chromium project; axe scans exist in several specs but only cover selected regions and viewports, and no test asserts whole-page horizontal overflow or console-free rendering across the route set at 390/768/1440. | Chat M010 WP6–WP7 |

Axe-core reported **0 violations** across the 13 page, dialog, palette, theme and mobile scans (the two later entries in the saved JSON are measurement records).
That is necessary but not sufficient: axe does not detect clipping, overlap, duplicate
`aria-current` semantics, 11 px text or route-focus gaps.

### 2.2 Persistence, backup and restore

| ID | Severity | Finding and inspected evidence | Plan |
|---|---|---|---|
| DAT-01 | High | **Valid near-quota backups can be refused on restore.** `restore` rejects archives when `count > 600` (`crates/eggui-server/src/local_ops.rs:498-502`). A valid archive contains the database and manifest plus two entries per referenced attachment (`:183-196`); the store quota allows 512 attachment objects (`crates/eggui-store/src/lib.rs:81`), so a near-quota backup has about 1,026 entries. The byte cap (16 GiB) is above the 1 GiB attachment quota and is not the limiting problem. | Local Ops 003 WP1 |
| DAT-02 | High | **Restore lacks durability barriers and crash reconciliation.** Staged files are not fsynced before rename; `sync_directory` ignores both open and sync errors (`local_ops.rs:789-793`); a crash between `rename(data_dir, rollback)` and `rename(stage, data_dir)` can leave `data_dir` missing (`:284-303`). Rollback directories are returned to the caller and never reconciled or pruned. | Local Ops 003 WP3–WP4 |
| DAT-03 | High | **The newer-schema refusal happens after mutating pragmas.** `initialize` opens the database, sets `journal_mode=WAL` and `synchronous=FULL`, and only then reads `user_version` and refuses a newer schema (`crates/eggui-store/src/lib.rs:13632-13640`). Launching this schema-53 binary against a newer database (for example the owner’s schema-66 default data directory, which was deliberately not opened) would change journal mode before refusing. The same preflight should guard backup, doctor and restore. | Persistence 003 WP1 |
| DAT-04 | Medium | **Every store operation opens a fresh connection.** `Store::call` opens a new connection inside `spawn_blocking` for each operation (`eggui-store/src/lib.rs:13481-13494`); `open_connection` sets `busy_timeout`, `foreign_keys` and `secure_delete` but not `synchronous` explicitly (`:14041-14045`). Per-operation setup amplifies cost on hot paths, notably the SSE loop in RUN-03. | Persistence 003 WP2–WP3 |
| DAT-05 | Medium | **Backup snapshot temp file has default permissions and crash-prone cleanup.** The snapshot is created with `Connection::open(&snapshot)` in the destination parent (`local_ops.rs:94,105-106`) without forcing 0600; cleanup runs on the normal path, so a crash can leave a full database copy beside the chosen backup destination. | Local Ops 003 WP2 |

The backup byte cap, SHA-256 closure, tar path allowlist, atomic archive publication, server lock,
attachment barrier, private data directories and migration transactions were verified as sound
controls and must not regress.

### 2.3 Runtime reliability and observability

| ID | Severity | Finding and inspected evidence | Plan |
|---|---|---|---|
| RUN-01 | High | **Health is a static literal.** `/api/v1/healthz` returns `{version, status: "ok"}` without touching the store (`crates/eggui-server/src/main.rs:3082-3087`), so a locked, missing or unwritable data directory still reports healthy. | Foundation 002 WP3 |
| RUN-02 | High | **Default operational logging is effectively absent.** Tracing is configured only with `EnvFilter::from_default_env()` (`main.rs:738-742`); with `RUST_LOG` unset the live server log stayed empty during review. Worker loops also swallow store errors with `continue` (`memory_worker.rs:59-65`). There is no structured startup, shutdown, backup/restore or run-correlation logging by default. | Foundation 002 WP2 |
| RUN-03 | High | **SSE re-queries and discards up to 499 events per emitted event; store errors become 404.** The stream fetches `events_after(id, cursor, 500)` then emits only `.next()` and throws the rest away (`main.rs:17140-17195`). The initial run check maps every store error to `not_found` (`:17119-17132`), masking database failures as a missing run. | Foundation 002 WP4 |
| RUN-04 | Medium | **Shutdown has no outer deadline (not reproduced).** `coding_delegate.shutdown().await`, `handle.shutdown()` and `handle.wait().await` are awaited without a timeout (`main.rs:918-923`), and several background loops are detached. If one component fails to resolve, the process has no bounded forced-exit path. Static finding only; the live restart in this line completed normally. | Foundation 002 WP1 |
| RUN-05 | Medium | **A panic can leak a worker slot, poison mutexes or amplify writes.** The memory worker decrements its running counter after an await with no drop guard (`memory_worker.rs:74-81`; cap is 2), so one panic permanently leaks a slot. Production code uses `expect("... poisoned")` on mutexes (for example `main.rs:17213` and `worker_gate.rs:137,146,156`). Coding progress uses an unbounded channel and appends one activity row per item (`main.rs:12479-12486`). | Foundation 002 WP5 |

### 2.4 Dependencies and release integrity

| ID | Severity | Finding and inspected evidence | Plan |
|---|---|---|---|
| REL-01 | High | **Lockfiles carry known advisories and no audit gate runs in CI.** `npm audit` reports 3 vulnerabilities: `cross-spawn` critical (dev transitive), `dompurify` high (direct, advisory up to 3.4.18), `vite` critical (direct, advisory up to 6.4.5); fixes are available. `cargo audit` reports 7 vulnerabilities: `calamine 0.38.0` (RUSTSEC-2026-0628; patched ≥0.39.0; legacy formats, current code calls `Xlsx::new`), `libsqlite3-sys 0.35.0` (RUSTSEC-2026-0459; patched ≥0.39.0; via `rusqlite 0.37` bundled), `lopdf 0.31.0` (RUSTSEC-2026-0187; patched ≥0.42.0; transitive via `printpdf 0.7.0` while direct `lopdf 0.42` is also present), `serde_json 1.0.154` (RUSTSEC-2026-0650/0649/0659; patched ≥1.0.157), and `url 2.5.8` (RUSTSEC-2026-0592; patched ≥2.5.9). Warnings cover unmaintained `chrono 0.4.45`, `chrono-tz 0.10.4` and `ttf-parser` (0.19.2, 0.25.1), and yanked `pin-project-lite 0.2.17` and `serde`/`serde_core`/`serde_derive 1.0.229`. | Local Ops 002 WP1–WP3 |
| REL-02 | Medium | **Release trust and toolchain pinning are inconsistent.** The only workflow (`.github/workflows/release.yml`) uses mutable action tags (`checkout@v4`, `setup-node@v4`, artifact actions `v4`, `action-gh-release@v2`), has no audit job, emits unsigned macOS binaries and publishes checksums in the same release channel as the artifacts. It builds with Node `22.23.5` (`release.yml:30`) while `.nvmrc` and docs say `20.19.1` and `web/package.json` has no `engines` field. There is no provenance attestation or SBOM. | Local Ops 002 WP3–WP4 |

Context for REL-01, not a dismissal: DOMPurify is called with `USE_PROFILES` only and does not
enable `SAFE_FOR_TEMPLATES` (`web/src/lib/markdown.ts:117`); Vite’s dev server binds
`127.0.0.1` (`web/package.json:7`); and the calamine advisories concern legacy
`.xls/.xlsb/.ods` parsing while current code uses `Xlsx::new`. Those reduce immediate
exploitability; they do not remove the need to ship patched versions.

### 2.5 Local trust boundary

| ID | Severity | Finding and inspected evidence | Plan |
|---|---|---|---|
| SEC-01 | Medium | **Document parsing runs in-process with no deadline (not reproduced).** `extract` wraps third-party parsers in `catch_unwind` with size and cancellation checks but no wall-clock bound and no memory/CPU isolation (`crates/eggui-server/src/extraction.rs:112-126`). A parser hang or abort can block a worker or take down the process; `catch_unwind` does not cover aborts or OOM. | Local Ops 004 WP1 |
| SEC-02 | Medium | **Installed VM artifacts are not re-verified before execution; kernel download is unbounded.** Helper SHA-256 and codesign status are verified at install (`coding/runtime_manager.rs:698-725`), but probe checks only `helper.is_file()` before executing it (`:791-805`); the run path does the same at `:866-879`. `fetch_kernel` uses `reqwest::get(&pin.url).bytes()` with no timeout, size cap or redirect policy before the digest check (`:1130-1146`). | Local Ops 004 WP2 |
| SEC-03 | Medium | **Workspace file tools have a final-symlink check-then-open window (not reproduced).** `resolve` permits a symlink in the final component (`coding/workspace.rs:203-246`); `resolve_existing` checks only that the entry exists (`:250-263`); `readable_file` and `capture_file` call `symlink_metadata` then open the path (`coding/tools.rs:507-512,1135-1146`). A guest with write access to the workspace can replace the entry between check and open, escaping the workspace read boundary, which ADR-0021 relies on. | Local Ops 004 WP3 |
| SEC-04 | Low | **Provider egress proxy policy is implicit.** The provider client does not call `.no_proxy()` (`crates/eggui-integrations/src/openai.rs:220-229`), unlike the other local outbound clients, so ambient proxy variables can route provider traffic, including a loopback provider, unexpectedly. | Local Ops 004 WP4 |

**Accepted residual risk:** there is no user authentication or authorization layer. That is
consistent with the documented single-owner loopback contract (exact Host/Origin admission, no
CORS, loopback bind). It is recorded here as an accepted boundary, not a defect, and none of the
corrective plans adds remote exposure or an auth system.

## 3. Verified strengths that must not regress

- **Transport:** loopback-only bind, exact Host/Origin admission, no CORS, strict CSP, request
  body limits and embedded SPA assets.
- **Backup content:** database-consistent snapshot, manifest with app/schema version, SHA-256 for
  every file, tar path traversal refusal, attachment references validated, secrets excluded,
  private data directory and server lock.
- **Persistence:** numbered atomic migrations, newer-schema guards in initialize/backup/doctor/
  restore (ordering fix is DAT-03), WAL mode, foreign keys and secure delete on connections.
- **Network-facing tools:** remote-asset fetching enforces public-only DNS/IP checks, manual
  redirects, byte caps and `no_proxy`; external content is separated from instructions.
- **Agents and memory:** scope isolation, evidence-grounded writes, owner-only review, v5
  default-off, schema 53 unchanged, fail-open chat behavior.
- **UI primitives:** bits-ui dialogs, skip link, reduced-motion and forced-colors handling, live
  regions, focus-visible rings and zero axe violations across the reviewed surfaces.

## 4. Interface review detail

Corrected captures used explicit viewports of 1440×900, 768×1024 and 390×844. An earlier pass
that accidentally captured 1280×720 is not cited as 1440×900 evidence. No console or page errors
were observed while navigating the route set.

- **Library (P0):** see UI-01 and the two linked screenshots. The page content starts at the
  viewport edge and under the topbar because the scroll/padding wrapper is missing. This is a
  one-line structural fix plus responsive verification.
- **Settings → Coding → Advanced (P0):** see UI-02 and screenshot. The closed page fits, the
  opened `details` creates a 626 px scroll width at a 390 px viewport. The same grid pattern is
  used by `.coding-delegation-form` and `.coding-advanced-body`, so the fix belongs in those
  shared rules rather than only on the image row.
- **Settings depth and entry:** 16,418 px at 390×844 with 13 sections, one section link, and the
  only Settings entry inside the profile menu. A section index and a visible entry point are
  needed for mobile and keyboard use.
- **First-run onboarding:** the empty chat pane has no explanatory content or connection CTA.
  With a configured live fixture connection the composer is usable, so this needs a targeted
  state-based component test and a fresh-config browser run in the implementation plan.
- **Small text and navigation semantics:** UI-04 and UI-05 are low-risk CSS/attribute fixes with
  clear acceptance checks.
- **Resilience and focus:** UI-06 requires an `online`/`offline` listener, a retry action on
  the boot-error banner, and focus placement on route change; all can be covered by unit tests
  plus a Playwright offline/route test.
- **Performance:** `web/dist` 6.4 MB and a 581 KB gzip entry bundle are acceptable for a local
  app but still slow the first paint and every route transition because every page is imported
  eagerly. Route-level imports are the highest-leverage change; measure before and after.

## 5. Corrective plan index and suggested order

| Order | Plan | Owns | Primary outcomes |
|---|---|---|---|
| 1 | [Local Ops 002](../implementation/local-ops/002-dependency-and-release-hardening.md) | Rust/npm locks, release workflow, toolchain pins | Patched dependencies, audit gates, SHA-pinned actions, attestations/SBOM, single Node pin |
| 2 | [Local Ops 003](../implementation/local-ops/003-backup-and-restore-safety.md) | `local_ops.rs` backup/restore pipeline | Quota-derived restore cap, private temp files, fsync/error propagation, restore journal and reconciliation |
| 3 | [Persistence 003](../implementation/persistence/003-sqlite-connection-and-upgrade-safety.md) | Store initialize/connections, schema preflight | Newer-schema refusal without mutation, explicit connection pragmas, bounded connection reuse |
| 4 | [Chat M010](../implementation/chat/010-interface-polish-and-production-ux.md) | `web/` | Library and mobile Settings P0 fixes, 12 px floor and nav semantics, onboarding/section nav, offline/retry/focus, code splitting and broader browser gates |
| 5 | [Foundation 002](../implementation/foundation/002-runtime-reliability-and-observability.md) | Server lifecycle, health, logging, SSE, worker primitives | Bounded shutdown, default logging, real health probe, batched SSE with honest errors, panic-safe slots and bounded progress |
| 6 | [Local Ops 004](../implementation/local-ops/004-local-trust-boundary-hardening.md) | Local install/runtime trust and cross-subsystem touchpoints | Supervised parser isolation, helper re-verification and bounded kernel fetch, fd-first workspace confinement, explicit provider proxy policy |

Waves 1–3 are data and release safety; Chat M010 P0 fixes touch only `web/` and can proceed in
parallel. Local Ops 003 and Persistence 003 both edit `local_ops.rs`; land Local Ops 003 first or
coordinate the preflight call-site changes. Chat M010 WP5 consumes the health signal defined by
Foundation 002 as an interface dependency. Local Ops 002 owns `.github/workflows/release.yml`;
Chat M010 WP7 adds browser projects and supplies the test command, with CI browser installation
wired after Local Ops 002 if the matrix is enabled in CI.

## 6. Limitations and unverified items

- The schema-53 binary was not run against a newer database; DAT-03 is a source-level finding.
  The owner’s default data directory was never opened.
- RUN-04 (shutdown hang), SEC-01 (parser hang), SEC-03 (workspace symlink race) and advisory
  exploitability were not reproduced. They are stated as risks with the inspected code paths.
- The live config contained fixture connections, so the fresh-install onboarding finding is based
  on the rendered empty state plus source inspection, not a freshly initialized config directory.
- Browser review was Chromium-only; Firefox and WebKit were not run. Existing e2e suites were not
  rerun for this note.
- The dependency audit results are point-in-time against the lockfiles at `267ff9d`; the
  upgrade plan requires re-running both audits and the full workspace gates rather than copying
  these counts forward as closure evidence.
