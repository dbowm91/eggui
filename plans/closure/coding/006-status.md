# Coding 006 Closure — Coding image

Status: **closed** (2026-11-12) — a pinned Linux arm64 image containing CodeGG was built, imported and verified inside a booted VM. The no-go gate passed.

Plan: [Coding 006](../../implementation/coding/006-coding-image.md)

ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted Coding M001/M002 line. No commit was made.

## Summary

CodeGG at commit `1d2d9dce2` was compiled for `aarch64-unknown-linux-gnu` inside a real VM booted by the EggUI helper, without Docker, BuildKit, Apple `container` or a Linux host. Both binaries (`codegg`, `codegg-sandbox-helper`) were installed into a Debian 12 rootfs with Node 22, Python 3, Git, gcc/make, ripgrep and zip/unzip, a non-root `agent` user at uid/gid 1000, and an empty `/workspace`; the rootfs was exported, imported as a single-layer OCI image, and booted to run the full verification including an ACP `initialize` handshake over plain pipes with no PTY and no provider.

The image reference and digest are pinned in `crates/eggui-server/src/coding/mod.rs` and reported in the settings payload as `coding.coding_image`.

## The no-go gate

The first attempt used the repository's release profile (`lto = "thin"`, `codegen-units = 1`) in a 6 vCPU / 6 GiB VM. Dependencies finished in about seven minutes; the final `codegg` crate ran for over 75 minutes in an earlier session and, on this host, a bounded-profile attempt at 6 GiB spent 50 minutes with no new output, 5.74 GB of 6 GB used, ~70 MB available and 2.1 of 6 cores busy. It was stopped.

The successful build kept the same source and flags but changed the **compile profile and the memory**:

```text
cargo build --release --locked --bin codegg --bin codegg-sandbox-helper \
  --config profile.release.lto=false \
  --config profile.release.codegen-units=16
```

in 6 vCPU / 12288 MiB. Dependencies took about four minutes, the final crate compiled with memory headroom (peak guest RSS 10.0 GiB) and the whole builder stage finished in **1115 s** (cargo 1086 s). The 6 GiB run could never have finished: its measured peak exceeds its ceiling. No CodeGG source was patched; the profile override is the only difference.

## Pinned inputs and outputs

| Item | Value |
|---|---|
| CodeGG commit | `1d2d9dce2a52cbe0a89f6094075d0f6e4685f199` |
| Toolchain | rustc / cargo `1.89.0`, host `aarch64-unknown-linux-gnu` |
| Builder image | `docker.io/library/debian:bookworm-slim` |
| Base image | `docker.io/library/node:22-bookworm-slim` |
| Kernel | Kata `4.3.1` arm64, `vmlinux-6.18.56-208`, sha256 `dece3888…` |
| Initfs | `ghcr.io/apple/containerization/vminit:0.54.0`, digest `sha256:ab76bf71…` |
| Image reference | `localhost/codegg-coding:0.1.0` |
| Image digest | `sha256:505de69b976e4c9dcb712e39fcc91af8a6e215373c4579d40e6a874b39e08970` |
| Image total | 262,390,449 bytes (single layer, gzip 262,384,117 bytes) |
| Rootfs | 15,056 entries, 774,256,640 bytes uncompressed |
| Builder stage | 1115 s wall, peak guest RSS 10,496,984 KiB |
| Rootfs stage | 48 s |
| Verify stage | 1–2 s warm; includes unpack and boot on the cold path |

## Requirements and evidence

| Requirement (plan §4, §5, §11) | Evidence |
|---|---|
| Both Linux arm64 binaries built within a recorded budget | `codegg` 142,843,536 bytes, `codegg-sandbox-helper` 856,696 bytes, and the `eggui-gateway-shim` relay; builder 1115 s at 12 GiB; `codegg --version` → `codegg 0.1.0` inside the image |
| Rootfs contains CodeGG, Node 22, Python 3, Git, build-essential, ripgrep, zip/unzip, `agent` uid 1000, empty `/workspace` | `verify.log`: 51 PASS / 0 FAIL — `node v22.23.5`, `npm 10.9.9`, `python 3.11.2`, `git 2.39.5`, `gcc 12.2.0`, `make 4.3`, `ripgrep 13.0.0`, `id agent` → 1000/1000, `/workspace` empty |
| No credential, `.codegg` state, cargo cache or host path | PASS for `.ssh`, `.cargo`, `.rustup`, `.codegg`, `.npm`, `.cache`, `.netrc`, `.git-credentials`, `.aws`, `.docker/config.json`, `gh/hosts.yml`, `/root/cargo-target`; no credential-shaped content; no host build path |
| Image imports into the local store and the helper boots it | Import via `Containerization.InitImage.create`; the verify VM boots from the pinned digest and runs the image's own binaries |
| ACP `initialize` succeeds with no PTY and no provider | `{"protocolVersion":1,"agentInfo":{"name":"codegg","title":"CodeGG","version":"0.1.0"}}`, `authMethods: []`, over plain pipes |
| Reference and digest are pinned constants and reported in runtime status | `CODING_IMAGE` in `coding/mod.rs`; `settings.coding.coding_image` = `{reference, digest, size_bytes, pinned}` |
| Two builds compared | The same rootfs tar was imported twice and produced the **same index digest** both times. A second full CodeGG compile was not run; the digest of a rebuild is not claimed |
| `diffIDs` caveat recorded | Upstream `InitImage.create` writes the **compressed** layer digest into `diffIDs`; recorded in the harness README and `architecture/coding-workspaces.md`. The image is correct for Containerization's unpacker and must not be published as a general registry artifact |
| Licence travels with the artifact | CodeGG is MIT; the harness README and `runtime/eggui-vm/LICENSES/codegg.md` record it; Debian/Node notices remain in the image |

## Repository harness

New `runtime/eggui-coding-image/`:

- `README.md` — inputs, outputs, measured times, the profile finding, the reproducibility contract and the `diffIDs` caveat.
- `build.sh` — one lock, one VM at a time, stages `builder → rootfs → import → verify`, disk guards, never imports a partial tar.
- `guest/build-codegg.sh` — rustup 1.89.0, apt deps, the bounded cargo invocation, staged install.
- `guest/prepare-rootfs.sh` — packages, `agent` user, directories, cache scrub, numeric-owner tar.
- `guest/verify-image.sh` — 51 checks including the ACP handshake.
- `import/` — a small SwiftPM executable that calls `InitImage.create` for `linux/arm64`.

The store used for the build is `/tmp/eggui-coding-006/store` on the verifying host; the repository contains the recipe, not the artifact.

## Known limits

- The image is single-layer and locally built. Its `diffIDs` are the compressed digests, so it is not portable to another runtime without re-import.
- A full rebuild of the CodeGG crate was not repeated; only the import step was proven deterministic.
- The `codegg-eggsearch` binary is deliberately absent: ACP does not need it.
- The image carries no model, provider, proxy or credential.

## Recommendation

`closed`. The coding image exists, is pinned, boots through the M001 helper, and passed the in-VM verification including the ACP handshake. Coding M003 can name it by constant, and does.
