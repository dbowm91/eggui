import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/005/screenshots');

const initialBody = '# Alpha\nalpha bytes stay with Alpha\n## Child\nchild bytes stay in the subtree\n# Beta\nbeta bytes stay with Beta\n# Gamma\ngamma bytes stay with Gamma\n';

async function seedPage(request: APIRequestContext, title: string, body: string) {
  const response = await request.post('/api/v1/pages', { headers, data: { title, body_md: body } });
  expect([200, 201], await response.text()).toContain(response.status());
  const value = await response.json() as { id?: string; page?: { id: string } };
  const id = value.page?.id ?? value.id;
  expect(id).toBeTruthy();
  return id as string;
}

async function getStoredBody(request: APIRequestContext, id: string) {
  const response = await request.get('/api/v1/pages/' + encodeURIComponent(id), { headers: { Origin: origin } });
  expect(response.status(), await response.text()).toBe(200);
  return (await response.json() as { body_md: string }).body_md;
}

async function openPage(page: import('@playwright/test').Page, id: string, width: number, height: number) {
  await page.setViewportSize({ width, height });
  await page.goto('/');
  await page.evaluate(() => localStorage.setItem('eggui.theme', 'light'));
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.getByRole('region', { name: 'Space' })).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Page title' })).toHaveValue(/M005 section fixture/);
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(initialBody);
}

test('Space M005 folds locally, reorders a whole draft section, saves explicitly, and opens its copied anchor', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M005 section fixture', initialBody);
  await openPage(page, id, 390, 844);

  const alphaFold = page.getByRole('button', { name: 'Fold section Alpha' });
  await alphaFold.scrollIntoViewIfNeeded();
  const handleBox = await page.getByRole('button', { name: 'Actions for section Alpha' }).boundingBox();
  expect(handleBox).not.toBeNull();
  expect(handleBox!.width, 'the phone section handle is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
  expect(handleBox!.height, 'the phone section handle is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
  await alphaFold.click();
  await expect(alphaFold).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator('#sec-alpha-1 > .page-section-body')).toBeHidden();
  await page.reload();
  await expect(page.getByRole('button', { name: 'Unfold section Alpha' })).toHaveAttribute('aria-expanded', 'false');
  expect(await getStoredBody(request, id), 'folding never writes to the page').toBe(initialBody);

  const betaHandle = page.getByRole('button', { name: 'Actions for section Beta' });
  await betaHandle.focus();
  await page.keyboard.press('Alt+ArrowUp');
  const reordered = '# Beta\nbeta bytes stay with Beta\n# Alpha\nalpha bytes stay with Alpha\n## Child\nchild bytes stay in the subtree\n# Gamma\ngamma bytes stay with Gamma\n';
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(reordered);
  await expect(page.locator('.page-section-action-message')).toContainText('Moved “Beta” to position 1 of 3.');
  expect(await getStoredBody(request, id), 'a move stays in the draft until Save').toBe(initialBody);

  const save = page.getByRole('button', { name: 'Save', exact: true });
  const saved = page.waitForResponse(response =>
    response.request().method() === 'PATCH' && response.url().endsWith('/api/v1/pages/' + encodeURIComponent(id))
  );
  await save.click();
  expect((await saved).status()).toBe(200);
  expect(await getStoredBody(request, id)).toBe(reordered);

  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  await page.getByRole('button', { name: 'Actions for section Beta' }).click();
  await page.getByRole('menuitem', { name: 'Copy link' }).click();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain(origin + '/#/space/pages/' + encodeURIComponent(id) + '#sec-beta-1');
  const linkedPage = await page.context().newPage();
  await linkedPage.goto(copied);
  const target = linkedPage.locator('#sec-beta-1');
  await expect(target).toBeVisible();
  await expect(target).toHaveClass(/is-anchor-highlight/);
  await linkedPage.screenshot({ path: resolve(evidence, 'space-m005-anchor-390.png'), fullPage: true });
});

test('Space M005 pointer moves whole sibling sections and Escape cancels a drag', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M005 section fixture pointer', initialBody);
  await openPage(page, id, 1440, 900);

  const gamma = page.getByRole('button', { name: 'Actions for section Gamma' });
  const alphaHeading = page.locator('#sec-alpha-1 > .page-section-heading-row');
  const from = await gamma.boundingBox();
  const to = await alphaHeading.boundingBox();
  expect(from).not.toBeNull();
  expect(to).not.toBeNull();
  await page.mouse.move(from!.x + from!.width / 2, from!.y + from!.height / 2);
  await page.mouse.down();
  await page.mouse.move(to!.x + to!.width / 2, to!.y + to!.height / 2, { steps: 6 });
  await page.mouse.up();
  const moved = '# Gamma\ngamma bytes stay with Gamma\n# Alpha\nalpha bytes stay with Alpha\n## Child\nchild bytes stay in the subtree\n# Beta\nbeta bytes stay with Beta\n';
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(moved);
  await expect(page.locator('.page-section-action-message')).toContainText('Moved “Gamma” to position 1 of 3.');

  const alphaHandle = page.getByRole('button', { name: 'Actions for section Alpha' });
  const betaTarget = page.getByRole('button', { name: 'Actions for section Beta' });
  const alphaBox = await alphaHandle.boundingBox();
  const betaBox = await betaTarget.boundingBox();
  expect(alphaBox).not.toBeNull();
  expect(betaBox).not.toBeNull();
  await page.mouse.move(alphaBox!.x + alphaBox!.width / 2, alphaBox!.y + alphaBox!.height / 2);
  await page.mouse.down();
  await page.mouse.move(betaBox!.x + betaBox!.width / 2, betaBox!.y + betaBox!.height / 2, { steps: 4 });
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await expect(page.getByRole('textbox', { name: 'Markdown editor' })).toHaveValue(moved);
  await expect(alphaHandle).toBeFocused();
  await page.screenshot({ path: resolve(evidence, 'space-m005-moved-1440.png'), fullPage: true });
});

test('Space M005 passes the accessibility scan at three widths and keeps the handle targets', async ({ page, request }) => {
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M005 section fixture accessibility', initialBody);

  for (const [width, height] of [[1440, 900], [768, 1024], [390, 844]] as [number, number][]) {
    await openPage(page, id, width, height);

    const handleBox = await page.getByRole('button', { name: 'Actions for section Alpha' }).boundingBox();
    expect(handleBox).not.toBeNull();
    expect(handleBox!.width, 'the section handle is at least 24 CSS pixels at ' + width).toBeGreaterThanOrEqual(24);
    expect(handleBox!.height, 'the section handle is at least 24 CSS pixels at ' + width).toBeGreaterThanOrEqual(24);
    if (width <= 639) {
      expect(handleBox!.width, 'the phone section handle is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
      expect(handleBox!.height, 'the phone section handle is at least 44 CSS pixels').toBeGreaterThanOrEqual(44);
    }

    const accessibility = await new AxeBuilder({ page }).include('.space-page').analyze();
    const violations = accessibility.violations.flatMap(violation => violation.nodes.map(node => ({ id: violation.id, target: node.target, failure: node.failureSummary })));
    expect(violations, 'no accessibility violation at ' + width + 'px: ' + JSON.stringify(violations)).toEqual([]);

    if (width === 1440) {
      await page.screenshot({ path: resolve(evidence, 'space-m005-accessibility-1440.png'), fullPage: true });
    }
    if (width === 390) {
      await page.screenshot({ path: resolve(evidence, 'space-m005-accessibility-390.png'), fullPage: true });
    }
  }
});
