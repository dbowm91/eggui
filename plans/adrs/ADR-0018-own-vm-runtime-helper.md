# ADR-0018 — Own VM runtime helper on Containerization

Status: accepted, 2026-11-11. Supersedes the runtime mechanism in [ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md); ADR-0017's product scope and ownership decisions remain in force.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md).

## Context

[ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md) chose Apple's `container` tool as the per-workspace VM backend: EggUI would detect or install it, allocate a workspace, and run CodeGG inside it over ACP. The owner has since asked how EggUI can manage its own runtime instead of depending on a separately installed `container`, with macOS as the current target.

Source inspection changed the trade-off:

- Apple's `container` is a daemon architecture. `container-apiserver` is a launchd service with the hardcoded XPC identifier `com.apple.container.apiserver` (`apple/container` `Sources/APIServer/APIServer+Start.swift:92`), and `container system start` registers a launch agent with the same label (`Sources/ContainerCommands/System/SystemStart.swift:116`). The repository contains 82 `com.apple.container` occurrences across client, server, runtime, network, image and health paths. A bundled copy cannot coexist with a user-installed `container` without forking the service prefix.
- Its user-scoped roots are real: `CONTAINER_APP_ROOT` and `CONTAINER_INSTALL_ROOT` override the data and install roots, and `ServiceManager.getDomainString()` bootstraps `gui/<uid>` or `user/<uid>`. So a no-admin install is plausible. The global service name and daemon remain.
- The signed 1.7.1 package is 162 MB compressed and expands to 464 MB; the subset needed for a CLI-only runtime is roughly 184 MB uncompressed. The signed payload is Developer ID signed by Apple with hardened runtime and only `com.apple.security.virtualization` on the runtime and network helpers. The kernel and `vminit` init image are downloaded separately.
- Apple's `Containerization` package at commit `7723232d1832e059f2a092bc3377f844ec7b3803` is Apache-2.0 and exposes the primitives EggUI actually needs: one VM per container, OCI image pull and rootfs unpacking, read-only base rootfs plus a writable ext4 layer, virtiofs mounts, process execution with `ReaderStream`/`Writer` stdio, statistics, and a `NATInterface` backed by `VZNATNetworkDeviceAttachment`.
- VZ NAT is outbound-only and uses Virtualization.framework rather than `vmnet`. It therefore avoids the restricted `com.apple.vm.networking` entitlement; the helper needs only `com.apple.security.virtualization`.
- The package's `cctl` is an Apache-2.0 reference CLI that already performs image pull, rootfs creation, kernel boot, host mounts, process start and wait. A production helper can adapt that flow to pipes and VZ NAT instead of reimplementing it.
- EggUI has no `.app` bundle or signing pipeline today, so owning a helper also forces a distribution decision. That decision does not change the runtime architecture.

The owner's product decisions remain unchanged: fully local, per-workspace VM isolation, network allowed by default with proxy/offline settings, chat model reused by default with a CodeGG override, delegation through one tool, persistent workspaces, scheduled tasks allowed, and artifacts in the Library and chat.

## Decision

1. **EggUI owns the runtime process.** It ships `eggui-vm`, a small Swift helper linked against `Containerization` at a pinned commit. The helper is the only component that creates VMs. EggUI does not invoke, bundle, fork, or install Apple's `container` CLI, `container-apiserver`, its plugins, or its launchd service.

2. **One helper process owns one VM and one workspace.** EggUI spawns a helper per active workspace and closes it when the workspace goes idle or is deleted. There is no background daemon, no launch agent, no Mach service, no global name, and no administrator install.

3. **CodeGG runs as the VM's process, not through a container daemon.** The helper starts `codegg acp` with working directory `/workspace` and relays stdin/stdout. M003's ACP client speaks JSON-RPC to that stdio. No `container exec`, `pkill`, or XPC hop is involved.

4. **A minimal host mount set.** The workspace root is mounted at `/workspace` over virtiofs. A persistent ext4 home block is mounted at the agent home for CodeGG daemon and session state. An optional read-only seed directory is mounted at `/run/eggui-seed` for a provider config file. No other host path is exposed. The base image rootfs is read-only and shared per image digest; each workspace gets its own writable ext4 layer and home.

5. **Outbound VZ NAT is the network model.** The helper uses `VZNATNetworkDeviceAttachment`; it does not call the `vmnet` API and does not request `com.apple.vm.networking`. Network is allowed by default and can be disabled or proxied. Inbound port publishing is not part of M001–M004; a future dev-server preview uses a vsock relay inside the helper, not `vmnet`.

6. **The runtime is versioned and atomic.** A manifest pins the helper, kernel and `vminit` initfs by sha256 and source URL. Install/update/rollback is a versioned directory plus an atomic `current` pointer. Updates are refused while any helper is active. The previous version remains for rollback.

