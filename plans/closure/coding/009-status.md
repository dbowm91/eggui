# Coding 009 — Workspace file and shell tools: closure record

Status: **closed**, 2026-11-16. Six provider-facing tools operate on one coding
workspace: `workspace_list`, `workspace_read`, `workspace_write`,
`workspace_edit`, `workspace_search` and `workspace_exec`. The five file tools
are host-side through `WorkspacePaths` and work on a stopped workspace; `exec` is
a bounded one-shot guest command that never falls back to the host. No schema
change: `SCHEMA_VERSION` stays 36. The exec latency gate passed on a real VM:
**p95 640 ms**, against a 5 s ceiling.

Plan: [009-workspace-file-and-shell-tools](../../implementation/coding/009-workspace-file-and-shell-tools.md).
Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Authority:
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md) (accepted
2026-11-16), with [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(amended), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md),
[ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md) and
[ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md).

Baseline: `52b41af` with the Attachments M005 work uncommitted in the same tree.
The M009 diff is additive on top; M005's `documents` feature,
`ToolAvailability.documents_allowed`, its handlers and its tests are untouched.

## What changed

| Area | Change |
|---|---|
| Tool surface | `crates/eggui-server/src/coding/tools.rs` (new): six names, argument parsing, every bound, typed errors, result shaping, the exec wrapper and capture reader, activity labels. |
| File operations | `crates/eggui-server/src/coding/supervisor.rs`: `begin_file_operation`, `list_workspace_tree`, `read_workspace_file`, `write_workspace_file`, `edit_workspace_file`, `search_workspace_files`. Same `try_lock`, active marker, `deleting` refusal and `last_used_at_ms` touch as the M002 file API. |
| One-shot exec | `run_command_once` + `execute_exec` in the supervisor: `.eggui-exec/<uuid>/`, the server-authored `/bin/sh -c <wrapper> -- <argv…>` launch, the workspace network mode, a wall-clock timeout, cancellation, and removal of the capture directory on every path. |
| Availability | `ToolAvailability.workspace_tools_allowed`, resolved once at dispatch from `live_coding_workspace_for_conversation` (kind `coding`, not `deleting`, coding not disabled, never deep research, never while finalizing). |
| Definitions and dispatch | Six definitions in `run_tool_definitions`; a dispatch branch before the plugin prefix; `handle_workspace_tool` owns the 24-call budget, the activity row and the error body. |
| Activity | Phase `workspace`, label `read docs/readme.md` / `exec npm test`, 120 chars, one line. |
| Web | `WorkPanel.svelte` gains the `Workspace` chip beside `Coding`; two component tests. No new component. |
| Tests | `coding/tools_tests.rs` (new, 25 tests + 1 ignored live measurement), two definition/dispatch tests in `main.rs`, two component tests, one browser spec. |
| Dependency | `regex = "1"` (already in the lock graph as a transitive package; now a direct dependency for `workspace_search`). |
| Docs | `architecture/coding-workspaces.md` (tool surface, file boundary, exec contract, budgets, network rule, limits), `plans/001-terminology-and-domain-model.md` (**workspace tool**), roadmap, registry, this record. |
| Unchanged | `SCHEMA_VERSION = 36`, no migration, no route change, `build_software` semantics, the workspace manager, the network-mode control, the M005 documents line, the bot check workspace. |

Schema delta: **none**.

## Requirements-to-evidence matrix

### Plan §4 invariants

