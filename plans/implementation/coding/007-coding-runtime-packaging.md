# Coding 007 — Runtime release packaging

Status: **blocked (deferred)** — part A is delivered (release script, licences, pinned artifact build scripts); part B needs a Developer ID identity and a Linux build host. See [closure](../../closure/coding/007-status.md).

Repository baseline: `ed12785` plus the uncommitted Coding M001/M002 line. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: infrastructure (release evidence).

## 1. Objective

Close the release half of Coding M001 that could not be produced during implementation: Developer ID signing with the virtualization entitlement, notarization, Gatekeeper assessment on a clean account, a reproducible kernel and initfs build, and the licence artifacts that must ship with the runtime.

This plan exists so those items stop living inside a closure record as a caveat and instead have an owner, a scope and a closure gate. It is independent of Coding 003–006 and may run in parallel with them once M001's helper is stable.

## 2. Readiness and dependencies

HARD: Coding M001's helper, runtime manager and manifest exist and the manager's install path is stable. M001 currently recommends `conditionally closed` precisely because of the items this plan owns.

INTERFACE: `runtime/eggui-vm/scripts/build.sh` (build plus ad-hoc signing), `scripts/build-kernel.sh`, `signing/vz.entitlements`, the manifest in `crates/eggui-server/src/coding/mod.rs`, and the `runtime status` payload that reports helper and artifact versions.

OPERATIONAL: a Developer ID Application identity with the `com.apple.security.virtualization` entitlement; a notarization path; a clean macOS 26 Apple silicon account with no Apple `container` and no administrator rights; a Linux or macOS 26 CI job that can build the kernel and the `vminit` initfs from pinned sources.

SOFT: none.

## 3. Inspected current-state evidence

- The helper is ad-hoc signed with only `com.apple.security.virtualization`, which is the documented development path and matches what Apple does for `cctl`. `codesign --verify --strict` passes. No Developer ID signature and no notarization exist.
- The verification host has no signing identity (`security find-identity -v -p codesigning` reports zero) and no full Xcode 26, so none of this can be produced here.
- The runtime ships pinned public artifacts: the Kata `4.3.1` arm64 kernel (sha256 `dece3888…`, extracted from a tarball whose own sha256 is `2c5bf7cd…`) and Apple's `vminit:0.54.0` OCI image (digest `sha256:ab76bf71…`). Both are verified on install, but neither is built from source in this repository.
- `runtime/eggui-vm/NOTICE.md` carries the Containerization and CodeGG notices. The per-artifact `LICENSES/` directory the M001 plan calls for does not exist, and the Linux kernel's GPLv2 source offer is a sentence in a plan rather than a shipped file.
- The distribution vehicle is undecided: EggUI currently ships as a Rust binary with an embedded web build, with no `.app` bundle and no `Info.plist`.

## 4. Invariants and non-goals

Invariants:

- The signed helper requests only `com.apple.security.virtualization`. It never requests `com.apple.vm.networking`, and it never gains a launchd label, an XPC service or an administrator-only install step.
- Release signing changes the signature, not the code. A signed helper and a development helper run the same runtime and produce the same manifest fields beyond the recorded signature state.
- The manifest continues to pin every artifact by digest, and a mismatch refuses to start.
- Kernel and initfs stay reproducible from pinned sources, with the build recipe and source offer shipped alongside.
- No secret, key or developer credential enters the repository, a log, or a screenshot.
- The development path keeps working: a contributor without a Developer ID must still be able to build and test with ad-hoc signing.

Non-goals:

- Changing the runtime design, the mount set, the network model or the helper CLI.
- Shipping a general container runtime or supporting Apple's `container`.
- macOS 15, Intel, or a Linux host.
- Codesigning the Rust server or the web assets beyond what the chosen distribution vehicle requires.

## 5. Expected changes

- `runtime/eggui-vm/scripts/release.sh`: build, Developer ID sign with hardened runtime and the entitlement, verify, and submit for notarization; a `--check` mode that reports what is missing without signing.
- `runtime/eggui-vm/scripts/build-kernel.sh`: extended to build the kernel from Containerization's pinned configuration rather than fetch the Kata artifact, with the source archive and recipe recorded in the manifest.
- A `vminit` initfs build job from the pinned `vminitd`/`vmexec` sources, producing the ext4 or OCI artifact the helper accepts.
- `runtime/eggui-vm/LICENSES/` with the kernel source offer, the initfs notice, and the Containerization dependencies.
- Manifest fields for artifact provenance: build recipe URL, source archive sha256, and signature state. Additive; `format_version` stays 1 unless a field would break an older reader.
- Documentation: the release section of `runtime/eggui-vm/README.md`, plus the distribution decision record if one is made.

