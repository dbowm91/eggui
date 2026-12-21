# Local Ops 004 Closure — Local trust-boundary hardening

> **Reconciliation gate note (2026-12-21):** on the merged tree (schema 78) the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — superseding the red-suite sentence below. The attachment and workspace-tools browser specs pass on this tree.

Status: **closed with known limits** (2026-12-20)

Plan: [Local Ops 004 — Local trust-boundary hardening](../../implementation/local-ops/004-local-trust-boundary-hardening.md)
Roadmap: [Local operations roadmap](../../subsystems/local-ops-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. The accepted single-owner loopback no-auth model is unchanged; no remote exposure, proxy feature, authentication or schema migration was added.

## Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Supervise untrusted document parsers | Extraction runs in a hidden internal worker mode of the installed binary, with bounded input/output, a supervised wall-clock deadline, kill-and-reap on timeout/cancel, a global child-permit cap, and `catch_unwind` defense in depth. Tests: `worker_dispatch_preserves_extraction_output_and_contains_panics`, `worker_input_and_extraction_are_bounded`, `extraction_child_permits_enforce_the_global_cap_and_cancel_waiters`, `worker_supervisor_times_out_and_reaps_hanging_child`, `worker_supervisor_cancels_and_bounds_stdout` and `configured_worker_limits_allow_a_child_process_to_spawn`. The hang/panic triggers are compiled only under `#[cfg(test)]`, so ordinary/release builds do not expose them. | Passed, with platform limit below |
| Re-verify installed VM helper and bound kernel downloads | Probe/run re-hash the installed helper against `InstalledRecord.helper_sha256` and fail closed on mismatch, truncation, missing/invalid record or unverifiable signature. Tests: `helper_tampering_after_install_fails_closed_for_probe_and_run`, `missing_invalid_and_unverifiable_signed_records_fail_closed`. Kernel fetch uses a dedicated client with connect/total timeouts, strict redirect policy, a 512 MiB streaming cap, digest verification before staging publication and private staging cleanup; tests: `kernel_fetch_rejects_slow_oversized_redirected_and_wrong_digest_responses`, `valid_kernel_fixture_is_verified_before_publication`, `cancelling_a_streaming_kernel_download_cleans_its_archive_file`. | Passed; no real VM smoke run |
| Make workspace file tools fd-first | `WorkspacePaths` opens the root and traverses components through directory file descriptors with `O_NOFOLLOW`, validates opened files with `fstat`, and performs read/capture/write/edit/delete/list operations against the verified descriptors. Tests: `final_symlinks_are_refused_for_read_write_edit_and_capture_but_list_delete_safely` and `replaced_components_cannot_redirect_file_tools_or_capture_outside_the_root`; existing traversal/absolute/NUL/parent/atomic-write/read-only-capture error tests still pass. | Passed |
| Make provider proxy policy explicit | `OpenAiCompatible` uses a direct provider client (`.no_proxy()`); ambient proxy variables are not inherited. `ambient_proxy_variables_do_not_route_loopback_provider_requests` sets `HTTP_PROXY`/`HTTPS_PROXY` to a local stub and verifies the provider stub receives the request while the proxy receives zero requests. Existing streaming, tool-call, cancellation and timeout tests pass. | Passed |
| Update docs, tests and handoff | `architecture/runtime-and-http.md` records parser isolation, helper/kernel verification, fd-first workspace operations and direct provider egress; `docs/local-operations.md` records extraction/helper failure recovery and the direct-egress policy. Full Rust gates and web gates pass; the attachment and workspace-tools browser specs passed in the isolated full run. | Passed |

## Verification

```text
cargo fmt --all -- --check
  passed.

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed.

cargo test --workspace --all-targets --locked -- --test-threads=1
  7 test binaries; 1,305 passed, 0 failed, 7 ignored.

npm --prefix web run check
  0 errors, 0 warnings.

npm --prefix web run test
  102 files / 1,054 tests passed.

npm --prefix web run build
  passed.

npx playwright test --project=chromium --reporter=line
  isolated full run: 156 passed, 12 failed; the attachment, coding/workspace-tools
  and responsive/axe specs passed. The failures are unrelated strict-mode,
  suite-order and pre-existing foundation expectations listed in the
  [Chat M010 closure](../chat/010-status.md).
```

## Known limits and risks

- **macOS memory limits:** macOS rejects every finite `RLIMIT_AS`/`RLIMIT_DATA`/`RLIMIT_RSS` value (`EINVAL`), so the 512 MiB address-space cap is applied only on Linux. Timeout, bounded I/O, child-permit cap, kill/reap and `catch_unwind` protection still apply on macOS. The implementation logs/keeps the platform difference rather than claiming a memory cap it cannot enforce.
- **No real VM smoke:** the helper/kernel fixtures are local unit/integration fixtures. A real VM install/probe/run smoke was not run in this worktree; the existing coding VM tests and previously recorded VM qualification remain the runtime evidence.
- **Unsigned helper and local attacker:** verification detects corruption/tampering at rest and fails closed, but an attacker who can write the private app-data directory or replace the helper between verification and execution is outside this plan's guarantee. The helper remains unsigned; Developer ID signing belongs to Coding 007.
- **Symlink race residual:** fd-first traversal removes the check-then-open path races covered by the swap tests; a concurrently replaced entry between verification and a later operation or an attacker with write access to the workspace remains a local-filesystem trust limit.
- **Provider egress:** provider requests are direct by default; explicit proxy configuration is intentionally out of scope and would require a separate configuration/security plan.
- The full Chromium gate remains red for unrelated failures; the plan's relevant attachment and workspace-tools browser coverage passed.

**Closed with known limits.** The four local trust boundaries are hardened and covered by focused tests, full Rust gates, relevant browser coverage and documentation. The macOS memory-limit difference, lack of a real VM smoke, unsigned helper/local-attacker residual and explicit-proxy deferral are recorded rather than claimed solved.
