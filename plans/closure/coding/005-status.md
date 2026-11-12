# Coding 005 Closure — Runtime guest environment

Status: **closed** (2026-11-12) — the helper and the manager can set the guest environment, and the contract M003 needs is verified against a real VM.

Plan: [Coding 005](../../implementation/coding/005-runtime-guest-environment.md)

ADRs: [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted Coding M001/M002 line. No commit was made.

## Summary

`eggui-vm run --env NAME=VALUE` (repeatable) now reaches the guest process environment, and `RunSpec.env` carries the same pairs from the server. Validation is identical on both sides and runs before any image, store or VM work: name `[A-Za-z_][A-Za-z0-9_]*`, no NUL or newline in a value, at most 32 entries, at most 4 KiB of `NAME=VALUE` bytes, duplicate names refused. With no `--env`, the guest environment is byte-for-byte the image default. `PATH` may be overridden; the helper never silently drops it.

The channel is explicitly **not** a secret channel: the helper's argv is visible to `ps`, and the README, the architecture doc and M003 all say so. Provider credentials stay in the read-only seed directory.

## Requirements and evidence

| Requirement (plan §4, §5, §11) | Evidence |
|---|---|
| `--env NAME=VALUE`, repeatable, optional, split at the first `=` | `Sources/EgguiVMRuntime/GuestEnvironment.swift`; `CLI.swift`; 11 unit tests; a value containing `=` arrives intact |
| Behaviour with no `--env` is unchanged | `GuestEnvironment.imageDefault` is built from `LinuxProcessConfiguration.defaultPath`; `resolved([])` returns exactly that; the "argument vector is unchanged without environment" test |
| Name, NUL/newline, duplicate, 32-entry and 4 KiB caps refuse with `runtime_usage` before any VM work | Manual refusals all exit 64 with no `ready` line: `1BAD`, a newline value, a duplicate name, a 33rd entry, a value past the cap; exactly 4096 bytes is accepted |
| `PATH` override, default preserved when omitted | `--env PATH=/opt/bin:/usr/bin` with `sh -c` prints the requested value (a login shell `sh -l` re-sources `/etc/profile`; documented as guest behaviour) |
| No value in stderr, logs, status or probe output | Error text names only the variable; unit tests assert the value is absent; the manual refusals print no value |
| `RunSpec.env` is `Vec<(String, String)>`, one argv pair per entry, before `--` | `run_spec_appends_environment_pairs_before_the_guest_command` asserts `--env HOME=/home/agent`, `CODEGG_TUI_CONFIG=…`, `GREETING=hello world`, `PAIR=a=b=c` each as one element immediately before `--` |
| Bad values fail fast in the manager, never spawn | `a_rejected_environment_never_spawns_the_helper`; `environment_validation_mirrors_the_helper` |
| `probe` and `start` unchanged with an empty env | Both pass `env: Vec::new()`; `run_spec_argument_vector_is_unchanged_without_environment` |

Commands actually run:

```sh
cd runtime/eggui-vm && swift build -c release && swift test        # 81 tests in 9 suites, 0 failures
cd runtime/eggui-vm && ./scripts/build.sh                          # ad-hoc sign, only virtualization entitlement
cd runtime/eggui-vm && EGGUI_VM_IT=1 swift test                    # 81 tests, real-VM cases included
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1  # 30 passed at the time
cargo fmt --all -- --check                                         # exit 0
cargo clippy --workspace --all-targets -- -D warnings              # clean
```

Real-VM transcript (signed release helper, `alpine:3.20`):

```text
--env EGGUI_TEST_VALUE='hello=world from the guest'  → guest prints value=[hello=world from the guest]
--env EGGUI_TEST_VALUE='hello world'                 → hello world
never-set variable                                   → unset=[]
--env PATH=/opt/bin:/usr/bin, sh -c                  → /opt/bin:/usr/bin
```

The real-VM suite later grew to 88 tests (four gated cases) with the M002 writable-layer work and stayed green.

## Files

Helper: `GuestEnvironment.swift` (new), `CLI.swift`, `Runtime/Runtime.swift`, `Runtime/Runner.swift`, `README.md`, `GuestEnvironmentTests.swift` (new), `CLITests.swift`, `IntegrationTests.swift`.

Server: `crates/eggui-server/src/coding/runtime_manager.rs` (`MAX_ENV_ENTRIES`, `MAX_ENV_BYTES`, `RunSpec.env`, `arguments()`, `validate_env`, four tests), `crates/eggui-server/src/coding/supervisor.rs` (empty env at `start` and `probe`).

Docs: `architecture/coding-workspaces.md` — one new "Guest environment" section.

## Freed contract for M003

- Flag: `--env NAME=VALUE`, repeatable, only on `run`; the inline `--env=NAME=VALUE` form also parses.
- `RunSpec.env: Vec<(String, String)>`; empty reproduces the image default.
- Caps: 32 entries, 4096 bytes of `NAME=VALUE` (UTF-8), duplicate names refused.
- The values M003 needs — `CODEGG_TUI_CONFIG`, `CODEGG_DAEMON_HOME`, `HOME` — are non-secret configuration and travel this way; the provider key never does.
- A newer manager with an older helper fails loudly with `runtime_usage` rather than silently dropping configuration.

## Known limits

- The guest's login shell re-sources `/etc/profile`; a `PATH` override is visible to a non-login shell and may be rewritten by a login shell. That is image behaviour, not the helper's.
- The flag is not a secret channel by design. There is no environment file, no inheritance from the host and no `--env-from-host`.

## Recommendation

`closed`. The guest-environment contract exists, is validated on both sides, is documented with its secret rule, and is proven against a real VM. Coding M003 consumed it without change.
