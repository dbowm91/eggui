# Coding M001 — Own VM runtime helper (eggui-vm)

Status: **closing** — implemented and verified with real VM boots; release evidence is owned by [Coding 007](007-coding-runtime-packaging.md). See [closure](../../closure/coding/001-status.md).

Repository baseline: `ed12785` on `main` (schema 22, clean tree except the untracked `.worktrees/` directory and the uncommitted planning set from 2026-11-11). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: infrastructure.

## 1. Objective

Give EggUI its own local VM runtime: a signed Swift helper, `eggui-vm`, built on Apple's `Containerization` framework. The helper boots one Linux VM per coding workspace, mounts exactly one host workspace over virtiofs, keeps a persistent ext4 home for CodeGG state, provides outbound NAT through Virtualization.framework, and starts a command as the VM's process with stdio relayed to the caller.

This milestone delivers the runtime and its manager, not coding. Its probe starts `/bin/sh` in a small pinned image, writes and reads a file, runs `npm install` in a fixture, and proves restart persistence. Coding M002 builds the workspace manager and schema on top; M003 runs CodeGG; M004 captures artifacts.

The design deliberately replaces Apple's `container` daemon as the runtime. EggUI owns the helper process and its API, while reusing Apple's Apache-2.0 `Containerization` implementation for OCI images, VM creation, virtiofs, vsock, and process execution. There is no launchd service, no XPC name, no system install, and no administrator prompt.

## 2. Readiness and dependencies

HARD: [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md) accepted.

INTERFACE: the M002 `CodingRuntime` trait and workspace lifecycle; the EggUI private data directory (`crates/eggui-server/src/main.rs:461-471`); `app_settings` accessors (`crates/eggui-store/src/lib.rs:2799-2875`); the existing `/api/v1/settings` surface (`crates/eggui-server/src/main.rs:570`, `:2339`, `:2474`).

OPERATIONAL: the development path needs only a macOS 26 Apple silicon host with Swift 6.2+ command-line tools — the helper builds and runs ad-hoc signed with the virtualization entitlement, which is what Apple does for `cctl`. The **release** path needs a Developer ID Application identity, notarization, and a Linux or macOS 26 CI job that builds the pinned kernel and `vminit` initfs. That release work is owned by [Coding 007](007-coding-runtime-packaging.md) so it does not gate the runtime itself.

SOFT: the coding base image and CodeGG build are M003. M001 uses a small probe image (`node:22-bookworm-slim`, pinned by digest, which includes Node and npm for the install probe).

## 3. Inspected current-state evidence

