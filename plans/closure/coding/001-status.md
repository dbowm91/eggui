# Coding M001 Closure — Own VM runtime helper (`eggui-vm`)

Status: **conditionally closed** (2026-11-12) — functionality verified end to end on this host; the release artifacts are partially delivered by [Coding 007](../../implementation/coding/007-coding-runtime-packaging.md), and the two items that need a Developer ID identity and a Linux build host remain open by design.

Plan: [Coding M001](../../implementation/coding/001-own-vm-runtime-helper.md)

ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785`, schema 22 (M002 advances it to 23 in the same working tree). No commit was made; the working tree is uncommitted and is the deliverable.

## Summary

EggUI now owns its coding runtime. `runtime/eggui-vm` is a Swift package on Apple's `Containerization` (pinned `7723232d1832e059f2a092bc3377f844ec7b3803`) that boots one Linux VM per workspace, mounts the workspace over virtiofs, keeps a persistent ext4 home, uses outbound VZ NAT, and relays guest stdio byte-for-byte. The server side is `crates/eggui-server/src/coding/` — a versioned runtime manager, four metadata routes, a `coding_enabled` setting and a Settings → Coding card.

There is no Apple `container` dependency: no CLI, no `container-apiserver`, no launchd label, no XPC service, no daemon and no administrator install.

The M001 WP A no-go gate passed before implementation: `swift build` against Containerization succeeds with command-line tools only (first build 228 s), and a real VM booted with kernel `6.18.56` and `vminit:0.54.0`.

## Requirements and evidence

| Requirement (plan §2, §4, §5, §11) | Evidence |
|---|---|
| Own helper on Containerization, no Apple `container` | `runtime/eggui-vm/Package.swift` pins the commit; `grep` shows no `container` CLI/service invocation; `ps` shows no `container-apiserver` during any run |
| `version`/`probe`/`run` CLI as specified | `eggui-vm version --json` → `{build_target, containerization_commit, helper_version: "0.1.0", host_arch, manifest_format_version}`; `probe --json` returns the agreed keys with `ok`, `entitlement_present: true`, `virtualization_supported: true` |
| Exactly one `eggui-vm: ready` line on stderr; stdout carries only guest bytes | Real run: `od -c` of stdout was exactly `o k`; stderr had one ready line |
| Workspace virtiofs mount, persistent ext4 home, read-only seed | Host saw `/workspace/probe`; restart with the same home preserved `/home/agent/state`; a guest write to `/run/eggui-seed/new` failed while reads succeeded |
| Outbound VZ NAT; `--network none` | `wget https://example.com` exit 0 in 0.80 s with `nat`; exit 1 in 5.60 s with `none`; no `vmnet` API and only `com.apple.security.virtualization` |
| Signing with only the virtualization entitlement | `codesign -d --entitlements :-` → `{'com.apple.security.virtualization': True}`; `codesign --verify --strict` exit 0 |
| Stable exit codes | usage/path/digest/pull/unpack/home/mount/boot/failed/manifest/unsupported/entitlement as `64`–`75`; forced stops `124`/`130`/`143`; guest codes pass through |
| Digest mismatch refuses to boot | Exit `66`, `runtime_digest_mismatch`, empty stdout |
| No VM outlives the helper | `ps` shows no `eggui-vm` after every run; parent-death pipe EOF → 143; SIGTERM/SIGINT and stdin EOF bounded |
| Versioned atomic install/rollback, digest verification, refused while busy | `runtime_manager` copies helper+kernel, verifies the pinned kernel sha256, writes the manifest, renames into `versions/0.1.0` and moves `current`; tests cover digest refusal, rollback and rollback-refused-while-running |
| Runtime routes and settings | `GET /api/v1/coding/runtime`, `POST .../setup`, `POST .../rollback`, `GET .../versions`; `coding_enabled` default true; `GET /api/v1/settings` carries `coding.{enabled,runtime}` |
| No host path in any response | Manager test serialises `RuntimeStatus` and asserts neither the runtime root nor the artifact directory appears |
| Server reaches `ready` with the real helper | `POST /setup` → `updating` → `ready`; `helper_version 0.1.0`, `kernel_version 6.18.56`, `initfs_version 0.54.0`, `image_store_ok true`, `current 0.1.0`, runtime bytes ≈ 70 MB |
| Boot cost is usable | Cold 5.14 s, warm 1.98 s, helper 52,080,752 bytes |