## 6. Ordered work packages

### A — Signing identity and release script

Add `release.sh` with signing, hardened runtime, entitlement verification and a dry-run mode. Acceptance: on a host with an identity, `codesign -d --entitlements` shows only the virtualization entitlement and `codesign --verify --deep --strict` passes; on this host the dry run reports the missing identity and changes nothing.

### B — Notarization and clean-account assessment

Notarize the helper and the runtime artifacts, then run `spctl --assess` and launch the helper on a clean macOS 26 account with no Apple `container` and no administrator rights. Acceptance: a transcript; no Gatekeeper block; no admin prompt.

### C — Reproducible kernel

Build the kernel from Containerization's pinned configuration, record the source URL, archive sha256, config and recipe, and verify the produced `vmlinux` boots through the helper. Acceptance: a rebuild produces the same kernel digest; the helper boots it; the manifest pins it.

### D — Reproducible initfs

Build `vminit` from the pinned sources and produce the artifact the helper consumes. Acceptance: a rebuild is byte-identical or the difference is explained; the helper boots it and the probe reports the initfs present.

### E — Licences and closure

Create `LICENSES/`, ship the GPLv2 source offer with the kernel recipe, and update the M001 closure record to `closed` when and only when A–D are recorded.

## 7. Crash, cancel, error and concurrency semantics

- A signing or notarization failure leaves the previous signed artifact untouched; the script never overwrites a good binary with an unsigned one.
- Notarization is asynchronous; the script polls with a bounded deadline and reports a stable failure rather than hanging.
- Kernel and initfs builds are locked per output path so two runs cannot interleave.
- A failed artifact build never updates the manifest's pin; the previous pin remains valid.

## 8. Migration and compatibility

Additive manifest fields are optional to older readers, so a runtime installed by an earlier build keeps working. A signed helper replaces an ad-hoc one in the same version directory only through a normal install, so `current` moves atomically. No schema change, no API change, no workspace change.

## 9. Tests

Focused: signature and entitlement assertions; notarization ticket presence; clean-account launch; kernel and initfs reproducibility comparisons; manifest provenance fields round-tripping.

Broad: the standard Rust and web gates, because the manifest and status payload change; plus the M001 gated helper tests to prove a signed helper behaves like the development one.

## 10. Documentation

- `runtime/eggui-vm/README.md` — release section, identity requirements, notarization, artifact provenance.
- `architecture/coding-workspaces.md` — signed helper, artifact provenance, licences.
- `architecture/supported-features.md` — the supported-host statement, unchanged.
- Coding M001's closure record — updated with the release evidence.

## 11. Acceptance

1. `codesign -d --entitlements` shows only `com.apple.security.virtualization` on the release helper.
2. `codesign --verify --deep --strict` and `spctl --assess` pass.
3. The helper launches on a clean macOS 26 account with no Apple `container` and no administrator rights.
4. The kernel is built from pinned sources, boots, and its digest is recorded; a rebuild reproduces it.
5. The initfs is built from pinned sources, boots, and its digest is recorded.
6. `LICENSES/` and the GPLv2 source offer ship with the runtime.
7. The manifest records artifact provenance and signature state without breaking an older reader.
8. The development path (ad-hoc signing, no identity) still builds and tests.
9. No credential or secret appears in the repository, a log, or a screenshot.

## 12. Stop conditions

Stop and re-scope if:

- No Developer ID identity can be obtained, which keeps this plan deferred rather than failed.
- Notarization cannot accept the helper's entitlement set.
- The kernel or initfs cannot be built reproducibly from the pinned sources.
- The distribution vehicle cannot carry a notarized helper without a system install.

## 13. Closure evidence and handoff

The closure record must include: the signing identity's team and certificate kind; `codesign` and `spctl` output; the clean-account transcript; the kernel and initfs build logs, source URLs and digests; the `LICENSES/` listing; and the updated M001 recommendation. Coding M001 becomes `closed` only when this record recommends `closed`.