- Apple's `container` is a daemon architecture, not an embeddable library. `container-apiserver` is a launchd service with the hardcoded XPC identifier `com.apple.container.apiserver` (`apple/container` `Sources/APIServer/APIServer+Start.swift:92`); `container system start` writes a launch agent with the same label (`Sources/ContainerCommands/System/SystemStart.swift:116`). There are 82 `com.apple.container` occurrences across the source, including runtime, network, image, and health clients. A bundled copy therefore collides with a user-installed `container` unless the service prefix is forked.
- The signed 1.7.1 package is 162 MB compressed and expands to 464 MB; the subset needed for a CLI-only runtime is roughly 184 MB uncompressed (CLI, apiserver, runtime, network, image store, machine helper). The signed payload is Developer ID signed by Apple (`TeamIdentifier=UPBK2H6LZM`) with hardened runtime and only `com.apple.security.virtualization` on the runtime and network helpers. The unsigned package is ad-hoc signed.
- Apple's runtime is user-scoped in principle: `CONTAINER_APP_ROOT` and `CONTAINER_INSTALL_ROOT` override its data and install roots (`Sources/ContainerPlugin/ApplicationRoot.swift`, `InstallRoot.swift`), and `ServiceManager.getDomainString()` bootstraps `gui/<uid>` or `user/<uid>`, not the system domain. That is a promising no-admin path, but it does not remove the global label collision or the daemon.
- `Containerization` at commit `7723232d1832e059f2a092bc3377f844ec7b3803` is Apache-2.0 and requires macOS 26 and Xcode 26. It provides `ContainerManager` and `LinuxContainer` with `create`, `start`, `stop`, `wait`, `exec`, `statistics`, `copyIn/out`; OCI image pull and rootfs unpacking through `ImageStore`; read-only base rootfs plus a separate writable ext4 layer (`writableLayerSizeInBytes`); virtiofs mounts (`Mount.share`); and process stdio as `ReaderStream`/`Writer`.
- `NATInterface` uses `VZNATNetworkDeviceAttachment` (`Sources/Containerization/VZVirtualMachineInstance.swift:573-585`), which is Virtualization.framework's built-in outbound NAT. It does not use `vmnet`, so the restricted `com.apple.vm.networking` entitlement is not required. The `com.apple.security.virtualization` entitlement is a normal Boolean entitlement that the Virtualization framework checks.
- `cctl` in the same package is an Apache-2.0 reference CLI that already pulls an image, unpacks a rootfs, boots a VM with a kernel, mounts host directories, starts a process, and waits. It uses terminal IO and `VmnetNetwork`; the helper adapts it to pipes and VZ NAT rather than starting from zero.
- The verification host is macOS 26.6.2 on arm64 with virtualization support. Swift 6.3.3 and the macOS 26.5 SDK are present; full Xcode is not installed. Apple's `container` is not installed. EggUI has no `.app` bundle or `Info.plist`; distribution is currently a Rust build, so signing/notarization and runtime packaging need a release decision.
- EggUI has no schema for runtime files and no need for one. The runtime is versioned files plus a manifest under the private data directory; workspace rows arrive in M002 schema 23.

## 4. Invariants and non-goals

Invariants:

- `eggui-vm` is the only component that creates or starts a VM. EggUI never invokes Apple's `container` CLI, `container-apiserver`, `container-runtime-linux`, or any launchd/XPC service.
- The helper runs as the logged-in user, needs no administrator rights, and installs no launch agent, system daemon, or global Mach service.
- The helper is signed with the hardened runtime and `com.apple.security.virtualization`; it does not request `com.apple.vm.networking`. Networking is outbound-only VZ NAT.
- One helper process owns one VM and one workspace. At most three host paths are exposed: the workspace root at `/workspace` over virtiofs, the persistent home block device at `/home/agent` (or `/home/<user>`), and an optional read-only seed directory at `/run/eggui-seed` for a provider/config file. No other host path is mounted.
- The workspace and seed paths are canonicalized once. A symlink, `..`, absolute guest path, or non-directory source is rejected. The helper never mounts the EggUI data directory as a whole, the user's home, or `/`; the seed directory is a single, explicit read-only input.
- The base image rootfs is read-only and shared per image digest; each workspace gets its own writable ext4 layer and its own home ext4 image. The helper never writes into the shared base.
- The kernel and `vminit` initfs are pinned by URL and sha256 in a manifest. A digest mismatch refuses to start. The helper reports the effective versions.
- Helper stdout carries only the child process's stdout (for M003, ACP JSON-RPC). Logs, boot output and diagnostics go to stderr or a bounded log file. No secret is written to stdout.
- Closing the helper's stdin, sending SIGTERM, or losing the parent process stops the VM and the guest process. No VM survives its helper. Workspace and home files persist; the VM is disposable.
- The helper exits non-zero on boot failure, image failure, mount failure, or child failure, with a stable error code on stderr and a bounded boot log.
- Runtime installation is atomic and versioned. A new helper/kernel/initfs set is unpacked into a new directory, verified, and only then selected. An update is refused while any helper is running. The previous version remains available for rollback.
- License notices travel with the runtime: `Containerization` and its dependencies, `vminit`, and the Linux kernel source offer. No runtime file is shipped without its notice.
- No schema change in this milestone. Runtime state is files plus app settings; workspace rows are M002.

