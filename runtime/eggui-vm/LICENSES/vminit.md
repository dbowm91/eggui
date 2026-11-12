# vminit initfs

The runtime's guest init and process-execution payload is Apple Containerization's
`vminit` initfs.

- OCI reference: `ghcr.io/apple/containerization/vminit:0.54.0`
- OCI manifest digest:
  `sha256:ab76bf71fbedcbf67a54dc5f37b0acefd68b1ba090d93f752f8e27c9961a685c`
- Source: <https://github.com/apple/containerization>
- Pinned commit: `7723232d1832e059f2a092bc3377f844ec7b3803`
- Licence: Apache License 2.0 (see [Apache-2.0.txt](Apache-2.0.txt))
- Use: guest init (`vminitd`) and process execution (`vmexec`); the initfs is a
  separate program loaded by the VM, not linked into `eggui-vm`.

## Components and build recipe

The guest components `vminitd` and `vmexec` are Swift binaries built against
the Swift Static Linux SDK (musl). They are **not** Go programs and no Go
toolchain is involved. The binaries statically link the Swift runtime, which is
distributed under Apache-2.0 with the Swift Runtime Library Exception; the
Containerization repository's `LICENSE` covers the project code. The rootfs
layout and ext4 packing come from Containerization's own
`scripts/build-initfs.sh` at the pinned commit.

`runtime/eggui-vm/scripts/build-initfs.sh` is the recorded local recipe:

1. Check out Containerization at
   `7723232d1832e059f2a092bc3377f844ec7b3803` (or use `--source-dir` with a
   checkout at exactly that commit).
2. Install the pinned Swift 6.3 Static Linux SDK for
   `aarch64-swift-linux-musl`:
   - <https://download.swift.org/swift-6.3-release/static-sdk/swift-6.3-RELEASE/swift-6.3-RELEASE_static-linux-0.1.0.artifactbundle.tar.gz>
   - sha256 `d2078b69bdeb5c31202c10e9d8a11d6f66f82938b51a4b75f032ccb35c4c286c`
3. Run `make -C vminitd LIBC=musl MUSL_ARCH=aarch64 BUILD_CONFIGURATION=release`
   with `GIT_COMMIT` and `BUILD_TIME` fixed for reproducibility.
4. Pack `vminitd`, `vmexec` and the documented rootfs layout into
   `initfs.ext4` (default 512 MiB) and `init.rootfs.tar.gz`.
5. Record the `vminitd`, `vmexec`, ext4 and rootfs-tar digests in
   `initfs.ext4.provenance` and `initfs.ext4.sha256`.

The script's `--plan` output is the authoritative current recipe. The produced
ext4 gets a random ext4 UUID and timestamps from the upstream packer, and the
rootfs tar carries file mtimes and a gzip timestamp, so both output digests are
recorded but not claimed identical across runs; the source commit, Swift
toolchain, SDK archive and binaries are the pinned inputs.

## What ships

The default runtime pin is Apple's published `vminit:0.54.0` OCI image at the
digest above. The helper pulls and unpacks that image through `ImageStore`.
Building a local initfs does not silently change that pin: the runtime manifest
records the shipped digest, and the runtime owner must adopt a rebuilt artifact
deliberately (with a new digest and a boot/probe validation). A locally built
`initfs.ext4` is accepted through the helper's `--initfs` path for testing.

Apple's `container` CLI, `container-apiserver`, its launch agent and its signed
payload are not shipped by this runtime.
