import { expect, test } from '@playwright/test';
import { mockProviderOrigin, mockProviderUrl } from './test-config';

// The live gate for Integration M016/M017. It is opt-in: it needs a real
// Eggsearch 0.4.5 server, so it only runs when EGGUI_LIVE_EGGSEARCH_URL names
// one. The hermetic fixture gate lives in eggsearch-surface.spec.ts.
//
// To run it:
//   1. start a real Eggsearch 0.4.5 with an operator cutoff for the model the
//      fixture briefs with, and a provider that advertises result_timestamps:
//        [search.providers]
//        hn_algolia = true
//        [knowledge_delta.cutoffs.knowledge-brief-live-model]
//        date = "2024-06-01"
//        precision = "day"
//        source = "operator"
//        verified_at = "2026-12-01"
//   2. EGGUI_EGGSEARCH_URL=http://127.0.0.1:11420/mcp npx playwright test
//      live-eggsearch.spec.ts
// EGGUI_LIVE_GATE_EXPECT=nocutoff runs the second case: the same call with the
// cutoff removed, which must be a typed message and must persist nothing.

const liveUrl = process.env.EGGUI_LIVE_EGGSEARCH_URL;
const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const expectCutoff = (process.env.EGGUI_LIVE_GATE_EXPECT ?? 'cutoff') === 'cutoff';

test('the live Eggsearch 0.4.5 answers the model-facing knowledge brief', async ({ page, request }) => {
  test.skip(!liveUrl, 'the live gate needs EGGUI_LIVE_EGGSEARCH_URL pointing at a live Eggsearch 0.4.5');
  const status = await (await request.get('/api/v1/integrations/eggsearch')).json() as {
    enabled: boolean;
    server_version: string | null;
    tools: string[];
  };
  console.log('LIVE_STATUS ' + JSON.stringify({ enabled: status.enabled, version: status.server_version, tools: status.tools }));
  expect(status.enabled).toBe(true);
  expect(status.server_version).toBe('0.4.5');
  expect(status.tools).toContain('knowledge_brief');
  expect(status.tools).toContain('fetch');

  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: 'Live gate ' + Date.now(), base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  const connection = await created.json() as { id: string; name: string };

  await page.goto('/');
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const conversation = await (await page.context().request.post('/api/v1/conversations', { headers, data: {} })).json() as { id: string };
  await page.goto('/#/chat/' + conversation.id);

  await page.locator('.model-picker-trigger').click();
  await expect(page.locator('.model-picker-content')).toBeVisible();
  const picker = page.locator('.model-picker-content');
  const conn = picker.locator('.model-picker-connections').getByRole('button', { name: connection.name, exact: true });
  if (await conn.count()) await conn.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: 'knowledge-brief-live-model' }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);

  await page.locator('#message-draft').fill('What changed in rust async runtimes since my cutoff?');
  await page.getByRole('button', { name: 'Send message' }).click();
  await expect(page.getByText('Response complete.')).toBeVisible({ timeout: 120_000 });

  const last = await (await request.get(mockProviderOrigin + '/__test/last-request')).json() as {
    messages: Array<{ role: string; content?: string }>;
  };
  const toolMessages = last.messages.filter(message => message.role === 'tool');
  const toolText = toolMessages.at(-1)?.content ?? '';
  console.log('LIVE_TOOL ' + toolText.slice(0, 1200));

  const evidence = await (await request.get('/api/v1/conversations/' + conversation.id + '/evidence', { headers })).json() as Array<{ id: string }>;
  console.log('LIVE_EVIDENCE ' + JSON.stringify(evidence.map(row => row.id)));

  const messages = page.locator('.message-list');
  if (expectCutoff) {
    expect(toolText).toContain('[source:kdelta_');
    expect(toolText).toContain('date_basis=publication');
    expect(evidence.map(row => row.id).filter(id => id.startsWith('kdelta_')).length).toBeGreaterThan(0);
    await expect(messages).toContainText('The knowledge brief returned:');
  } else {
    expect(toolText).toContain('knowledge_brief_no_cutoff');
    await expect(messages).toContainText('knowledge_brief_no_cutoff');
    await expect(messages).not.toContainText('nothing new');
    expect(evidence.filter(row => row.id.startsWith('kdelta_')).length).toBe(0);
  }
});
