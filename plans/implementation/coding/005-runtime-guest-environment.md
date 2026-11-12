# Coding 005 — Runtime guest environment

Status: **closed** — implemented and verified against a real VM; see [closure](../../closure/coding/005-status.md). Consumed by Coding M003 without change.

Repository baseline: `ed12785` plus the uncommitted Coding M001/M002 line (schema 23). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: infrastructure.

## 1. Objective

Let the server set the environment of the guest process it starts. Today the helper runs the guest command with the image's default environment and no way to add to it, so a coding run cannot tell CodeGG where its configuration file is, where its daemon home lives, or what `HOME` it should use.

This is a prerequisite for Coding M003 (CodeGG ACP delegation): M003's plan requires `CODEGG_TUI_CONFIG`, `CODEGG_DAEMON_HOME` and `HOME` inside the VM, and the helper currently cannot supply any of them.

## 2. Readiness and dependencies

HARD: Coding M001 and Coding M002 delivered their contracts — the `eggui-vm run` helper and `RuntimeManager::run(RunSpec)`. Both are `closing`; this plan may start against the frozen helper contract because it only adds an optional flag and never changes existing behaviour. The M001 release items tracked in [Coding 007](007-coding-runtime-packaging.md) do not gate this work.

INTERFACE: `runtime/eggui-vm/Sources/EgguiVMRuntime/CLI.swift` (`run` argument parsing), `Runtime/Runtime.swift` (process configuration), `Runtime/Runner.swift` (command construction); `crates/eggui-server/src/coding/runtime_manager.rs` (`RunSpec`, `arguments`); `crates/eggui-server/src/coding/supervisor.rs` (spec construction).

OPERATIONAL: none. No new artifact, no network, no signing change.

SOFT: none.

## 3. Inspected current-state evidence

- The helper sets no guest environment: a search of `runtime/eggui-vm/Sources/EgguiVMRuntime/Runtime/` finds no assignment to `environmentVariables`. `LinuxProcessConfiguration` defaults to `["PATH=<the image default>"]`, so the guest command sees `PATH` and nothing else.
- The guest process runs as `root` by default (deliberate, documented in `architecture/coding-workspaces.md`). With no `HOME` set, CodeGG would resolve the root account's home from `/etc/passwd`, so its daemon state would land in the writable layer rather than the persistent home image. That silently defeats the home mount M001/M002 built.
- `RunSpec` carries image, workspace, home, seed, cpu/memory, network, user and command. It has no environment field, and `RuntimeManager::run` passes only those flags.
- The helper already validates paths strictly and reports stable exit codes. An environment flag must join that validation rather than bypass it.
- CodeGG resolves its configuration from `CODEGG_TUI_CONFIG` first (`docs/providers.md` and `crates/codegg-config/src/paths.rs` in the CodeGG tree), and its daemon refuses an ACP policy override without an explicit `CODEGG_DAEMON_HOME`. Both are guest environment variables.
- The helper's own argv is visible to any local process (`ps`). Anything passed as `--env NAME=VALUE` is therefore **not** a secret channel.

## 4. Invariants and non-goals

Invariants:

- `--env NAME=VALUE` is optional and repeatable; the helper's behaviour with no `--env` is byte-for-byte what it is today.
- Names must match `[A-Za-z_][A-Za-z0-9_]*`. Values may not contain NUL or a newline. At most 32 entries and 4 KiB of total `NAME=VALUE` bytes; exceeding either refuses the run with the usage error before any VM work.
- `PATH` may be overridden, but the helper never drops it implicitly: when no `PATH` is supplied the image default is preserved.
- Duplicate names are refused rather than silently last-wins, so a caller cannot accidentally shadow a value.
- **Secrets are not passed this way.** The helper documents, and the Rust caller enforces, that `--env` carries only non-secret configuration such as a path or a mode. Provider credentials stay in the read-only seed directory, as M003 specifies. A proxy URL that embeds credentials must not travel through `--env`.
- No environment value is ever written to a log, an error message, the runtime status payload, or a probe result.
- `RunSpec.env` is a `Vec<(String, String)>`; the manager passes each entry as its own `--env` argument pair, never as a shell string.

Non-goals:

- Reading the host environment into the guest. There is no inheritance and no `--env-from-host`.
- An env file, a secrets store, or any credential transport.
- Changing the guest user, `HOME` defaults, or the mount set.
- Any change to `probe`, `version`, the manifest, the install path, or the routes.
- Any schema change.

