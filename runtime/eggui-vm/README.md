# eggui-vm

EggUI's own per-workspace Linux VM helper. It boots one Virtualization.framework
VM per coding workspace, mounts exactly one host workspace over virtiofs, keeps
a persistent ext4 home, and starts the guest command with byte-exact stdio.

This is the runtime behind Coding M001. It does not use Apple's `container`
CLI, `container-apiserver`, launchd, XPC, `vmnet`, or an administrator install.
The only host paths it exposes are:

| Guest path | Source | Mode |
| --- | --- | --- |
| `/workspace` | `--workspace` | writable virtiofs |
| `/home/agent` (or `/home/<user>`) | `--home` ext4 image | writable block device |
| `/run/eggui-seed` | `--seed-dir` | read-only virtiofs |

The base rootfs is unpacked once per image digest and then cloned per
workspace. Each workspace gets its own writable ext4 overlay, its own home
image, and its own clone of the base.

The clone exists because of a pinned dependency detail: `LinuxContainer.create`
removes `ro` from the rootfs options before the disk attachment, so the base is
attached read-write and Apple's Virtualization framework refuses a second VM on
the same file. The base is immutable, so the helper clones it with `clonefile`
on APFS: blocks are shared, the clone is a regular file with its own handle, and
two workspaces can boot from one pinned image at the same time. A filesystem
without clone support falls back to the shared file, which keeps the previous
one-VM behaviour instead of refusing to boot.

## Requirements

- macOS 26 on Apple silicon.
- Swift 6.2+ with the macOS 26 SDK. Command Line Tools are enough to build and
  test; full Xcode is only needed for release signing/notarization.
- A pinned Linux kernel and a `vminit` initfs.

## Build and sign

```sh
cd runtime/eggui-vm
./scripts/build.sh
```

`scripts/build.sh` runs `swift build -c release` and ad-hoc signs
`.build/release/eggui-vm` with `signing/vz.entitlements`. The plist contains
only:

```xml
<key>com.apple.security.virtualization</key>
<true/>
```

Ad-hoc signing is the development path. Release builds sign with a Developer ID
Application identity, hardened runtime, and the same entitlement; no other
entitlement is required because networking is VZ NAT, not `vmnet`.

Verify the signature:

```sh
codesign -d --entitlements :- .build/release/eggui-vm
codesign --verify --strict .build/release/eggui-vm
```

## Kernel and initfs

Development kernel (pinned Kata release, verified twice):

```sh
./scripts/build-kernel.sh
# artifacts/kernel/kernel
```

The release artifact is rebuilt from Containerization's optimized kernel
configuration at the pinned commit; the Kata download is a documented
development convenience only. See [NOTICE.md](NOTICE.md) for the GPLv2 source
offer.

Initfs: `ghcr.io/apple/containerization/vminit:0.54.0`. The helper pulls it
through `ImageStore` and unpacks it once per digest into
`<image-store>/eggui/initfs/`.

Image: any OCI image; the M001 probe image is
`docker.io/library/alpine:3.20` (the plan's `node:22-bookworm-slim` is used for
the npm probe in a later work package).

## CLI

```text
eggui-vm version [--json]

eggui-vm probe [--json] [--kernel <path>] [--initfs <path-or-reference>]
               [--image-store <dir>] [--manifest <path>]

eggui-vm run --image <oci-reference> --image-store <dir> --kernel <path>
             --initfs <path-or-reference> --workspace <abs-dir>
             --home <abs-ext4> [--home-size-mb <n>] [--seed-dir <dir>]
             [--cpus <n>] [--memory-mb <n>] [--rootfs-size-mb <n>]
             [--network nat|none] [--user <name|uid>]
             [--image-digest <sha256:...>] [--initfs-digest <sha256:...>]
             [--grace-seconds <n>] [--stdin-eof-grace-seconds <n>]
             [--stop-timeout-seconds <n>] [--parent-death-fd <n>]
             [--env NAME=VALUE]...
             -- <command> [args...]
```

