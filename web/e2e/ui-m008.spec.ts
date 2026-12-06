import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const failingPayload = readFileSync(
  resolve(process.cwd(), 'src/lib/components/widgets/fixtures/ui-m008-failing-payload.jsonl'),
  'utf8'
).trim();
const fence = String.fromCharCode(96).repeat(3);

for (const viewport of [
  { name: 'desktop-1440', width: 1440, height: 1000 },
  { name: 'narrow-390', width: 390, height: 844 }
]) {
  test('UI M008 widget failure legibility at ' + viewport.width + ' pixels', async ({ page, request }, testInfo) => {
    test.setTimeout(180_000);
    const created = await request.post('/api/v1/conversations', { headers, data: {} });
    expect(created.status()).toBe(201);
    const conversation = await created.json() as { id: string };
    const branchId = 'm008-branch-' + viewport.name;
    const userMessageId = 'm008-user-' + viewport.name;
    const assistantMessageId = 'm008-assistant-' + viewport.name;
    const assistantText = 'The dashboard summary is below.\n\n' +
      fence + 'ui\n' + failingPayload + '\n' + fence + '\n\n' +
      'The surrounding explanation remains available.';
    const detail = {
      conversation: {
        id: conversation.id,
        title: 'M008 stored widget failure',
        created_at_ms: Date.now() - 1,
        updated_at_ms: Date.now(),
        selected_branch_id: branchId,
        archived: false,
        pinned: false,
        folder_id: null,
        folder_name: null,
        instructions: null,
        model_web_search: false,
        memory_enabled: false,
        model_ui: false,
        model_plugins: false,
        generating: false
      },
      messages: [
        {
          id: userMessageId,
          conversation_id: conversation.id,
          branch_id: branchId,
          parent_id: null,
          role: 'user',
          content_json: JSON.stringify([{ type: 'text', text: 'Please build a sales dashboard.' }]),
          created_at_ms: Date.now() - 1
        },
        {
          id: assistantMessageId,
          conversation_id: conversation.id,
          branch_id: branchId,
          parent_id: userMessageId,
          role: 'assistant',
          content_json: JSON.stringify([{ type: 'text', text: assistantText }]),
          created_at_ms: Date.now()
        }
      ],
      branches: [{
        id: branchId,
        conversation_id: conversation.id,
        name: 'Main',
        tip_message_id: assistantMessageId,
        created_at_ms: Date.now() - 1
      }]
    };

    try {
      await page.route(/\/api\/v1\/conversations\/[^/]+$/, route =>
        route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(detail) })
      );
      let runStarts = 0;
      page.on('request', browserRequest => {
        if (browserRequest.method() === 'POST' && browserRequest.url().includes('/runs')) runStarts += 1;
      });
      await page.setViewportSize({ width: viewport.width, height: viewport.height });
      await page.goto('/#/chat/' + encodeURIComponent(conversation.id));
      await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible();

      const card = page.locator('.widget-error').last();
      await expect(card).toBeVisible();
      await expect(card.locator('.widget-error-title')).toHaveText('Widget could not be parsed');
      await expect(card.locator('.widget-error-message')).toHaveText(/^Widget line 2 is not valid JSON\./);
      await expect(card.locator('.widget-error-message')).not.toContainText('This surface has no components.');
      await expect(page.getByText('The dashboard summary is below.', { exact: true })).toBeVisible();
      await expect(page.getByText('The surrounding explanation remains available.', { exact: true })).toBeVisible();
      await expect(card.getByRole('button', { name: 'Ask the model to fix this widget' })).toBeVisible();

      if (viewport.width === 390) {
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      }
      await page.screenshot({ path: testInfo.outputPath('ui-m008-' + viewport.name + '.png'), fullPage: true });

      const axe = await new AxeBuilder({ page })
        .include('.widget-error')
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
        .analyze();
      const severe = axe.violations.filter(item => item.impact === 'serious' || item.impact === 'critical');
      expect(severe.map(item => ({ id: item.id, impact: item.impact, nodes: item.nodes.length }))).toEqual([]);

      // The repair action is a real button: it takes focus and activates from
      // the keyboard, and it only fills the composer.
      const repair = card.getByRole('button', { name: 'Ask the model to fix this widget' });
      await repair.focus();
      await expect(repair).toBeFocused();
      await page.keyboard.press('Enter');
      await expect(page.locator('#message-draft')).toHaveValue(/Widget line 2 is not valid JSON\./);
      await expect(page.locator('#message-draft')).toHaveValue(/Please resend the ui fence with valid JSON\./);
      await expect(page.locator('.streaming-message')).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Send message' })).toBeVisible();
      expect(runStarts).toBe(0);
    } finally {
      await request.delete('/api/v1/conversations/' + encodeURIComponent(conversation.id), { headers: { Origin: origin } });
    }
  });
}