| Invariant | Evidence |
|---|---|
| Every path resolves through `WorkspacePaths`; symlinks, `..`, absolute paths, NUL and non-UTF-8 names refused | `tools_tests::guard_refuses_escapes_and_accepts_a_nested_path`; the negatives are listed below. The guard itself is M002's and keeps its own tests (`coding::workspace::tests::path_guard_*`). |
| No tool accepts or returns a host path | The dispatch test asserts the result has no workspace id and no temp-directory prefix; the browser spec asserts no `coding/workspaces` text in the activity panel or in the tool results. `read_exec_output` returns only the three capture fields. |
| File tools work on a stopped workspace; refused while `deleting` | `file_tools_work_on_a_stopped_workspace` (row stays `stopped`, `running_count == 0`), `a_file_written_before_a_restart_is_readable_after_it`, `a_held_lock_a_coding_turn_and_a_deleting_row_are_busy` (`workspace_not_found`). |
| `exec` runs one guest command with the workspace mount and the workspace's `coding_network_mode`, never a host process, no PTY, no leftover VM | `exec_runs_one_guest_command_and_stops_the_vm`, `exec_caps_cwd_and_honours_the_network_mode` (Settings `offline` → helper `--network none`; argv log), `exec_timeout_stops_the_vm_and_keeps_partial_output` (`running_count == 0`), `exec_reports_unavailable_without_a_runtime` (no host fallback). Live: the latency test writes its capture through the guest and reads it back with the host. |
| The model cannot supply an environment variable, a host path or a redirection target; the server builds the wrapper | `exec_wrapper_keeps_arguments_out_of_the_script_body` (exact wrapper text, `"$@"` only, `'\''` escaping); `parse_exec` rejects a bad vector before any VM; there is no `env` argument in the definition. |
| Budgets: 24 calls, 256 KiB read, 12 execs, 10 min, 64 KiB per stream, 4 MiB written; exhaustion is a typed error and never fails the run | `budgets_stop_at_the_documented_limits`, `read_caps_one_call_at_128_kib`, `exec_output_is_bounded_and_refuses_symlinks`, `edit_refuses_before_writing_when_the_run_budget_is_short`, and the dispatch test's 25th-call `budget_exhausted`. |
| Output bounded, sanitized, marked untrusted; no secret, host path or `.eggui-exec` internal | Every result carries `"untrusted": true`; streams are control-character-stripped and capped; the capture directory is removed before the result is returned; the browser spec asserts the result JSON. |
| A busy workspace returns `workspace_busy` and never blocks the run | `a_held_lock_a_coding_turn_and_a_deleting_row_are_busy`, `exec_is_busy_behind_a_running_coding_helper`; note `is_active` (held by a CodeGG turn) is checked before the lock, so a turn's long hold is a refusal, not a queue. |
| Cancellation kills the helper, removes `.eggui-exec/<uuid>/` and produces no tool result | `exec_cancellation_stops_the_vm_and_returns_no_result`; `DispatchError::Cancelled` returns `None` from the handler, so `execute_tool_calls` returns without a tool message. |

### Plan §5 surface

| Requirement | Evidence |
|---|---|
| Six functions, gated by `workspace_tools_allowed` | `workspace_tools_are_advertised_only_with_a_workspace` (exact six, in order; absent when the flag is false; absent in deep research even when the flag is set; additive beside `build_software`). |
| `list`: `path?`, `depth?` 1–3, bounded entries, `truncated` | `list_is_bounded_and_reports_depth` (200-entry cap, depth clamp, missing path `workspace_not_found`). |
| `read`: `path`, `offset?`, `limit?`, binary refusal, `truncated`, `bytes`, `sha256` | `read_returns_digest_and_continuation_offsets`, `read_caps_one_call_at_128_kib`. |
| `write`: `path`, `content`, `mode?`; creates parents inside the root; atomic | `write_modes_refuse_and_replace_atomically`, `a_failed_write_leaves_the_old_file_intact`. |
| `edit`: exactly one match unless `replace_all`; both digests; no partial write | `edit_requires_exactly_one_match_and_writes_nothing_on_failure`, `edit_refuses_before_writing_when_the_run_budget_is_short`. |
| `search`: literal or regex, glob, 200 matches, 16 KiB, skip >1 MiB and binary | `search_handles_literal_regex_glob_and_bounds`, `search_caps_excerpts_and_skips_large_files`. |
| `exec`: argv 1–32, `cwd?`, `timeout_ms?` 120 s default / 300 s cap, `exit_code`, `stdout`, `stderr`, `timed_out`, `truncated`, `digest` | `argument_contract_is_closed` (clamps 5 → 1000 ms, 1e7 → 300000 ms; rejects empty, non-string, NUL, 33 entries, non-numeric timeout), `exec_output_is_bounded_and_refuses_symlinks`, `exec_runs_one_guest_command_and_stops_the_vm` (argv with spaces and a quote), `exec_timeout_*`. |
| Activity label per call, bounded and control-free | `activity_labels_are_one_line_and_bounded`, plus the browser spec's `Workspace` chip and four labels. |
| Typed error list | `WorkspaceToolError::code()`; asserted for `workspace_busy`, `workspace_not_found`, `workspace_path_invalid`, `workspace_exists`, `binary_file`, `edit_no_match`, `edit_ambiguous`, `budget_exhausted`; `exec_timeout` is a result field; `workspace_unavailable`, `workspace_too_large`, `workspace_failed` and `exec_failed` are mapped in the same enum. |

