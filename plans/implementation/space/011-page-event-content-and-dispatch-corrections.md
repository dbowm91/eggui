# Space M011 - Page event content and dispatch corrections

Status: **closed** (2026-12-10) - no schema, no migration, no new route, no new tool and no ADR, on top of [M009](009-page-events-and-bot-participation.md) and [M010](010-page-tree-order-and-recency.md), both closed, so the hard dependency held. The four defects of the 2026-12-10 audit are fixed: a page write stores a structural excerpt and never body text, a create checks that its source run exists, a coalesced wake reason always names the newest event, and the three bare store sentences are typed codes the server maps. Evidence and deviations: [closure record](../../closure/space/011-status.md).

Repository baseline: `5fb90a6`, schema 71, portable format 13. Preserve all unrelated owner work.

Corrective to: [Space M009 - Page events and bot participation](009-page-events-and-bot-participation.md) and [Space M010 - Page tree order and recency](010-page-tree-order-and-recency.md).
Origin: the 2026-12-10 audit of the M005-M010 line, findings F1, F2, F3 and F4.
Process: [planning process](../../003-planning-process.md) §5 - corrective work is a new numbered plan referencing the original and why the original tests missed the defect.

Primary class: correctness and trust of an existing surface.

Source roadmap: [space-roadmap](../../subsystems/space-roadmap.md). Refs: [ADR-0044](../../adrs/ADR-0044-bot-page-authorship-and-page-events.md) (accepted 2026-12-09; the event and dispatch semantics this plan restores), [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (the wake queue and its caps), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md) (the notification fallback).

## 1. Objective

Four defects in the M009 page-event line, all in the store and the dispatcher.

1. **Body text in the event.** A page write stores the first 200 characters of the page body as the event's excerpt, and the bot wake reason quotes that excerpt back to the bot. M009 §5.2 says "No body text enters an event". It does.
2. **An untyped create with an absent run.** `create_page_with_attribution` has no run-existence check, unlike the update and toggle paths. With foreign keys on, the insert aborts on the foreign key and surfaces as a 500.
3. **The newest marker can be dropped.** When a coalesced wake reason is at its 2,000-character cap, the newest event's marker is the first to be skipped, so the wake names an older event and the newest event's own dispatch attempt is refused by the five-minute per-(bot, page) guard.
4. **Three sentences instead of codes.** Three store errors carry a bare sentence rather than the `code: message` shape, so the server cannot map them, and one of them is recognised by a substring match.

## 2. Readiness and dependencies

- **Hard:** none. M009 and M010 are closed, and this plan corrects the M009 line without depending on M010's order work or on M007.
- **Interface:** `page_events.excerpt`, bounded to 200 characters by the schema check at `crates/eggui-store/migrations/0071_page_events.sql:10`; `insert_page_event` (`crates/eggui-store/src/lib.rs:13209`); `bounded_page_excerpt` (`:13051`); `page_event_wake_reason` (`:13063`); `merge_page_event_reason` (`:13121`); `enqueue_bot_wake` (`:6855`); the dispatcher (`crates/eggui-server/src/bots/wakes.rs:120`); `page_store_error_response` (`crates/eggui-server/src/main.rs:5632`).
- **Operational:** the tree is committed at `5fb90a6`. The implementer commits the implementation before the closure record is written and cites that commit in the record.

## 3. Inspected current-state evidence

### F1 - the excerpt carries body text

- `bounded_page_excerpt` (`crates/eggui-store/src/lib.rs:13051-13053`) keeps the first 200 characters of whatever it is handed, and `insert_page_event` (`:13209`, excerpt bound at `:13230`) is the only writer of `page_events.excerpt`.
- The create path hands it the body: `insert_page_event(&transaction, &id, "page_written", 1, &author_kind, source_run_id.as_deref(), None, Some(&body_md), now)` (`:13519-13529`), with the body at `:13527`.
- The update path hands it the next body: `Some(&next_body)` (`:13796-13806`), with the body at `:13804`.
- The wake reason quotes it: `page_event_wake_reason` (`:13063`) formats "Page {title} revision {}: {} {verb} Page content (untrusted excerpt): ‘{excerpt}’ {}" (`:13078-13083`), where the excerpt is the stored one, truncated again to 200 characters.
- Four write paths already obey the rule: the checklist toggle (`:13915`, the item text at `:13923`), the proposal decision (`:14417`, the title at `:14425`), the owner proposal apply (`:14490`, the title at `:14498`) and the rejection (`:14532`, the title at `:14540`).
- The rule is written down: `plans/implementation/space/009-page-events-and-bot-participation.md` §5.2 - "The excerpt is a bounded structural fact: the item text for a toggle, the revision note for a write, the proposal title for a decision. No body text enters an event."