## 5. Expected changes

### Helper

`runtime/eggui-vm`:

- `CLI.swift`: `--env NAME=VALUE` (repeatable) on `run`, with the validation above and a stable `runtime_usage` refusal.
- `Runtime/Runtime.swift` and `Runtime/Runner.swift`: build `environmentVariables` as the image default plus the requested entries, or exactly the requested set when `PATH` is supplied.
- `README.md`: document the flag, the validation rules, and the "not a secret channel" rule prominently.

### Rust

`crates/eggui-server/src/coding/runtime_manager.rs`:

- `RunSpec.env: Vec<(String, String)>`, defaulting to empty at every existing call site.
- `arguments()` appends `--env NAME=VALUE` per entry after the other flags and before `--`.
- Validation mirrors the helper's rules so a bad value fails fast with `runtime_start_failed` rather than a helper usage error.

`crates/eggui-server/src/coding/supervisor.rs`: pass `env: Vec::new()` from `start` and `probe` so behaviour is unchanged until M003 populates it.

### Tests

- Helper unit tests: name/value validation, duplicate refusal, count and byte caps, `PATH` override, empty list preserves the default.
- A real-VM gated test (`EGGUI_VM_IT=1`) that runs `/bin/sh -lc 'printf "%s" "$EGGUI_TEST_VALUE"'` and asserts the value arrives, and one that asserts an unset variable stays unset.
- Rust tests: `RunSpec` serialises to the expected argument vector, including a value containing `=` and one containing spaces; a rejected value never spawns.

## 6. Ordered work packages

### A — Helper flag and process environment

Implement the flag, validation and `environmentVariables` wiring. Acceptance: unit tests pass; a manual VM run prints the requested variable; `--env` absent behaves exactly as before.

### B — `RunSpec.env` and manager plumbing

Add the field, the argument construction and the validation. Acceptance: the argument-vector test; `probe` and `start` still produce today's vector with an empty list.

### C — Real-VM qualification and docs

Run the gated tests, update `architecture/coding-workspaces.md` with the environment channel and its secret rule, and record the transcript in the closure.

## 7. Crash, cancel, error and concurrency semantics

- An invalid environment entry refuses the run before any image or VM work, with no partial state.
- The helper still stops the VM on stdin EOF, signals or parent loss; the environment plays no part in teardown.
- No new shared state, so no new concurrency: the supervisor's per-workspace mutex already serialises starts.
- A guest that reads the environment cannot observe another workspace's values: each VM is separate.

## 8. Migration and compatibility

No schema change. The flag is additive, so an older manager and a newer helper interoperate, and a newer manager with an older helper fails loudly with `runtime_usage` rather than silently dropping configuration. The manifest format is unchanged, so no runtime reinstall is required beyond replacing the helper binary.

## 9. Tests

Focused: helper unit tests above; the gated real-VM test; Rust argument-vector and validation tests.

Broad:

- `cd runtime/eggui-vm && swift build -c release && swift test`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --all-targets -- --test-threads=1`

## 10. Documentation

- `runtime/eggui-vm/README.md`: the flag, validation, and the secret rule.
- `architecture/coding-workspaces.md`: the guest environment section.
- Coding M003's plan references this contract; keep the two consistent.

## 11. Acceptance

1. `eggui-vm run --env EGGUI_TEST_VALUE=hello …` makes `EGGUI_TEST_VALUE` visible to the guest command.
2. Without `--env`, the guest environment is unchanged from today.
3. A value containing `=` and a value containing spaces both arrive intact.
4. An invalid name, a newline value, a duplicate name, a 33rd entry or a value past the byte cap each refuse the run before any VM work.
5. `PATH` can be overridden, and omitting it preserves the image default.
6. No environment value appears in helper stderr, the manager's error text, the runtime status payload, or a log line.
7. `probe` and `start` argument vectors are unchanged when `env` is empty.

## 12. Stop conditions

Stop and re-scope if:

- The Containerization API cannot set the guest environment on the process configuration used by the helper.
- Preserving today's environment proves impossible without changing existing behaviour.
- Any design would require passing a secret through argv.

## 13. Closure evidence and handoff

The closure record must include: the helper commit state; unit and gated test results; the real-VM transcript showing a variable arriving and an unset one staying unset; the Rust vector test; the validation refusals; and the freed contract for M003 (`RunSpec.env`, flag spelling, caps). M003 starts only after this record recommends `closed`.