### Plan §12 acceptance

| Criterion | Status |
|---|---|
| Six tools, closed surface, advertised only where ADR-0021 allows | **met** (definition + dispatch tests, browser spec) |
| Every path confined; no host execution; no host path in a result | **met** (negatives below; argv-log and capture assertions) |
| File tools work on a stopped workspace; exec runs in the VM and stops it after | **met** (supervisor tests; live measurement) |
| Budgets and typed errors behave; a busy workspace never hangs a run | **met** |
| Exec p95 ≤ 5 s on the qualification host | **met**: p95 640 ms (cold 2,017 ms) |
| All gates pass | **met** (below) |

## Path-escape negatives

Every one is refused before any file IO (`guard_refuses_escapes_and_accepts_a_nested_path`):

| Attempt | Result |
|---|---|
| `../etc/passwd` | `workspace_path_invalid` |
| `/etc/passwd` (absolute) | `workspace_path_invalid` |
| `notes/\0todo` (NUL) | `workspace_path_invalid` |
| final-component symlink to `/etc/passwd` | `workspace_not_found` (never followed) |
| symlinked intermediate (`etc` → `/etc`) | `workspace_path_invalid` |
| symlink as a write target | `workspace_path_invalid` |
| `../escape.txt` as a write target | `workspace_path_invalid`; no file outside the root |
| non-UTF-8 file name | not advertised in a listing (APFS refuses to create the name at all; the listing assertion runs where the filesystem allows it) |
| `cwd: "../etc"` on exec | `workspace_path_invalid`, no VM started (argv log absent) |
| capture file replaced by a symlink | read as empty, never followed |
| a guest-written absolute path in stdout | plain text in the bounded result |

## Exec latency (ADR-0021 decision 3)

Run on the qualification host: macOS 26.6.2 arm64, the installed `eggui-vm`
0.1.1 runtime, the node qualification image in the image store, one command
(`/bin/echo "hello from the guest"`) per fresh VM, the workspace warm after the
first call.

```text
cold: 2017 ms
warm 1: 640 ms
warm 2: 432 ms
warm 3: 434 ms
warm 4: 434 ms
warm 5: 427 ms
cold 2017 ms; warm samples [427, 432, 434, 434, 640]; p50 434 ms; p95 640 ms
```

p95 is the nearest-rank value of five warm samples. The gate is 5,000 ms, so the
milestone does **not** stop for a persistent guest channel. The cold sample
includes creating `home.ext4` on the first boot; a fresh clone appeared in the
shared image store during the run, which confirms a real VM booted.

Reproduce with:

```text
EGGUI_LIVE_RUNTIME_DIR=$HOME/.local/share/eggui/coding/runtime \
  cargo test -p eggui-server --bin eggui \
  coding::tools_tests::live_exec_latency_measurement \
  -- --ignored --nocapture --test-threads=1
```

## Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 981 passed, 0 failed, 4 ignored (four binaries: 14 + 27 + 745 + 195) |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 71 files, 858 tests passed |
| `npm --prefix web run build` | built (pre-existing >500 kB chunk warning) |
| `EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 npx playwright test workspace-tools.spec.ts` (from `web/`) | 2 passed |

The browser spec runs the real app: a chat with a mock provider writes
`notes/todo.md`, reads it back, searches for `hello` and lists `notes`, asserts
the `Workspace` chip and the four labels, asserts that the files API the workspace
manager reads now lists the file, asserts that every result is untrusted JSON with a
workspace-relative path and no workspace id, and asserts that a conversation
without a workspace never sees the six tools.

## Not run

- **Live-provider browser gate.** No provider credential is available in this
  environment, so a real-model transcript driving the six tools is not recorded.
  The same code is covered by the definition/dispatch tests, the tools unit tests
  and the mock-provider browser spec above.
