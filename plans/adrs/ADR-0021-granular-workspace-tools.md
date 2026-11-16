# ADR-0021 — Granular workspace file and shell tools

Status: **accepted**, 2026-11-16 (owner decision: general file and shell tools are
part of the harness). Authorizes
[Coding M009](../implementation/coding/009-workspace-file-and-shell-tools.md).
[ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md) was amended
to correct the recorded intent, so its originally worded "one coarse delegation
tool" clause and the matching coding-roadmap known limit no longer describe the
intended surface; this ADR implements the corrected direction. The tool catalog
([ADR-0024](ADR-0024-owner-tool-catalog.md)) makes each tool individually
disableable.

Related: [ADR-0018](ADR-0018-own-vm-runtime-helper.md) (the VM helper),
[ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md) (untrusted file
content), [ADR-0020](ADR-0020-owner-bot-capability-grants.md) (the Rule of Two
and grants).

## Context

[ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md) decision 5
recorded the milestone as exposing `build_software`, "not file, patch or shell
tools". Read as a durable prohibition, that was wrong: the clause existed to keep
the per-turn schema small and to avoid mirroring CodeGG's coding-specific surface,
not to deny the agent general work tools. The owner corrected the intent on
2026-11-16, and ADR-0017 now carries an amendment saying so.

The work-tool research pass of 2026-11-16 changes the premise. The harness can
read, search, remember and schedule, but it cannot change anything outside its
own database. Every ordinary task that is not a code generation — reorganize a
folder, inspect a generated report, run a formatter, diff two files, check a
build — has no path at all. The coding workspace already exists, already has a
confined path guard (`WorkspacePaths`), and already runs one-shot guest commands
for bot checks (`run_check_once`). The missing piece is a tool surface, not a new
sandbox.

Two boundary questions decide the design.

**File operations do not need a running VM.** The workspace root is a host
directory under the data directory; the workspace manager already lists and
deletes files there through `WorkspacePaths`. Reading and writing files through
the same guard is not "host code execution" — it is the existing workspace file
API, exposed to the model. The VM is required only to *execute* code.

**Execution does need the VM.** `RunSpec.command` runs one guest process per
helper. There is no persistent shell, and a second exec while CodeGG holds the
helper must not race it. The existing check runner already solves the bounded
one-shot case: a generated script, file-based stdout/stderr/exit capture, a
timeout, 64 KiB caps, and a digest.

The alternatives are unattractive. A host shell behind `sandbox-exec` is
deprecated, undocumented, non-nestable, and cannot contain a process the harness
did not sign. A persistent guest agent is the better long-term answer but is new
software in the image and a new protocol to maintain. A full IDE toolset is scope
drift toward the coding harness ADR-0017 rejected.

## Decision

1. **Granular workspace tools are authorized, and only inside a workspace.** The
   tool family operates on one workspace's root and never on an arbitrary host
   path. Every path is resolved through `WorkspacePaths`; symlinks, `..`,
   absolute paths and escape attempts are refused. There is no host fallback and
   no "open a folder" action.
2. **File tools are host-side and do not require a running VM.** `list`, `read`,
   `write`, `edit` and `search` operate on the workspace root through the
   existing guard. They work while the VM is stopped and are refused while the
   workspace is deleting.
3. **`exec` is a bounded one-shot guest command.** It reuses the check runner's
   pattern: a generated wrapper script under `.eggui-exec/`, one helper VM with
   the workspace mount, file-based bounded output, a wall-clock timeout, and the
   workspace's configured network mode. A persistent guest shell is future work
   and would need a new ADR.
4. **The surface is closed and budgeted.** At most six tools; per run at most 24
   workspace calls, 256 KiB read, 12 execs, 10 minutes of exec time, and 64 KiB
   per output stream. Budget exhaustion returns a typed tool error and never
   fails the run.
5. **No model-authored shell semantics beyond one command line.** `exec` takes an
   argument vector plus an optional working directory and timeout; the server
   builds the wrapper. The model cannot inject host paths, environment variables
   or a different interpreter.
6. **The workspace network mode is the egress control.** `exec` follows the
   workspace's `coding_network_mode` (`allow`, `proxy`, `offline`). Offline is a
   real control, not a suggestion.
7. **Bots use their own workspace.** The tools are advertised to a bot in its own
   workspace only. They are workspace-local actions and are not [C]-leg
   capabilities under ADR-0020; egress remains governed by decision 6.
8. **Deep research never receives them.** Deep research is retrieval-only.
9. **CodeGG remains the coding delegate.** These tools are for file and command
   work in a workspace; they do not replace `build_software`, do not mirror
   CodeGG's internal toolset, and do not make EggUI a coding harness.

## Consequences

- The agent can inspect and modify a workspace without delegating a whole turn to
  CodeGG. Ordinary work that previously had no path becomes possible.
- `exec` latency is boot-bound: one VM start per command. The plan must measure
  it and stop if p95 exceeds 5 seconds on the qualification host.
- The workspace becomes a general work sandbox, so its network mode and its
  provider-key residual risk (ADR-0017: keys are readable inside the VM) now
  apply to a shell the model can drive. This is a real widening of an existing
  risk, recorded rather than hidden.
- A file the agent reads from the workspace is untrusted content. It is wrapped
  as data and never as instructions, like every other external source.

## Affected subsystems

Coding (workspace supervisor, path guard, check-runner reuse, tool handlers),
Chat (tool advertisement and activity), Bots (their workspace), Settings (the
network mode already exists), and the export/backup rules (workspace files are
not exported; artifacts and Library assets are).

## Alternatives considered

1. **Keep the coarse-only contract.** Safe, but leaves the harness unable to do
   ordinary file work. Rejected as the destination; retained as the fallback.
2. **Host shell behind `sandbox-exec`.** Rejected: deprecated since 2016, no
   replacement for unsigned CLI processes, non-nestable, and weaker than the VM
   already shipped.
3. **Persistent guest agent.** The better long-term design; too much new surface
   for this milestone. Deferred with a named trigger (exec p95 above 5 s).
4. **Full IDE toolset (patches, LSP, ports, background jobs).** Rejected: scope
   drift toward a second coding harness, and CodeGG already owns that loop.
5. **Bounded one-shot exec plus host-side confined file tools (chosen).** The
   smallest design that makes the workspace usable for work.

## Compatibility

No schema. No existing route changes. `build_software` is unchanged. A workspace
with no tools behaves exactly as today. The tools are additive provider
functions, gated by `ToolAvailability` and by the presence of a live workspace.
An older web build ignores the new activity labels.

## Residual risks

- A shell in a VM with network access can reach anything the VM can reach,
  including the provider keys in the workspace home. ADR-0017 already accepted
  that for CodeGG; this ADR extends it to a model-driven command. Offline mode is
  the mitigation, not a guarantee.
- File tools are host-side. A bug in the path guard is a host filesystem bug, not
  a VM-contained one. The guard is the boundary and needs its own negative tests.
- One-shot exec is slow and stateful only through the filesystem; a command that
  expects a persistent environment will fail. That is a documented limit, not a
  defect to paper over.
