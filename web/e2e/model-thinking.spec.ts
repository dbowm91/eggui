import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return (await created.json()) as { id: string; name: string };
}

async function openChat(page: Page, request: APIRequestContext) {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = (await created.json()) as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  return conversation;
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connections = picker.locator('.model-picker-connections button');
  const connection = connections.filter({ hasText: connectionName }).first();
  await connection.dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  return { picker, option };
}

test('a model with published levels exposes the control and records the level', async ({
  page,
  request
}) => {
  const connection = await createConnection(request, `Thinking ${Date.now()}`);
  const conversation = await openChat(page, request);

  const modelsResponse = await request.get(`/api/v1/connections/${connection.id}/models`);
  expect(modelsResponse.status()).toBe(200);
  const models = (await modelsResponse.json()) as Array<{
    id: string;
    thinking?: { levels: string[]; source: string };
  }>;
  expect(models.find(model => model.id === 'thinking-model')?.thinking).toMatchObject({
    levels: ['low', 'high', 'max'],
    source: 'provider'
  });

  const { picker, option } = await chooseModel(page, connection.name, 'thinking-model');
  await expect(option.locator('.model-thinking-badge')).toHaveCount(0);
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);

  const trigger = page.locator('.thinking-picker-trigger');
  await expect(trigger).toBeVisible();
  await expect(trigger).toHaveText('Default');
  await expect(trigger).toHaveAccessibleName('Thinking level: Default');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  await trigger.click();

  const thinkingPicker = page.locator('.thinking-picker-content');
  await expect(thinkingPicker).toBeVisible();
  await expect(thinkingPicker.locator('.model-option > span:first-child')).toHaveText([
    'Default', 'low', 'high', 'max'
  ]);
  await thinkingPicker.getByRole('option', { name: 'high', exact: true }).click();
  await page.locator('#message-draft').fill('Which level is set?');
  await page.locator('.send-button').click();
  await expect(page.getByText('streamed fixture')).toBeVisible({ timeout: 15_000 });

  const runResponse = await request.get(
    `/api/v1/conversations/${conversation.id}/latest-run`
  );
  expect(runResponse.status()).toBe(200);
  const run = (await runResponse.json()) as { thinking_level?: string | null };
  expect(run.thinking_level).toBe('high');

  await page.reload();
  await expect(page.locator('.thinking-picker-trigger')).toHaveText('high');
});

test('a model without published levels has no thinking control', async ({ page, request }) => {
  const connection = await createConnection(request, `Plain ${Date.now()}`);
  await openChat(page, request);

  const { picker, option } = await chooseModel(page, connection.name, 'fixture-model');
  await expect(option.locator('.model-thinking-badge')).toHaveCount(0);
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
  await expect(page.locator('.thinking-picker-trigger')).toHaveCount(0);
});
