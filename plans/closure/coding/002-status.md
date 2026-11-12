# Coding M002 Closure — Local workspaces and the workspace manager

Status: **closed** (2026-11-12) — the workspace lifecycle works end to end against a real VM, and the probe defect is diagnosed, fixed and re-run.

Plan: [Coding M002](../../implementation/coding/002-local-vm-workspaces.md)

ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted M001 line. Schema advances 22 → 23. No commit was made.

Dependency: Coding M001 is `conditionally closed`; its helper CLI contract is frozen and M002 builds on it.

## Summary

The owner gets opaque coding workspaces that EggUI provisions without a path: schema 23 `coding_workspaces`, a `WorkspaceSupervisor` that owns helper start/stop, a per-workspace mutex, the running limit with LRU idle stop, a path guard, measurement, TTL pruning, restart reconciliation, eleven routes, seven settings, a Coding settings section and a `Workspaces` manager dialog in the owner profile menu.

Against a real VM on this host: create → start (VM `running`) → measure (2,147,483,712 bytes) → stop → delete all succeeded, with no orphan helper afterwards. A probe on a fresh workspace booted its own VM and verified `/workspace/.eggui-probe` on the host (`ok: true`, `bytes: 16`, 1,191 ms).

## Requirements and evidence

| Requirement (plan §4, §5, §11) | Evidence |
|---|---|
| Schema 23, additive, no row inserted | `crates/eggui-store/migrations/0023_coding_workspaces.sql`; `SCHEMA_VERSION = 23`; `PRAGMA foreign_key_check` empty on a populated schema-22 replica |
| One live workspace per conversation | Partial unique index `coding_workspaces_conversation`; store test rejects a second live row and allows a replacement after a tombstone |
| Deleting a chat keeps the workspace | `conversation_id … ON DELETE SET NULL`; covered by a store test |
| Supervisor: one helper per workspace, mutex, active marker | `supervisor.rs`; tests cover busy, LRU, limit, crash, boot timeout, restart reconciliation |
| Running limit and LRU idle stop | `coding_max_running_workspaces`; test starts past the limit and stops the LRU idle workspace; refuses when every running workspace is active |
| Idle stop never deletes | Test asserts files survive idle stop and `state='stopped'` |
| TTL default never; prune only stale, non-active | `coding_workspace_ttl_days` default `0`; prune test is bounded to stale live rows |
| Path guard: relative only, no `..`, no absolute, no symlink escape, sibling prefix safe | `workspace.rs` tests: escapes rejected, `/ws/ab` vs `/ws/abc` distinguished, deleting a symlink removes the link only |
| Files API bounded, symlinks never followed | 500-entry cap, `truncated` flag, bounded listing test |
| API never returns a host path | Router test asserts the serialised workspace view contains no root/home path |
| Errors as specified | `404 coding_workspace_not_found`, `409 workspace_busy|workspace_exists|workspace_limit|runtime_not_ready`, `422 invalid_workspace_path|invalid_workspace_title`, `500 coding_runtime_error` — each has a router test |
| Seven settings with exact ranges | `coding_workspace_ttl_days` 0–3650, `coding_max_workspaces` 1–32, `coding_max_running_workspaces` 1–4, `coding_idle_stop_minutes` 0–240, `coding_workspace_cpus` 1–16, `coding_workspace_memory_mb` 1024–65536/256, `coding_workspace_home_mb` 512–65536/256; returned top-level and inside `coding` |
| Maintenance: idle stop 5 min, TTL 6 h, tombstone purge 30 d | `maintenance.rs`, wired at startup; two maintenance tests |
| No workspace command runs as a host process | The only child is `eggui-vm` from the M001 manager |
| Frontend: settings fields, manager dialog, profile entry | `SettingsPage.svelte` extended in place; `WorkspaceManagerDialog.svelte`; `Workspaces` profile item with live count |
| Browser evidence | `web/e2e/coding-workspaces.spec.ts` — 4/4 passed (`EGGUI_E2E_PORT=4273 npx playwright test coding-workspaces`) |

Commands actually run:

```sh
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1   # 26 passed
cargo test --workspace --all-targets -- --test-threads=1              # see below
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings
npm --prefix web run check && npm --prefix web run test && npm --prefix web run build
cd web && EGGUI_E2E_PORT=4273 npx playwright test coding-workspaces
```

Web numbers from the implementing pass: `check` 0 errors, `test` 51 files / 571 tests (40 new), `build` pass, Playwright 4/4.

Real-host qualification transcript (server on `127.0.0.1:4283`, real helper and kernel):

```text
setup → ready  (helper 0.1.0, kernel 6.18.56, initfs 0.54.0, image_store_ok, bytes ≈ 70 MB)
create → {state: stopped, bytes: 0}
start  → {state: running, last_error: null}
measure→ {state: running, bytes: 2147483712}
stop   → {state: stopped}
delete → {"deleted":true}
orphan helpers: 0
probe (fresh workspace, never started) → {ok: true, verified: true, bytes: 16, duration_ms: 1191}
```

