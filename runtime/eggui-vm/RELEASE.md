# Release checklist

Operator checklist for Coding 007's release half. The binding scope and
acceptance criteria are in `plans/implementation/coding/007-coding-runtime-packaging.md`.
This file is operational guidance; it does not claim that any step has run.

## 0. Host and scope

- Apple silicon macOS 26 for the helper; Linux arm64 (or a Linux x86_64 cross
  host) for the kernel and initfs builds.
- A Developer ID Application certificate and a notarytool keychain profile.
- Never put a certificate, private key, password, app-specific password or team
  identifier in this repository, a build log, a transcript or a screenshot.

## 1. Read-only preflight

```sh
cd runtime/eggui-vm
./scripts/release.sh --check; echo "exit=$?"
```

Expected on a host without a certificate: identity and notary profile are
reported missing and the exit is 1. Do not proceed until it exits 0. The check
must not modify any artifact.

## 2. Signing only (work package A)

On a host with the identity:

```sh
./scripts/release.sh --sign-only
codesign -d --entitlements :- .build/release/eggui-vm
codesign --verify --deep --strict .build/release/eggui-vm
```

Record the entitlement output (it must show only
`com.apple.security.virtualization`), the `codesign --verify` result, and the
identity kind (Developer ID Application). If the evidence policy permits the
common name, record it with any parenthetical team identifier redacted. Never
record a certificate fingerprint, serial number or private key.

## 3. Notarization (work package B, partial)

```sh
./scripts/release.sh --keychain-profile eggui-notary
```

Record the submission id, the accepted status, and the `spctl --assess` result.
`release.sh` skips `stapler` for the bare helper because `stapler` does not
support bare Mach-O executables; record that limitation and the packaging
decision that will supply a stapleable vehicle.

Still required for work package B: a `.app`/`.dmg`/`.pkg` vehicle (or a decided
equivalent), a stapled ticket, and a launch on a clean macOS 26 account with no
Apple `container` and no administrator rights. Those cannot be produced on a
host with no identity and no clean account.

## 4. Kernel (work package C)

On the Linux build host:

```sh
./scripts/build-kernel.sh --plan
./scripts/build-kernel.sh --from-source
shasum -a 256 artifacts/kernel/kernel
cat artifacts/kernel/kernel.provenance
```

Record the source archive URL and sha256, the config URL and sha256, the
compiler and make versions, the produced digest, and a second build's digest.
A rebuild is reproducible only with the same toolchain and
`SOURCE_DATE_EPOCH`. Then boot the produced kernel through the signed helper
and record the probe/boot transcript. The manifest pin changes only in the
runtime module, deliberately, and only after the boot succeeds.

## 5. Initfs (work package D)

On the Linux build host with the pinned Swift 6.3 Static Linux SDK:

```sh
./scripts/build-initfs.sh --plan
./scripts/build-initfs.sh
shasum -a 256 artifacts/initfs/initfs.ext4 artifacts/initfs/init.rootfs.tar.gz
cat artifacts/initfs/initfs.ext4.provenance
```

Record the Containerization commit, Swift/SDK versions, both binary digests,
the ext4 and rootfs-tar digests, and a second build's comparison. The ext4 UUID
and timestamps are not normalised, so explain any byte difference rather than
claiming a reproduction you did not observe. Boot the initfs through the helper
and record that the probe reports the initfs present.

## 6. Licences (work package E)

```sh
find runtime/eggui-vm/LICENSES -maxdepth 1 -type f -print
```

Confirm the GPL-2.0-only kernel source offer names the exact Kata archive and
`vmlinux-6.18.56-208` member, and that the release kernel's source archive,
configuration and recipe are recorded. Confirm the Apache-2.0 Containerization
and `vminit` notices, and CodeGG's MIT notice for the separate coding image.

## 7. Evidence to attach to the closure record

- `release.sh --check` output and exit code.
- `codesign -d --entitlements :-` and `codesign --verify --deep --strict`
  output for the release helper.
- Notarization submission id/status and `spctl --assess` output.
- Clean-account launch transcript.
- Kernel and initfs build logs, source URLs, source/config digests and produced
  digests; the second-build comparison.
- The `LICENSES/` listing and the GPL source offer.
- The updated Coding M001 recommendation. Coding 007 is not `closed` until
  A–E are recorded; a partial pass must stay `closing` or `conditionally
  closed`, never `closed`.
