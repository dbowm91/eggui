# Local Operations and Packaging Roadmap

Status: proposed; M001 blocked on Chat M001 + Persistence M001.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001.

## Purpose / owner

Own CLI lifecycle, XDG/OS-specific config and data directories, static UI bundling, runtime provisioning, backup/restore, platform smoke tests and release assets. No SaaS, cloud sync, system-wide implicit privileged installs or remote login.

## Milestone

- **M001 — Single-host install, migration, backup/restore and release qualification** (capability; hard: Foundation M001, Persistence M001, Chat M001; soft: Provider M001). Rust binary serves built SPA, user-friendly first-run connection setup, safe updates, database-consistent backups including attachments and config references, restore verification, documented platform support.

## Invariants / exit

No Node or Python needed after installation; loopback-only; path permissions protect secrets; upgrades do not destroy prior conversation trees; interrupted backups are not published as valid. Qualify Linux x86_64/aarch64 and macOS arm64 only on actually tested targets. Windows is not a promise. Release-size, idle-memory and small-device performance are measured before claims.
