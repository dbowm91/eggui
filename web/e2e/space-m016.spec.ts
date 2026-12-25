import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

// The app reads at one smaller scale, the Space
// phone bar is one row, and every button keeps its label on one line.
//
// The owner asked on 2026-12-11 for a smaller type across the webapp, for
// the Space nav bar to use its vertical space well on a phone, and for the
// buttons to sit on one line rather than two.
//
// The gate measures each of those in the running build.

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/016/screenshots');

const BODY = [
  '# A section heading',
  '',
  'The owner reads this body on a phone and on a desktop.',
  '',
  '- one item',
  '',
  '> One quoted line.',
  ''
].join('\n');

async function seedPage(request: APIRequestContext, title: string): Promise<string> {
  const created = await request.post('/api/v1/pages', { headers, data: { title, body_md: BODY } });
  const value = await created.json() as { id?: string; page?: { id: string } };
  return (value.page?.id ?? value.id) as string;
}

async function openPage(page: Page, id: string, width: number, height: number): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto('/#/space/pages/' + encodeURIComponent(id));
  await expect(page.locator('.space-document')).toBeVisible();
}

async function fontSize(page: Page, selector: string): Promise<number> {
  return await page.locator(selector).first().evaluate(
    element => parseFloat(getComputedStyle(element).fontSize)
  );
}

/** The ramp the app hands to the browser, read off the root element. */
async function ramp(page: Page): Promise<Record<string, number>> {
  return await page.evaluate(() => {
    const style = getComputedStyle(document.documentElement);
    const out: Record<string, number> = {};
    for (const step of ['2xs', 'xs', 'sm', 'md', 'base', 'lg', 'xl', '2xl', '3xl', '4xl', '5xl']) {
      out[step] = parseFloat(style.getPropertyValue('--fs-' + step));
    }
    return out;
  });
}

test('Space M016 reads at one smaller scale', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M016 scale ' + Date.now().toString(36));
  await openPage(page, id, 1440, 900);

  const desktop = await ramp(page);

  // The body copy of the app reads small enough to be read.
  const body = await fontSize(page, '.page-block-text');
  expect(body, 'the document body').toBeLessThanOrEqual(14);
  expect(body, 'the document body is not microscopic').toBeGreaterThanOrEqual(12);
  const markdown = await fontSize(page, 'body');
  expect(markdown, 'the app body copy').toBeLessThanOrEqual(14);

  // The title is the biggest thing on the page, a heading is a step below
  // it, and the body is a step below that.
  const title = await fontSize(page, '.space-document-title');
  const heading = await fontSize(page, '.space-document h1.page-section-heading');
  expect(title, 'the document title').toBeLessThanOrEqual(30);
  expect(title, 'the document title is above the heading').toBeGreaterThan(heading);
  expect(heading, 'the heading is above the body').toBeGreaterThan(body);

  // The ramp runs upward without a hole in it.
  const steps = Object.values(desktop);
  for (let index = 1; index < steps.length; index += 1) {
    expect(steps[index], 'the ramp grows').toBeGreaterThan(steps[index - 1]);
  }

  await page.screenshot({ path: resolve(evidence, 'm016-scale-1440.png'), fullPage: false });

  // A phone reads a step below the desktop.
  await openPage(page, id, 390, 844);
  const phone = await ramp(page);
  expect(phone.lg, 'the phone body is a step below the desktop body').toBeLessThan(desktop.lg);
  expect(phone['4xl'], 'the phone title is a step below the desktop title').toBeLessThan(desktop['4xl']);
  const phoneBody = await fontSize(page, '.page-block-text');
  expect(phoneBody, 'the phone document body').toBeLessThanOrEqual(13);

  await page.screenshot({ path: resolve(evidence, 'm016-scale-390.png'), fullPage: false });
});