Commands actually run:

```sh
cd runtime/eggui-vm && swift build -c release && ./scripts/build.sh
swift test                      # 64 tests, 8 suites
EGGUI_VM_IT=1 swift test        # real VM suite passed
codesign -d --entitlements :- .build/release/eggui-vm
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1   # 26 passed
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings
```

Note: this host has Command Line Tools only, with no XCTest or Swift Testing module, so the test target uses the pinned `swift-testing` package plus a small `_TestingInterop` C shim. That is a test-only workaround, recorded here deliberately.

## Open items (why this is `closing`, not `closed`)

Items 1–3 are owned by [Coding 007](../../implementation/coding/007-coding-runtime-packaging.md), which exists so the release half has its own plan, scope and closure gate instead of living here as a caveat.

1. **Release signing and notarization.** The helper is ad-hoc signed, which is the documented development path and is what Apple does for `cctl`. Coding 007 delivered `runtime/eggui-vm/scripts/release.sh` with Developer ID signing, hardened runtime, entitlement verification, bounded notarization polling and a `--check` preflight that reports honestly on this host: the Developer ID identity and the notary keychain profile are absent, so nothing was signed or notarized. `stapler` cannot staple a bare Mach-O executable, so a distribution vehicle is still a decision. **Open, blocked on the credential.**
2. **Reproducible kernel and initfs artifacts.** The runtime still uses the plan's documented development fallback: the Kata `4.3.1` arm64 kernel (sha256 pinned and verified) and Apple's published `vminit:0.54.0` OCI image (digest pinned). Coding 007 added `build-kernel.sh --from-source` and `build-initfs.sh` with pinned source archives, configurations and digests, plus `--plan` output; both refuse on macOS and **were not run**, because the build needs a Linux arm64 host or a Linux VM with the Swift Static Linux SDK. **Open, blocked on a build host.**
3. **`LICENSES/` directory.** Delivered by Coding 007: `runtime/eggui-vm/LICENSES/` carries the canonical GPL-2.0-only and Apache-2.0 texts, CodeGG's MIT notice, a written kernel source offer naming the exact archive and member, and the vminit notice, with source URLs. `NOTICE.md` now points at it.
4. **`setup` does not verify the initfs.** `probe` reports presence only, and the initfs image is pulled by the helper on the first `run`. `ready` therefore covers host support, entitlement, kernel and image store, not a pulled initfs.
5. **Named non-root home permissions.** A late change making a fresh home writable for a named non-root user compiled and signed but was not re-run, because the host entered a system-wide dyld/`syspolicyd` stall with swap exhausted. The default `root` and numeric-uid paths are unaffected and were validated.
6. **Boot log cap.** The per-workspace boot log is overwritten each run but not explicitly size-capped.

## Risks

- Containerization is pre-1.0; the pin must be upgraded deliberately.
- VZ NAT is outbound only, so there is no dev-server preview and no inbound publishing.
- The Rust manager trusts the helper's signature only as far as it reports it; the manifest records `helper_signed` but does not gate on it.

## Recommendation

`conditionally closed`: the runtime, manager, routes, settings and card are implemented and verified against real VMs, and the WP A gate passed. Items 1 and 2 are owned by Coding 007 and cannot be produced on this host — one needs a Developer ID identity, the other a Linux build host — so M001 keeps this recommendation rather than claiming a release it does not have. Everything the coding line consumes from M001 (the helper CLI, the manifest, the digest checks, the artifact pins) is implemented and exercised.

Update (2026-11-12): the helper was further hardened while fixing the M002 probe defect — journaled writable and home images, a clean-stop marker that forces recreation after an unclean stop, and the `--env` guest environment from Coding 005. Those changes are recorded in [Coding 002](../../closure/coding/002-status.md) and 005 and do not alter the helper CLI contract.
