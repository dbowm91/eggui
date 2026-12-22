import { expect, test, type Page, type Response } from '@playwright/test';

// The browser gate checks that hashed assets are cached immutably, the shell
// revalidates, and a deep client route still boots.
//
// The Rust tests in the server prove the header contract one response at a time.
// Only a browser proves that Chromium honours it: that a reload re-downloads no
// hashed asset, that it revalidates the shell, that a script is negotiated as
// gzip with the right Vary, and that the compressed script still runs far enough
// to mount the app. A header that compressed a script incorrectly would satisfy
// a unit test and fail here, because the app would not boot.
//
// The exact 304 is not asserted over the wire here: a browser is free to treat a
// reload as a revalidation without a conditional request, and a gate that depends
// on that choice is flaky. The server test asserts the 304 deterministically.
// This gate asserts what the browser decides: that a conditional request was
// attempted and that the asset bytes were not fetched again.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;

type SeenResponse = {
  url: string;
  path: string;
  status: number;
  cacheControl: string;
  contentEncoding: string;
  vary: string;
  etag: string;
};

function record(page: Page): SeenResponse[] {
  const seen: SeenResponse[] = [];
  page.on('response', (response: Response) => {
    try {
      const headers = response.headers();
      const url = new URL(response.url());
      seen.push({
        url: response.url(),
        path: url.pathname,
        status: response.status(),
        cacheControl: headers['cache-control'] ?? '',
        contentEncoding: headers['content-encoding'] ?? '',
        vary: headers.vary ?? '',
        etag: headers.etag ?? ''
      });
    } catch {
      // A response whose headers cannot be read is not one this gate asserts on.
    }
  });
  return seen;
}

const isAsset = (entry: SeenResponse) => entry.path.startsWith('/assets/');
const isScript = (entry: SeenResponse) => isAsset(entry) && entry.path.endsWith('.js');
const isDocument = (entry: SeenResponse) => entry.path === '/' || entry.path === '/index.html';

test('a cold load caches hashed assets immutably and compresses scripts', async ({ page }) => {
  const seen = record(page);
  await page.goto('/');
  await expect(page.locator('.app-sidebar')).toBeVisible();

  const assets = seen.filter(isAsset);
  expect(assets.length).toBeGreaterThan(0);
  for (const asset of assets) {
    expect(asset.status, asset.url).toBe(200);
    expect(asset.cacheControl, asset.url).toContain('immutable');
    expect(asset.cacheControl, asset.url).toContain('max-age=31536000');
  }

  const scripts = seen.filter(isScript);
  expect(scripts.length).toBeGreaterThan(0);
  const compressed = scripts.filter((entry) => entry.contentEncoding === 'gzip');
  expect(compressed.length).toBeGreaterThan(0);
  for (const entry of compressed) {
    // A proxy that strips Vary could hand a compressed body to a client that
    // never asked for one, so the header must be present on a variant.
    expect(entry.vary.toLowerCase(), entry.url).toContain('accept-encoding');
  }

  // A PNG is already compressed, so it is never gzipped.
  for (const image of assets.filter((entry) => entry.path.endsWith('.png'))) {
    expect(image.contentEncoding, image.url).toBe('');
  }

  // A deploy has to be picked up on the next load, so the shell is not cached.
  const document = seen.find(isDocument);
  expect(document).toBeTruthy();
  expect(document!.cacheControl).toContain('no-cache');
  expect(document!.etag).not.toBe('');
});

test('a reload revalidates the shell and re-downloads no hashed asset', async ({ page, request }) => {
  await page.goto('/');
  await expect(page.locator('.app-sidebar')).toBeVisible();
  // The first load keeps fetching after the sidebar mounts: a font, a CSS chunk
  // and a pet image can land late. Attaching the recorder before the network
  // settles would count the tail of the first load as a reload re-fetch.
  await page.waitForLoadState('networkidle');

  const seen = record(page);
  await page.reload();
  await expect(page.locator('.app-sidebar')).toBeVisible();

  // A response event alone cannot tell a cache hit from a network fetch: the
  // browser reports the stored response either way. The transferred bytes can,
  // so the immutable claim is asserted on transferSize.
  const resources = await page.evaluate(() =>
    performance
      .getEntriesByType('resource')
      .map((entry) => {
        const timing = entry as PerformanceResourceTiming;
        return { name: timing.name, transferSize: timing.transferSize };
      })
      .filter((entry) => new URL(entry.name).pathname.startsWith('/assets/'))
  );
  expect(resources.length).toBeGreaterThan(0);
  expect(
    resources.filter((entry) => entry.transferSize > 0).map((entry) => entry.name),
    'a reload transferred bytes for a content-hashed asset'
  ).toEqual([]);

  // The shell is not cached: a reload fetches it again.
  const document = seen.find(isDocument);
  expect(document).toBeTruthy();
  expect(document!.cacheControl).toContain('no-cache');
  expect(document!.status).toBe(200);

  // Chromium's own reload does not send If-None-Match for the document, so the
  // 304 path is asserted by a client that does store and send the validator.
  // The server test proves the 304 deterministically; this proves it over HTTP
  // through the same harness.
  const shell = await request.get('/');
  expect(shell.status()).toBe(200);
  expect(shell.headers()['cache-control']).toContain('no-cache');
  const etag = shell.headers()['etag'];
  expect(etag).toBeTruthy();
  const revalidated = await request.get('/', { headers: { 'If-None-Match': etag } });
  expect(revalidated.status()).toBe(304);
});

test('a deep client route boots from the shell', async ({ page }) => {
  const seen = record(page);
  // A hash route is the deep link this app has. The shell is fetched once and
  // the client router resolves the route, so the same header policy has to let
  // the app mount at a route that is not the entry route.
  await page.goto('/#/agents');
  await expect(page.locator('.app-sidebar')).toBeVisible();
  expect(page.url()).toContain('#/agents');

  const document = seen.find(isDocument);
  expect(document).toBeTruthy();
  expect(document!.cacheControl).toContain('no-cache');
  expect(seen.filter(isAsset).length).toBeGreaterThan(0);
});
