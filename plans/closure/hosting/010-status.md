# Hosting H010 — Static asset delivery: closure record

Status: **conditionally closed** (2026-12-11). Caching, revalidation and gzip are
implemented and covered by passing tests. **Acceptance item 3 fails**: the dist tree
is 19.01 MB against an 8 MB budget and six assets exceed the 2 MB single-asset limit.
Item 4 was not verified in a browser. The budget script exists but is **not wired into
CI**, and wiring it now would fail the build, so it is deliberately unwired pending an
owner decision.

Plan: [010](../../implementation/hosting/010-static-asset-delivery.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No new dependency (`flate2` was already a server dependency), no API
and no schema change.

## Implementation commits on this branch

| Commit | Subject |
|---|---|
| `6aeee37` | feat(web): immutable asset caching, gzip and a dist byte budget (H010) |

## What changed

| Area | Change |
|---|---|
| Caching | `/assets/*` returns `Cache-Control: public, max-age=31536000, immutable`. The shell and the extensionless SPA fallback return `no-cache` with a weak ETag derived once from the embedded bytes, and `If-None-Match` yields 304. |
| Compression | Text types at or above 1 KiB are gzipped lazily through `flate2` and held in a bounded 8 MiB in-memory cache. `Content-Encoding: gzip`, `Content-Length` of the compressed body, and `Vary: Accept-Encoding` when a compressed variant exists. Binary images are never compressed. |
| Budget | `web/scripts/asset-budget.mjs` asserts total dist, total JavaScript and the largest single asset, and names the offending file on failure. Exposed as `npm run asset-budget`. |
| Docs | `docs/local-operations.md` tells an operator that a fronting proxy must preserve `Vary` and the conditional-request headers; `architecture/runtime-and-http.md` records the header policy. |

## Requirements-to-evidence matrix

| Plan section | Status and evidence |
|---|---|
| 10.1 `/assets/*` immutable, shell `no-cache` with an ETag that yields 304 | **met** — `static_hashed_assets_are_immutable_and_missing_extensions_are_404` and `static_index_and_spa_fallback_are_no_cache_with_a_stable_weak_etag`; `static_index_honors_if_none_match_with_304` covers the revalidation. |
| 10.2 a gzip client gets the compressed body and identical bytes after decompression | **met** — `static_gzip_negotiation_preserves_content_type_and_original_bytes`. |
| 10.3 dist within 8 MB, nothing above 2 MB | **FAILS** — see the byte budget section. |
| 10.4 the app boots from a deep route and from a cold cache in the browser gate | **not verified** — no Playwright request-log gate was added by this change and none was run. The Rust header tests prove the response contract, not that the app boots from it. |
| 10.5 no CSP, path-guard or SPA-fallback test changes | **met** — the only deletions in `main.rs` are the old `static_response` signature and its inline header insertion; the security-header wrapper, the path guard and the SPA rule are intact and their tests pass unmodified. |

## The byte budget, measured

`
npm run asset-budget
Dist: 19,009,824 bytes (19.01 MB) across 89 files
JavaScript: 2,527,095 bytes (2.53 MB) across 4 files
Budgets: total 8.00 MB, JavaScript 3.00 MB, single asset 2.00 MB
Asset budget FAILED
  total 19.01 MB exceeds 8.00 MB
  assets/percy-4elzWZ_t.png        3,555,790 bytes  referenced
  assets/inky-eu9IicsT.png         3,535,297 bytes  referenced
  assets/egg-e0eRGGn8.png          3,007,669 bytes  referenced
  assets/pigeon-B1O_o_ZS.png       2,669,102 bytes  referenced
  assets/index-DdMv58Yx.js         2,257,074 bytes  referenced
  assets/ferris-the-crab-DoSAfB_R.png 2,008,568 bytes  referenced
`

The JavaScript budget **passes** (2.53 MB against 3 MB) and no file is unreferenced, so
the plan's "remove an unused asset" route to the budget does not exist here. Meeting 8 MB
requires either re-encoding or downscaling six referenced assets — a visual change, which
section 4 forbids without owner approval — or raising the budget, which is an owner
decision. **Both are open and neither was taken.** The five largest PNGs alone account for
14.8 MB, so no JavaScript change can close the gap.

The reference audit is a build-output check: it proves an asset is named by the bundle, not
that a shipped surface displays it.

## Exact commands and results

`sh
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
cargo test -p eggui-server --bin eggui -- --test-threads=4 static  # 5 passed
node web/scripts/asset-budget.mjs                                  # exit 1, over budget
cargo fmt --all -- --check                                         # clean
`

The five tests are `static_hashed_assets_are_immutable_and_missing_extensions_are_404`,
`static_index_and_spa_fallback_are_no_cache_with_a_stable_weak_etag`,
`static_index_honors_if_none_match_with_304`,
`static_gzip_negotiation_preserves_content_type_and_original_bytes` and
`static_compression_cache_never_exceeds_its_byte_bound`.

## Divergences from the plan

- **The budget is not enforced in CI.** Section 6 package 3 says it runs in CI.
  `.github/workflows/release.yml` runs `npm run check`, `test`, `build` and the Playwright
  suite; it does not run `asset-budget`. Adding the step would turn the build red today,
  so the script ships as an available gate and the wiring is left to the owner decision
  above. This is stated rather than silently satisfied.
- **No browser gate** was added for item 4, so the deep-route and cold-cache claim rests on
  unit tests of headers alone.

## Known risks and what this record does not claim

- **The embedded binary still carries 19 MB.** Caching and gzip reduce repeat-visit bytes
  and transfer size, not the artifact size, the cold-load payload of the five large PNGs,
  or the binary size. The plan's objective of cutting cold-load bytes is only partly met:
  gzip helps text, and the images are already compressed.
- The compression cache is process-local and warms per process, so the first request for
  each text asset pays the compression cost.
- The five large PNGs are likely the pets. Shrinking them changes how the product looks,
  which is an owner decision, not an engineering one.

## Handoff

H012's router can serve the same header policy unchanged. A CDN, brotli and any image
re-encoding remain outside this plan. The owner must choose between a visual change and a
raised budget before this record can become a close.