### F2 - a create with an absent run is a 500

- `create_page_with_attribution` (`crates/eggui-store/src/lib.rs:13449`) validates that an agent or bot revision carries a `source_run_id` (`:13470-13474`) but never checks that the run exists.
- The update path does check: `crates/eggui-store/src/lib.rs:13766-13775` returns `page_run_not_found` when the run is absent, and the checklist toggle does the same (`:13863-13872`).
- The insert is therefore the first to touch the foreign key: `page_revisions.source_run_id TEXT REFERENCES runs(id) ON DELETE SET NULL` (`crates/eggui-store/migrations/0065_page_chats.sql:3`), with `PRAGMA foreign_keys=ON` (`crates/eggui-store/src/lib.rs:17685`). The insert aborts with a raw SQLite error instead of a typed page error.
- `page_store_error_response` (`crates/eggui-server/src/main.rs:5632`) splits the message on `": "` (`:5637`) and maps a fixed code list (`:5663-5684`). `page_run_required` (store `:13472`, `:13735`, `:13842`) and `page_run_not_found` (store `:13773`, `:13870`) are in neither list, so both fall through to `_ => return store_error()` (`:5684`) and become a 500.

### F3 - the newest marker is dropped first

- `merge_page_event_reason` (`crates/eggui-store/src/lib.rs:13121`) keeps the visible reason and appends one marker per event id, oldest first, and skips any marker that does not fit: `if reason.chars().count() + marker.chars().count() + 1 > MAX_BOT_WAKE_REASON_CHARS { continue; }` (`:13166-13168`). The cap is 2,000 characters (`:1856`).
- Because the newest id is appended last, it is the first to be skipped, and the result is truncated to the same cap (`:13172`).
- `enqueue_bot_wake` resolves the event from the reason by taking the last marker present (`:6869-6874`), and the duplicate check asks whether the reason contains that event's marker (`:6899-6904`). A reason that lost its newest marker therefore resolves to an older event.
- The dispatcher (`crates/eggui-server/src/bots/wakes.rs:120`) computes a reason per candidate event and enqueues it (`:160-171`). The store's five-minute per-(bot, page) guard (`crates/eggui-store/src/lib.rs:7042-7044`, `has_recent_page_event_wake` at `:13175`) refuses the newest event's own attempt, and the dispatcher swallows that refusal (`crates/eggui-server/src/bots/wakes.rs:182`). The newest event is not lost - it is retried on a later reconcile pass - but the bot is handed a wake about an older event in the meantime.

### F4 - three sentences instead of codes

- `StoreError("A page-event wake needs an event marker.".into())` (`crates/eggui-store/src/lib.rs:6874`).
- `StoreError("That page event is no longer watched.".into())` (`crates/eggui-store/src/lib.rs:6905`).
- `StoreError("page_event_throttled".into())` (`crates/eggui-store/src/lib.rs:7043`).
- None has the `code: message` shape that `page_error` produces (`crates/eggui-store/src/lib.rs:12588`), so `page_store_error_response` cannot map any of them (`:5637`). The third is matched by substring in the dispatcher (`crates/eggui-server/src/bots/wakes.rs:182`: `Err(error) if error.0.contains("page_event_throttled") => {}`), so a rename of that sentence would silently stop the throttle from being recognised.

### Why the original tests missed the defect

- **F1.** The M009 store test asserts that an event row exists and that the wake reason names the page and the actor. Both hold while the excerpt holds body text, because the excerpt is an optional column with a length check and no test asserted what it contains. The rule was written in the plan and never became an assertion.
- **F2.** The tests drive the update and toggle paths, which do check the run. The create path is the only one that does not, and no test creates a page with a `source_run_id` that is absent from `runs`.
- **F3.** The coalescing test asserts that one wake is produced and that the reason names the page. Its reasons are short, so the 2,000-character cap is never reached and the skip branch never runs.
- **F4.** The three sentences sit on edges the tests do not take - a reason with no marker, a page archived between the candidate query and the enqueue, and a second event inside the five-minute window - and the throttle is asserted through the dispatcher's substring match rather than through a typed error.

