# Local Ops 004 — Local trust-boundary hardening

Status: **closed with known limits** (implemented 2026-12-20). See [closure record](../../closure/local-ops/004-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Local Ops M001 remains closed; this plan hardens four local trust boundaries found during the
review. No schema change (`SCHEMA_VERSION` stays 53), no authentication or remote-exposure
change.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53,
`MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off.
Source roadmap: [local-ops-roadmap](../../subsystems/local-ops-roadmap.md).
Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md),
[ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md),
[ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md),
[ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md),
[ADR-0021](../../adrs/ADR-0021-granular-workspace-tools.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: local security hardening corrective. It touches files under Coding, Attachments
and Provider ownership; Local Ops owns this cross-cutting pass so the install/runtime trust
boundary has one closure, and each touchpoint must keep its subsystem's contracts.

## 1. Objective

Harden the local trust boundary without changing the accepted single-owner loopback model:
run untrusted document parsers under a supervised deadline and memory/CPU isolation; re-verify
installed VM artifacts before execution and bound kernel downloads before accepting bytes; make
workspace host file tools fd-first so a guest cannot win a symlink check-then-open race; and
make the provider egress proxy policy explicit so ambient proxy variables cannot silently
route provider traffic or expose a bearer token to a local proxy.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: `crates/eggui-server/src/extraction.rs` (Attachments ingestion callers and stable
extraction output codes); `crates/eggui-server/src/coding/runtime_manager.rs` (installed
record, install/probe/run lifecycle); `crates/eggui-server/src/coding/workspace.rs` and
`coding/tools.rs` (ADR-0021 workspace tool contracts); `crates/eggui-integrations/src/openai.rs`
(provider transport client builder). [Foundation 002](../foundation/002-runtime-reliability-and-observability.md)
WP1 owns the shutdown coordinator: any new extraction subprocess must be bounded and reaped
under that lifecycle. [Local Ops 002](002-dependency-and-release-hardening.md) owns dependency
updates and audit policy; any new direct crate (for example a small `openat` wrapper if std is
insufficient) must pass that plan's audit gate and MSRV 1.89.0 check.

SOFT: Local Ops 002's patched dependency set (calamine, lopdf, serde_json, url) should land
first or at least before closure so parser tests run against patched parsers. Coding 007 owns
Developer ID signing/notarization and remains blocked; this plan re-verifies the recorded
signature/digest at execution but does not create a signing identity.

OPERATIONAL: no test opens the owner's default data directory or stops the live server. Real VM
smoke tests are limited to hosts with the macOS 26 Apple silicon runtime and are not required
on Linux CI; deterministic unit/integration tests with temp directories and local fixture
servers are required on every target.

## 3. Inspected evidence and why existing tests missed it

- **Untrusted parsers run in-process without a deadline or resource isolation.** `extract`
  checks input size and cancellation and wraps `extract_inner` in `catch_unwind`
  (`crates/eggui-server/src/extraction.rs:112-126`), mapping a panic to a failed output. There
  is no wall-clock timeout, no memory/CPU cap and no process isolation; a hang blocks a worker
  and an abort/OOM is outside `catch_unwind`. PDF/DOCX/XLSX parsing of owner-supplied files was
  not reproduced as a denial of service; this is a hardening finding.
- **Installed VM artifacts are trusted by path after install.** Install computes the helper
  SHA-256 and codesign status and stores them in the installed record
  (`coding/runtime_manager.rs:698-725`). Probe checks only `helper.is_file()` and then executes
  the installed helper (`:786-805`); the run path uses the installed helper without re-checking
  the recorded digest. `fetch_kernel` downloads with `reqwest::get(&pin.url).bytes()` and no
  timeout, size cap or redirect policy before the digest is checked after staging
  (`:1130-1146`, with staged digest verification at `:713-716`). Tests verify good installs
  and digest mismatch at install, not tampering after install or an oversized/slow/redirected
  download.
- **Workspace resolution allows a final symlink and host tools check then re-open by path.**
  `WorkspacePaths::resolve` permits the final component to be a symlink and validates only
  intermediate components (`coding/workspace.rs:203-246`); `resolve_existing` only checks
  entry existence (`:250-263`). `readable_file` and `capture_file` call
  `symlink_metadata`, reject symlink metadata, then return or open the path again
  (`coding/tools.rs:507-512,1135-1146`). A guest process with write access to the workspace
  can swap that entry for a symlink between check and open. The race was not reproduced, and
  existing tests only cover static symlink/traversal inputs, not a concurrent swap.
- **Provider client inherits ambient proxies.** `OpenAiCompatible::default` builds a reqwest
  client with timeout, no redirects, no automatic decompression and no retry, but without
  `.no_proxy()` (`crates/eggui-integrations/src/openai.rs:220-229`), unlike the other local
  outbound clients. With `HTTP_PROXY`/`HTTPS_PROXY` set in the environment, provider traffic
  including a loopback provider URL can be routed through that proxy; a plaintext `http://`
  provider base URL would expose its bearer token to the proxy. No provider test manipulates
  proxy environment variables.

## 4. Invariants and non-goals

- **Accepted risk unchanged:** this is a single-owner loopback app. Do not add authentication,
  remote bind, CORS or a multi-user model. Exact Host/Origin admission, CSP, body limits and
  redaction stay intact.
- Preserve parser output schema and existing stable error states/codes; add only a new
  documented failure code for timeout/worker failure if needed, handled by the existing failed
  extraction UI. Extraction cancellation must still cancel promptly.
- Preserve the kernel pin's SHA-256 as the authority; never accept unverified bytes or register
  a partially downloaded kernel. Do not weaken codesign verification during install; keep
  version selection/upgrade working through explicit reinstall or verified records.
- Preserve ADR-0021 workspace tool semantics, read-only boundaries, budgets, path traversal
  rejection, atomic write/rename behavior and error mapping; only the unsafe check-then-open
  mechanism changes. A final symlink must not let a host tool read or capture outside the root.
- Keep the provider protocol, streaming, cancellation, TLS verification, redirect refusal and
  request timeouts unchanged. The proxy policy change is explicit and documented.
- Non-goals: OS sandboxing of the whole server, seccomp/App Sandbox, malware protection,
  replacing the parser libraries, Developer ID signing/notarization, remote proxy configuration
  UI, or a general MCP/plugin sandbox.

## 5. Expected changes

- **Parser isolation:** execute each extraction in a supervised child process of the same
  installed binary using a hidden internal mode (preserving the single-binary, Node/Python-free
  install contract) or a small bundled helper if a self-exec mode proves infeasible on a target.
  Send bounded input and receive a bounded JSON output over pipes; enforce a wall-clock timeout,
  kill and reap the child on timeout/cancel, cap stdout/extra output and apply Unix CPU/address
  limits where available. Keep `catch_unwind` inside the worker as defense in depth and map
  timeout/kill/abnormal exit to stable failed output. Bound concurrent child processes through
  the existing ingestion concurrency path. Keep release builds free of test-only hang/panic
  fixtures.
- **VM helper re-verification:** before every probe and run execution, hash the installed helper
  and compare to `InstalledRecord.helper_sha256`; if the record says it was signed, re-verify
  the signature or refuse when verification cannot be performed. Refuse with a clear
  manifest/digest error on mismatch, truncation or missing record; do not auto-download or
  execute. Note the residual local-attacker limitation: this detects corruption/tampering at
  rest and fails closed; it is not a defense against an attacker who already has write access to
  the private app data directory at execution time.
- **Bounded kernel download:** replace `reqwest::get` with a dedicated client using connect and
  total timeouts, a strict redirect policy (https-only, bounded hops or none for the pinned
  host), streaming reads capped at a documented constant or pin size, and digest verification
  before the bytes are moved into the final staging location. Keep the staged re-hash, write
  temp files privately, fsync, and clean the staging directory on error/cancel.
- **fd-first workspace access:** open the workspace root once and traverse relative components
  with directory file descriptors (`openat`-style with `O_NOFOLLOW` on components and final
  open); validate the opened file with `fstat` and read/capture directly from that fd rather
  than re-opening a path. Apply the mechanism to every host-side workspace file operation that
  can follow a path (read, capture, write/edit, delete/list as applicable); preserve the existing
  rule that read/capture reject a symlink entry, and ensure any operation that intentionally
  handles symlinks operates on the link itself inside a verified parent. Choose the smallest
  compatible crate if direct syscalls are unavailable in std; add it through Local Ops 002's
  audit policy.
- **Provider proxy policy:** disable ambient proxy inheritance for the provider client
  (`.no_proxy()`) so provider requests go directly by default, matching the other local
  outbound clients; document the decision and that a future explicit proxy setting would need
  its own plan/owner configuration. Keep loopback provider requests direct and add a proxy-env
  regression test.
- **Docs:** architecture note for the local trust boundary (parser isolation, helper
  verification, kernel fetch limits, workspace fd confinement, provider proxy policy);
  operations docs for new extraction failure text and VM verification failure recovery.

## 6. Ordered work packages

### WP1 — Supervised parser isolation

Changes: worker mode + parent supervision + timeout/cancel/kill/reap + bounds + stable error
mapping + test-fixtures-only hang/panic fixture. Preserve existing extraction outputs and
cancellation. Coordinate with Foundation 002 WP1 so child processes cannot outlive shutdown.

Acceptance evidence: existing extraction corpus passes identically; a hanging fixture is
killed at the deadline and returns a failed output promptly; a panicking fixture returns the
panic code; cancellation kills the child and returns cancelled; child processes are reaped (no
zombies); oversized output/input is bounded; release build contains no test fixture trigger;
concurrent ingestion remains bounded. Record the hidden worker argument's non-public status.

### WP2 — VM helper verification and bounded kernel fetch

Changes: re-verify helper digest/signature before probe/run; refuse missing/tampered records;
replace kernel download with a bounded client and verify-before-stage; clean staging on errors.
Add tests with temp installed records and a local fixture HTTP server for slow, oversized,
redirected and wrong-digest responses, plus a tamper-after-install test.

Acceptance evidence: tampering with the installed helper after a successful install makes
probe/run fail closed with no child execution; a good record still probes/runs through the
existing fixture tests; oversize/slow/redirect/digest-mismatch kernel responses fail without
leaving registered or staged artifacts; a valid fixture download still verifies and installs;
real VM smoke is recorded only on a host where it can be executed.

### WP3 — fd-first workspace file operations

Changes: root fd traversal, `O_NOFOLLOW` component/final opens, fd-based read/capture and
fstat validation; update all host-side path operations and error mapping; add the small
syscall dependency if required (audited via Local Ops 002).

Acceptance evidence: all existing workspace path/tool tests pass (traversal, absolute, NUL,
parent-dir, static symlink rejection, atomic write/rename, read-only capture); a deterministic
swap test replaces a resolved entry with a symlink before open and shows the fd-first path
cannot open or read outside the workspace; a final symlink is still rejected by read/capture;
write/edit/delete do not follow a swapped component outside the root; budgets and error messages
stay stable.

### WP4 — Explicit provider egress proxy policy

Changes: disable ambient proxy inheritance for `OpenAiCompatible`, document it, and add a test
that sets `HTTP_PROXY`/`HTTPS_PROXY` to a local stub proxy and verifies a loopback provider
request goes directly to the provider stub and never to the proxy.

Acceptance evidence: the proxy stub receives zero requests; provider streaming/tool-call tests
pass unchanged; the docs state the direct-by-default policy and that explicit proxy support is
out of scope for this plan.

### WP5 — Cross-subsystem verification and documentation

Changes: update architecture/operations docs, run all affected subsystem tests, record
remaining limitations (especially local-attacker limits and unsigned helper if applicable),
update roadmaps/registry/closure when work lands.

Acceptance evidence: focused suites for extraction, coding runtime/workspace/tools and
integrations pass; full workspace gates pass; docs describe failure recovery for tampered
helper/kernel download and parser timeout; no live server or owner data is touched.

## 7. Crash, cancel, error and concurrency semantics

- **Extraction subprocesses:** parent cancellation or timeout kills and reaps the child before
  returning; a parent crash cannot leave a long-lived child beyond its own timeout. Output is
  bounded and incomplete output is never committed as extracted content. Concurrent children
  stay within the existing ingestion concurrency bound; shutdown waits for or kills active
  children within Foundation 002's grace budget.
- **VM install/probe/run:** verification happens before spawn; mismatch refuses without
  executing or mutating the installed version. A concurrently replaced helper path is a residual
  local-filesystem race outside this plan's guarantee; install/update still atomically stages,
  verifies and renames as today. Kernel download failure/cancel leaves no registered version and
  cleans staging.
- **Workspace:** an opened fd pins the verified inode for the duration of the read/capture, so a
  concurrent guest swap cannot redirect it; new opens fail or handle the link without following
  outside the root. Write/edit temp+rename remains atomic inside the verified directory. Errors
  map to existing tool error categories; no partial file writes on failure.
- **Provider egress:** proxy environment changes at runtime do not affect the client; direct
  connections preserve existing timeout/cancel/redirect behavior. No concurrent state change.

## 8. Migration and compatibility

No schema, API, export or protocol change. Parser output JSON remains compatible; a new failed
code for timeout/worker failure is additive and rendered by the existing failed-extraction UI.
The hidden worker mode is an internal implementation detail of the installed binary and must
not be advertised as a public CLI; the standard CLI/help surface stays unchanged. VM
`InstalledRecord` format stays compatible; existing valid installs re-verify successfully,
while missing/invalid records fail closed and are repaired by reinstalling/selecting the
version. Kernel download policy may reject unusual redirects that previously "worked" without
verification; the pinned URL path is tested. Workspace and provider changes do not require data
migration; provider proxy behavior changes from implicit ambient-proxy use to direct-by-default
and is documented in operations/architecture notes.

## 9. Required tests

- Parser: existing extraction corpus; test-fixtures-only hang/panic/cancel fixtures; timeout
  deadline and reap checks; bounded stdout/input; concurrent extraction bound; release-build
  fixture absence check.
- VM runtime: good install/probe fixture tests; tamper-after-install refusal; missing/invalid
  record refusal; kernel fetch slow/oversized/redirect/wrong-digest cleanup tests; valid kernel
  fixture install; staging cleanup and atomic publication checks; optional real VM smoke on a
  qualified host.
- Workspace: existing WorkspacePaths/tools tests plus deterministic symlink-swap and
  component-replacement tests for read/capture/write/edit/delete/list; fd/fstat behavior and
  path error mapping.
- Provider: proxy-env bypass test with local stub; existing OpenAI-compatible streaming, tool
  call, cancellation and timeout tests; web tests if any provider DTOs are touched (they should
  not be).
- Broad: full workspace fmt, strict clippy, all workspace tests; web check/test/build; Chromium
  browser smoke covering attachments and coding cards if the host supports them.

## 10. Verification commands

These are **planned commands**, not executed by this review.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server extraction -- --test-threads=1
cargo test -p eggui-server coding::runtime_manager -- --test-threads=1
cargo test -p eggui-server coding::workspace -- --test-threads=1
cargo test -p eggui-server coding::tools -- --test-threads=1
cargo test -p eggui-integrations -- --test-threads=1
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Record focused test names, fixture timings, tamper/swap test outputs and whether a real VM smoke
ran (and on which host) in the closure record.

## 11. Documentation updates

- `architecture/runtime-and-http.md` or the relevant architecture note: parser isolation
  boundary, VM artifact re-verification, kernel fetch limits, workspace fd confinement and
  provider proxy policy.
- `docs/local-operations.md`: extraction timeout failure guidance, helper verification failure
  and recovery (reinstall/select), kernel download failure cleanup, proxy behavior note.
- [Local Ops roadmap](../../subsystems/local-ops-roadmap.md), `plans/registry.md` and closure
  record `plans/closure/local-ops/004-status.md` when work lands. Note touchpoints in Coding,
  Attachments and Integration closure/roadmap updates if required by those subsystems.

## 12. Acceptance criteria

- Hanging/cancelling document extraction terminates promptly, reaps its child and returns a
  stable failed/cancelled output; existing parser results and error codes remain compatible.
- Tampered or missing VM helper records fail closed before execution; kernel downloads enforce
  timeouts, size/redirect limits and verify the pin digest before staging; failures clean up.
- Workspace host tools use fd-first traversal; deterministic swap tests prove no read/capture
  or write can escape the workspace root through a symlink race; all existing tool semantics
  and budgets pass.
- Provider client ignores ambient proxies for direct-by-default egress; the proxy-env
  regression test passes; docs record the policy.
- Full gates pass; schema remains 53; no auth/remote exposure or new user-visible surface is
  added beyond the additive extraction failure code.

## 13. Stop conditions

Stop and re-plan if the single-binary self-exec worker is incompatible with a supported target
or breaks packaging/shutdown, if parser isolation would require changing extraction output
contracts or external parser licenses, if fd-first traversal requires a dependency incompatible
with Rust 1.89.0 or cannot preserve ADR-0021 tool behavior, if helper re-verification breaks
legitimate version install/upgrade flows, if the kernel pin URL depends on redirects the strict
policy would reject without an approved alternative, or if direct provider egress conflicts
with a documented owner proxy requirement (in that case design an explicit provider proxy
setting with a separate decision rather than silently inheriting environment variables). Do
not add remote exposure or weaken existing path/URL/secret controls to make a test pass.

## 14. Closure evidence and handoff notes

Record in `plans/closure/local-ops/004-status.md`: commits; extraction timeout/panic/cancel
and reap results; VM tamper/kernel-download test results and any real VM smoke; workspace swap
tests and preserved tool contract results; provider proxy-stub evidence; full gate outputs;
docs updates; residual limitations (local attacker with app-data write access, unsigned helper
status, etc.). Update the roadmap and registry in the same change.

Handoff: Local Ops 002 supplies audited dependency updates and any new small crate approval;
Foundation 002 provides the shutdown budget that bounds extraction children; Coding 007
supersedes the unsigned-helper limitation when signing prerequisites exist. Follow-up provider
proxy configuration, if desired, needs its own plan.