7. **The kernel and initfs are owned artifacts.** The kernel is built from Containerization's optimized configuration at the pinned commit and shipped with a GPLv2 source offer. The `vminit` initfs is built from the pinned sources and shipped with its notice. Apple's Kata kernel download is a development convenience, not the release artifact.

8. **The helper is signed, hardened and notarized.** It carries only `com.apple.security.virtualization` in addition to the hardened runtime. The distribution signs and notarizes the helper and runtime artifacts. A clean-account `codesign --verify --deep --strict` and `spctl --assess` are acceptance gates.

9. **The coding line is renumbered around the runtime.** Coding M001 is the runtime helper and manager. M002 is the workspace store and manager (schema 23). M003 is CodeGG ACP delegation (schema 24). M004 is artifacts and Library capture (schema 25). M001 has no schema change.

10. **No fork and no host fallback.** A private-prefixed fork of Apple `container` is rejected. If the helper approach fails its spike, the project stops and re-plans; it does not silently fall back to running generated code on the host or to an unmanaged system daemon.

## Consequences

- EggUI gains a Swift component and a macOS 26/Xcode 26 build step. The helper is a separate executable, launched and supervised by the Rust server; it does not link into the Rust process.
- The runtime payload is smaller and more focused than Apple's 162 MB package: helper, optimized kernel, `vminit` initfs, and notices. The coding image is pulled or loaded separately.
- There is no global service to collide with, no launchd state, and no admin prompt. A helper crash takes its VM with it; workspace files persist.
- The kernel and initfs become release artifacts with their own CI, licensing and versioning. This is new operational work that ADR-0017 did not have.
- `Containerization` is pre-1.0. The helper pins a commit and treats the API as unstable; upgrades are explicit and tested.
- Distribution must become signable: an app bundle, package, or notarized archive. A bare developer tarball remains possible for source builds but is not the product path.
- M001's acceptance is a runtime probe, not a coding task. M002–M004 keep their product behavior, models, artifacts and schema plans, but their runtime calls target the helper instead of `container`.
- Residual risks remain: provider keys live inside the VM; generated code can exfiltrate them; the VM shares the hypervisor attack surface; VZ NAT is outbound-only; prompt injection can steer the coding agent within its VM.

## Affected subsystems

Coding (new runtime helper and manager), Local Operations (runtime files, backup exclusion, licenses), Settings (runtime status/setup), Persistence (no schema in M001; M002–M004 unchanged), Chat UX and Library (M003–M004 consumers).

## Alternatives considered

- **Bundle Apple's signed `container` payload (L1).** Rejected as the primary design: the hardcoded launchd/XPC names collide with an installed runtime, the payload is large, and the daemon lives outside EggUI's process tree. It remains a possible short-term development fallback only if the helper spike is blocked.
- **Fork Apple `container` with a private service prefix (L2).** Rejected: 82 label references and a pre-1.0 codebase create a maintenance burden larger than the thin helper. Upstreaming a prefix option is not a dependency.
- **Direct Virtualization.framework (L4).** Rejected: reimplements OCI unpacking, the guest agent, virtiofs, vsock, process execution and networking that `Containerization` already provides.
- **Lima plus QEMU.** Rejected as primary: larger, slower, GPL QEMU packaging, and a shared-VM model by default. A future fallback for macOS 15 or Intel only.
- **Tart.** Rejected: FSL-1.1-ALv2 is not open source and restricts competing use.
- **Docker Desktop or OrbStack.** Rejected: proprietary, user-installed, and not ownable.
- **A long-lived `eggui-vm` daemon.** Deferred: one helper per workspace is simpler, has no global name, and dies with its VM. A pool is a later performance decision.

## Compatibility

No database schema change in M001; the runtime status/setup/rollback routes are additive HTTP surface. Runtime files live under the private data directory and are excluded from Local Ops backups by construction. Older binaries ignore them; a restored database opens without the runtime. The feature is unavailable before macOS 26 on Apple silicon and says so. ADR-0017's product scope, security posture, workspace retention, Library capture and scheduled-task behavior are unchanged; only the VM mechanism and ACP transport are superseded. The existing Coding plans are renumbered M001–M004; no implementation has shipped, so there is no historical closure record to rewrite.

## Residual risks

- `Containerization` API changes before 1.0. The helper pins a commit and upgrades deliberately.
- A kernel or initfs build failure blocks the runtime; the manager reports it instead of falling back to a host process.
- Code signing/notarization of a nested helper is a release gate, not an assumption.
- VZ NAT has no inbound path. A future preview relay must be designed and tested; it does not justify `vmnet` now.
- Provider credentials remain readable inside the VM, and network egress is allowed by default. A host-side provider proxy remains future work.
