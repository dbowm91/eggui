# EggUI Planning and Agent-Handoff Process

Status: normative planning governance, adapted from EggPool's `plans/003-planning-process.md`.

## 1. Planning hierarchy

Canonical `000` specification, `001` terms, `002` roadmap and this process set enduring direction. Accepted ADRs settle cross-subsystem choices. `subsystems/` roadmaps list dependency-ordered user-visible milestones. `implementation/<subsystem>/NNN-*.md` is the bounded agent handoff; `closure/<subsystem>/NNN-status.md` records verification; `registry.md` reports real status. Do not rewrite canonical scope to fit an implementation shortcut.

## 2. Agent implementation plan contract

Every milestone plan MUST include: status; repository baseline; source roadmap and spec/ADR references; primary class; objective; readiness and typed dependencies; inspected current-state evidence; invariants and explicit non-goals; expected code/storage/protocol/security changes; ordered independently verifiable work packages; crash/cancel/error/concurrency semantics; migration/compatibility; focused and broad tests; actual verification commands; docs; acceptance; stop conditions; closure evidence and handoff notes.

A plan covers one coherent implementation pass, preferably a vertical consumer slice. If the work demands several distinct migrations or subsystems, split it and state the dependency. Plan filenames are local to their owning subsystem (`001`, `002`, etc.).

## 3. ADR threshold

Record a durable decision involving authentication/remote exposure, canonical message/run storage, HTTP protocol/runtime, model transport ownership, licensing, or external hard dependencies. ADRs MUST include context, alternatives, decision, consequences, compatibility and affected subsystems. Once accepted, supersede rather than rewrite. An ADR does not authorize undocumented breaking behavior.

## 4. Dependency and status semantics

Dependencies: **hard** (must close), **interface** (can proceed against frozen contract), **soft** (parallel), **operational** (release evidence). Status vocabulary comes from `001`. Registry MUST list ready, blocked and active plans and concrete blockers. Do not mark plans ready before hard deps close. Promote only after closure evidence has been recorded.

## 5. Closure

Implementation code + green tests alone is not closure. A closure record MUST give implementation commits, requirements-to-evidence matrix, exact commands/results, browser visual/keyboard evidence for UI work, restart/failure/security evidence where relevant, migration impact, known risks and `closed | conditionally closed | blocked | corrective pass required` recommendation. For any failed gate, retain milestone as active/closing or blocked.

When a milestone closes, update the roadmap and registry, inspect dependent plans and promote those now ready. Corrective work is a new numbered plan referencing the original and why original tests missed the defect.

## 6. Agent conventions

Inspect the current code before changes. Protect unrelated owner changes. Keep UI framework details out of core domain types. Prefer Rust type-safe DTOs and versioned events, compile-time API checks at the frontend boundary, secure local defaults and explicit capabilities. Do not invent external dependency APIs; test them against real public crate surfaces. Keep provider secrets out of source, bundles, database exports, screenshots and logs. Never report unexecuted tests as passing. Document material divergences from a plan.

Suggested verification after workspace exists: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --all-targets -- --test-threads=1`, `npm --prefix web run check`, `npm --prefix web run build`, `npm --prefix web run test`. Browser end-to-end gates are required once Playwright or equivalent is configured. Before bootstrap these commands are **planned**, not executed.

## 7. Stop conditions

Stop/re-scope for a violated invariant, unsafe remote exposure, unreviewed schema incompatibility, missing hard dependency, unexpectedly absent Eggstack public interface, scope drift toward a full Open WebUI clone, or secrets crossing the frontend boundary.