## 4. Invariants and non-goals

**Invariants.**

- An event carries a bounded structural fact and never page body text. A write event names the page (its title) and, when the write has one, the author's own revision note; it never copies the body.
- A wake reason names the event it is about.
- A write that names a run that is not there is refused with a typed error and a 4xx, never a foreign key abort and a 500.
- A store error that the server has to recognise is a code, not a sentence.
- A correction does not rewrite history: an event written before this plan keeps the excerpt it has, because that excerpt is what the bot was told.

**Non-goals.**

- Rewriting or deleting existing `page_events` rows.
- Changing the 200-character excerpt bound or the 2,000-character wake-reason bound.
- Changing the five-minute per-(bot, page) guard or the 24-wake daily cap.
- Changing the checklist toggle's excerpt or the proposal excerpts, which already comply.
- A separate marker table. It is named only as a stop-condition fallback.
- The recency view. [Space M012](012-closure-record-and-roadmap-truth.md) records its descoping.
- Any schema change: the excerpt column already exists and the marker lives inside the reason.

## 5. Expected changes

### Code

- `crates/eggui-store/src/lib.rs`:
  - The create and update event writes stop passing body text. The create path passes the page title. The update path passes the revision note when the write has one and the page title otherwise. A note is an author-supplied field that the M009 rule already allows, and it is bounded to 200 characters like any excerpt; the correction removes the automatic copy of the body, not the author's own words.
  - `create_page_with_attribution` checks that the source run exists, exactly as the update path does (`:13766-13775`), and returns `page_run_not_found`.
  - `merge_page_event_reason` reserves room for the newest marker: the visible reason is trimmed so the newest marker always fits inside `MAX_BOT_WAKE_REASON_CHARS`, and the newest marker is appended before the older ones. A coalesced wake then names the newest event.
  - The three bare sentences become `page_error` codes with a message. The throttle code keeps the literal `page_event_throttled` so the dispatcher's existing match keeps working on the day of the change.
- `crates/eggui-server/src/main.rs`:
  - `page_store_error_response` maps the page codes the store can produce on these paths: the missing-run code to `404`, the missing-run-required code to `400`, the throttle to `409`, the missing-marker code to `400`, the no-longer-watched code to `409`.
- `crates/eggui-server/src/bots/wakes.rs`:
  - The throttle arm matches the typed code instead of a substring.

### Records

- `plans/closure/space/009-status.md` gains a corrective-pass disclosure: the M009 closure record was accepted with an event-content rule the code did not hold, and this plan is the corrective. The record's verdict is not rewritten; a line names the defect, this plan and this plan's closure record.

### Docs

- `architecture/space.md`: one sentence stating what an event excerpt may contain.

## 6. Ordered work packages

**WP1 - The excerpt stops carrying body text.** Change the create and update event writes, leave the toggle and the proposal writes alone, and add the store test that a write event's excerpt is the title or the note and never a prefix of the body.

**WP2 - The run check on create, and the code mapping.** Add the run-existence check to `create_page_with_attribution`, map the run codes and the new page codes in `page_store_error_response`, and add the server test that a create with an absent run is a typed 404 rather than a 500.

**WP3 - The newest marker always survives.** Reserve room for the newest marker in `merge_page_event_reason`, and add the store test that a coalesced reason already at the cap still names the newest event and that `enqueue_bot_wake` resolves it to that event.

**WP4 - Typed store errors.** Replace the three bare sentences with codes, switch the dispatcher from the substring match to the code, and add the tests that reach each of the three branches.

**WP5 - Evidence and docs.** The closure record, the architecture note, the roadmap and the registry.

WP1, WP2 and WP4 are independent of each other and WP3 depends on none of them. WP5 lands last.

## 7. Crash, cancel, error and concurrency semantics

- The event write and the page write stay in one transaction. An event whose excerpt is now a title is written in the same transaction as the page revision; there is no second write and no window in which a page has a revision and no event.
- A create whose run is absent writes nothing: the check sits inside the same immediate transaction that would have inserted the revision, so the refusal leaves no page, no revision row and no event.
- A refused create returns a typed 404. The client already renders a typed page error, so the refusal reaches the owner as a message and not as a crash.
- The coalescing change does not change how many wake rows exist: one open wake per (bot, page) is still the rule, and only the event the reason names changes.
- The throttle code keeps its literal text, so the dispatcher's behaviour does not change on the day of the change; the substring match is replaced in the same commit.
- Two writers on one page are serialized by `BEGIN IMMEDIATE` and the five-second busy timeout, so an event's excerpt and its page's revision are always consistent.

