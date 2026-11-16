# Coding image — CodeGG for EggUI workspaces

The pinned Linux arm64 image that EggUI's coding workspaces boot: CodeGG and its
sandbox helper plus the toolchain a coding run needs, built from pinned inputs on
a macOS host with **no Docker, no BuildKit and no Apple `container`**.

Output image (local ImageStore only, not published):

| | |
| --- | --- |
| reference | `localhost/codegg-coding:0.1.0` |
| digest | `sha256:901a13881679693b906058ce17c0947f782deb7e180d1e21e092c6cdfac97c34` |
| platform | `linux/arm64` |
| uncompressed rootfs | `780,216,320` bytes (744 MiB) |
| layer (gzip) | `264,662,099` bytes |
| image total (index+manifest+config+layer) | `264,663,323` bytes |

This is Coding 006's artifact. Coding M003 names the reference and digest as
constants and the helper verifies the digest before start.

The first build (2026-11-12) produced
`sha256:ec847fd27c895f95b7ddd35c3226e8a3d503c1d12e74a55a35f27199cbaca9c9`.
The rebuild on 2026-11-13 used the same CodeGG commit and reproduced both base
image digests, but the rootfs stage installs Debian packages by name, so the
unpinned apt layer moved and the image digest changed. The rebuild was verified
again (52 PASS / 0 FAIL, including a real tool round-trip) and the constants
were re-pinned to the digest above.
A build on a later day can produce a different digest for the same reason.

## What is inside

- `/usr/local/bin/codegg` and `/usr/local/bin/codegg-sandbox-helper`, mode 0755,
  built from CodeGG `089f9479cd4edf446a8529322d5465e13ced0ffe`.
- Node 22 (`node`, `npm`), Python 3, git, curl, ca-certificates,
  build-essential (gcc/make), ripgrep, zip/unzip, procps,
  `libssl3`, `libsqlite3-0`.
- `agent`, uid/gid **1000**, home `/home/agent`, shell `/bin/bash`.
- An empty `/workspace` owned by `agent`.
- Nothing else: no credentials, no SSH keys, no `.codegg` state, no `.cargo`,
  no `.rustup`, no apt/npm cache, no cargo target directory, no host path.

`codegg-eggsearch` is deliberately **not** built: the host mode does not need it and
CodeGG's own upgrade code treats only `codegg` plus the sandbox helper as the
managed pair.

## Pinned inputs

| Input | Pin |
| --- | --- |
| CodeGG source | commit `1ca8f7b01180e9d57e8c41faff41fb9c06d8a91a`, exported with `git archive` |
| Rust toolchain | `1.89.0`, rustup `--profile minimal` |
| Builder base | `docker.io/library/debian:bookworm-slim` (`sha256:734a72b3d6142a71993b4bc580ca01d8ca687f77a2c422d96a961d3376b179bc`) |
| Rootfs base | `docker.io/library/node:22-bookworm-slim` (`sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee`) |
| Kernel | `/tmp/eggui-vm-spike/artifacts/opt/kata/share/kata-containers/vmlinux-6.18.56-208` (Kata 6.18.56-208) |
| Initfs | `ghcr.io/apple/containerization/vminit:0.54.0` |
| Containerization | revision `7723232d1832e059f2a092bc3377f844ec7b3803` (helper and importer) |
| apt packages | `python3 git curl ca-certificates build-essential ripgrep zip unzip procps libssl3 libsqlite3-0` |
| builder packages | `build-essential pkg-config libssl-dev libsqlite3-dev cmake curl ca-certificates git xz-utils` |

The base and builder image digests are the ones the helper prints and resolves
(`eggui-vm: image sha256:...` in `logs/*.log`); the base images are pulled by tag
and the digest recorded here is the resolved one. A registry tag that moves is a
changed input, so a rebuild records a new digest.

## Exact cargo invocation

```sh
export CARGO_TARGET_DIR=/root/cargo-target
cargo build --release --locked \
    --bin codegg --bin codegg-sandbox-helper \
    --config 'profile.release.lto=false' \
    --config 'profile.release.codegen-units=16'
```

