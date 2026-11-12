# Linux kernel source offer

EggUI's VM runtime ships Linux kernel binaries under the GNU General Public
License, version 2 only (GPL-2.0-only). This file is the written offer for the
complete corresponding source and identifies the exact binaries and sources.
The kernel is a separate program loaded by Virtualization.framework; it is not
linked into `eggui-vm`.

## Development kernel: Kata Containers 4.3.1

The development kernel is the arm64 `vmlinux` member of Kata Containers'
official 4.3.1 static tarball:

- Archive:
  <https://github.com/kata-containers/kata-containers/releases/download/4.3.1/kata-static-4.3.1-arm64.tar.zst>
- Archive sha256:
  `2c5bf7cde334ad5307d482f45cceda496f91c9b6b96f5278c47f4f4eac1bbae6`
- Member: `opt/kata/share/kata-containers/vmlinux-6.18.56-208`
- Member sha256:
  `dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66`
- Member size: 18,883,072 bytes
- Installed by `scripts/build-kernel.sh` at `artifacts/kernel/kernel`.

### Corresponding source

The complete corresponding source is available from these public locations:

1. Kata Containers 4.3.1 source tree, including its kernel build metadata
   (`tools/packaging/kernel/build-kernel.sh`, `configs/`, `patches/` and
   `kata_config_version`):
   <https://github.com/kata-containers/kata-containers/tree/4.3.1>
2. The upstream Linux source identified by the member name, Linux 6.18.56:
   <https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.18.56.tar.xz>
   (sha256 `4633bbda2ab95eaf2a7af4041236451d6759c72e6946265531af4b3aacefbf89`).
3. Any Kata kernel patches applied to that upstream tree are the files under
   `tools/packaging/kernel/patches` at the 4.3.1 tag. Apply them and the
   configuration from that tag with Kata's `build-kernel.sh` to reproduce the
   binary. The kernel configuration used for the binary is the relevant arm64
   configuration under `tools/packaging/kernel/configs` at that tag.

If a Kata point release rebuilds the same member name with different contents,
the archive and member digests above identify the exact binary shipped here;
use the Kata tag that produced that archive, not a later rebuild.

## Release kernel: built from pinned source

The release kernel is built by `scripts/build-kernel.sh --from-source` from:

- Source archive:
  <https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.18.5.tar.xz>
- Archive sha256:
  `189d1f409cef8d0d234210e04595172df392f8cb297e14b447ed95720e2fd940`
- Configuration:
  <https://raw.githubusercontent.com/apple/containerization/7723232d1832e059f2a092bc3377f844ec7b3803/kernel/config-arm64>
- Configuration sha256:
  `dedb03de6d686534efbca3a90bac304721e818bd96bc421b4d2213724a4e260b`
- Containerization commit:
  `7723232d1832e059f2a092bc3377f844ec7b3803`
  (Apple Containerization, Apache-2.0; see [vminit.md](vminit.md))

The complete corresponding source for that binary is exactly the archive and
configuration above, plus the build recipe in
`runtime/eggui-vm/scripts/build-kernel.sh`. The script records the produced
`vmlinux`/arm64 `Image` digest and build provenance next to the artifact. The
build is deterministic for a fixed toolchain and `SOURCE_DATE_EPOCH`; the
script records the compiler and make versions it used.

## Written offer

For at least three years from the date a GPL-2.0-only kernel binary is
distributed by EggUI, the distributor will provide the complete corresponding
source identified above on request, at no more than the cost of physical media
and shipping. The public source locations above are the corresponding source
for the binary; this written offer additionally covers a request for a copy on
physical media. This file is shipped with the runtime so the offer travels with
the binary.

## Rebuilding the development binary

1. Download the archive at the URL above and verify its sha256.
2. Extract the exact member listed above and verify its sha256 and size.
3. To rebuild rather than fetch, use the Kata 4.3.1 source tree and its
   `tools/packaging/kernel/build-kernel.sh` with the arm64 configuration and
   patches from that tag. Record the compiler and configuration you used; the
   produced digest is expected to match the pinned member only when the
   toolchain and configuration match Kata's release build.

The `--from-source` path in this repository is the release build; it uses the
pinned upstream Linux archive rather than Kata's tarball. Its manifest pin is
updated deliberately by the runtime owner, never by the build script.