Non-goals:

- Coding workspaces, workspace rows, the Workspaces dialog, TTL pruning or the `build_software` tool. Those are M002–M004.
- CodeGG, model calls, provider credentials, ACP or artifact capture.
- Inbound port publishing or dev-server previews. The helper may add a vsock relay later; M001 is outbound-only.
- macOS 15, Intel Macs, nested virtualization, GPU, Rosetta for x86 images, Kubernetes, Compose, image building, or a general container CLI.
- Apple `container` compatibility, its image store, its builder, its network subnets, or its CLI.
- A long-lived background daemon. One helper per workspace is deliberate; a pool/daemon is a later decision.
- Bundling a full coding image or CodeGG binary in this milestone.

## 5. Expected changes

### Swift helper

New `runtime/eggui-vm/` Swift package:

```text
runtime/eggui-vm/
  Package.swift
  Sources/eggui-vm/main.swift
  Sources/EgguiVMRuntime/...
  Tests/...
```

`Package.swift` depends on `Containerization` at the pinned commit. The helper is a single executable with:

- `eggui-vm version --json` — helper version, Containerization commit, build target.
- `eggui-vm probe --json` — host OS/arch, virtualization availability, entitlement presence, kernel/initfs presence, image-store health.
- `eggui-vm run` — the runtime entry point:

```text
eggui-vm run
  --image <oci-reference>
  --image-store <absolute-directory>
  --kernel <path>
  --initfs <path-or-reference>
  --workspace <absolute-host-directory>
  --home <absolute-ext4-image>
  --home-size-mb <n>
  --seed-dir <host-directory>            # optional, read-only at /run/eggui-seed
  --cpus <n>
  --memory-mb <n>
  --rootfs-size-mb <n>
  --network nat|none
  --user <name|uid>                      # default root inside the VM
  -- <command> [args...]
```

The helper:

1. Validates the workspace and home paths, canonicalizes them, and rejects symlinks or a non-directory workspace.
2. Opens the image store at `--image-store` (the runtime manager passes `<data_dir>/coding/runtime/images`), pulls or loads the image, and verifies its digest if one is supplied.
3. Unpacks the base rootfs once per image digest, read-only, and creates or reopens the workspace's writable layer and the home ext4 image. A missing home is formatted at `--home-size-mb` (default 2048); an existing home is never reformatted.
4. Creates the VM with the kernel and initfs, the workspace virtiofs mount at `/workspace`, the home block at `/home/agent`, the optional read-only seed directory at `/run/eggui-seed`, the requested CPU/memory, and a `NATInterface` when networking is `nat`.
5. Starts the command as `--user` (default `root`) with working directory `/workspace`, stdin/stdout pipes, and stderr inherited or captured to a bounded log. Root inside the disposable VM avoids virtiofs UID mapping problems and lets CodeGG install packages; the VM is the boundary.
6. Relays stdin to the guest process and guest stdout to its own stdout without adding bytes. After the guest process starts, writes exactly one `eggui-vm: ready` line to stderr as a readiness marker.
7. On stdin EOF, SIGTERM, SIGINT or parent loss, sends a graceful stop, waits a bounded time, then stops the VM. It exits with the guest exit code or a stable runtime error.
8. On `--network none`, attaches no interface.

The helper uses `ContainerManager`/`LinuxContainer` and `ContainerizationEXT4` for the home and writable layers. It does not use `VmnetNetwork`, `container`, or a launchd service. It may reuse the cctl `RunCommand` flow as a reference, adapted to pipes and VZ NAT.

### Runtime manager (Rust)

New `crates/eggui-server/src/coding/runtime_manager.rs`:

- Layout under `<data_dir>/coding/runtime/`:
  - `versions/<version>/eggui-vm`
  - `versions/<version>/kernel`
  - `versions/<version>/initfs`
  - `versions/<version>/manifest.json`
  - `current` (a symlink or pointer file)
  - `images/`