CodeGG's own `[profile.release]` is `lto = "thin"`, `codegen-units = 1`,
`strip = true`. At that profile the final `codegg` crate alone ran for more than
75 minutes on a 6 vCPU VM without finishing (previous attempt). The two profile
knobs are overridden **on the command line**; the CodeGG tree is not patched, so
the source stays byte-identical to the pinned commit. `strip = true` is kept, so
the shipped binaries are stripped.

## Build stages

One VM at a time. `build.sh` takes an atomic lock (`$WORK/.build.lock`, PID
liveness for crash recovery) and refuses to run two stages at once.

| Stage | VM | What happens |
| --- | --- | --- |
| `helper` | — | copy `runtime/eggui-vm/.build/release/eggui-vm` to the work dir, verify its signature, print its version |
| `source` | — | `git archive` the pinned CodeGG commit into `ws/src/codegg` (no `.git`, no `target`) |
| `builder` | Debian bookworm-slim, 6 vCPU / 12288 MiB / 20 GiB layer | apt build deps, rustup 1.89.0, the cargo invocation above, staged install to `/workspace/out`, `codegg --version` |
| `rootfs` | node:22-bookworm-slim, 4 vCPU / 4096 MiB / 8 GiB layer | packages, `agent` uid 1000, empty `/workspace`, both binaries, cache scrub, gzipped numeric-owner rootfs tar |
| `import` | — | Swift importer calls `InitImage.create`; imports the same tar twice and compares digests; deletes the tar.gz |
| `verify` | the produced image, 2 vCPU / 2048 MiB, **offline** | content checks, the host-protocol `initialize` handshake over plain pipes, and one real `bash` tool call driven by a local stub provider |
| `cleanup` | — | drop the builder layer, home images, Swift build tree and any tar |

`builder` is resumable: the helper's writable layer is keyed by workspace + image
digest, so re-running the stage keeps `/root/cargo-target` and cargo resumes.
A VM that dies leaves its layer on disk; the stage fails and nothing is imported.

`-- <command>` always runs `/bin/bash <script>`; scripts reach the guest through
the `/workspace` share (`builder`, `rootfs`) or the read-only `/run/eggui-seed`
mount (`verify`), never through a host path baked into the image.

### Guest stdin

`eggui-vm run` treats stdin EOF as "drain, then force-stop after
`--stdin-eof-grace-seconds`". Build stages therefore hold stdin open with a
read/write FIFO; without that, a non-interactive build would be killed after
60 seconds. The verify stage intentionally closes stdin after writing one JSON
line so `codegg host --stdio` sees EOF and exits.

## Measured result

Host: macOS 26.6.2 arm64, 14 CPUs, 24 GiB RAM. One VM at a time.

| Attempt | Profile | Outcome |
| --- | --- | --- |
| 1 | 6 vCPU / 6144 MiB, `lto=false`, `codegen-units=16` | stopped after 52 min. The guest sat at ~5.99 GiB of 5.93 GiB usable (~70 MB available), the writable layer stopped growing, and the final crate had made no observable progress for 30 min. Memory-bound, not buildable. |
| 2 | 6 vCPU / **12288 MiB**, same flags | **complete**: builder stage 1115 s, cargo 1086 s, peak guest RSS 10.0 GiB |

Attempt 2 is the shipped build (`build_mode=clean`, fresh layer). Its peak memory
(10.0 GiB) is itself the proof that attempt 1's 6 GiB could never finish: the
compile needs ~10 GiB of aggregate rustc RSS before linking.

| Measurement | Value |
| --- | --- |
| `builder` stage wall time (apt + rustup + cargo + install) | **1115 s** (18 min 35 s) |
| cargo build wall time (`--locked`, both bins) | **1086 s** (18 min 6 s) |
| of which the `codegg` package itself (lib + 2 bins, from the log) | ~14 min |
| peak aggregate guest RSS during cargo | **10,496,984 KiB** (10.0 GiB) |
| peak rustc RSS | **10,220,556 KiB** (9.75 GiB) |
| guest `MemTotal` | 12,382,180 KiB |
| `rootfs` stage wall time (fresh node:22 layer) | **48 s** |
| rootfs tar.gz | 262,384,117 bytes → 774,256,640 bytes uncompressed, 15,056 entries |
| import (one pass over 250 MiB) | 0.28 s |
| `verify` stage, cold (unpack 753 MiB + boot + checks) | **2 s** |
| `verify` stage, warm (helper cache present) | ~1 s |
| final image store on disk | 1.9 GB |
| free disk after cleanup | 130 GiB |

