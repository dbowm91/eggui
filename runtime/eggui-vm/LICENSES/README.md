# Licences shipped with the EggUI VM runtime

This directory is the per-artifact notice set for `runtime/eggui-vm`. It ships
with the helper and with the runtime artifacts the helper installs. The
repository's own code is MIT (see the repository `LICENSE`); no third-party
work is relicensed here.

| Artifact | Pin | Licence | Notice |
| --- | --- | --- | --- |
| Kata Containers 4.3.1 arm64 development kernel | tarball sha256 `2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6`, member `vmlinux-6.18.56-208` sha256 `dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66` | GPL-2.0-only | [kernel-source-offer.md](kernel-source-offer.md) |
| Release kernel built from source | Linux 6.18.5 archive sha256 `189d1f409cef8d0d234210e04595172df392f8cb297e14b447ed95720e2fd940` + Containerization `config-arm64` sha256 `dedb03de6d686534efbca3a90bac304721e818bd96bc421b4d2213724a4e260b` | GPL-2.0-only | [kernel-source-offer.md](kernel-source-offer.md), [GPL-2.0-only.txt](GPL-2.0-only.txt) |
| Apple Containerization | commit `7723232d1832e059f2a092bc3377f844ec7b3803` | Apache-2.0 | [Apache-2.0.txt](Apache-2.0.txt), [vminit.md](vminit.md) |
| `vminit:0.54.0` initfs | `ghcr.io/apple/containerization/vminit:0.54.0`, digest `sha256:ab76bf71fbedcbf67a54dc5f37b0acefd68b1ba090d93f752f8e27c9961a685c` | Apache-2.0 | [vminit.md](vminit.md) |
| CodeGG (separate coding image) | commit `089f9479cd4edf446a8529322d5465e13ced0ffe` | MIT | [codegg.md](codegg.md), [CodeGG-MIT.txt](CodeGG-MIT.txt) |
| swift-system | 1.8.1 | Apache-2.0 with Runtime Library Exception | `../NOTICE.md` |
| Swift Testing, swift-syntax | 6.3.2, 603.0.2 (test only) | Apache-2.0 with Runtime Library Exception | `../NOTICE.md` |
| zstd (build host tool) | host package | BSD-3-Clause OR GPL-2.0 | `../NOTICE.md` |

## Source URLs

- Kata Containers 4.3.1:
  <https://github.com/kata-containers/kata-containers/releases/tag/4.3.1>
- Linux kernel archives:
  <https://cdn.kernel.org/pub/linux/kernel/v6.x/>
- Apple Containerization:
  <https://github.com/apple/containerization>
- `vminit` image:
  <https://github.com/apple/containerization/pkgs/container/containerization%2Fvminit>
- CodeGG:
  <https://github.com/dbowm91/codegg>

## What is not in this directory

- The repository's own MIT licence is the top-level `LICENSE`.
- The Rust server and web assets are separate distributions and keep their own
  notices.
- CodeGG's Debian, Node.js and apt-package notices belong to the coding image
  built by `runtime/eggui-coding-image`; those packages retain their own
  licences under `/usr/share/doc` in that image. [codegg.md](codegg.md) records
  only CodeGG's own MIT notice, because the coding image is built separately
  from this runtime.
- Apple's `container` CLI, its launch agent and its payload are not shipped,
  invoked or installed by this runtime.

## GPL source offer

The kernel is a separate program loaded by Virtualization.framework; it is not
linked into `eggui-vm`. The written offer, the exact Kata archive and member,
and the location of the corresponding source are in
[kernel-source-offer.md](kernel-source-offer.md). The offer covers both the
development Kata binary and the release kernel built by
`scripts/build-kernel.sh --from-source`.
