# Coding 006 — Coding image

Status: **closed** — the image was built, imported, pinned and verified in a booted VM; see [closure](../../closure/coding/006-status.md).

Repository baseline: `ed12785` plus the uncommitted Coding M001/M002 line (schema 23). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: infrastructure.

## 1. Objective

Produce a pinned Linux arm64 OCI image that contains CodeGG and the toolchains a coding run needs, built reproducibly from pinned inputs on a host with no Docker, no BuildKit and no Apple `container`.

This is a prerequisite for Coding M003. M003's plan assumed the image exists as a build output; it does not, and there is no build path today.

## 2. Readiness and dependencies

HARD: Coding M001's helper can boot a VM and pull an image. M001 is `closing`; its release items are tracked separately in [Coding 007](007-coding-runtime-packaging.md) and do not gate this plan. Coding M002 is **not** required — the build harness drives the helper directly with a workspace directory.

INTERFACE: `eggui-vm run` (M001); `Containerization.InitImage.create(reference:rootfs:platform:labels:imageStore:contentStore:)`; CodeGG at commit `1d2d9dce2` in `~/projects/codegg`; the pinned kernel and `vminit:0.54.0` initfs from M001.

OPERATIONAL: an Apple silicon host with enough memory to run a build VM (8 vCPU / 12 GiB recommended) and outbound network for crates.io, npm and the distro archive.

SOFT: Coding M003 consumes the artifact; it is not needed to produce it.

## 3. Inspected current-state evidence

- CodeGG publishes **no** Linux release assets: the latest GitHub release has an empty asset list. `install.sh` downloads release archives that do not exist yet for this platform.
- Cross-compiling from macOS is not available: `Cross.toml` and `Dockerfile.aarch64-unknown-linux-gnu` assume `cross` plus Docker, and neither is installed. Building inside a Linux VM is the only path.
- Two binaries are required: `codegg` and `codegg-sandbox-helper`. CodeGG's own upgrade code treats them as a set (`src/upgrade/managed.rs`). `codegg-eggsearch` is not needed for ACP.
- CodeGG's release profile is `lto = "thin"`, `codegen-units = 1`, `strip = true`. In a 6 vCPU / 6 GiB VM the dependency graph compiled in roughly 7 minutes, then the final `codegg` crate ran for over 75 minutes without finishing before the attempt was stopped under host swap pressure. Cargo accepts profile overrides on the command line, so `--config 'profile.release.lto=false'` and `--config 'profile.release.codegen-units=16'` change the cost without patching CodeGG.
- There is no image builder. The viable import path is `InitImage.create`, which packs a gzipped rootfs tar into a real OCI index/manifest/config/layer set in a local `ImageStore`.
- That initializer carries an upstream `TODO`: it writes the **compressed** layer digest into `rootfs.diffIDs`, which should be the uncompressed digest. The resulting image is correct enough for Containerization's own unpacker but is not strictly OCI-correct and may not port to another runtime. It must not be published as a general-purpose image.
- A working, if unfinished, build harness from the earlier attempt exists outside the repository (`/tmp/eggui-m003-image/`): a small Swift driver that boots a VM, mounts a workspace, and runs guest build scripts, plus scripts for the build, the final image and verification. It is reference material only; the repository needs its own versioned script.

## 4. Invariants and non-goals

Invariants:

- The image contains no provider credentials, no SSH keys, no EggUI data, no `.codegg` state, and no build cache or target directory.
- The build is reproducible from pinned inputs: CodeGG commit, base image digest, package list, and the exact cargo invocation. A rebuild on the same inputs produces the same rootfs content; the OCI digest may differ only by timestamp fields, and the plan records whichever it pins.
- The build never runs on the host as a substitute for the VM, and never requires Docker, BuildKit, or Apple's `container`.
- The image carries `codegg` and `codegg-sandbox-helper` at `/usr/local/bin`, the toolchains M003 lists, an `agent` user at UID 1000 with `/home/agent`, and an empty `/workspace`.
- No host path from the build (workspace mount, source tree, cargo home) survives into the image.
- The image reference and digest become pinned constants in the coding module; the helper verifies the digest before start.
- Licences travel with the artifact: CodeGG's licence notice and the distro/package notices are recorded, with source URLs, in the runtime `NOTICE.md` family.

Non-goals:

- Publishing to a public registry. A locally built and locally stored image is sufficient for M003; publishing is a later packaging decision.
- A general-purpose base image, a builder service, or image layers beyond a single rootfs layer.
- Multi-arch images. Linux arm64 only, matching the M001 runtime.
- Adding CodeGG features, patches, or configuration to the binary beyond the compile profile override.
- Baking a model, a provider, or a proxy into the image.

## 5. Expected changes

### Build harness

New `runtime/eggui-coding-image/` containing:

- `README.md` — inputs, outputs, measured time, and the reproducibility contract.
- `build.sh` — stages the base image, boots a build VM through `eggui-vm run`, runs the guest build, exports the rootfs tar, and imports it as an OCI image.
- `guest/build-codegg.sh` — rustup, apt packages, `cargo build --release --locked --profile …` for both binaries with the profile overrides, then a staged install into `/usr/local/bin`.
- `guest/prepare-rootfs.sh` — the `agent` user, `/home/agent`, `/workspace`, toolchain verification, cache removal, and the gzipped rootfs tar.
- `guest/verify-image.sh` — boots the produced image and checks versions, the user, and an ACP `initialize` handshake.
- `import.swift` or a small addition to the existing helper tooling that calls `InitImage.create`.

