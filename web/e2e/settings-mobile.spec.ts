import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';
import { settingsTabs } from '../src/lib/settings-tabs';

const evidence = resolve(process.cwd(), '../plans/closure/chat/019/screenshots');

// Chat M019: Settings on a phone. The strip is a 766-pixel row of seven tabs
// in a 358-pixel window, so the selected tab can sit outside the viewport on
// a deep link, and a long token such as the coding image's digest can size
// its grid track past the viewport and be clipped rather than scrollable.
test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

test.describe('settings at 390px', () => {
  test('every settings tab shows its selected tab inside the viewport', async ({ page }) => {
    await mkdir(evidence, { recursive: true });

    for (const tab of settingsTabs) {
      await page.goto('/#/settings/' + tab.id);
      // The panel must be rendered before anything is measured, or the
      // assertion would pass against an empty document.
      await expect(page.getByRole('tabpanel')).toHaveCount(1);
      await expect(page.locator('[role="tab"][data-tab="' + tab.id + '"]')).toHaveAttribute('aria-selected', 'true');
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

      const selected = page.locator('[role="tab"][aria-selected="true"]');
      const box = await selected.boundingBox();
      expect(box, 'the selected tab must be laid out').not.toBeNull();
      expect(box!.x, 'the selected tab must not start off-screen').toBeGreaterThanOrEqual(0);
      expect(
        box!.x + box!.width,
        'the selected tab must end inside the viewport on ' + tab.id
      ).toBeLessThanOrEqual(390);

      // The document itself must not scroll sideways.
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth),
        'the document must not overflow horizontally on ' + tab.id
      ).toBe(false);

      await page.screenshot({ path: resolve(evidence, 'settings-' + tab.id + '-390.png') });
    }
  });

  test('the coding panel keeps a long digest inside the viewport', async ({ page }) => {
    await page.goto('/#/settings/coding');
    await expect(page.getByRole('tabpanel')).toHaveCount(1);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

    // The coding rows are rendered from the settings payload, so the panel is
    // still empty until it arrives. Waiting for the runtime card means the
    // widest content on the tab is really on the page, rather than the
    // measurement passing against a panel that has not filled in yet.
    await expect(page.locator('#settings-row-coding-runtime')).toBeVisible({ timeout: 30_000 });

    // The digest sits inside a collapsed disclosure. Open it, so the
    // measurement covers the widest content on the tab.
    const disclosure = page.locator('details.coding-advanced');
    await expect(disclosure).toHaveCount(1);
    await disclosure.evaluate(node => node.open = true);

    // Wait for the digest to be laid out with a real box before measuring it.
    await page.waitForFunction(() => {
      const digest = document.querySelector('.coding-image-row code');
      if (!digest) return false;
      const box = digest.getBoundingClientRect();
      return box.width > 0 && box.height > 0;
    }, null, { timeout: 20_000 });
    await expect(page.locator('.coding-image-row code')).toBeVisible();

    // The digest must really be on the page, and it must be the long
    // unbreakable token that caused the overflow. Without this the
    // measurement could pass against a page that never rendered it.
    const digest = await page.locator('.coding-image-row code').evaluate(element => ({
      text: element.textContent ?? '',
      width: Math.round(element.getBoundingClientRect().width),
      height: Math.round(element.getBoundingClientRect().height)
    }));
    expect(digest.text, 'the coding digest must be present').toMatch(/^sha256:[0-9a-f]{64}$/);
    expect(digest.width, 'the digest must fit its container')
      .toBeLessThanOrEqual(390);

    const scroller = page.locator('.page-scroll');
    const widths = await scroller.evaluate(element => ({
      scrollWidth: element.scrollWidth,
      clientWidth: element.clientWidth
    }));
    expect(widths.scrollWidth, 'the settings panel must not overflow its scroller')
      .toBeLessThanOrEqual(widths.clientWidth);

    // No element inside the panel may reach past the viewport's right edge.
    const escapes = await page.evaluate(() => {
      const limit = window.innerWidth;
      const found: string[] = [];
      for (const element of Array.from(document.querySelectorAll('#settings-panel *'))) {
        const style = getComputedStyle(element);
        if (style.display === 'none' || style.visibility === 'hidden') continue;
        const rect = element.getBoundingClientRect();
        if (rect.width === 0) continue;
        if (rect.right > limit + 1) {
          found.push(element.tagName.toLowerCase() + '.' + String(element.className).split(/\s+/).filter(Boolean)[0]);
        }
      }
      return found;
    });
    expect(escapes, 'nothing in the settings panel may escape the viewport').toEqual([]);

    await page.screenshot({ path: resolve(evidence, 'settings-coding-digest-390.png'), fullPage: true });
  });

  test('a check-row label and its hint are on separate lines', async ({ page }) => {
    await page.goto('/#/settings/coding');
    await expect(page.getByRole('tabpanel')).toHaveCount(1);

    const label = page.locator('label.check-row').filter({ hasText: 'Allow coding in chat' }).first();
    await expect(label).toBeVisible();
    const hint = label.locator('.hint').first();
    await expect(hint).toBeVisible();

    const geometry = await label.evaluate((element) => {
      const span = element.querySelector('span')!;
      const hint = element.querySelector('.hint')!;
      // Measure only the label's own text, which is the text node in front of
      // the hint. Selecting the whole span would include the hint's own box
      // and could never put the hint below the label.
      const textNode = Array.from(span.childNodes)
        .find(node => node.nodeType === 3 && node.textContent!.trim().length);
      const textRange = document.createRange();
      textRange.selectNodeContents(textNode!);
      const textBox = textRange.getBoundingClientRect();
      const hintBox = hint.getBoundingClientRect();
      return {
        hintDisplay: getComputedStyle(hint).display,
        hintTop: hintBox.top,
        textBottom: textBox.bottom,
        labelText: textNode!.textContent!.trim()
      };
    });

    expect(geometry.hintDisplay).toBe('block');
    // The hint starts below the label's own line, so the two cannot run
    // together into "Allow coding in chatThe model builds...".
    expect(geometry.hintTop).toBeGreaterThanOrEqual(geometry.textBottom - 1);
    // Guard against a vacuous pass: the label must really be the one named.
    expect(geometry.labelText).toBe('Allow coding in chat');
    await page.screenshot({ path: resolve(evidence, 'settings-coding-label-390.png') });
  });
});