Peak memory is sampled inside the guest every 5 s (`memory-samples.txt` in the
artifact directory): the sum of RSS over all guest processes and, separately,
over `rustc` processes. It is guest-side, not host footprint.

The ~14-minute figure for the `codegg` package is derived from the point cargo
reported `Compiling codegg` (~05:38Z, about four minutes into the cargo phase)
to the 05:52Z completion. The 25-minute bound was not exceeded, so no
`opt-level` override was needed. The profile that produced the
shipped binaries is exactly:

```
--release --locked --bin codegg --bin codegg-sandbox-helper
--config profile.release.lto=false --config profile.release.codegen-units=16
```

`codegg --version` from the shipped binary: `codegg 0.1.0`.

### Host-protocol `initialize` response (as returned inside the image)

One newline-delimited JSON-RPC request over a plain pipe, no PTY, no provider,
no network, `HOME=/home/agent`, as uid 1000:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientName":"eggui-coding-image"}}
```

Response (reproduced from the 008 verification run):

```json
{"jsonrpc":"2.0","id":1,"result":{"apiVersion":1,"codeggVersion":"0.1.0","capabilities":["descriptor","streaming","cancellation","usage"]}}
```

## Output and verification

`guest/verify-image.sh` runs inside a VM booted from the produced image with
`--network none` and prints a PASS/FAIL line per check:

- `codegg --version`, both binaries executable at `/usr/local/bin`, and
  `ldd` resolving every shared library.
- `node`, `npm`, `python3`, `git`, `rg`, `gcc`, `make`, `zip`, `unzip`.
- `id agent` → `uid=1000(agent) gid=1000(agent)`, `/home/agent` and `/workspace`
  present, `/workspace` empty.
- Absence of `.ssh`, `.cargo`, `.rustup`, `.codegg`, `.npm`, credential files,
  `cargo-target`, and any `/Users/...` host path.
- The host handshake: one `initialize` request written to a plain pipe (no PTY,
  no terminal allocation, no provider configured, no network), asserting
  `apiVersion == 1`, the `descriptor` capability and a non-empty
  `codeggVersion`. It also prints the full response JSON.
- The absence of the relay: no `/usr/local/bin/eggui-gateway-shim` and no
  `/run/eggui-seed/gateway.json` in the image.

The Coding 008 run reported **52 PASS / 0 FAIL** and printed `VERIFY-DONE`. The full
transcript is `logs/verify.log` in the work directory; the response is
reproduced above and in the closure record for Coding 006.

## Reproducibility contract

- Every input is pinned: CodeGG commit, Rust version, base image tags (and their
  resolved digests), apt package list, kernel, initfs and Containerization
  revision. No floating `latest`, no host state, no environment variables that
  select different packages.
- The rootfs tar is built with `--format=posix --numeric-owner --sort=name`, so
  entry order and ownership are deterministic for the same inputs.
- File mtimes are real build times, so the *bytes* of the tar.gz — and therefore
  the layer, manifest and index digests — differ between builds at different
  times. The **content** (paths, modes, owners, file bytes) is reproducible.
  This is the contract the plan allows: "the OCI digest may differ only by
  timestamp fields".
- Importing the *same* tar twice is bit-identical; `build.sh import` asserts
  that, which isolates the importer from the build when a digest changes.
- A second clean build was run on 2026-11-13 from the merged CodeGG commit
  (`1ca8f7b01`) on the same base image digests. It produced a different image
  digest because the rootfs stage installs Debian packages by name, so the apt
  layer is an unpinned input. The rebuild was verified again (52 PASS / 0 FAIL)
  before the constants were re-pinned.
- Importing the identical tar twice produced the identical index digest, so the
  import step is deterministic and a digest change on a rebuild comes from the
  rootfs bytes, not from the importer.
- Acceptance item 7 ("two builds from identical inputs are compared") remains
  **partially satisfied**: the importer is proven bit-stable and two clean
  builds were compared, but the apt layer is not pinned, so the two builds are
  not byte-identical. Pinning apt package versions would close it.
- A silent defect this gap hid: the 2026-11-12 image was built from a CodeGG
  tree whose headless host did not root its tool registry in the session
  workspace. `initialize` passed and every tool call failed, so the handshake
  check alone could not see it. The `verify` stage now also drives one real
  `bash` tool call through a local stub provider and requires its stdout back.

## The `diffIDs` caveat

`InitImage.create` is the only import path available on this host (no Docker, no
BuildKit). It carries an upstream `TODO`:

```swift
// TODO: compute and fill in the correct diffID for the above layer
// We currently put in the sha of the fully compressed layer, this needs to be replaced with
// the sha of the uncompressed layer.
let rootfsConfig = ContainerizationOCI.Rootfs(type: "layers", diffIDs: [result.digest.digestString])
```

So `rootfs.diff_ids[0]` in the image config is the **gzip layer digest**, not
the digest of the uncompressed tar. Consequences:

- `eggui-vm` (Containerization's own `EXT4Unpacker`) unpacks it correctly —
  verified by booting the image.
- It is **not** strictly OCI-correct for other runtimes: a runtime that verifies
  `diff_ids` against the uncompressed layer (or a registry/scanner that does)
  will reject or mis-describe it.
- Therefore this image must not be published to a registry or promoted as a
  general-purpose base image. It is a local artifact for EggUI's helper. Fixing
  it means either patching the initializer or computing the diffID after import.

The importer's `inspect` output prints `config.diffIDs` next to the layer digest
so the equality is visible in the build log.

## Disk, and what is kept

- The build refuses to start a stage with less than **8 GiB** free
  (`require_disk`); a failing stage reports the stage name, never a truncated
  tar or a partial image.
- The raw tar is deleted inside the guest immediately after gzip; the tar.gz is
  deleted immediately after a successful import; the builder layer (the multi-GB
  cargo target) is dropped by `cleanup` after verify. What remains is the two
  binaries in `ws/out` and the OCI image in the store.
- Work directory default: `/tmp/eggui-coding-006` (`EGGUI_CODING_WORK`), image
  store `$WORK/store`, logs `$WORK/logs`.

Operational note for M003: never delete `$STORE/eggui/base/<image-digest>/rootfs.ext4`
while a workspace writable layer for that image exists. The layer's overlay
upper directory carries an origin xattr tied to the base filesystem UUID; after
a re-unpack the base gets a new UUID and the guest fails at mount with
`overlayfs: failed to verify upper root origin` (errno 116, ESTALE). Delete the
base cache and the dependent `eggui/workspaces/<key>/<image-token>/` directory
together, or neither.

## Re-running

```sh
cd runtime/eggui-coding-image
./build.sh all          # full build (helper → source → builder → rootfs → import → verify → cleanup)
./build.sh builder      # resume/retry just the compile (keeps the cargo target)
./build.sh verify       # re-run content + host-initialize checks against the imported image
```

Environment overrides: `EGGUI_CODING_WORK`, `EGGUI_VM_HELPER`,
`EGGUI_VM_KERNEL`, `EGGUI_VM_INITFS`, `CODEGG_REPO`, `CODEGG_COMMIT`,
`BUILDER_IMAGE`, `BASE_IMAGE`, `IMAGE_REF`, `BUILDER_CPUS`, `BUILDER_MEM_MB`,
`BUILDER_FRESH` (`1` drops the writable layer first for a measured clean build;
the stage records `build_mode=clean|resume` in `ws/out/build-mode.txt`).

The importer is a standalone SwiftPM executable pinned to the same
Containerization revision as `runtime/eggui-vm` (`import/Package.resolved` is
copied from it). It is built with `--scratch-path` and `--cache-path` inside the
work directory so nothing is written into the repository.

## Non-goals

Publishing, multi-arch, a general-purpose base image, multiple layers, a daemon,
and baking a model/provider/proxy into the image. Linux arm64 only, matching the
M001 runtime.

## Licences

- CodeGG: MIT (see the pinned repository's `LICENSE`).
- Debian bookworm base, Node.js 22, and every apt package retain their own
  licences under `/usr/share/doc`; the exact versions are recorded by the
  builder's `dpkg -l` output and the rootfs report.
- The kernel and the `vminit` initfs are inputs to the VM, not part of this
  image; their notices stay in `runtime/eggui-vm/NOTICE.md`.
