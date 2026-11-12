# Coding 007 Closure — Runtime release packaging

Status: **blocked (deferred)** (2026-11-12) — the release-engineering artifacts are delivered; Developer ID signing, notarization and the reproducible kernel/initfs builds require prerequisites this host does not have.

Plan: [Coding 007](../../implementation/coding/007-coding-runtime-packaging.md)

ADRs: [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted M001–M004 line. No commit was made.

## Summary

Part A is delivered: a release script that signs, verifies, notarizes and assesses with an honest read-only preflight; a shipped licence set with the written kernel source offer; and pinned, plan-only build scripts for the kernel and the `vminit` initfs.

Part B is not deliverable on this host. Two of the plan's acceptance items need a **Developer ID Application identity and a notary keychain profile**; two need a **Linux arm64 build host**. Neither exists here, and the plan's own stop condition says a missing identity keeps this plan deferred rather than failed.

## Delivered

### `runtime/eggui-vm/scripts/release.sh`

- `--check` is read-only: it reports the identity, the notary keychain profile, `codesign`, `notarytool`, `stapler`, `ditto`, `security`, `spctl`, the entitlement set and the helper artifact, then exits non-zero when something is missing. Captured before/after helper sha256 and mtime were identical, and no `artifacts/` directory was created.
- Signing uses a Developer ID Application identity, the hardened runtime and only `com.apple.security.virtualization` from `signing/vz.entitlements`; it signs into a temporary path, verifies, then moves into place, so a failed run never replaces a good binary with an unsigned one.
- Notarization submits with `notarytool` and polls with a bounded deadline. `stapler` supports bundles, disk images and installers, not a bare Mach-O executable, so the script reports the skipped staple explicitly instead of pretending; Gatekeeper then checks the ticket online. The distribution vehicle is still undecided.

`--check` on this host:

```text
signing identity   MISSING  no 'Developer ID Application' identity in the keychain
notary profile     MISSING  no keychain profile 'eggui-notary' (service com.apple.gke.notary.tool)
codesign/notarytool/stapler/ditto/security/spctl  ok
entitlements       ok       only com.apple.security.virtualization
result: 2 prerequisite(s) missing
```

Note: this host has Command Line Tools only, but those **do** provide `notarytool` and `stapler`; the preflight reports them present rather than inventing missing tooling.

### `runtime/eggui-vm/LICENSES/`

`README.md` (index), `GPL-2.0-only.txt`, `Apache-2.0.txt`, `CodeGG-MIT.txt`, `kernel-source-offer.md` (written offer naming the exact Kata archive, the `vmlinux-6.18.56-208` member and its sha256, the Linux source tarballs, and the Containerization `config-arm64` digest), `vminit.md`, `codegg.md`. `NOTICE.md` now points at the offer instead of carrying a sentence.

### Kernel and initfs build scripts

- `scripts/build-kernel.sh` keeps the Kata fetch path and adds `--from-source` (pinned `linux-6.18.5` archive sha256 `189d1f40…`, Containerization `config-arm64` sha256 `dedb03de…`, `SOURCE_DATE_EPOCH`, arm64 `Image` verification, atomic install, `.sha256` and `.provenance`) plus `--plan`.
- `scripts/build-initfs.sh` pins the Containerization commit and the Swift 6.3 Static Linux SDK (sha256 `d2078b69…`), builds `vminitd`/`vmexec` for `aarch64-swift-linux-musl`, packs the ext4 and records digests and provenance, plus `--plan`.
- Both refuse off Linux with exit 2 and create nothing; `--plan` was run for both and is recorded in `runtime/eggui-vm/RELEASE.md`.

Correction to an earlier assumption: `vminitd`/`vmexec` are **Swift**, not Go. The scripts and notices document the actual Static Linux SDK recipe.

## Not delivered, and why

| Plan item | State | Reason |
|---|---|---|
| §11.1 release entitlement check on a signed helper | not produced | no Developer ID Application identity (`security find-identity -v -p codesigning` reports zero) |
| §11.2 `codesign --verify --deep --strict` and `spctl --assess` | not produced | no signed/notarized artifact; the ad-hoc helper is rejected by `spctl`, as expected |
| §11.3 clean macOS 26 account launch | impossible here | no notarized artifact, no clean account, distribution vehicle undecided |
| §11.4 kernel from pinned sources, boots, reproducible | not run | needs a Linux arm64 host or a Linux VM; `--from-source` refuses on macOS |
| §11.5 initfs from pinned sources, boots | not run | needs the Swift Static Linux SDK and `mke2fs` on Linux |
| §11.6 `LICENSES/` and the GPLv2 offer | **done** | files above |
| §11.7 manifest provenance and signature state | **not done** | `coding/mod.rs` is owned by the coding line; the scripts write `.sha256`/`.provenance` sidecars instead. A manifest field addition remains open |
| §11.8 development path still builds and tests | **done** | `swift build -c release`, 88 helper tests, `scripts/build.sh` ad-hoc signing with only the virtualization entitlement |
| §11.9 no credential or secret | **done** | no certificate, key, password or team identifier added; a secret-pattern scan of the new files found nothing |

## Recommendation

`blocked (deferred)`, not failed. The release engineering is written and its read-only paths are exercised; producing the release evidence needs a Developer ID identity plus a Linux build host, and the plan's stop condition treats that as a deferral. Coding M001 therefore keeps its `conditionally closed` recommendation, with those two items recorded as external prerequisites rather than open implementation work.