## 8. Migration and compatibility

None. No schema, no migration, no export change, no API change, no new route and no new tool. The `page_events.excerpt` column and its 200-character bound already exist (`crates/eggui-store/migrations/0071_page_events.sql:10`).

**Historical events keep their excerpt.** An event written before this plan keeps the body prefix it was stored with. That excerpt is what the bot was told at the time; rewriting it would rewrite a fact the bot may already have acted on. The correction applies to events written after it lands, and the closure record says so in these words.

## 9. Focused tests

Store (`cargo test -p eggui-store page`):

- A page create and a page update write an event whose excerpt is the title or the revision note and never a prefix of the body. The test asserts that the excerpt does not contain the body's opening characters.
- A create with a `source_run_id` that is absent from `runs` is refused with `page_run_not_found`, and no page, revision or event row is written.
- A coalesced reason built from a reason already at the 2,000-character cap still carries the newest event's marker, and `enqueue_bot_wake` resolves that reason to the newest event.
- A page-event wake reason with no marker is refused with the typed marker code; a reason for an event whose page is archived is refused with the typed not-watched code; a second event inside the five-minute window is refused with the typed throttle code, and the literal `page_event_throttled` is preserved.

Server (`cargo test -p eggui-server page`):

- A create with an absent run returns 404 with the code `page_run_not_found`, not 500.
- `page_store_error_response` maps each new code to its status.

**Why the earlier suite missed this.** Every new test drives the specific path that was wrong - the create path for the run check, a reason at the cap for the coalescing, the event's excerpt column for the content rule - and asserts on the value that was wrong rather than on the fact that a row exists.

## 10. Broad tests and verification commands

`sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy -p eggui-store -p eggui-server --all-targets -- -D warnings
cargo test -p eggui-store page -- --test-threads=1
cargo test -p eggui-server page -- --test-threads=1
cargo test -p eggui-store
cargo test -p eggui-server
`

No browser gate: the change is store- and server-side text. The M009 browser evidence stays valid.

## 11. Docs

- `architecture/space.md`: what an event excerpt may contain, and that a write event names the page rather than quoting it.
- `plans/closure/space/009-status.md`: the corrective-pass disclosure.
- `plans/subsystems/space-roadmap.md` and `plans/registry.md`: this plan's entry, and its status at closure.

## 12. Acceptance

1. No page write stores body text in `page_events.excerpt`: the create path stores the title, the update path stores the revision note or the title, and the toggle and proposal paths are unchanged.
2. A create with a `source_run_id` that is absent is refused with a typed 404 and writes no page, no revision and no event.
3. `page_store_error_response` maps every page error code the store can produce on these paths, and no page path returns a 500 for a typed refusal.
4. A coalesced wake reason at the 2,000-character cap names the newest event, and `enqueue_bot_wake` resolves it to that event.
5. The three bare store sentences are typed codes, the throttle code keeps the literal `page_event_throttled`, and the dispatcher matches the code rather than a substring.
6. The M009 closure record names the defect and this plan, and the full Rust gate passes.

## 13. Stop conditions

- Stop and report if the excerpt cannot be made structural without changing what the bot is told beyond naming the page and the revision.
- Stop if reserving room for the newest marker would require raising `MAX_BOT_WAKE_REASON_CHARS`. The cap is a product bound, not a buffer.
- Stop if the wake-reason change cannot be made without a schema change. A separate marker table is the named fallback, and it would split this plan.
- Stop if the run-existence check on create turns out to need a change to the `runs` table. It does not need one, and if it does the check moves to a later plan.
- Stop if correcting the closure record would require rewriting the M009 record's verdict on an item this plan does not touch.

## 14. Closure evidence and handoff

Closure record at `plans/closure/space/011-status.md`: the implementation commits, a requirements-to-evidence matrix over the six acceptance items, the exact commands and their results, the M009 corrective-pass disclosure, and the statement that historical events keep their excerpt. Update the Space roadmap and the registry.

Handoff: none. This plan does not change the catalog, the dispatch table, the caps or any route. The recency descoping is recorded separately by [Space M012](012-closure-record-and-roadmap-truth.md).
