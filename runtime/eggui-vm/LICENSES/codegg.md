# CodeGG (separate coding image)

CodeGG is **not** part of `eggui-vm` and is not shipped in the VM runtime
artifacts in this directory. It is built into the separate Linux coding image
by `runtime/eggui-coding-image/`. This notice travels with the runtime licence
set so the coding image's own notice has a source, and so the CodeGG licence is
recorded alongside the runtime it delegates to.

- Source: <https://github.com/dbowm91/codegg>
- Pinned commit in the coding image plan:
  `089f9479cd4edf446a8529322d5465e13ced0ffe`
- Licence: MIT (see [CodeGG-MIT.txt](CodeGG-MIT.txt)); the pinned repository's
  `LICENSE` is the authoritative copy.
- Copyright: Copyright (c) 2026 David Bowman.
- Role: the coding agent executed inside the coding workspace. It is not linked
  into `eggui-vm`, the kernel or the initfs.

The coding image built by `runtime/eggui-coding-image/` also contains a Debian
bookworm base, Node.js 22 and apt packages. Those components retain their own
licences under `/usr/share/doc` in that image; they are not relicensed by this
file. CodeGG's own MIT notice is reproduced here because the coding image is
built and distributed separately from the runtime.

The codegg source tree is used unpatched: the coding image plan overrides only
Cargo's release profile on the command line (`lto` and `codegen-units`), so the
MIT-licensed source remains byte-identical to the pinned commit.