test('Space M016 folds the phone bar into one row', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M016 bar ' + Date.now().toString(36));
  await openPage(page, id, 390, 844);

  // The Space heading, the views, the page list and the page actions are
  // one row: the three bands share one line of the screen.
  const bands = await page.evaluate(() => {
    const pick = (selector: string) => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const rect = element.getBoundingClientRect();
      return { top: Math.round(rect.top), bottom: Math.round(rect.bottom), left: Math.round(rect.left), right: Math.round(rect.right) };
    };
    return {
      header: pick('.space-page-header'),
      pages: pick('.space-pages-bar'),
      toolbar: pick('.space-toolbar')
    };
  });
  expect(bands.header, 'the Space header').not.toBeNull();
  expect(bands.pages, 'the page list control').not.toBeNull();
  expect(bands.toolbar, 'the page actions').not.toBeNull();
  for (const name of ['pages', 'toolbar'] as const) {
    const band = bands[name]!;
    expect(band.top, 'the ' + name + ' band shares the header row').toBeLessThanOrEqual(bands.header!.bottom);
    expect(band.bottom, 'the ' + name + ' band shares the header row').toBeGreaterThanOrEqual(bands.header!.top);
  }

  // The bar fits the phone: nothing is cut off at the edge.
  const overflow = await page.evaluate(() => {
    const header = document.querySelector('.space-page-header');
    if (!header) return -1;
    return header.scrollWidth - header.clientWidth;
  });
  expect(overflow, 'the bar does not overflow the phone').toBeLessThanOrEqual(0);

  // The document starts after the two-row editor head, near the top of the
  // screen.
  const head = await page.locator('.space-editor-head').boundingBox();
  expect(head, 'the editor head is laid out').not.toBeNull();
  const document = await page.locator('.space-document').boundingBox();
  expect(document, 'the document is laid out').not.toBeNull();
  expect(document!.y, 'the document starts after the editor head')
    .toBeGreaterThanOrEqual(head!.y + head!.height - 1);
  expect(document!.y, 'the document starts near the top of a phone').toBeLessThanOrEqual(200);

  // And the page the owner opened is on the screen.
  const editor = await page.locator('.space-editor').boundingBox();
  expect(editor!.y + editor!.height, 'the page fits the first viewport on a phone').toBeLessThanOrEqual(844);

  await page.screenshot({ path: resolve(evidence, 'm016-bar-390.png'), fullPage: false });
});

/** The surfaces a phone reaches, and the routes they live on. */
const SURFACES = [
  { name: 'chat', path: '/#/chat' },
  { name: 'agents', path: '/#/agents' },
  { name: 'settings', path: '/#/settings' },
  { name: 'tasks', path: '/#/tasks' },
  { name: 'scheduled', path: '/#/scheduled' },
  { name: 'space', path: '/#/space/pages' }
];

test('Space M016 keeps the one-line button rule honest across the app', async ({ page }) => {
  test.setTimeout(180_000);
  await mkdir(evidence, { recursive: true });
  await page.setViewportSize({ width: 390, height: 844 });

  for (const surface of SURFACES) {
    await page.goto(surface.path);
    await page.waitForTimeout(1200);

    const audit = await page.evaluate(() => {
      // A button inside a sideways scroller is meant to be wider than the
      // screen, so it is not an offender.
      const inScroller = (element: Element) => {
        let node: Element | null = element.parentElement;
        while (node) {
          const overflowX = getComputedStyle(node).overflowX;
          if (overflowX === 'auto' || overflowX === 'scroll') return true;
          node = node.parentElement;
        }
        return false;
      };
      const offenders: Array<{ label: string; why: string }> = [];
      for (const element of Array.from(document.querySelectorAll('button, a.btn'))) {
        const rect = element.getBoundingClientRect();
        if (rect.width === 0 || rect.height === 0) continue;
        if (inScroller(element)) continue;
        const label = (element.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 40)
          || element.getAttribute('aria-label')
          || '(no name)';
        // The label has to stay inside its own button.
        const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
        let textRight = -1;
        while (walker.nextNode()) {
          const node = walker.currentNode;
          if (!(node.textContent ?? '').trim()) continue;
          const range = document.createRange();
          range.selectNodeContents(node);
          for (const box of range.getClientRects()) {
            if (box.width === 0) continue;
            textRight = Math.max(textRight, box.right);
          }
        }
        if (textRight > rect.right + 1) offenders.push({ label, why: 'the label runs past its button' });
        // The button has to stay inside its own box.
        if (element.scrollWidth > element.clientWidth + 1) offenders.push({ label, why: 'the button cuts its own label off' });
        // And it has to stay on the phone.
        if (rect.right > window.innerWidth + 1 || rect.left < -1) offenders.push({ label, why: 'the button is off the phone' });
      }
      return {
        offenders,
        pageOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth
      };
    });

    expect(audit.offenders, 'the buttons on ' + surface.name).toEqual([]);
    expect(audit.pageOverflow, 'the page does not scroll sideways on ' + surface.name).toBeLessThanOrEqual(0);
    await page.screenshot({ path: resolve(evidence, 'overflow-' + surface.name + '-390.png'), fullPage: false });
  }
});

