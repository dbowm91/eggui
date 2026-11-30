# Bots M018 — closure record

Status: **closed**; implementation and gates pass, and the live database was migrated on 2026-11-30.

Implementation commit `f7f939d` on branch `feat/reconcile-agent-web-memory-20261122`. Repository schema remains **56**; no migration. No message is deleted or rewritten.

Plan: [Bots M018](../../implementation/bots/018-visible-archive-boundary-and-admission.md).

## Implementation scope

- Compaction now retains up to `COMPACTION_KEEP_VISIBLE_MESSAGES = 8` visible user/assistant messages within `COMPACTION_KEEP_TAIL_BYTES = 64 * 1024`; wake briefs do not consume either budget. The newest visible message is retained even if it alone exceeds the byte budget (`crates/eggui-server/src/bots/compaction.rs:26-28,437-463`).
- Server admission uses `MAX_USER_MESSAGE_BYTES = 256 * 1024` (262,144 bytes). Send and edit refuse above-bound content before writing, with HTTP 413 and `message_too_large` (`crates/eggui-server/src/main.rs:92-93,5732-5734,5934-5936,17692-17700`). `ConversationContext.max_message_bytes` is additive; the checked-in schema and generated TypeScript were regenerated (`crates/eggui-core/src/client_api_dtos.rs:3246-3258`, `schema/client-api.schema.json:6460-6463`, `web/src/lib/client-api.generated.ts:2364-2370`).
- The composer uses the server-supplied bound and UTF-8 byte length to refuse over-limit drafts (`web/src/lib/app-state.svelte.ts:771-778`; `web/src/lib/components/chat/Composer.svelte:334-338`).
- For an over-cap non-bot dispatch, the server calls `compact_before` once before the pending message, reassembles once, then fails with `context_too_large` and the blocking message id if still over cap. Bot runs do not take this preflight path (`crates/eggui-server/src/main.rs:15760-15808`). The pending message is not archived.
- Added focused Rust tests and `web/e2e/m018-context-bound.spec.ts` browser evidence; the latter contains three M018 tests and the sibling M019 label test.

## Requirements to evidence

| # | Acceptance criterion | Evidence |
|---|---|---|
| 1 | Keep the newest eight visible owner/assistant turns live when wake briefs occupy the newest rows; do not archive a visible turn still in the tail. | `wake_briefs_do_not_consume_the_visible_keep_tail` (`crates/eggui-server/src/bots/compaction.rs:1492-1542`) leaves eight of nine visible turns live despite 24 briefs per turn; `visible_keep_tail_obeys_the_64_kibibyte_budget` (`:1545-1573`) keeps six roughly 10 KiB turns within 64 KiB; `newest_visible_message_stays_live_when_it_exceeds_the_byte_budget` (`:1576-1605`) keeps the newest 65,537-byte message. The all-brief boundary is separately covered below. |
| 2 | Refuse a new message over `max_message_bytes` with `message_too_large` and no stored row; refuse an over-bound composer draft. | `oversized_owner_send_is_refused_before_inserting_a_message` (`crates/eggui-server/src/main.rs:18109-18138`) verifies 413/code/no row; `oversized_message_edit_is_refused_without_changing_the_branch` (`:18140-18183`) verifies edit refusal; `M018 composer refuses a multibyte draft above the server byte bound` (`web/e2e/m018-context-bound.spec.ts:113-142`) verifies 262,146 UTF-8 bytes against 262,144, disabled Send, and re-enabled Send for a valid draft. |
| 3 | Recover an ordinary conversation with an oversized inherited live turn in one forced close; never archive the pending message; name the blocking ID if still over cap. | `ordinary_dispatch_preflight_closes_the_oversized_prefix_and_sends` (`crates/eggui-server/src/main.rs:35013-35118`) records one provider call and pending message live; assembled bytes fall from 2,324,075 to 7,478. `ordinary_dispatch_preflight_reports_a_still_oversized_pending_message` (`:35121-35193`) verifies `context_too_large` names the pending ID and leaves it live. |
| 4 | A 5 MiB compacted branch reads only its live tail, assembles under cap, and has read time that does not grow with the prefix. | `two_and_five_mib_compacted_prefixes_read_only_the_visible_tail` (`crates/eggui-server/src/main.rs:35195-35327`): each fixture retains 8 live tail bodies; 2 MiB / 5 MiB prefixes assemble to 4,890 / 4,898 bytes; median live reads are 2.243 / 2.443 ms. These are test-fixture measurements, not measurements of the live database. |
| 5 | Full gate set and browser evidence pass. | The full gate set and the browser gate are recorded verbatim in the Gates section below. `checked_in_schema_matches_the_rust_wire_types` passes; the Playwright run is 21 passed, with the M018 browser cases at `web/e2e/m018-context-bound.spec.ts:113,144,176`. |

## Gates

Recorded in `target/gate-results.md` and run by the parent on the final tree; not rerun for this closure task.

