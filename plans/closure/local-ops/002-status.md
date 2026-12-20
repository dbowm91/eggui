# Local Ops 002 Closure — Dependency and release hardening

Status: **conditionally closed** (2026-12-20)

Plan: [Local Ops 002 — Dependency and release hardening](../../implementation/local-ops/002-dependency-and-release-hardening.md)
Roadmap: [Local operations roadmap](../../subsystems/local-ops-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No database migration, schema change or product-protocol change was introduced.

## Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Patch vulnerable or yanked Rust dependencies while retaining MSRV 1.89.0 | `Cargo.lock` carries `calamine 0.39.0`, `libsqlite3-sys 0.39.0`, `lopdf 0.42.0` and `0.47.0`, `serde_json 1.0.157` and `url 2.5.9`. `cargo audit --json` reports 0 vulnerabilities and no yanked warning; it reports three unmaintained warnings with no patched releases: `chrono 0.4.45` (RUSTSEC-2026-0543), `chrono-tz 0.10.4` (RUSTSEC-2026-0555) and `ttf-parser 0.25.1` (RUSTSEC-2026-0192). The first two are direct scheduling/timezone dependencies; `ttf-parser` is transitive through `lopdf 0.42.0` and `pdf-extract 0.12.1`. These are dispositioned as non-vulnerability maintenance debt for a separate dependency migration, not silenced. Two patched `lopdf` versions remain because `pdf-extract 0.12.1` requires 0.42 and `printpdf 0.13.4` requires 0.47. | Passed with known limits |
| Patch the web dependency set and prove the build | `web/package.json` pins `dompurify ^3.5.1`, `vite ^6.4.6`, and the lockfile resolves `cross-spawn 7.1.2`. `npm audit --audit-level=high` exits 0 with 0 vulnerabilities. `npm run check`, `npm run test` and `npm run build` pass. The full Chromium suite is not green (see Verification). | Passed except the repo-wide browser gate |
| One Node pin and a failing audit gate | `.nvmrc` is `22.23.5`; `web/package.json` declares `engines.node: >=22.23.5 <23`; README, local-operations docs and the release workflow all point at Node 22.23.5, with `setup-node` using `node-version-file: .nvmrc`. The workflow has an `audit` job on push and pull_request that installs `cargo-audit 0.23.0`, runs `cargo +1.89.0 audit` and `npm audit --prefix web --audit-level=high`, and grants only `contents: read`. | Implemented; workflow execution and negative-gate proof pending |
| Immutable actions, provenance, SBOM and honest release docs | Every workflow action is pinned to a full commit SHA with a version comment. Top-level permissions are `contents: read`; the package job alone has `id-token: write` and `attestations: write`; the publish job has `contents: write` and downloads the package artifacts rather than rebuilding. The package job generates CycloneDX Rust and web SBOMs, checks `bomFormat` and `components`, attests the archive with `actions/attest-build-provenance` and both SBOMs with `actions/attest`, and uploads `dist/*`. README and `docs/local-operations.md` describe verification, SBOM/attestation meaning, the audit policy and the unsigned macOS limitation. | Implemented; release-workflow qualification pending |
| Keep the release boundary honest | No signing identity or notarization was added; macOS remains unsigned and Coding 007 owns that work. No credential or secret is added to the workflow. | Passed |

## Verification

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

## Known limits and closure conditions

- The release workflow has **not** been run in this worktree. There are no generated CycloneDX release SBOM assets, no pushed workflow run URL, no `gh attestation verify` result and no checksum verification of a published archive.
- The package smoke above used `target/debug/eggui`, not a release archive built by the workflow.
- The full Chromium suite remains red with 12 unrelated failures, so the acceptance criterion that browser/package smoke be green is not fully met. No browser file was changed by this plan.
- Three unmaintained Rust advisories remain explicitly dispositioned; two patched `lopdf` versions remain because of the current extraction stack. Do not force-unify them without an extraction-stack plan.
- macOS remains unsigned. No Developer ID or notarization is claimed.

**Conditionally closed.** Local dependency, audit and workflow hardening is implemented and the local gates above pass. Conditions for unconditional closure: (1) run the release workflow on a branch/dispatch/tag and record its URL, SBOM assets, attestation verification and release-archive checksum check; (2) run `scripts/package-smoke.sh` against the release archive binary; (3) obtain a green full Chromium gate or explicitly accept and track the 12 unrelated failures; and (4) schedule the maintenance migration for the unmaintained crates and the extraction-stack `lopdf` unification.
