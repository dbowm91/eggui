# H010 — Static asset delivery: caching, compression and a byte budget

Status: **ready** (2026-12-11). Planning only; no code or asset change is implemented.
Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No new dependency; `flate2` is already in `eggui-server`.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: web delivery.

## 1. Objective

Make the embedded frontend behave like a web tier: immutable caching for hashed
assets, revalidation for the entry document, gzip for text, and a byte budget that
stops the 18 MB binary payload from growing silently. Cut cold-load bytes and the
per-node bandwidth a hosted deployment pays for every account.

## 2. Readiness and dependencies

- **Hard:** none.
- **Soft:** none.
- **Interface:** `static_response`, the SPA fallback rule, the CSP and security
  headers, and the browser gates that load the app.

## 3. Inspected current-state evidence

- `static_response` (`main.rs:23990-24023`) resolves an embedded path, guesses the
  MIME type and returns the bytes. It sets no `Cache-Control`, no `ETag`, no
  `Last-Modified` and no `Vary`.
- The binary embeds `../../web/dist/` through `rust-embed` (`main.rs:654-656`).
- `web/dist` is 18 MB: a 2.2 MB JavaScript bundle and several multi-megabyte PNGs
  (3.4 MB, 3.4 MB, 2.9 MB, 2.5 MB, 1.9 MB) among 89 files.
- The remote-asset path does set a max-age (`main.rs:8794-8806`); the embedded path
  does not, so the two asset responses disagree.
- Vite emits content-hashed filenames under `/assets/`; the SPA fallback serves
  `index.html` for extensionless paths (`main.rs:24000-24010`).
- CSP is same-origin only and must not change.

## 4. Invariants and non-goals

- **SPA fallback unchanged.** Extensionless client routes still return `index.html`;
  a missing file with an extension still returns 404.
- **Path guard unchanged.** The `..` and backslash refusal stays.
- **CSP and security headers unchanged.**
- **No visual change without owner approval.** Converting or downscaling a product
  image is a visual change; the byte budget may be met by not shipping an unused
  asset, which is not.
- **No new dependency.** gzip uses `flate2`; brotli is a named follow-up.
- **Non-goals:** a CDN configuration, service-worker offline caching, HTTP/2 push,
  image-format changes without approval, and any change to the API.

## 5. Expected changes

**Caching.** `/assets/*` (hashed filenames) returns
`Cache-Control: public, max-age=31536000, immutable`. `index.html` and the SPA
fallback return `Cache-Control: no-cache` plus a weak `ETag` derived once from the
embedded bytes; `If-None-Match` returns 304. Every static response gains
`Vary: Accept-Encoding` when a compressed variant exists.

**Compression.** Text types (JavaScript, CSS, HTML, JSON, SVG) at or above 1 KiB are
gzipped lazily through `flate2` and held in a bounded in-memory cache (8 MiB). When
`Accept-Encoding` includes gzip, the compressed bytes are returned with
`Content-Encoding: gzip` and `Content-Length` of the compressed body. Binary images
are never compressed.

**Budget.** A script `web/scripts/asset-budget.mjs` asserts total dist ≤ 8 MB,
JavaScript ≤ 3 MB and no single asset > 2 MB, and it runs in CI. The pet PNGs are
audited: an unused asset is removed, and a used one is re-encoded only with owner
approval recorded in the closure record.

**Docs.** `docs/local-operations.md` notes the cache behaviour for operators
running a proxy in front of EggUI; the proxy must not strip `Vary`.

## 6. Work packages

1. **Header policy.** Cache-Control, ETag, 304 and Vary in `static_response`, with
   unit tests for each path class.
2. **Compression cache.** Lazy gzip, bounded cache, negotiation parsing, and a test
   that a gzip client receives fewer bytes with the same content type.
3. **Budget script and CI.** The byte budget, the largest-asset check, and a failure
   message that names the offending file.
4. **Asset audit.** A list of assets by size and reference; remove unreferenced files;
   propose any visual change to the owner instead of applying it.
5. **Browser verification.** A second page load revalidates `index.html` and does not
   re-download hashed assets; the app still boots from a deep route.

## 7. Crash, cancel and concurrency semantics

The compression cache is populated on first request; concurrent misses may compress the
same asset twice and the second result replaces the first — bounded memory, no
correctness effect. The cache is process-local and resets on restart. No request holds a
lock while compressing; the cache uses a mutex only around insert and lookup.

## 8. Migration and compatibility

No schema and no API change. A cached older client may hold an `index.html` for the
lifecycle of one navigation; `no-cache` forces revalidation, so a deploy is picked up
on the next load. Hashed assets never change under a given name.

## 9. Tests and verification

Focused: header assertions for `/assets/x.js`, `/`, a deep route and a missing file;
304 on `If-None-Match`; gzip negotiation; cache bound. Browser: the app boots from a
deep link and a reload does not re-download hashed assets (Playwright request log).
Budget: the script fails on an over-budget tree.

`@sh
cd /Users/davidbowman/projects/eggui
export PATH=/opt/homebrew/opt/node@22/bin:$PATH
npm --prefix web run build
node web/scripts/asset-budget.mjs
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 static
npm --prefix web test -- --run src
`@

## 10. Acceptance

1. `/assets/*` responses carry one-year immutable caching; `index.html` carries
   `no-cache` and an `ETag` that yields 304 when unchanged.
2. A gzip-capable client receives the compressed text body and the identical bytes
   after decompression.
3. The dist budget passes at ≤ 8 MB with no single asset above 2 MB; every removal is
   recorded and no visual change is made without owner approval.
4. The app boots from a deep route and from a cold cache in the browser gate.
5. No CSP, path-guard or SPA-fallback test changes.

## 11. Stop conditions

Stop and re-scope if: a cache header would make a deploy invisible past one revalidation;
compression changes a content type or a byte; the budget can only be met by a visual
change the owner has not approved; or the SPA fallback or path guard must change.

## 12. Closure evidence and handoff

The closure record names the header policy, the compression cache bound, the byte
budget before and after, the asset audit result and the browser request log. A CDN or
brotli remains outside this plan; H012's router may serve the same headers.
