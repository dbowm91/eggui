# Local Ops 002 — Dependency and release hardening

Status: **conditionally closed** (implemented 2026-12-20; release-workflow and full Chromium qualification pending). See [closure record](../../closure/local-ops/002-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Local Ops M001 remains closed; this plan does not reopen it. No schema change:
`SCHEMA_VERSION` stays 53.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53,
`MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off. The review note holds the full point-in-time
evidence; re-run every audit rather than copying its counts into closure.

Source roadmap: [local-ops-roadmap](../../subsystems/local-ops-roadmap.md).
Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: dependency security and release integrity corrective; no product behavior,
protocol, storage or schema change.

## 1. Objective

Remove known vulnerable and yanked dependency versions from the Rust and web lockfiles, make
both audits fail CI on new high/critical findings, pin the GitHub Actions that build and publish
releases to immutable commits, align the Node toolchain on one version, and add verifiable build
provenance and SBOM artifacts to releases. Keep the existing supported-target and unsigned-macOS
limitations explicit rather than implying a stronger guarantee than is delivered.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: this plan owns `.github/workflows/release.yml`, `.github/workflows/*`,
`Cargo.lock`, `Cargo.toml` dependency constraints, `web/package.json`,
`web/package-lock.json`, `.nvmrc` and the release sections of `docs/local-operations.md`.
[Chat M010](../chat/010-interface-polish-and-production-ux.md) supplies Firefox/WebKit browser
projects and a test command; if that matrix is run in CI, the browser install line in
`release.yml` is added here after both plans are reviewed.

SOFT: [Coding 007](../coding/007-coding-runtime-packaging.md) owns Developer ID signing,
notarization and the reproducible kernel/initfs pipeline and remains blocked on external
prerequisites. This plan adds attestations and SBOMs for the existing native archives; it does
not claim Developer ID signing or notarization.

OPERATIONAL: network access is required for `cargo audit`, `npm audit`, dependency updates
and tool downloads in CI. The pinned Rust toolchain is `1.89.0` and the target Node pin chosen
here is `22.23.5` (already used by the release workflow).

## 3. Inspected evidence and why existing gates missed it

- **Rust advisories are present and unguarded.** `cargo audit --json` at `267ff9d` exited
  non-zero with 7 vulnerabilities: `calamine 0.38.0` (RUSTSEC-2026-0628, patched ≥0.39.0;
  legacy `.xls/.xlsb/.ods` formats, current code uses `Xlsx::new`), `libsqlite3-sys 0.35.0`
  (RUSTSEC-2026-0459, patched ≥0.39.0, pulled through `rusqlite 0.37` bundled),
  `lopdf 0.31.0` (RUSTSEC-2026-0187, patched ≥0.42.0, transitive through `printpdf 0.7.0`
  while direct `lopdf 0.42` is also present), `serde_json 1.0.154`
  (RUSTSEC-2026-0650/0649/0659, patched ≥1.0.157) and `url 2.5.8`
  (RUSTSEC-2026-0592, patched ≥2.5.9). Warnings cover unmaintained `chrono 0.4.45`,
  `chrono-tz 0.10.4` and `ttf-parser` (0.19.2 and 0.25.1), plus yanked
  `pin-project-lite 0.2.17` and `serde`/`serde_core`/`serde_derive 1.0.229`.
- **Web advisories are present and unguarded.** `npm audit --json` in `web/` reported 3
  vulnerabilities with fixes available: `cross-spawn` critical (dev transitive, 7.0.0–7.1.0),
  `dompurify` high (direct, ≤3.4.18) and `vite` critical (direct, 4.0.0–6.4.5).
  DOMPurify is invoked with `USE_PROFILES` only and not `SAFE_FOR_TEMPLATES`
  (`web/src/lib/markdown.ts:117`); the Vite dev script binds loopback
  (`web/package.json:7`). These context facts reduce immediate exploitability but the packages
  are still in vulnerable ranges.
- **The release workflow has no supply-chain gate.** `.github/workflows/release.yml` is the
  only workflow. It has no `cargo audit` or `npm audit` step, and its actions use mutable
  tags (`actions/checkout@v4`, `actions/setup-node@v4`, `actions/upload-artifact@v4`,
  `actions/download-artifact@v4`, `softprops/action-gh-release@v2`). It publishes a SHA-256
  file in the same release channel as the archive; a party able to alter the archive could
  alter the checksum file equally. There is no provenance attestation or SBOM.
- **Node is pinned twice, differently.** `.nvmrc` and the README/operations documentation say
  `20.19.1` while `release.yml:30` uses `22.23.5`; `web/package.json` declares no
  `engines` field.
- **Why existing gates missed it.** Release qualification runs format, Clippy, tests, web
  checks, build and package smoke, but never asks the advisory databases. Dependencies are only
  changed when a feature adds one; there is no periodic update or audit failure. The workflow
  uses conventional action tags because no pinning convention exists.

## 4. Invariants and non-goals

- Schema stays 53; no migration, no route, protocol, event, export or UI behavior change.
- Advisory fixes must preserve the existing Rust MSRV (`1.89.0`) or explicitly raise and
  re-record the pinned toolchain in the same change; do not silently move it.
- No credentials or tokens in workflows, artifacts, logs or SBOMs. Use only the automatic
  `GITHUB_TOKEN` and OIDC permissions required for attestations.
- Keep the qualified targets unchanged: Linux x86_64, Linux aarch64 and macOS arm64. Windows
  remains unsupported and unclaimed.
- No unreviewed audit ignore list. If an advisory cannot be fixed, record the exact ID, reason,
  compensating control and expiry in the closure and roadmap.
- Do not claim notarization, Developer ID signing, reproducible builds or an independent update
  channel. Attestations and SBOMs improve verifiability; the macOS binary remains unsigned
  until Coding 007 delivers its external prerequisites.
- Non-goals: container packaging, auto-update, new package registries, replacing crates solely
  because of an unmaintained warning without a concrete risk, or adding a second CI provider.

## 5. Expected changes

- **Rust:** update `Cargo.lock` and direct constraints where required so `calamine ≥0.39`,
  `libsqlite3-sys ≥0.39` (with a compatible `rusqlite`), `lopdf ≥0.42` everywhere
  (including replacing or updating `printpdf 0.7.0` if it keeps the vulnerable transitive
  `lopdf 0.31.0`), `serde_json ≥1.0.157` and `url ≥2.5.9`; move yanked versions to
  non-yanked releases; triage `chrono`, `chrono-tz` and `ttf-parser` warnings by upgrading
  or recording a bounded acceptance.
- **Web:** update `dompurify` above 3.4.18, `vite` above 6.4.5 (or to a compatible major if
  the patched line requires it) and the transitive `cross-spawn` fix; keep updates minimal and
  verify `@sveltejs/vite-plugin-svelte`, `svelte-check`, `vitest` and Playwright compatibility.
- **Toolchain:** set `.nvmrc` to `22.23.5`, add `engines` to `web/package.json`
  (`>=22.23.5 <23` or the exact pin decided in WP3), update README/docs, and make
  `setup-node` read `node-version-file: .nvmrc`.
- **Workflow:** pin every action by full commit SHA with a version comment; add a read-only
  audit gate plus web audit step on pull requests and pushes; keep `contents: read` at the
  top level and grant `contents: write` only to the publish job; add build provenance
  attestation and SBOM assets for release archives. Prefer keeping one workflow with a gate job
  over adding a second workflow.
- **Docs:** release runbook and README install/toolchain instructions; note what attestation
  verification proves and that macOS is still unsigned.

## 6. Ordered work packages

### WP1 — Patch the Rust dependency set and keep MSRV 1.89.0

Changes: selectively update the vulnerable and yanked crates with `cargo update -p <crate>`;
bump direct constraints only as needed; align the duplicate `lopdf` versions; resolve or
triage unmaintained warnings. Run `cargo audit` and `cargo tree -d` and record the output.

Acceptance evidence: `cargo audit` reports 0 vulnerabilities and the yanked packages are gone;
remaining warnings have an explicit disposition; `cargo +1.89.0 check --workspace --all-targets
--locked` passes; `cargo fmt --all -- --check`, strict Clippy and the workspace tests pass with
no behavior change. Do not run `cargo update` blindly; keep the lockfile diff scoped.

### WP2 — Patch the web dependency set and prove the build

Changes: update vulnerable direct dependencies and the dev-transitive `cross-spawn` via a
minimal lockfile change; regenerate types only if a dependency change requires it; verify no
unexpected major upgrade slipped in.

Acceptance evidence: `(cd web && npm audit --audit-level=high)` exits 0; `npm ci` from a clean
`node_modules`; `npm run check`, `npm run test` and `npm run build` pass; the existing
Chromium browser suite and the responsive suite pass; the production bundle contains the
patched DOMPurify/Vite output and does not grow unexpectedly.

### WP3 — One Node pin and a failing audit gate

Changes: align `.nvmrc`, `web/package.json` `engines`, docs and the workflow on
`22.23.5`. Add an audit job or step to `release.yml` on push and pull_request: install a
pinned `cargo-audit` version (recording the version), run `cargo audit` and fail on
vulnerabilities; run `npm audit --audit-level=high` with `--omit=dev` only if the dev
dependency risk is separately gated, otherwise gate the full tree. Keep least privilege on the
audit job (`contents: read` only).

Acceptance evidence: the gate passes on the updated tree; a deliberate temporary local check
with the old lockfile or a synthetic advisory confirms the gate fails rather than warns (do not
commit a vulnerable lockfile); workflow YAML is valid and runs on a pull request.

### WP4 — Immutable actions, provenance, SBOM and honest release docs

Changes: replace every action tag with a full commit SHA and a comment naming the release;
split minimal permissions per job; add `id-token: write` and `attestations: write` only on
the build/attestation job; generate a CycloneDX SBOM for the Rust workspace and the web package
per target, attach the SBOM and provenance attestation to the artifact set, and keep the
SHA-256 files for convenience. Document `gh attestation verify` against the release asset and
state that the SHA-256 file alone is not independent verification. Note the unsigned macOS
status and link Coding 007. Optionally protect the publish job with a release environment if the
repository supports one.

Acceptance evidence: a workflow run (branch or dispatch) produces attested artifacts and SBOM
files; on a tag/dispatch test asset, `gh attestation verify` succeeds; publish downloads the
exact artifacts built by the package job and does not rebuild; permissions diff shows no
job with unnecessary write scope; workflow run link and verification output recorded.

## 7. Crash, cancel, error and concurrency semantics

Workflow jobs fail closed: if an audit, build, SBOM or attestation step fails, the package
artifact is not published and the publish job does not run. A cancelled build leaves no release
asset because publication is a separate tag-only job. Dependency updates are lockfile changes;
no runtime concurrency, stream or persistence semantics change. If a newly published advisory
appears between PRs, the scheduled/push audit gate fails and blocks release until triaged under
the stop conditions.

## 8. Migration and compatibility

No database migration, export change or API change. Lockfile upgrades must keep existing data
compatible; run the full workspace and browser gates, not only the affected crate tests. If a
patched crate requires Rust newer than `1.89.0`, stop and record the required toolchain move
explicitly (update the workflow pin, README and this plan) rather than widening dependencies
silently. If Vite 6 cannot reach the patched line, evaluate the smallest supported major and
record its compatibility results; do not leave the advisory in place.

## 9. Required tests

- Focused: `cargo audit` (0 vulnerabilities), `cargo tree -i` checks for `lopdf`,
  `sqlite` and patched crates, `npm audit` (0 high/critical), MSRV check on `1.89.0`.
- Broad: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D
  warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`,
  `npm --prefix web run check`, `npm --prefix web run test`, `npm --prefix web run build`,
  Playwright Chromium suite, `scripts/package-smoke.sh` for packaged binaries.
- Release: workflow dry run with artifacts, SBOM schema sanity, attestation verify, checksum
  verification, publish job permission review. Record exact tool versions and outputs.
- Negative: confirm the new audit gate fails on a known vulnerable lockfile in a throwaway
  branch without committing it.

## 10. Verification commands

These are **planned commands**, not executed by this review. Run from the repository root and
record versions and outputs in the closure record.

```bash
cargo audit
cargo tree -i lopdf@0.31.0 --locked
cargo tree -i libsqlite3-sys --locked
cargo +1.89.0 fmt --all -- --check
cargo +1.89.0 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.89.0 test --workspace --all-targets --locked -- --test-threads=1
(cd web && npm ci && npm audit --audit-level=high)
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
(cd web && npm run test:e2e)
scripts/package-smoke.sh target/release/eggui
# after a workflow run that produced attested assets:
gh attestation verify <downloaded-archive> --repo dbowm91/eggui
shasum -a 256 -c <downloaded-archive>.sha256
```

For SBOM generation and browser matrix wiring, use the exact commands added by WP3–WP4 and
record the workflow run URL in the closure record.

## 11. Documentation updates

- `README.md` and `docs/local-operations.md`: Node pin `22.23.5`, release verification
  steps, attestation/SBOM description, unsigned macOS limitation, audit policy.
- `.nvmrc`, `web/package.json` and `.github/workflows/release.yml` as described above.
- [Local Ops roadmap](../../subsystems/local-ops-roadmap.md) and `plans/registry.md` when work
  lands; closure record `plans/closure/local-ops/002-status.md` after evidence.

## 12. Acceptance criteria

- `cargo audit` reports no vulnerabilities and no yanked versions remain in the lockfile;
  unmaintained warnings are upgraded or explicitly dispositioned.
- `npm audit --audit-level=high` exits 0 and clean install, check, unit tests and build pass.
- One Node pin (`22.23.5`) appears in `.nvmrc`, `engines`, docs and the release workflow.
- Every workflow action is pinned to a full commit SHA; audits run on pull requests and pushes
  and fail closed.
- Release assets include a verifiable provenance attestation and SBOM alongside archives and
  checksums; the publish job only downloads what the package job built.
- Full workspace gates and browser/package smoke remain green; no schema or behavior change.

## 13. Stop conditions

Stop and re-plan if a patched dependency requires a Rust toolchain above the approved MSRV
without an explicit pin update, if a required Vite major causes broad frontend code changes
beyond a lockfile/minor update, if the provenance/SBOM step needs a secret or permission the
repository cannot grant, or if an advisory has no fixed release and would need a runtime
mitigation or ignored finding. Do not leave a vulnerable package in place merely to keep a green
workflow. Do not expand into signing identity acquisition or remote/multi-user scope.

## 14. Closure evidence and handoff notes

Record in `plans/closure/local-ops/002-status.md`: implementation commit(s), before/after
audit commands and result counts, lockfile diff summary, MSRV/Node versions, full gate results,
workflow run URLs, attestation verification output, SBOM asset list, any remaining warning with
rationale, and the unsigned-macOS limitation. Update the local-ops roadmap and registry in the
same change.

Handoff: [Local Ops 003](003-backup-and-restore-safety.md) and
[Persistence 003](../persistence/003-sqlite-connection-and-upgrade-safety.md) do not depend on
these lockfile updates, though they should land on the patched base. Chat M010 WP7 provides a
browser test command; wire any new browser installation into `release.yml` only after both
plans are reviewed so workflow edits do not conflict.