test('Space M016 keeps the page chat and a four-digit page count in the phone bar', async ({ page, request }) => {
  test.setTimeout(120_000);
  await mkdir(evidence, { recursive: true });
  const id = await seedPage(request, 'M016 chat ' + Date.now().toString(36));

  // The page chat arrives with the route, so the bar holds a chat control
  // even when the page has no agent run against it yet.
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/space/pages/' + encodeURIComponent(id) + '?chat=conv-m016');
  await expect(page.locator('.space-document')).toBeVisible();
  const link = page.getByRole('link', { name: 'Open page chat', exact: true });
  await expect(link).toBeVisible();

  // The desktop has room for the word; the phone has room for the glyph.
  const desktop = await link.evaluate(element => ({
    word: getComputedStyle(element.querySelector('.space-chat-word')!).display,
    glyph: getComputedStyle(element.querySelector('.space-chat-icon')!).display
  }));
  expect(desktop.word, 'the desktop shows the word').not.toBe('none');
  expect(desktop.glyph, 'the desktop hides the glyph').toBe('none');
  await page.screenshot({ path: resolve(evidence, 'm016-chat-1440.png'), fullPage: false });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  const phone = await link.evaluate(element => ({
    word: getComputedStyle(element.querySelector('.space-chat-word')!).display,
    glyph: getComputedStyle(element.querySelector('.space-chat-icon')!).display
  }));
  expect(phone.word, 'the phone hides the word').toBe('none');
  expect(phone.glyph, 'the phone shows the glyph').not.toBe('none');
  await page.screenshot({ path: resolve(evidence, 'm016-chat-390.png'), fullPage: false });

  // The bar holds the chat control and still fits a four-digit page count.
  const bar = await page.evaluate(() => {
    const header = document.querySelector('.space-page-header');
    const badge = document.querySelector('.space-pages-count');
    const pagesBar = document.querySelector('.space-pages-bar');
    const toolbar = document.querySelector('.space-toolbar');
    const bar = document.querySelector('.space-bar');
    if (!header || !badge || !pagesBar || !toolbar || !bar) return null;
    badge.textContent = '1234';
    const gap = parseFloat(getComputedStyle(bar).columnGap);
    return {
      overflow: header.scrollWidth - header.clientWidth,
      free: bar.clientWidth - (pagesBar.offsetWidth + gap + toolbar.offsetWidth)
    };
  });
  expect(bar, 'the bar is measurable').not.toBeNull();
  expect(bar!.overflow, 'the bar does not overflow with a four-digit page count').toBeLessThanOrEqual(0);
  expect(bar!.free, 'the bar has room for a four-digit page count').toBeGreaterThan(0);
});

test('Space M016 keeps every button label on one line', async ({ page, request }) => {
  test.setTimeout(120_000);
  const id = await seedPage(request, 'M016 buttons ' + Date.now().toString(36));
  await openPage(page, id, 390, 844);

  const buttons = await page.evaluate(() => {
    const scope = '.space-page-header button, .space-editor-head button';
    const found: Array<{ label: string; lines: number; textRight: number; buttonRight: number }> = [];
    for (const element of Array.from(document.querySelectorAll(scope))) {
      const rect = element.getBoundingClientRect();
      if (rect.width === 0) continue;
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      const rects: Array<{ top: number; bottom: number; right: number }> = [];
      while (walker.nextNode()) {
        const node = walker.currentNode;
        if (!(node.textContent ?? '').trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        for (const box of range.getClientRects()) {
          if (box.width === 0) continue;
          rects.push({ top: box.top, bottom: box.bottom, right: box.right });
        }
      }
      if (rects.length === 0) continue;
      // A line is a band of the text that overlaps another band of it.
      let lines = 0;
      const used = new Array<boolean>(rects.length).fill(false);
      for (let index = 0; index < rects.length; index += 1) {
        if (used[index]) continue;
        lines += 1;
        used[index] = true;
        for (let other = index + 1; other < rects.length; other += 1) {
          if (used[other]) continue;
          const a = rects[index];
          const b = rects[other];
          if (Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1) used[other] = true;
        }
      }
      found.push({
        label: (element.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 30) || (element.getAttribute('aria-label') ?? ''),
        lines,
        textRight: Math.max(...rects.map(box => box.right)),
        buttonRight: rect.right,
        buttonLeft: rect.left
      });
    }
    return found;
  });

  expect(buttons.length, 'the bar has buttons to measure').toBeGreaterThan(3);
  for (const button of buttons) {
    expect(button.lines, 'the label of "' + button.label + '" is one line').toBe(1);
    expect(button.textRight, 'the label of "' + button.label + '" fits its button').toBeLessThanOrEqual(button.buttonRight + 1);
    // The bar is tight, so nothing is pushed off the edge of the phone.
    expect(button.buttonRight, 'the control "' + button.label + '" is on the phone').toBeLessThanOrEqual(390);
    expect(button.buttonLeft, 'the control "' + button.label + '" is on the phone').toBeGreaterThanOrEqual(0);
  }
});