- `manifest.json` carries `format_version`, helper version, Containerization commit, kernel `{url, sha256, license, source_url}`, initfs `{url, sha256, license, source_url}`, and build metadata.
- `install(manifest)` stages the bundled helper (or a release artifact) and downloads any missing kernel/initfs artifacts into a temporary directory, verifies sha256 and the helper signature, writes the manifest, fsyncs, and renames into `versions/<version>`, then updates `current` atomically.
- `probe()` runs `eggui-vm probe --json` and maps its result into runtime status. It never trusts a version string without a matching manifest digest.
- `run(spec)` spawns `current/eggui-vm run ...` as a child, with a bounded stderr ring and a parent-death pipe. It is the only place that spawns the helper.
- `rollback(version)` selects a previously installed version when no helper is running.
- `uninstall(version)` removes a non-current version and its files; the current version cannot be removed while active.

The manager in M001 supports a development mode (`EGGUI_CODING_RUNTIME_DIR`) and a packaged mode. It never invokes `container`.

### HTTP and settings

New routes (consumed by M002's UI):

- `GET /api/v1/coding/runtime` — host support, helper version, kernel/initfs version, image-store health, setup state, active helper count, runtime bytes.
- `POST /api/v1/coding/runtime/setup` — single-flight install/verify of the pinned helper/kernel/initfs; returns current state.
- `POST /api/v1/coding/runtime/rollback` with `{version}` — refused while any helper is active.
- `GET /api/v1/coding/runtime/versions` — installed versions and the current one.

`setup_state` is `unsupported`, `not_installed`, `verifying`, `ready`, `updating`, `error`. `GET /api/v1/settings` includes the runtime summary; `coding_enabled` is the only new setting in M001 (default `true`). Workspace settings arrive in M002.

Errors: `409 runtime_busy`, `422 runtime_manifest_invalid`, `422 runtime_digest_mismatch`, `422 runtime_unsupported_host`, `500 runtime_install_failed`, `500 runtime_start_failed`.

### Kernel and initfs

- The kernel is built from Containerization's optimized kernel configuration at the pinned commit. The plan requires a reproducible CI artifact (`vmlinux-arm64`) with its source URL and build recipe recorded in the manifest. The Linux kernel is GPLv2; the runtime ships the source offer and build instructions.
- The `vminit` initfs is built from the pinned Containerization `vminitd`/`vmexec` sources and shipped as an ext4 image or OCI artifact. Its notice is included.
- A fallback to Apple's Kata kernel download is allowed only as a development convenience; it is not the release artifact.

### Packaging and signing

- The helper is built for arm64 macOS 26, signed with Developer ID Application, hardened runtime, and `com.apple.security.virtualization`.
- The distribution (app/pkg/dmg, decided separately) notarizes the helper and the runtime artifacts. `codesign --verify --deep --strict` and `spctl --assess` must pass on a clean account.
- The runtime directory contains `NOTICE.md` for Containerization and dependencies and a `LICENSES/` directory for the kernel and initfs.
- No administrator installer is required. Runtime files live under the user's data directory; the helper is an ordinary executable launched by EggUI.

### Frontend

M001 adds a small runtime card to the existing Settings → Coding section (the full section is M002): host support, helper/kernel versions, setup state, “Set up runtime”, and “Roll back” when an older version exists. The Workspaces dialog stays in M002.

## 6. Ordered work packages

### A — Runtime spike

Adapt `cctl` into a development-only `eggui-vm` that boots `node:22-bookworm-slim` with a pinned kernel and initfs, mounts a temp workspace, attaches VZ NAT, and runs `sh -lc 'printf ok > /workspace/probe && cat /workspace/probe'` with piped stdio. Then run `npm install` in a fixture and confirm outbound network. Measure boot time, memory, helper size, and image/rootfs size. Confirm no `container` process, no launchd entry, no admin prompt, and no `vmnet` use.

Acceptance: a transcript with the probe, `npm install`, `launchctl list | grep -i container` empty, and measured boot/memory. This work package is a no-go gate for the rest.

### B — Helper CLI and lifecycle

Implement `version`, `probe`, `run`, argument parsing, path guards, stdio relay, signal handling, parent-death detection, bounded stderr, exit codes, and the `--network none` path. The helper must not add bytes to stdout and must not write logs to stdout.

Acceptance: unit tests for argument/path handling; integration tests for clean exit, non-zero child exit, stdin EOF, SIGTERM, SIGINT, parent kill, boot failure, and a child that ignores SIGTERM (bounded kill).

### C — Image, rootfs, writable layer and home

Implement the image store, pinned digest check, read-only base rootfs reuse, per-workspace writable ext4 layer, persistent home ext4 image, and virtiofs workspace mount. Prove that two workspaces share one base image but cannot see each other's writable layer.

Acceptance: two-workspace isolation test; restart with the same home and workspace; base image read-only; disk usage report.

### D — Kernel, initfs and runtime manager

Build/publish the optimized kernel and `vminit` initfs. Implement the Rust manifest, download/verify/install/rollback manager, `current` pointer, version reporting, and license files. Development mode uses local paths; packaged mode uses the manifest.

Acceptance: fresh install from a manifest; digest mismatch refusal; rollback; update refused while a helper runs; no network after a complete offline install.

### E — Packaging and signing (moved)

Release signing, notarization, Gatekeeper assessment, a reproducible kernel and initfs, and the `LICENSES/` directory are owned by [Coding 007](007-coding-runtime-packaging.md). The development helper built in work package B is ad-hoc signed with only the virtualization entitlement and is sufficient for every other acceptance item here.

### F — Rust status/setup API

Add the runtime routes, `coding_enabled`, setup single-flight, status DTO, and the settings runtime card. The API never returns a filesystem path or a secret.

Acceptance: route tests for each state and error; setup idempotency; rollback conflict; browser tests for the card.

### G — Qualification and handoff

Run the full M001 acceptance on a clean data directory and a second run after restart. Confirm M002 can call the manager's `run` with a workspace and receive ACP-ready stdio (a trivial `cat` echo is enough before M003).

Acceptance: closure transcript, screenshots, and a written handoff of the helper contract to M002.

## 7. Crash, cancel, error and concurrency semantics

- A helper crash takes its VM with it. The workspace and home files survive; the next run reopens them. No VM or process survives the helper.
- Parent death is detected through a pipe; the helper stops the VM within a bounded grace period. A killed parent does not leave a VM.
- SIGTERM/SIGINT first closes stdin and sends a graceful stop; after the grace period it force-stops the VM. The helper exits non-zero only when the runtime, not the guest, failed.
- A child that exits non-zero produces the child's code; the helper does not mask it.
- A boot failure writes the bounded boot log and exits `runtime_boot_failed`. A retry is allowed once from the manager; a second failure is surfaced.
- Image pull failure, digest mismatch, mount failure and home-layer failure are distinct stable codes. A partial image download is never selected.
- Two workspaces run in separate helpers and VMs. They share the read-only base image and image store; the manager serializes image pulls and installs.
- The runtime manager refuses an install or rollback while any helper is active. An install is atomic; a crash leaves the previous `current` pointer intact.
- Disk-full and read-only filesystem errors surface with the failing path category, never a host path.
- The helper does not retry a failed guest command automatically; the caller decides.

## 8. Migration and compatibility

No schema change. Runtime files live under the private data directory and are excluded from Local Ops backups by construction (backup archives only the database and referenced attachments). A restored database has no runtime dependency. Older EggUI binaries ignore the runtime directory. The feature is unavailable before macOS 26 on Apple silicon and says so; there is no host-process fallback. The helper is versioned independently of the EggUI database, so a runtime rollback does not touch chats or attachments. The runtime manager never modifies another application's `container` installation.

## 9. Tests

Focused:

- Swift unit: argument parsing, path canonicalization, digest verification, manifest validation, stdio framing, signal state machine.
- Swift integration (gated): boot, NAT, virtiofs, writable layer, home persistence, restart, two-workspace isolation, parent death, force stop, boot log.
- Rust: runtime manager install/verify/rollback, digest mismatch, busy conflict, status DTO, setup idempotency.
- Packaging: entitlements, hardened runtime, notarization, license files.
- Security: no `vmnet` API call and no `com.apple.vm.networking` entitlement in the helper; no launchd plist; no admin; no host path outside the workspace, home and optional seed mount.

Broad:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --all-targets -- --test-threads=1`
- `npm --prefix web run check`
- `npm --prefix web run test`
- `npm --prefix web run build`
- `cd web && EGGUI_E2E_PORT=4273 npx playwright test`
- Swift: `swift test` in `runtime/eggui-vm`; gated integration `EGGUI_VM_IT=1`.

## 10. Documentation

- New `architecture/coding-workspaces.md` runtime section: helper, VM boundary, mounts, image store, NAT, parent-death, update/rollback, known limits.
- `architecture/runtime-and-http.md`: runtime status/setup routes.
- `architecture/local-operations.md`: runtime files, backup exclusion, licenses.
- `architecture/supported-features.md`: macOS 26 Apple silicon only; no Apple `container` dependency.
- Settings copy and the runtime card.
- `runtime/eggui-vm/README.md`: build, sign, test, and artifact manifest.

## 11. Acceptance

1. On a clean macOS 26 Apple silicon account with no Apple `container` installed and no admin rights, EggUI installs/verifies the runtime and reaches `ready`.
2. `eggui-vm probe` reports virtualization support and the entitlement; `run` boots the pinned Node probe image, writes `/workspace/probe`, and the host sees the same file.
3. `npm install` succeeds through VZ NAT; `--network none` fails it with a clear network error.
4. Two workspaces share one base image and cannot see each other's files or home.
5. Restarting the helper with the same workspace and home preserves files and CodeGG-style state; no VM is left after the helper exits.
6. `launchctl list` has no `com.apple.container` or EggUI runtime service; `ps` shows no Apple `container` process.
7. The helper is signed with only `com.apple.security.virtualization`, passes `codesign --verify --deep --strict` and `spctl --assess`, and launches without an admin prompt.
8. A digest mismatch, missing kernel, boot failure, parent kill and child failure each produce a stable error and no orphan VM.
9. Runtime update/rollback is atomic and refused while a helper is active.
10. Local Ops backup contains no runtime files; a restored database opens without the runtime and reports `not_installed`.
11. License notices and kernel source offer are present; no secret or host path appears in a log or API response.
12. Measured boot time, memory, helper size and disk usage are recorded; the spike gate is met.

## 12. Stop conditions

Stop and re-scope if:

- The helper cannot be signed with `com.apple.security.virtualization` or cannot launch after notarization.
- `Containerization` cannot pipe a long-lived process's stdio without a PTY, or cannot keep a process alive as the VM's workload.
- VZ NAT is insufficient for package installs, or a required network path needs `vmnet`.
- Boot time or memory makes a per-workspace VM unusable on the target hardware (define the gate from the spike; do not guess).
- The kernel/initfs cannot be built reproducibly or licensed cleanly.
- A helper crash can leave an orphan VM or guest process.
- The helper requires a launchd/XPC service, admin rights, or a global name.
- The runtime manager cannot install/rollback atomically.
- The helper would need to mount a host path outside the workspace/home pair.

## 13. Closure evidence and handoff

The closure record must include: helper commit; Swift and Rust test results; spike measurements; clean-account install transcript; `codesign`/`spctl` output; `launchctl list` and `ps` evidence; two-workspace isolation and restart transcripts; digest-mismatch and parent-kill transcripts; backup exclusion; license files; screenshots of the runtime card; and the exact commands. M002 starts only after this record recommends `closed` and the helper CLI contract is frozen.
