# Local Ops M002 — Portable format 11: summaries and archived prefixes

Status: **blocked** on [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md)
acceptance (proposed). No schema. Repository baseline `546f1d4`, schema 56.
Source roadmap: [local-ops-roadmap](../../subsystems/local-ops-roadmap.md).
Applicable decisions: [ADR-0028](../../adrs/ADR-0028-portable-export-format-8.md)
(portable export), [ADR-0033](../../adrs/ADR-0033-portable-export-format-11.md)
(proposed). Related: [Bots M016](../bots/016-closed-prefix-compaction.md),
[Bots M019](../bots/019-metered-model-assisted-summary.md).
Research: [2026-11-30 known-limit remediation](../../research/2026-11-30-known-limit-remediation.md).
Primary class: capability.

## 1. Objective

Make a portable round trip preserve a compacted conversation: the installed
summary, its version and watermark, and the archived prefix stay together. A
conversation exported after Bots M016/M019 and imported into a fresh or existing
store keeps the same live branch, the same summary and the same archived count,
instead of re-expanding to a whole, un-compacted conversation. Older bundles keep
importing exactly as today.

## 2. Readiness and dependencies

HARD: ADR-0033 accepted. Bots M016 closed (archive writer, summary fields, live
and all reads).

INTERFACE: `ExportData`, `PortableSections`, `export_sections`, `import_sections`
and `ImportIdMaps` (portable), the import transaction and id maps, `validate_export`,
and the `conversation_summaries` table. Bots M019 is a SOFT dependency: model
summaries travel the same section once they exist.

OPERATIONAL: import is capped at 32 MiB; the round-trip fixtures are small.

## 3. Inspected current-state evidence

- `crates/eggui-store/src/lib.rs:2376-2412`: `ExportData` carries conversations,
  branches, messages, runs, events, folders, memories, widgets, bots, agents,
  tasks and the memory hierarchy. It carries **no** `conversation_summaries`
  section.