## Defect resolution (2026-11-12)

**Symptom.** A probe on a workspace whose VM had already run returned `{ok:false, verified:false, bytes:0}` in under a second, left the host workspace root empty, and `last_error` was `null`. A probe on a never-started workspace succeeded.

**Root cause.** Not a lock and not timing. The per-workspace writable layer is a journal-less ext4 created by `EXT4.Formatter`; a forced VM stop leaves it dirty, and `Ext4Image.isValid` only checks the superblock magic, so the next boot reused it. The guest then failed during setup. Reproduced directly against the helper with the real kernel and image: once as `runtime_boot_failed: cannot create VM: VZErrorDomain Code=2 "The storage device attachment is invalid."` and once as `runtime_boot_failed: cannot create VM: internalError: "configureDns"`, with the boot log showing `EXT4-fs error (device vdc): __ext4_new_inode: … failed to insert inode 16389: doubly allocated?` and an `I/O error` writing `/run/container/<id>/rootfs/etc/resolv.conf`. A fresh workspace with the same store and base rootfs succeeded, which confines the corruption to the writable layer. The exit code was 0 on the server path, which is why the recorded `last_error` was null.

**Fixes.**

1. The helper creates the writable layer and the home image with `journal: .init(defaultMode: .ordered)`; the read-only base rootfs and initfs stay journal-less. `minDiskSize` remains usable capacity (a 2048 MiB home is 2,181,038,080 bytes on disk).
2. The helper reuses a writable layer only when it is valid ext4 **and** a clean-stop marker exists next to it; the marker is consumed when the layer is handed to a boot and written only after an orderly guest exit plus a bounded `container.stop()` that completed. A forced stop, a signal, a parent-death stop, a create/start failure or a crash leaves the layer unproven, and the next `prepare` recreates it.
3. The supervisor preserves a probe failure's reason: the final state write now carries the bounded detail instead of `None`, so a failed probe is never silent.
4. The supervisor retries a transient VM-create failure exactly once after 1.5 s, in `start`, `start_coding` and `probe`. Virtualization releases a stopped VM's block devices asynchronously; the retry is gated on the failure looking like that case (`storage device attachment is invalid`, `cannot create vm`, `configuredns`, `configureandstart`) and never applies to a path, configuration or image error.

**Evidence.**

```text
swift build -c release && swift test            # 88 tests in 10 suites, 0 failures
./scripts/build.sh                              # ad-hoc sign, virtualization entitlement only
EGGUI_VM_IT=1 swift test                        # 88/88, including forcedStopDoesNotPoisonTheNextRun (9.5 s)
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1   # 64 passed (63 + the new digest test)
cargo fmt --all -- --check                      # clean
cargo clippy --workspace --all-targets -- -D warnings                 # clean
```

The gated test reproduces the exact sequence — probe ok → force-stopped run (exit 124, no marker) → probe on the same workspace succeeds and the marker reappears — and the boot log shows `EXT4-fs (vdd): recovery complete` with `mounted … ordered data mode`.

Real HTTP proof on a fresh data dir (port 4391, signed release helper, real kernel):

```text
POST /api/v1/coding/runtime/setup   → updating
GET  /api/v1/coding/runtime         → ready, helper 0.1.0, kernel 6.18.56, image_store_ok
POST /api/v1/coding/workspaces      → 201 (fresh workspace)
POST /…/{id}/start                  → running in 0.727 s
POST /…/{id}/stop                   → stopped in 10.014 s
POST /…/{id}/probe                  → {ok:true, verified:true, bytes:16, duration_ms:595}
```

Two unit tests guard the server-side behaviour: `a_probe_that_cannot_boot_keeps_its_reason` (a fake helper that fails the create the way Virtualization does; the row stays `stopped` with the reason intact) and `transient_boot_failures_are_recognised_narrowly`.

**Residual risk.** A home image created before this fix is journal-less and is never reformatted by design; one left dirty by an old forced stop can still fail, and the remedy is to recreate that workspace. A force stop can still lose user writes that were not journal-committed, although metadata stays consistent (`data=ordered`).

## Other open items

- **TTL pruning was not exercised against real rows**; only the store-level bounded test and a backdated fixture cover it.
- **Backup exclusion** is true by construction (a Local Ops archive selects the database plus referenced attachment bytes and never walks the data directory). An archive listing proving `coding/` is absent was not captured.
- **Restart reconciliation** is covered by the fake-helper test; it was not re-run against a real running VM.
- **Host stability.** During the session the host exhausted swap and `syspolicyd` stalled newly built binaries for tens of minutes. Two full-suite runs failed only on pre-existing wall-clock benchmarks (memory retrieval and consolidation p95) while load was 16–23; both pass in isolation and one full run was green. No threshold or test was weakened.

## Recommendation

`closed`. The workspace capability is implemented, gated, works against a real VM, and the probe defect that kept this milestone in `closing` is diagnosed, fixed at its cause and re-run end to end. The TTL, backup and restart items above are recorded as evidence limits, not open defects: each has a bounded store-level test and none affects the workspace contract M003 consumes.
