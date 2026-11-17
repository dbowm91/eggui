# Coding M009 — Workspace file and shell tools

Status: **closed**, 2026-11-16. [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md)
accepted 2026-11-16. All six work packages are implemented: `coding/tools.rs`,
the supervisor file tools and one-shot `exec`, the six definitions and dispatch,
the `workspace` activity phase, docs and the [closure record](../../closure/coding/009-status.md).
No migration, so `SCHEMA_VERSION` stays 36. Post-line milestone after M001–M008.

Repository baseline: `e13c093` (schema 36). Implemented on `52b41af` with the
Attachments M005 work uncommitted in the same tree; the M009 diff is additive on
top and preserves Coding M001–M008 behavior, `build_software`, the workspace
manager and every existing route.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Applicable
ADRs: [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md) (this line),
[ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(workspaces, one coarse tool — §5 superseded),
[ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md) (the VM helper),
[ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md)
(untrusted file content), [ADR-0020](../../adrs/ADR-0020-owner-bot-capability-grants.md)
(the Rule of Two). Process: [planning process](../../003-planning-process.md) §2.

Primary class: capability (work execution inside an existing sandbox).

## 1. Objective

The harness can read, write, search and execute inside a coding workspace. Today
it can only delegate a whole turn to CodeGG through `build_software`; it cannot
inspect a file it just produced, fix one line, run a formatter, diff two
revisions, or do any non-code task that happens to live in a workspace.

This milestone adds six tools — `workspace_list`, `workspace_read`,
`workspace_write`, `workspace_edit`, `workspace_search`, `workspace_exec` — with
a closed surface, hard budgets and no host execution. File tools are host-side
through the existing `WorkspacePaths` guard and work while the VM is stopped;
`exec` reuses the check runner's one-shot guest pattern.

Why it is not "just expose the workspace routes": those routes are owner-only UI
actions with no provider-facing schema, no per-run budget, no untrusted-content
wrapping and no typed busy semantics. A model-callable tool needs all four.

## 2. Readiness and dependencies

HARD: Coding M002 (workspace store and supervisor, closed), Coding M001 (helper,
conditionally closed — release signing is Coding 007), [ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md)
accepted.

INTERFACE: `WorkspaceSupervisor` (`crates/eggui-server/src/coding/supervisor.rs`),
`WorkspacePaths` and `list_directory` (`crates/eggui-server/src/coding/workspace.rs`),
`RunSpec` (`crates/eggui-server/src/coding/runtime_manager.rs`),
`check_runner` (`crates/eggui-server/src/coding/check_runner.rs`),
`ToolAvailability` and `run_tool_definitions` (`crates/eggui-server/src/main.rs`),
`execute_tool_calls` (`main.rs:9949`), `ToolActivity` events. The tool catalog
([Tools M001](../tools/001-tool-catalog-and-settings.md)) registers each tool and
can disable it; if the catalog is not yet implemented, the tools use a new
`ToolAvailability.workspace_tools_allowed` flag and gain the per-tool toggle when
the catalog lands.

SOFT: Coding M003/M004 (conditionally closed) for a workspace created by a
`build_software` call; Coding M005's guest environment for `HOME` and proxy
variables.

OPERATIONAL: a macOS 26 Apple silicon host with a ready runtime and pinned
coding image; a fixture helper for tests; a browser gate.

## 3. Inspected current-state evidence

- `WorkspacePaths::new(root)` plus `resolve` (`coding/workspace.rs:205`) and
  `resolve_existing` (`:250`) already refuse `..`, absolute paths and symlink
  escapes. `list_directory` (`:281`) returns bounded entries with a `truncated`
  flag.
- `WorkspaceSupervisor::files` (`supervisor.rs:1381`) and `delete_files`
  (`:1423`) take the per-workspace `try_lock`, refuse a `deleting` workspace and
  resolve through the guard. There is no read/write tool.
- `run_check_once` (`supervisor.rs:1076`) is a one-shot guest exec: it validates
  the script path, clears `.eggui-check/`, builds a `RunSpec`, runs the helper,
  then reads bounded stdout/stderr/exit files (`check_runner.rs:147-172`,
  `MAX_STDOUT_BYTES = 64 * 1024`). It requires
  `workspace.kind == CHECK_WORKSPACE_KIND` and forces the offline network mode.
- `RunSpec.command: Vec<String>` (`runtime_manager.rs:206-225`) is the single
  guest process per helper; there is no persistent shell and no PTY.
- `build_software` is defined at `main.rs:5533` and dispatched in
  `execute_tool_calls`; `run_tool_definitions` (`main.rs:5289`) assembles the
  provider tool list from `ToolAvailability` (`main.rs:5246`).
- `ToolActivity` already carries a bounded human-facing `label`
  (`crates/eggui-core/src/lib.rs:87-99`), so workspace calls can reuse the
  existing activity surface with no new event.
- No tool named `workspace_*` exists; a grep over the server returns zero
  definitions.

## 4. Invariants and non-goals

Invariants:

- Every path resolves through `WorkspacePaths`; symlinks, `..`, absolute paths,
  NUL bytes and non-UTF-8 names are refused with a typed error. No tool ever
  accepts or returns a host path.
- File tools work on a stopped workspace and are refused while the workspace is
  `deleting`; `exec` requires a running or startable runtime.
- `exec` runs one guest command through the helper with the workspace mount and
  the workspace's `coding_network_mode`; it never runs a host process, never
  opens a PTY and never leaves a VM after the call.
- The model cannot supply an interpreter, environment variable, host path or
  shell redirection target: `exec` takes `argv`, an optional workspace-relative
  `cwd` and a timeout; the server builds the wrapper.
- Per run: at most 24 workspace calls, 256 KiB read, 12 execs, 10 minutes of exec
  time, 64 KiB per output stream, 4 MiB written. Exhaustion returns a typed tool
  error and never fails the run.
- Output is bounded, sanitized and marked untrusted; no provider secret, host
  path or `.eggui-exec` internals appear in a tool result.
- The workspace lock is respected: a call during a CodeGG turn returns
  `workspace_busy` with retry guidance, never blocks the run indefinitely.
- Cancellation kills the helper and removes the generated script and output
  directory; a cancelled exec produces no tool result.

Non-goals:

- A persistent shell, PTY, background processes, port forwarding or a dev server.
- Host execution, a host shell, `sandbox-exec`, or any fallback when the runtime
  is unavailable.
- Replacing `build_software`, mirroring CodeGG's internal tools, or adding
  patch/LSP/IDE semantics.
- Editing files outside the workspace, including the attachment store and the
  data directory.
- Package-manager UI, git UI, or a file browser beyond the tool results.
- Multi-workspace operations in one call.

## 5. Expected changes

### 5.1 Tool surface

Six functions in `run_tool_definitions`, gated by a new
`ToolAvailability.workspace_tools_allowed`:

| Tool | Arguments | Result |
|---|---|---|
| `workspace_list` | `path?`, `depth?` (1–3) | bounded entries: name, kind, bytes, modified; `truncated` |
| `workspace_read` | `path`, `offset?`, `limit?` | text or a binary refusal; `truncated`, `bytes`, `sha256` |
| `workspace_write` | `path`, `content`, `mode?` (`create`\|`overwrite`\|`append`) | bytes written, `created`; refuses overwrite unless stated |
| `workspace_edit` | `path`, `old`, `new`, `replace_all?` | replacements, `sha256` before/after; fails on zero or ambiguous matches |
| `workspace_search` | `pattern`, `glob?`, `max_results?` | matches with path, line, bounded excerpt; `truncated` |
| `workspace_exec` | `argv` (1–32), `cwd?`, `timeout_ms?` | `exit_code`, `stdout`, `stderr`, `timed_out`, `truncated`, `digest` |

- `workspace_read` refuses a file with a NUL byte in the first 8 KiB
  (`binary_file`); `offset`/`limit` are byte offsets, capped at 128 KiB per call.
- `workspace_search` is a literal substring or a bounded regex over UTF-8 files,
  skipping files over 1 MiB and binary files; at most 200 matches and 16 KiB.
- `workspace_exec` defaults to 120 s and caps at 300 s; `argv` is passed to the
  guest as an argument vector, never interpolated into a shell string.

### 5.2 File operations

- A new `coding/tools.rs` owns argument parsing, path resolution, bounds and
  result shaping. It calls the supervisor, not the filesystem directly, so the
  lock and the missing-files handling stay in one place.
- `WorkspaceSupervisor` gains `read_file`, `write_file`, `edit_file` and
  `search_files` beside `files`/`delete_files`. Each takes the same `try_lock`,
  marks the workspace active and touches `last_used_at_ms` on success.
- `write_file` writes to a temp file in the same directory, fsyncs, renames, and
  only then updates the size; a failed write leaves the old file intact.
- `edit_file` reads the file, requires exactly one match unless `replace_all`,
  writes through the same temp-and-rename path, and returns both digests.

### 5.3 One-shot exec

- `WorkspaceSupervisor::run_command_once(workspace, argv, cwd, timeout)` is a
  sibling of `run_check_once` with four differences: it accepts a coding
  workspace, it uses the workspace's network mode instead of offline, it writes
  the wrapper under `.eggui-exec/<uuid>/`, and it returns the same bounded
  `CheckRunOutput` shape.
- The wrapper is server-authored and writes its capture files by absolute path:
  `cd <cwd> && "$@" > /workspace/.eggui-exec/<uuid>/stdout 2> /workspace/.eggui-exec/<uuid>/stderr; printf %s $? > /workspace/.eggui-exec/<uuid>/exit`,
  invoked as `/bin/sh -c <script> -- <argv...>`. Paths are single-quoted and
  validated; `argv` is passed positionally so no model text reaches the script
  body. The host reads the three files through `WorkspacePaths` after the helper
  exits.
- The output directory is removed before the call and after the result is read;
  the script file is removed on every path including timeout and cancellation.
- The helper is stopped when the call ends, matching the check runner's "the VM
  does not outlive the run" rule.

### 5.4 Availability and budgets

- Ordinary chat: available when the conversation has a live workspace.
- Scheduled runs: available when the run can procure a workspace under the
  existing scheduled-coding rules.
- Bots: available in the bot's own workspace only.
- Deep research: never.
- The tool catalog can disable any of the six individually; a disabled tool is
  absent from the schema and refused at dispatch. `workspace_exec` is expected to
  be the first tool an owner turns off.
- Budgets are per run and counted in the tool loop; a `workspace_busy` result
  does not consume an exec but does consume a tool call.

### 5.5 Activity and errors

- Every call emits the existing `ToolActivity` label (`workspace_read
  docs/readme.md`, `workspace_exec npm test`), bounded to 120 characters and
  stripped of control characters.
- Typed errors: `workspace_unavailable`, `workspace_busy`, `workspace_not_found`,
  `workspace_path_invalid`, `workspace_too_large`, `binary_file`,
  `edit_no_match`, `edit_ambiguous`, `exec_timeout`, `exec_failed`,
  `budget_exhausted`.

## 6. Ordered work packages

- WP1 — `coding/tools.rs`, argument parsing, bounds, typed errors, unit tests
  against a temp workspace with the real guard.
- WP2 — supervisor `read_file`/`write_file`/`edit_file`/`search_files`, lock and
  missing-file semantics, temp-and-rename, tests.
- WP3 — `run_command_once`, wrapper generation, output capture, timeout,
  cancellation, network mode, fixture-helper tests.
- WP4 — tool definitions, `ToolAvailability`, dispatch, activity labels, budget
  accounting, definition/dispatch tests.
- WP5 — web: activity rendering and any tool-chip text; no new component unless
  the existing chip cannot render the labels.
- WP6 — docs, roadmap, registry, closure.

## 7. Crash, cancel, error and concurrency semantics

- A file write commits by rename; a crash leaves the old file or the new one.
- A cancelled run kills the helper, removes `.eggui-exec/<uuid>/`, and returns no
  tool result; the run records `Cancelled` as today.
- A helper that fails to boot returns `workspace_unavailable` with a bounded
  diagnostic; it never falls back to host execution.
- Two calls on one workspace serialize on the existing `try_lock`; the second
  returns `workspace_busy` rather than queueing behind a long CodeGG turn.
- A workspace deleted mid-call makes the next call `workspace_not_found`; an
  in-flight exec is stopped with the helper.
- A timeout returns `exec_timeout` with the partial bounded output and the exit
  code `-1`; it does not fail the run.

## 8. Migration and compatibility

No schema. No route change. `build_software` and the workspace manager are
unchanged. An older web build ignores the new activity labels. The tools are not
advertised when no workspace exists, so a conversation that never used coding
sees an unchanged tool list. The provider-facing tool names are new and cannot
collide with an existing tool.

## 9. Focused tests

- Guard: `../etc/passwd`, an absolute path, a symlink to outside the root, a NUL
  byte and a non-UTF-8 name are all refused; a valid nested path resolves.
- List: depth cap, entry cap, `truncated`; a missing path is `workspace_not_found`.
- Read: text round-trip, byte offset/limit, 128 KiB cap, binary refusal, digest.
- Write: create, overwrite refusal, append, atomic replace on a failed write,
  4 MiB cap, parent directories created only inside the root.
- Edit: single match, zero matches, ambiguous matches, `replace_all`, digest
  change, no partial write on failure.
- Search: literal and regex, glob filter, 200-match and 16 KiB caps, binary skip,
  1 MiB skip.
- Exec: exit 0 and non-zero, stdout/stderr caps, timeout, cancellation, network
  mode passthrough, cwd confinement, argv with spaces and quotes, no shell
  interpolation, output sanitization.
- Busy: a call during a held lock returns `workspace_busy`; a call during a
  `deleting` workspace returns `workspace_not_found`.
- Budgets: the 25th call and the 13th exec return `budget_exhausted`; the run
  still completes.
- Definitions: the six tools appear only under the allowed availability matrix;
  deep research never sees them.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`. Browser gate: in a conversation with a workspace, ask the agent to create
`notes/todo.md`, read it back, search for a phrase, and run
`/bin/sh -c 'printf hello'`; confirm the activity labels, the results and that
the file exists in the workspace manager. Restart evidence: a file written before
a restart is readable after it; a stopped workspace still serves file tools.

## 11. Documentation

`architecture/coding-workspaces.md` gains the tool surface, the host-side file
boundary, the one-shot exec contract, the budgets and the network-mode rule.
`plans/001-terminology-and-domain-model.md` gains **workspace tool** if the UI
uses the term. The coding roadmap and registry are updated. The closure record
records the exec latency measurement that decision 3 of ADR-0021 requires.

## 12. Acceptance criteria

- Six tools, closed surface, advertised only where ADR-0021 allows.
- Every path confined; no host execution; no host path in a result.
- File tools work on a stopped workspace; exec runs in the VM and stops it after.
- Budgets and typed errors behave; a busy workspace never hangs a run.
- Exec p95 is at most 5 s on the qualification host, or the milestone stops for
  re-scoping to a persistent guest channel.
- All gates pass.

## 13. Stop conditions

Stop for: any host process execution; a path escape; an unbounded read, write or
exec; an exec without a timeout; a provider secret or host path in a result; a
cancelled run that leaves a VM or a script; exec p95 above 5 s; a tool that
weakens the workspace network-mode control; a change to `build_software`
semantics.

## 14. Closure and handoff

Closure requires `plans/closure/coding/009-status.md` with a
requirements-to-evidence matrix, exact commands and results, a browser capture of
the four call kinds, the exec latency measurement, the path-escape negatives and
known risks (host-side file tools trust the guard; one-shot exec has no
persistent state; provider keys remain readable in the VM). Then update the
coding roadmap and registry, and inspect Integration M014/M015 and Attachments
M005 for readiness.