- **A browser call to `workspace_exec`.** The E2E server runs without a coding
  runtime, and faking one would be host execution. `exec` is covered by the
  supervisor's shell-fake tests (exit code, argv, timeout, cancellation, network
  mode, unavailable) and by the live VM measurement.
- **A second restart with a real VM.** `a_file_written_before_a_restart_is_readable_after_it`
  proves the file tools are stateless across a new supervisor; a VM restart
  after an exec is M002's start/stop coverage.

## Known risks

- **Host-side file tools trust the guard.** A guard bug is a host filesystem
  bug, not a VM-contained one. The guard is M002's and carries its own negative
  tests; this milestone adds the file-operation negatives above and refuses a
  symlinked write target and a symlinked capture file.
- **One-shot exec has no persistent state.** Environment exports, background
  jobs and a warm interpreter cache do not survive between calls. That is a
  documented limit, not a defect.
- **Provider keys remain readable in the VM.** ADR-0017 accepted this for
  CodeGG; a model-driven shell widens the exposure because the model can now
  choose the command. The workspace network mode is the egress control, not a
  credential boundary; `offline` is the mitigation.
- **A busy workspace is refused, not queued.** A call during a CodeGG turn gets
  `workspace_busy` with retry guidance. A model that retries immediately can
  burn its 24-call budget, which is honest but not free.
- **`workspace_search` is line-based.** A literal pattern containing a newline
  never matches, because the unit of a match is a line; the result's `line`
  field has no meaning for a multi-line expression.
- **The exec wrapper's cwd is validated and quoted**, but the guest shell still
  runs with the workspace mounted read-write and `HOME=/workspace`; an exec can
  overwrite any workspace file, including a `checks/` script a bot later runs.

## Deviations and assumptions

1. **Two error codes beyond the plan's §5.5 list**: `workspace_exists` (a
   `create` over an existing file) and `workspace_failed` (a file I/O failure).
   Reusing `workspace_path_invalid` for either would be misleading. `exec_failed`
   is reserved for exec setup/capture failures.
2. **`workspace_search` takes an optional `literal` flag.** The plan lists only
   `pattern`, `glob?` and `max_results?` but asks for "a literal substring or a
   bounded regex" without saying how to choose. `pattern` is a regex; `literal:
   true` forces exact text, and an invalid expression returns `argument_invalid`
   with that remedy.
3. **Availability requires a workspace that already exists.** The plan's §5.4
   says a scheduled run is available "when the run can procure a workspace under
   the existing scheduled-coding rules"; the tools never allocate one. A
   scheduled or bot run procures it through `build_software` first, and the tools
   are advertised on the next run. This keeps §8's "not advertised when no
   workspace exists" and avoids a read-only tool creating a workspace.
4. **`exec` uses the check runner's guest environment** (`HOME=/workspace`, a
   fixed `PATH`, `LANG`) plus the proxy variables, rather than CodeGG's
   `/home/agent`. It is narrower and matches "reusing the check runner"; a
   command that needs the CodeGG home sees only the mount.
5. **"A different interpreter" is read as the wrapper's interpreter.** The
   wrapper is always `/bin/sh -c` and argv travels positionally, so model text
   never reaches the script body. `argv[0]` may of course name any guest binary —
   that is the point of the tool, and the VM is the boundary.
6. **`workspace_exec` refuses to start while a helper is live** (`has_helper`),
   in addition to the `is_active` check. One guest process per workspace is the
   M002/M008 invariant; without this a second VM could race the first on the same
   root and home image.
7. **The live latency test is `#[ignore]`d** because it boots real VMs; it is the
   only test that needs the runtime.
8. **One availability flag, not six per-tool toggles.** The tool catalog
   ([ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md), Tools M001) has not
   landed, so the six tools share `workspace_tools_allowed` exactly as the plan
   allows. When the catalog lands, each of the six gains its own toggle and the
   dispatch refusal already sits behind one check.

## Acceptance status

**Closed.** Six tools, confined paths, no host execution, bounded output, typed
budgets, a busy refusal, a passing exec latency gate and every required gate
green. The three items above are recorded as not run with their reasons.