### Pinned artifact

- `crates/eggui-server/src/coding/mod.rs` gains the coding image constant: reference, digest, and size, with a comment recording the CodeGG commit and build profile.
- The runtime status payload may report the coding image digest; it is not a schema change.

### Documentation

- `architecture/coding-workspaces.md` gains a "Coding image" section: what is inside, how it is built, the single-layer import and its `diffIDs` caveat, and why it is not published.
- `runtime/eggui-coding-image/README.md` is the operational reference.

## 6. Ordered work packages

### A — Build harness with a bounded profile

Recreate the harness in the repository. Build with `--locked` and the profile overrides into a custom profile, sized for an 8 vCPU / 12 GiB VM. Measure wall time and peak memory and record both. Acceptance: both binaries exist for `aarch64-unknown-linux-gnu`, `codegg --version` runs, and the measured build finishes within the recorded budget.

**This is the no-go gate for the rest.** If the final crate cannot be built in a bounded time at a workable profile, stop and re-scope before packaging anything.

### B — Rootfs assembly

Base `debian:bookworm-slim` (or an equivalent pinned base), then Node 22, Python 3, Git, curl, ca-certificates, `build-essential`, ripgrep, zip/unzip, the `agent` user, `/home/agent`, an empty `/workspace`, and the two binaries. Remove cargo/rustup state, apt caches, and any build directory. Produce a gzipped rootfs tar. Acceptance: the tar contains no credential, no `.codegg` directory, no `/workspace` content, and no path from the host workspace.

### C — Import and pin

Import with `InitImage.create` for `linux/arm64`, record the resulting reference and digest, and set the constants. Acceptance: the image appears in the local store and the helper accepts it; a rebuilt image from identical inputs is recorded with its digest and the difference (if any) explained.

### D — Verify inside a booted VM

Boot from the produced image and prove: `codegg --version`, `codegg-sandbox-helper` present, `node --version`, `python3 --version`, `git --version`, `id agent`, and an ACP `initialize` handshake returning protocol 1 with `agentInfo.name == "codegg"` over plain pipes with no PTY. Acceptance: a transcript; no host `codegg` process; no `container` process.

### E — Documentation and handoff

Update the architecture section and the harness README; record the digest, size, build time and the `diffIDs` caveat. Acceptance: M003 can name the image by constant and rely on the verification transcript.

## 7. Crash, cancel, error and concurrency semantics

- A build VM that dies leaves its workspace and rootfs image on disk; the harness reports the failing stage and does not import a partial tar.
- A failed import leaves the previous image untouched; the local store is only written on success.
- The harness serialises builds with a lock file so two builds cannot share a store or image name.
- Disk exhaustion during the rootfs export fails the stage with the failing category, never a truncated image.
- No background daemon: the build VM is a child of the script and dies with it.

## 8. Migration and compatibility

No schema change and no runtime behaviour change until M003 consumes the constant. The image is additive; an EggUI build that does not know the reference simply never advertises coding. The `diffIDs` caveat means the image must not be promoted as a general registry artifact without fixing or wrapping the import.

## 9. Tests

Focused: a rootfs-content test (required binaries, user, empty workspace, no credentials), a digest-stability check across two identical builds, and the gated in-VM verification of work package D.

Broad:

- `cd runtime/eggui-vm && swift build -c release && swift test`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --all-targets -- --test-threads=1`

## 10. Documentation

- `runtime/eggui-coding-image/README.md`.
- `architecture/coding-workspaces.md` — coding image section.
- Runtime `NOTICE.md` family — CodeGG licence, base image and package notices with source URLs.

## 11. Acceptance

1. A clean checkout plus the recorded inputs produces both Linux arm64 binaries within the recorded budget.
2. The rootfs contains CodeGG, its sandbox helper, Node 22, Python 3, Git, `build-essential`, ripgrep, zip/unzip, the `agent` user and an empty `/workspace`.
3. The rootfs contains no credential, no `.codegg` state, no cargo cache, and no host path.
4. The image imports into the local store and the helper boots it.
5. Inside a booted VM, `codegg --version` and the ACP `initialize` handshake succeed with no PTY and no provider configured.
6. The reference and digest are pinned constants and reported in runtime status.
7. Two builds from identical inputs are compared and the difference, if any, is explained.
8. The `diffIDs` caveat is recorded in the architecture doc.

## 12. Stop conditions

Stop and re-scope if:

- The final crate cannot be built in a bounded time at a workable profile on plausible hardware.
- `InitImage.create` cannot produce an image the helper will boot.
- The ACP handshake requires a provider or a model before `initialize`.
- The rootfs cannot be made reproducible from pinned inputs.
- The image cannot be kept free of credentials and host paths.

## 13. Closure evidence and handoff

The closure record must include: the CodeGG commit and cargo invocation; measured build time and memory; the rootfs inspection output; the image reference, digest and size; the in-VM verification transcript including the ACP handshake; the two-build comparison; and the licence notices. M003 starts only after this record recommends `closed`.
