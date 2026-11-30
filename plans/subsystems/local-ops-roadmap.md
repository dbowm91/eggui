# Local Operations and Packaging Roadmap

Status: M001 closed.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001.

## Purpose / owner

Own CLI lifecycle, XDG/OS-specific config and data directories, static UI bundling, runtime provisioning, backup/restore, platform smoke tests and release assets. No SaaS, cloud sync, system-wide implicit privileged installs or remote login.

## Milestone

- **M001 — Single-host install, migration, backup/restore and release qualification** (capability; hard: Foundation M001, Persistence M001, Chat M001; soft: Provider M001).
- **M002 — Portable format 11: summaries and archived prefixes** (capability; closed under accepted [ADR-0033](../adrs/ADR-0033-portable-export-format-11.md); no schema). Format 11 carries conversation summaries and archived-message markers together, so a compacted conversation round-trips with the same live branch and summary; formats 1–10 keep importing whole. See [the M002 plan](../implementation/local-ops/002-portable-format-11-summaries-and-archive.md) and [its closure record](../closure/local-ops/002-status.md). Rust binary serves the built SPA; XDG paths and diagnostics; database-consistent backups include referenced attachments and exclude provider config/secrets; restore verification and documented qualified targets.

M001 is closed with [closure evidence](../closure/local-ops/001-status.md). Linux x86_64, Linux aarch64 and macOS arm64 passed native package qualification in [release workflow run 41692343329](https://github.com/dbowm91/eggui/actions/runs/41692343329). Windows is not supported or claimed.

## Invariants / exit

No Node or Python needed after installation; loopback-only; path permissions protect secrets; upgrades do not destroy prior conversation trees; interrupted backups are not published as valid. Qualify Linux x86_64/aarch64 and macOS arm64 only on actually tested targets. Windows is not a promise. Release-size and idle-memory measurements are local to the recorded host; no small-device performance claim is made.
