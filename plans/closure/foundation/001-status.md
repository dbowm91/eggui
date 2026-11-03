# Foundation M001 Closure — Rust/Svelte shell and HTTP qualification

Status: **closed**

## Implementation revision

The implementation is in the current uncommitted worktree, based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`. No implementation commit has been created. The handoff's stated baseline `9fffbe2a3e5b815922e7ce3356abb98d2ef80c7b` did not match the local repository HEAD.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Rust binary serves bundled Svelte UI and versioned health JSON | `web/e2e/foundation.spec.ts`: bundled workspace + health test; screenshots below |
| Browser reload and client route fallback, missing asset 404, static MIME and HEAD | Same browser test checks `/local/client-route`, missing `.js` path, and HEAD `/` |
| H1/Tower/Axum adapter, incremental SSE delivery and disconnect cancellation | Rust `eggserve_h1_streams_sse_incrementally_and_cancels_on_disconnect`; browser test reads the first event before releasing the second and verifies cancellation |
| Bounded body, Host/Origin and content type admission; no CORS | Browser admission test posts a body larger than 1 MiB and checks 413; forged Host 421; forged Origin 403; missing JSON media type 415; health response has no `Access-Control-Allow-Origin` |
| Loopback-only startup and config selection | Rust bind/CLI tests reject public bind addresses and cover config plus CLI parsing; server reads optional TOML config and `EGGUI_BIND` |
| Bounded shutdown of stalled streaming work | Rust SSE fixture shuts down the Eggserve runtime with a 100 ms drain budget and observes producer drop |
| No-JavaScript state is deliberate | Browser test checks the delivered static shell includes its no-JavaScript message |
| No fabricated chat or external font request | The shell says chat is still being set up; screenshot run has no page errors, and UI assets are self-hosted/embedded |

Desktop and 390 px mobile browser captures are [desktop.png](screenshots/desktop.png) and [mobile.png](screenshots/mobile.png). The mobile test confirms no horizontal overflow.

## Verification

All commands below completed successfully:

```text
rtk cargo fmt --all -- --check                                      passed
rtk cargo clippy --workspace --all-targets --all-features -- -D warnings   passed
rtk cargo test --workspace --all-targets --all-features -- --test-threads=1 5 passed
rtk npm --prefix web run check                                      passed, 0 diagnostics
rtk npm --prefix web run test                                       passed, 2 tests
rtk npm --prefix web run build                                      passed
rtk npm --prefix web run test:e2e                                   passed, 4 Chromium tests
rtk npm --prefix web audit --omit=dev                               passed, 0 production findings
```

The Playwright fixture server enables the `test-fixtures` Cargo feature. Its SSE and release routes are absent from ordinary builds. The direct Rust transport test separately covers connection close and process shutdown.

## Migration, security and known limits

There is no prior runtime data or schema to migrate. The server accepts only loopback IP socket binds, requires an exact listener Host, requires same-origin JSON for state-changing methods, emits no CORS permission, caps request bodies at 1 MiB, and uses Eggserve header limits. The shell and API have a restrictive CSP and standard content/referrer protections.

At Foundation M001 closure, the frontend was only a setup shell; Provider and Persistence M001 later added connection management, conversation storage and run APIs, and Chat M001 builds on them. The development dependency tree still has npm audit findings, including test/build tooling; `npm audit --omit=dev` reported zero production dependency findings at Foundation closure, and compatible automatic fixes were unavailable. Reassess the frontend toolchain during normal dependency maintenance.

No material transport divergence was needed: published `eggserve-server` 0.5 with its `tower` feature and Axum passed the real H1 streaming/cancellation fixtures. H2/H3 and non-loopback service remain unsupported.

## Recommendation and handoff

**Closed.** The API health/error envelopes are versioned, and the provider/store event contract is frozen in `architecture/generation-event-v1.md`. Provider and Persistence M001 have since closed against this boundary; Chat M001 consumes their integrated APIs.