- `cargo test --offline -p eggui-core -- --test-threads=1` — 23 passed, 0 failed, 0 ignored (0.21s).
- `cargo test --offline -p eggui-store -- --test-threads=1` — 302 passed, 0 failed, 0 ignored (76.06s).
- `cargo test --offline -p eggui-server --bin eggui -- --test-threads=1` — 966 passed, 0 failed, 5 ignored (240.70s). The final count includes the Local Ops M002 import-assembly test added after this plan's implementation; the M018 tests are unchanged.
- `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` — clean, `-D warnings`.
- `cargo fmt --all -- --check` — clean (no output).
- `npm --prefix web run check` — generated types match schema; 0 errors and 0 warnings.
- `npm --prefix web run build` — built in 5.47s.
- `npm --prefix web run test` — 104 files, 1,054 tests passed (15.85s).
- Contract regeneration: `cargo run --offline -q -p eggui-core --bin client-api-schema -- schema/client-api.schema.json` (29 lines added), then `cd web && npm run generate:client-api-types` (14 lines added).
- Browser gate, from `web` with Node 22 and throwaway data/config directories:

  ```sh
  cd /Users/davidbowman/projects/eggui/web
  export PATH=/opt/homebrew/opt/node@22/bin:$PATH
  DATA=$(mktemp -d /tmp/eggui-e2e-data.XXXXXX); CFG=$(mktemp -d /tmp/eggui-e2e-cfg.XXXXXX)
  EGGUI_E2E_PORT=4193 EGGUI_MOCK_PROVIDER_PORT=4194 EGGUI_WIDGET_PORT=4195 \
    EGGUI_FIXTURE_PLUGIN_PORT=4196 EGGUI_E2E_DATA_DIR=$DATA EGGUI_E2E_CONFIG_DIR=$CFG \
    npx playwright test e2e/bots.spec.ts e2e/bot-memory-line.spec.ts e2e/m018-context-bound.spec.ts --retries=1
  ```

  Result: 21 passed (6.6m), all on the first attempt; configured retry was not used.

## Browser evidence

- `M018 composer refuses a multibyte draft above the server byte bound`: the 262,146-byte draft produced the over-limit alert and disabled Send; a short valid draft enabled it again (`web/e2e/m018-context-bound.spec.ts:113-142`).
- `M018 server refuses an over-bound send with 413 and stores no message`: HTTP 413/`message_too_large`; live/archive counts unchanged and conversation has zero messages (`:144-174`).
- `M018 compacted chat marks the archive and opens its read-only transcript`: four accepted 236,000-byte turns triggered real dispatch-preflight compaction; the live view showed the archive marker and turn 4, not turn 1; the read-only transcript showed turns 1 and 3 (`:176-210`).
- The spec's fourth new test, `M019 Settings labels the recorded bot usage as background memory work` (`:212`), is sibling M019 evidence, not an M018 feature.

The same behaviour was then confirmed on the migrated live dev server (`127.0.0.1:4173`) in a real browser: opening the `twentyracoons` chat and filling the composer with 131,073 U+00E9 characters (262,146 UTF-8 bytes, two over the server's 262,144-byte bound) showed the alert "This message exceeds the 256 KiB limit. Shorten it before sending." with the send button disabled; clearing the draft removed the alert and re-enabled the send button. The live page reported no console errors or warnings.

## Measured limits

- An all-brief branch is deliberately a no-op: `visible_keep_tail_start` returns `None` when there is no visible message, and compaction leaves the existing marker alone (`crates/eggui-server/src/bots/compaction.rs:179-185,437-464`). `all_brief_prefixes_leave_the_marker_alone_until_a_visible_turn_exists` verifies the unchanged marker and no archived rows, then verifies that adding one visible turn closes the older briefs and advances the boundary (`:1608-1694`). This is the plan's “otherwise the marker alone” case, not progress. When a visible turn exists, the boundary starts at the oldest retained visible message and older briefs close with that prefix.
- One pre-existing browser test is flaky under load, not broken. `web/e2e/bots.spec.ts:424` waits for transient `[data-bot-working]`, present only during a wake; separate runs failed at `:282`, `:303`, or `:424`, with the failing test moving between runs. Standalone runs passed: lines 268 and 303, 2 passed in 34.9s; line 424, 1 passed in 34.0s (30.4s of a 45s timeout). The final full suite passed all 21 tests on its first attempt.
- Existing assertion updates in `web/e2e/bots.spec.ts` and `web/src/lib/components/bots/bots-settings.test.ts` were required by sibling M019's rename from `Memory work:` to `Background memory work`; they are not M018 scope.
- **The live database was migrated on 2026-11-30** with the `f7f939d` binary. Backups first: a byte-exact SQLite copy and the CLI archive (manifest, 18 attachments, database) at `~/.local/share/eggui/backups/eggui-20261130-052708-pre-schema56.{sqlite3,tar.gz}`. The migration was rehearsed on an isolated copy of the live database before the real data directory was upgraded. Schema 54 → 56, `eggui doctor` green, and all 694 messages, 146 conversations, 148 branches, 7 summaries, 522 runs, 3 bots and 28 memories preserved. The dev server runs the new build on 127.0.0.1:4173. Rollback stays restore-only, because an older binary refuses a schema-56 database.
- The live upgrade did not archive anything, and that is the expected shape of this data. Both bot branches already carried a schema-54 summary whose watermark sits near the branch tip (`twentyracoons` v18, `sweatpants` v1), so only 12 messages each sit after the watermark and the compaction threshold is not crossed. All 351 and 50 messages stay live. The provider prompt is still bounded because assembly consumes the installed summary plus the tail rather than the whole branch, and when a compaction does fire the visible keep-tail will keep the owner turns live — `twentyracoons` has only 9 visible rows among its 351, the rest being wake briefs and dream answers.
- The 2 MiB / 5 MiB fixture results above are test data only, not live-database measurements.

## Recommendation

**closed** — implementation and recorded gates satisfy the five acceptance criteria, and the live database has been migrated to schema 56 behind two backups with the new build serving on the dev port. The remaining recorded limits are the absence of a compacted prefix on the migrated data and the load-sensitive browser test.
