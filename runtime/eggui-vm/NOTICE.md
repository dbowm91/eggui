# Notices for the EggUI VM runtime

This package (`runtime/eggui-vm`) is part of EggUI, licensed under the MIT
License (see the repository `LICENSE`). It links or ships the third-party works
below. No third-party file is relicensed.

## Apple Containerization

- Source: https://github.com/apple/containerization
- Pinned revision: `7723232d1832e059f2a092bc3377f844ec7b3803`
- License: Apache License 2.0
- Use: OCI image pull/unpack, ext4 images, virtiofs mounts, VM creation,
  guest agent, process execution, VZ NAT interface.

A copy of the Apache-2.0 license is available at
https://www.apache.org/licenses/LICENSE-2.0 and in the Containerization
repository (`LICENSE`).

## swift-system

- Source: https://github.com/apple/swift-system
- Version: 1.8.1
- License: Apache License 2.0 with Runtime Library Exception
- Use: `FilePath` in `EXT4.Formatter`'s public API.

## Swift Testing (test target only)

- Source: https://github.com/swiftlang/swift-testing
- Version: 6.3.2
- License: Apache License 2.0 with Runtime Library Exception
- Use: unit tests. Not linked into the shipped helper.

The `_TestingInterop` C shim in `Sources/TestingInteropShim` is original code
under EggUI's MIT license. It implements the two no-op fallback-handler entry
points that Swift Testing autolinks on toolchains that do not ship
`lib_TestingInterop` (Command Line Tools). It is test-target-only.

## swift-syntax (test target only, transitive)

- Source: https://github.com/swiftlang/swift-syntax
- Version: 603.0.2
- License: Apache License 2.0 with Runtime Library Exception
- Use: Swift Testing macros.

## Linux kernel

- Development artifact: Kata Containers 4.3.1 arm64 static tarball
  `https://github.com/kata-containers/kata-containers/releases/download/4.3.1/kata-static-4.3.1-arm64.tar.zst`
  (sha256 `2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6`),
  member `opt/kata/share/kata-containers/vmlinux-6.18.56-208`
  (sha256 `dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66`,
  18,883,072 bytes).
- License: GNU General Public License, version 2 only (GPL-2.0-only), plus the
  Linux kernel's own licensing terms for included components.
- Use: development VM kernel only. Release builds use a kernel built from
  Containerization's optimized configuration at the pinned commit and carry the
  corresponding source offer.

GPL-2.0 source offer: see [LICENSES/kernel-source-offer.md](LICENSES/kernel-source-offer.md).
That file is the shipped written offer. It names the exact Kata 4.3.1 archive
(sha256 `2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6`),
the `opt/kata/share/kata-containers/vmlinux-6.18.56-208` member
(sha256 `dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66`,
18,883,072 bytes), where to obtain the corresponding Kata and upstream Linux
source, and the pinned source archive and configuration used by the release
kernel build. The kernel is a separate program loaded by
Virtualization.framework; it is not linked into `eggui-vm`.

Per-artifact licence texts and the CodeGG notice for the separately built
coding image are in [LICENSES/](LICENSES/).

## vminit initfs

- Reference: `ghcr.io/apple/containerization/vminit:0.54.0`
- Digest: `sha256:ab76bf71fbedcbf67a54dc5f37b0acefd68b1ba090d93f752f8e27c9961a685c`
- Source: https://github.com/apple/containerization (`vminitd`, `vmexec`)
- License: Apache License 2.0
- Use: guest init and process execution.

## zstd (build host tool)

`scripts/build-kernel.sh` uses the host `zstd` command to extract the pinned
kernel tarball. zstd is not shipped with the runtime. Source:
https://github.com/facebook/zstd (BSD-3-Clause OR GPL-2.0).

## No Apple `container` payload

This runtime does not bundle, invoke, or install Apple's `container` CLI,
`container-apiserver`, its plugins, its launch agent, or its signed payload.