- `crates/eggui-store/src/lib.rs` `export_bundle`: messages are selected with all
  rows and seven columns (`id,conversation_id,branch_id,parent_id,role,
  `content_json,created_at_ms`); `archived_at_ms` is not carried.
- `crates/eggui-store/src/portable.rs:169-180`: `PortableSections` is the export
  section bundle; `export_sections` reads each table explicitly.
- `crates/eggui-store/src/portable.rs:688-706`: `ImportIdMaps` has folder,
  conversation, message and run maps but **no branch map**, which a summary
  needs.
- `crates/eggui-store/src/lib.rs:10163`: the import message insert never sets
  `archived_at_ms`. `import_sections` runs at format ≥8 after messages are
  inserted, before widget snapshots.
- `crates/eggui-store/src/lib.rs:16854`: import accepts formats `1..=10`;
  `format_version` is chosen by content tier at `10022-10039`.
- `crates/eggui-store/migrations/0010_memory_extraction.sql:6-15` and the later
  previous-summary columns: the summary row is `(conversation_id,branch_id,
  through_message_id,summary,version,updated_at_ms,previous_summary,
  previous_updated_at_ms,rejected_updates)` with a 4,096-byte cap.
- `architecture/conversation-storage.md:21`: summaries are documented as derived
  local data excluded from portable export. ADR-0033 changes that durable rule.
- `architecture/search-and-export.md:21-32`: the current format ladder (3–10),
  import validation and the both-modes transaction are documented there.
- Live data: both active bot branches are above the compaction threshold, so a
  round-trip test with a real compacted branch is cheap to build.

## 4. Invariants and non-goals

Invariants:

- No message is deleted or rewritten by export or import.
- An archived marker is applied only with a valid imported summary for the same
  branch and a watermark that maps to a message on that branch.
- A summary is installed only when its mapped conversation, branch and watermark
  all exist. A bad summary leaves the conversation whole, never half-archived.
- The bundle stays one transaction; a failure leaves the database unchanged.
- Older formats 1–10 import unchanged: all messages live, no summary.
- Wakes, usage, grants, approvals, drafts and workspace bytes stay excluded.

Non-goals:

- SQL schema changes.
- Exporting wakes, checks, usage, grants, audit or workspace files.
- Changing merge/replace or the 32 MiB cap.
- Making a compacted conversation smaller on the target; it is the same rows.
- Model-assisted summaries themselves (Bots M019).

## 5. Expected changes

**Portable types (store).**

- `PortableConversationSummary` with every summary column.
- `PortableArchivedMessage { message_id, archived_at_ms }`.
- Two `ExportData` fields with `#[serde(default, skip_serializing_if =
  "Vec::is_empty")]`, and the same two vectors in `PortableSections`.

**Export.**

- `export_sections` selects all summaries and all `archived_at_ms IS NOT NULL`
  markers.
- The tier selector picks **11** when either list is non-empty, otherwise the
  existing ladder.

**Import.**

- Accept `1..=11` in `validate_export`.
- Add `branch_map` to `ImportIdMaps` and pass it from the import transaction.
- After messages are inserted, import summaries: map conversation, branch and
  watermark; require the watermark to be a message of that branch; enforce the
  4,096-byte cap and `version > 0`; insert. Track the imported
  `(conversation,branch)` pairs.
- Then apply archived markers: map the message, require the branch to be in the
  imported set, and require the message to belong to that branch; set
  `archived_at_ms`. Skip and count a marker with no valid summary.
- Preview gains `summaries`, `archived_messages` and `ignored_archived_messages`
  counts. The dry-run reports them without mutating.
- A malformed summary shape (missing ids, text over the cap, `version = 0`) is
  dropped with a counted warning; a structural bundle violation still fails the
  import as today.

**Docs.**

- `architecture/conversation-storage.md`: summaries are portable content when
  they define a closed prefix; the local-only rule is narrowed.
- `architecture/search-and-export.md`: format 11, the both-or-neither rule, the
  import validation and the older-format behaviour.

## 6. Ordered work packages

1. **Portable types and export.** Add the structs, the two sections, the tier
   selector and the export tests: a compacted conversation produces format 11; an
   uncompacted one keeps its current tier.
2. **Import ids and summaries.** Add `branch_map`, import summaries after
   messages, validate the watermark and the cap, and add the round-trip test.
3. **Archived markers.** Apply markers only with an imported summary; count
   ignored ones; test a marker without a summary, a wrong-branch watermark and a
   missing message.
4. **Old bundles and modes.** A format 10 bundle imports whole; merge and replace
   both preserve the invariants; the checksum and 32 MiB cap still hold.
5. **Preview, docs and closure.** Counts, architecture pages, closure evidence.

## 7. Crash, cancel, error and concurrency semantics

- The whole import is one immediate transaction; a failed summary or marker
  rolls back nothing else because the bad rows are dropped before insertion, and a
  hard failure rolls back everything.
- A summary inserted without its markers is valid (a summary can exist without a
  closed prefix, e.g. a memory-worker summary). Markers without a summary are
  never applied.
- Replace mode clears conversations and cascades summaries before import; merge
  remaps colliding conversation, branch and message ids, so a summary cannot
  overwrite a local one.
- Dry-run performs the same validation and counts but mutates nothing.

## 8. Migration and compatibility

- No SQL migration.
- Old bundles (1–10) import exactly as before: every message live, no summary.
  This remains lossless but un-compacted and is documented.
- Format 11 requires this build; an older build refuses it with the existing
  unsupported-format error. A current build imports 1–11.
- The checksum is computed over the new bundle; old bundles keep validating
  against their own data. New fields are omitted when empty, so an uncompacted
  export keeps its old shape.

## 9. Tests and verification

Focused:

- Export: a compacted bot conversation and a compacted ordinary conversation
  produce format 11 with the summary and markers; an uncompacted conversation
  keeps its tier.
- Round trip: import into a fresh store preserves live/archived counts, summary
  version and watermark, and assembly sends the summary plus the tail.
- Fail-open: a marker with no summary, a watermark outside the branch, a missing
  message and an oversized summary all leave the conversation whole with counted
  warnings.
- Compatibility: a format 10 bundle imports whole; merge and replace; checksum;
  dry-run counts; the 32 MiB cap.

Broad gate set:

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
cargo fmt --all -- --check
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

Browser evidence is not required: the export/import surface and its preview are
unchanged in shape apart from additive counts.

## 10. Docs

`architecture/conversation-storage.md`, `architecture/search-and-export.md`,
`plans/registry.md`, the local-ops roadmap and the closure record.

## 11. Acceptance

1. A compacted conversation exports at format 11 and imports with the same live
   branch, summary version, watermark and archived count.
2. The imported conversation's provider assembly sends the summary plus the live
   tail and never an archived message.
3. A marker without a valid summary, a watermark outside the branch or an
   oversized summary leaves the conversation whole and the import succeeds with a
   counted warning.
4. A format 10 bundle still imports whole; the checksum, dry-run and 32 MiB cap
   behave as before.
5. The full gate set passes.

## 12. Stop conditions

- If ADR-0033 is not accepted, do not start.
- If an archived marker can be applied without its summary, stop.
- If a summary can be installed with a watermark that is not a message of its
  branch, stop.
- If import can lose or duplicate a message, stop.
- If the additive sections require a breaking change to an existing client
  type, stop and re-scope.

## 13. Closure evidence and handoff

Closure record at `plans/closure/local-ops/002-status.md` with the round-trip
fixtures, the live/archived/summary before and after, the fail-open warnings, the
old-bundle import, the checksum evidence and the format-11 documentation. Handoff:
a future format may carry the model summary's provenance; it must not change the
both-or-neither rule.