`run` requires `--` before the guest command. There is deliberately no way to
specify a guest mount destination. See [Guest environment](#guest-environment)
for `--env` and its secret rule.

### Probe JSON

`probe --json` writes exactly these keys:

```json
{
  "ok": true,
  "host_arch": "arm64",
  "os_version": "Version 26.6.2 (Build 25G83)",
  "virtualization_supported": true,
  "entitlement_present": true,
  "kernel_present": true,
  "initfs_present": true,
  "image_store_ok": true,
  "helper_version": "0.1.0",
  "containerization_commit": "7723232d1832e059f2a092bc3377f844ec7b3803",
  "errors": []
}
```

`errors` is an array of `{ "code": "...", "message": "..." }`. `ok` is true
when the host is supported, the entitlement is present, and every supplied
input passed validation. A missing optional input reports `false` for that
field without failing the probe. Probe always exits 0 when it produced a
report; the manager reads `ok`/`errors`.

`version --json` reports `helper_version`, `containerization_commit`,
`build_target`, `manifest_format_version`, and `host_arch`.

### Exit codes

Guest exit codes pass through unchanged. Host-side failures use stable codes:

| Code | Exit | Meaning |
| --- | --- | --- |
| `runtime_usage` | 64 | invalid command line |
| `runtime_path_rejected` | 65 | path failed validation |
| `runtime_digest_mismatch` | 66 | pinned digest mismatch |
| `runtime_image_pull_failed` | 67 | image/initfs pull or store failure |
| `runtime_image_unpack_failed` | 68 | rootfs/initfs unpack failure |
| `runtime_home_failed` | 69 | home or writable-layer failure |
| `runtime_mount_failed` | 70 | mount plan or guest mount failure |
| `runtime_boot_failed` | 71 | VM create/start failure |
| `runtime_failed` | 72 | non-specific failure after start |
| `runtime_manifest_invalid` | 73 | malformed/invalid manifest |
| `runtime_unsupported_host` | 74 | not Apple silicon / macOS 26 / no VZ |
| `runtime_entitlement_missing` | 75 | missing virtualization entitlement |

Forced shutdowns caused by the helper report the conventional shell code:
130 for SIGINT, 143 for SIGTERM/parent loss, 124 for a stdin-EOF drain timeout.

## Runtime layout

Everything the helper owns is under `<image-store>/eggui/`:

```text
eggui/
  base/<sha256-image-digest>/rootfs.ext4   # unpacked once
  initfs/<sha256-initfs-digest>/initfs.ext4
  workspaces/<workspace-key>/<image-token>/base.ext4      # clonefile of base
  workspaces/<workspace-key>/<image-token>/writable.ext4
  logs/<workspace-key>.boot.log
  locks/
```

`workspace-key` is the first 32 hex characters of SHA-256 over the canonical
workspace path. Locks use `flock` so concurrent helpers cannot unpack or format
the same artifact twice. A partially written artifact is installed with an
atomic rename; a corrupt or non-ext4 home is refused, never reformatted.

### Writable layer lifecycle

New writable layers and new home images are ext4 with a JBD2 journal in
`data=ordered` mode, so a force-stopped VM leaves a filesystem the guest can
mount and replay instead of an ext4 inode/bitmap mismatch. The read-only base
rootfs and initfs stay journal-less, and `--rootfs-size-mb`/`--home-size-mb`
remain usable capacity: the journal is additive overhead (about 1/64th of the
image with a 4 MiB floor). A writable layer is reusable only when
`writable.ext4.clean` exists next to it in the same store directory. The helper
consumes that marker when it hands the layer to a boot and writes it again only
after the guest exited on its own and the bounded `container.stop()` returned;
a forced stop, a signal, parent loss, a create/start failure, a thrown error or
a crash leaves no marker and the next run reformats the layer. The marker is
never mounted, so the guest can neither see nor forge it. An existing home
image is never reformatted, so a home created before journaling was added
remains journal-less.

## Stdio and shutdown

- Helper stdout carries only the guest process's stdout bytes. There is no
  logging, progress output, or framing on fd 1.
- Exactly one `eggui-vm: ready` line is written to stderr after the guest
  process starts.
- Guest stderr is relayed to helper stderr. Kernel serial output goes to a
  per-workspace log file that is overwritten on each run
  (`<image-store>/eggui/logs/<workspace-key>.boot.log`).
- SIGTERM/SIGINT closes guest stdin, forwards the same signal, waits
  `--grace-seconds`, then force-stops.
- Closing helper stdin starts a drain window (`--stdin-eof-grace-seconds`,
  default 30 s); if the guest has not exited by then, it is force-stopped.
- Parent loss is detected through an inherited pipe (`--parent-death-fd`, also
  `EGGUI_VM_PARENT_FD`). Without a pipe the helper registers a kernel process
  source for its parent, with a `getppid()` check only for the already-orphaned
  case. A write failure on stdout (caller gone) is treated as parent loss.
  `SIGPIPE` is ignored and `F_SETNOSIGPIPE` is set on the relay descriptors, so
  a vanished reader cannot kill the helper before it stops the VM.
- Every path calls `container.stop()`, bounded by `--stop-timeout-seconds`.

## Network

`--network nat` attaches `NATInterface` backed by
`VZNATNetworkDeviceAttachment` (outbound only) and sets DNS nameservers.
`--network none` attaches no interface. There is no inbound port publishing and
no `vmnet` use.

## User

`--user` accepts a Linux user name (`agent`) or `uid[:gid]` (`1000`,
`1000:1001`). The default is `root` inside the disposable VM. A named user's
home is `/home/<name>`; root and numeric users use `/home/agent`. A freshly
created home is chowned to a numeric uid/gid. A fresh home for a named non-root
user is created mode `0777`, because the name's uid is only resolved after the
VM boots; the VM is the boundary. An existing home is never modified, so a
named user needs an existing home whose ownership already matches the image's
uid. The named user must exist in the image or the guest process will fail to
start.

## Guest environment

`--env NAME=VALUE` is optional and repeatable; each occurrence is one entry.
The entries become the guest process's environment
(`LinuxProcessConfiguration.environmentVariables`). The name is everything
before the first `=`, so a value may contain `=`, spaces and any byte except
NUL and newline. An empty value (`--env NAME=`) is allowed.

With no `--env`, the guest environment is unchanged: the image default, a
single entry

```text
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
```

which is Containerization's `LinuxProcessConfiguration.defaultPath`. Requested
entries are appended after that default. When `PATH` itself is supplied, the
caller's set replaces the default rather than producing two `PATH` entries.
A login shell (`sh -l`) may then reset `PATH` from the image's `/etc/profile`;
that is guest behaviour, not the helper, and `sh -c` shows the supplied value.

Validation, all refused with `runtime_usage` (exit 64) **before** any image
pull, image-store write or VM work:

- name matches `[A-Za-z_][A-Za-z0-9_]*`;
- value contains neither NUL nor a newline;
- at most 32 entries;
- at most 4096 bytes of total `NAME=VALUE` (name + `=` + value, UTF-8);
- no duplicate names (refused, never silently last-wins).

No environment value is ever written to stderr, an error message, a log line,
the boot log or the probe report. Error text names only the offending variable.

### `--env` is not a secret channel

The helper's argv is visible to every local process through `ps`, so anything
passed as `--env NAME=VALUE` is public on the host. Only non-secret
configuration belongs there: a path, a mode, a home directory. Provider
credentials stay in the read-only seed directory (`/run/eggui-seed`); a proxy
URL that embeds credentials must not travel through `--env`.

## Tests

```sh
cd runtime/eggui-vm
swift test                          # unit tests
EGGUI_VM_IT=1 swift test            # real VM, requires release helper signed
```

Real-VM tests spawn the signed release helper (Virtualization.framework checks
the entitlement of the process creating the VM, not the test process). Build and
sign first:

```sh
./scripts/build.sh
EGGUI_VM_IT=1 swift test
```

Environment overrides for the gated test:

| Variable | Default |
| --- | --- |
| `EGGUI_VM_IT_HELPER` | `.build/release/eggui-vm` |
| `EGGUI_VM_IT_KERNEL` | `/tmp/eggui-vm-spike/artifacts/.../vmlinux-6.18.56-208` |
| `EGGUI_VM_IT_STORE` | `/tmp/eggui-vm-spike/store` |

This host has Command Line Tools only, so the package depends on Swift Testing
(`swiftlang/swift-testing`, exact `6.3.2`) and ships a tiny `_TestingInterop`
C shim for the one library the toolchain normally provides. Full Xcode
toolchains provide the real library; the shim is test-target-only.

## Manifest

`probe --manifest` validates a runtime manifest and, when `--kernel`/`--initfs`
paths are also supplied, verifies their SHA-256 against the pinned values. The
manifest format is `format_version: 1`:

```json
{
  "format_version": 1,
  "helper_version": "0.1.0",
  "containerization_commit": "7723232d1832e059f2a092bc3377f844ec7b3803",
  "kernel": {
    "url": "https://example.com/kernel",
    "sha256": "sha256:...",
    "size": 18883072,
    "license": "GPL-2.0-only",
    "source_url": "https://example.com/kernel-source"
  },
  "initfs": {
    "url": "https://example.com/initfs",
    "sha256": "sha256:...",
    "license": "Apache-2.0",
    "source_url": "https://example.com/initfs-source"
  },
  "build": { "created_at": "...", "swift_version": "6.3.3", "target": "arm64-apple-macosx26.0" }
}
```

The Rust runtime manager owns installation, the `current` pointer, and
rollback; the helper only validates.

## Release

Release signing and notarization are separate from the development build.
`scripts/build.sh` remains the development path: it ad-hoc signs with
`signing/vz.entitlements` and needs no certificate, account or network.

### Identity and notary prerequisites

- A **Developer ID Application** certificate in the login keychain, with its
  private key. `security find-identity -v -p codesigning` must list it.
- A `notarytool` keychain profile. The default profile name is `eggui-notary`;
  store credentials interactively so no password enters the repository, a shell
  history, or a log:

  ```sh
  xcrun notarytool store-credentials eggui-notary
  ```

- Network access to Apple's timestamp and notary services, and `codesign`,
  `notarytool`, `stapler`, `ditto` and `spctl`. Command Line Tools provide these
  on this host; a full Xcode install is not required for the commands, but the
  notarization account and certificate are.
- `signing/vz.entitlements` must contain exactly
  `com.apple.security.virtualization`. `release.sh` refuses any other set.

`release.sh` prints only the selected identity's common name. It never prints a
certificate fingerprint, serial number, team identifier or credential.

### Dry run

```sh
./scripts/release.sh --check; echo "exit=$?"
```

`--check` is read-only: it does not build, sign, notarize or modify an
artifact. It reports the signing identity, notary profile, `codesign`,
`notarytool`, `stapler`, `ditto`, `security`, `spctl`, the entitlement file and
the `xcode-select` path. It exits 0 only when every prerequisite is present and
exits 1 when something is missing; it never fakes a signing path.

Optional identity/profile overrides:

```sh
./scripts/release.sh --check \
  --identity "Developer ID Application: Example (TEAMID)" \
  --keychain-profile eggui-notary
```

### Release build

```sh
./scripts/release.sh \
  --identity "Developer ID Application: Example (TEAMID)" \
  --keychain-profile eggui-notary
```

The script:

1. preserves any existing helper and builds through `scripts/build.sh`;
2. copies the built helper to a temporary sibling, so a failure cannot replace
   a good binary with an unsigned one;
3. signs that copy with the Developer ID Application identity, the hardened
   runtime (`--options runtime`), a secure timestamp and only
   `signing/vz.entitlements`;
4. verifies `codesign --verify --deep --strict`, the exact entitlement set, the
   hardened-runtime flag, the Developer ID authority and the timestamp;
5. submits the signed binary to `notarytool`, polls `notarytool info` with a
   bounded deadline (`--timeout`, default 1800 s; `--poll-interval`, default
   15 s), runs `spctl --assess --type execute` after acceptance, and moves the
   signed helper into place only after those checks pass.

`--sign-only` stops after step 4. Use it to produce and verify a Developer ID
signed helper without notarizing; it is the work-package-A half of the release.

Exit codes: `64` usage, `65` preflight/identity/profile, `66` build, `67`
signing, `68` signature/entitlement verification, `69` notarization submission
or info failure, `70` notarization rejected, `71` polling deadline, `72` staple
failure, `73` `spctl` assessment failure, `74` previous-helper restore failure.

### Staple limitation

`stapler` supports UDIF disk images, code-signed executable bundles and signed
flat installer packages. The helper is a **bare Mach-O executable**, which is
not one of those formats. After notarization is accepted, `release.sh` says so
explicitly and skips the staple; Gatekeeper checks the ticket online. A
stapled ticket requires a distribution vehicle (an `.app` bundle, `.dmg` or
`.pkg`), which is an open packaging decision; until it is made, the staple and
clean-account assessment parts of Coding 007 work package B remain unproven.

### Artifact provenance

Kernel and initfs builds are separate from the helper build and never edit the
runtime manifest; the Rust runtime manager owns the pins and the `current`
pointer.

```sh
./scripts/build-kernel.sh --plan
./scripts/build-kernel.sh --from-source   # Linux host
./scripts/build-initfs.sh --plan
./scripts/build-initfs.sh                 # Linux host
```

- `build-kernel.sh` keeps the pinned Kata development fetch. `--from-source`
  verifies the Linux 6.18.5 archive and the Containerization `config-arm64`
  digests, builds the arm64 `Image` (and `vmlinux`), checks the image magic,
  installs atomically and writes `kernel.sha256` plus `kernel.provenance`.
- `build-initfs.sh` checks out Containerization at the pinned commit, builds
  `vminitd` and `vmexec` with the pinned Swift Static Linux SDK (they are Swift,
  not Go), packs the initfs, and writes `initfs.ext4.sha256`,
  `init.rootfs.tar.gz.sha256` and provenance. The ext4 packer's random UUID and
  timestamps, and the tar's file mtimes and gzip timestamp, mean both digests
  are recorded but not claimed identical across runs.
- Both scripts take a per-output lock, build into temporary files, and leave an
  existing good artifact untouched on failure.
- `--plan` prints the full recipe and exits 0 on any host without downloading,
  locking or building.

The manifest's artifact provenance and signature-state fields are owned by the
runtime module; this pass does not change them.

### Licences

The shipped per-artifact notices are in [LICENSES/](LICENSES/): the GPL-2.0-only
Kata kernel with the written source offer, the Apache-2.0 Containerization and
`vminit` notices, and CodeGG's MIT notice for the separately built coding
image. [NOTICE.md](NOTICE.md) remains the package-level notice.

## Limits

- Apple silicon macOS 26 only; no Intel, no macOS 15, no nested virtualization,
  no Rosetta for x86 images.
- Outbound networking only. No port publishing, no compose, no Kubernetes, no
  image building.
- One VM per helper process and one workspace per VM.
- The writable layer is keyed by workspace and image digest. Switching images
  starts a fresh layer; the home is independent.
- `Containerization` is pinned by commit and treated as an unstable API.
