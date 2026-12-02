import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';
import { gotoSettings } from './settings-nav';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };

// Coding M003: settings round-trip plus a fixture-rendered activity stream and result card.
test.describe.configure({ timeout: 120_000 });

const codingSection = 'section[aria-labelledby="coding-title"]';

async function waitForShell(page: Page) {
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 30_000 });
}

async function createConnection(request: APIRequestContext) {
  const response = await request.post('/api/v1/connections', {
    headers,
    data: {
      name: `Coding M003 ${Date.now()}`,
      base_url: mockProviderUrl
    }
  });
  expect(response.ok()).toBe(true);
  return await response.json() as { id: string; name: string };
}

test('saves and reloads the coding model, agent, network, timeout and call limit', async ({ page, request }) => {
  const connection = await createConnection(request);
  // Seed the same model-discovery cache the chat model picker writes, so the
  // picker has a connection-scoped option without an extra network round-trip.
  await page.addInitScript(({ connectionId }) => {
    localStorage.setItem(
      `eggui.models.${connectionId}`,
      JSON.stringify([{ id: 'coding-e2e-model', owned_by: null }])
    );
  }, { connectionId: connection.id });

  await gotoSettings(page, 'coding');
  const section = page.locator(codingSection);
  await expect(section).toBeVisible({ timeout: 30_000 });
  await expect(section.getByRole('heading', { name: 'Agent and network' })).toBeVisible();

  const model = section.getByLabel('Coding model');
  await expect(model.locator(`option[value="${connection.id}::coding-e2e-model"]`)).toHaveCount(1, { timeout: 15_000 });
  await model.selectOption(`${connection.id}::coding-e2e-model`);

  await section.locator('summary').filter({ hasText: 'Advanced' }).click();
  const agent = section.getByLabel('Coding agent');
  await expect(agent).toBeVisible();
  await agent.fill('review');

  await section.getByRole('button', { name: 'Proxy', exact: true }).click();
  const proxy = section.getByLabel('Proxy URL');
  await expect(proxy).toBeVisible();
  await proxy.fill('http://127.0.0.1:3128');

  await section.getByLabel('Turn timeout (seconds)').fill('900');
  await section.getByLabel('Maximum calls per run').fill('2');
  await section.getByRole('button', { name: 'Save coding settings' }).click();

  await expect(page.getByText('Coding settings saved.')).toBeVisible({ timeout: 15_000 });
  await expect.poll(async () => {
    const body = await (await request.get('/api/v1/settings')).json() as Record<string, unknown>;
    return {
      model: body.coding_model,
      agent: body.coding_agent,
      network: body.coding_network_mode,
      proxy: body.coding_proxy_url,
      timeout: body.coding_turn_timeout_seconds,
      calls: body.coding_max_calls_per_run
    };
  }).toEqual({
    model: `${connection.id}::coding-e2e-model`,
    agent: 'review',
    network: 'proxy',
    proxy: 'http://127.0.0.1:3128',
    timeout: 900,
    calls: 2
  });

  await page.reload();
  await expect(section).toBeVisible({ timeout: 30_000 });
  await expect(section.getByLabel('Coding model')).toHaveValue(`${connection.id}::coding-e2e-model`);
  await expect(section.getByRole('button', { name: 'Proxy', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(section.getByLabel('Proxy URL')).toHaveValue('http://127.0.0.1:3128');
  await expect(section.getByLabel('Turn timeout (seconds)')).toHaveValue('900');
  await expect(section.getByLabel('Maximum calls per run')).toHaveValue('2');
  await section.locator('summary').filter({ hasText: 'Advanced' }).click();
  await expect(section.getByLabel('Coding agent')).toHaveValue('review');

  // Switching away from Proxy must hide the URL input; the saved value remains.
  await section.getByRole('button', { name: 'Allow', exact: true }).click();
  await expect(section.getByLabel('Proxy URL')).toHaveCount(0);

  // Leave the fixture server at the defaults for later specs. The backend may
  // not accept these fields yet; this cleanup is best effort and the per-test
  // assertions above never depend on it.
  await request.patch('/api/v1/settings', {
    headers,
    data: {
      coding_model: '',
      coding_agent: 'build',
      coding_network_mode: 'allow',
      coding_proxy_url: '',
      coding_turn_timeout_seconds: 1800,
      coding_max_calls_per_run: 3
    }
  }).catch(() => undefined);
});

test('renders a bounded coding activity stream and result card from a fixture', async ({ page, request }) => {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.ok()).toBe(true);
  const conversation = await created.json() as { id: string; title: string };
  const workspaceId = 'ws_fixture';

  const longLabel = `Building ${'x'.repeat(400)}`;
  const events = [
    { phase: 'search', label: 'Looking up the request', at_ms: 0 },
    ...Array.from({ length: 122 }, (_, index) => ({
      phase: 'coding',
      label: index === 0 ? longLabel : `Step ${index} in the workspace`,
      at_ms: index + 1
    }))
  ];
  const summaryPayload = 'Built a pizza flappy bird game. <img src=x onerror="globalThis.__codingXss=1">';
  const changedFiles = Array.from({ length: 50 }, (_, index) => `src/file-${index}.ts`);
  const detail = {
    conversation: {
      id: conversation.id,
      title: 'Coding fixture',
      created_at_ms: 1,
      updated_at_ms: 2,
      selected_branch_id: 'branch_fixture',
      archived: false,
      pinned: false,
      folder_id: null,
      folder_name: null,
      instructions: null,
      model_web_search: true,
      memory_enabled: false,
      model_ui: false,
      model_plugins: false,
      generating: false
    },
    messages: [
      {
        id: 'msg_user',
        conversation_id: conversation.id,
        branch_id: 'branch_fixture',
        parent_id: null,
        role: 'user',
        content_json: JSON.stringify([{ type: 'text', text: 'Build a pizza game.' }]),
        created_at_ms: 1
      },
      {
        id: 'msg_assistant',
        conversation_id: conversation.id,
        branch_id: 'branch_fixture',
        parent_id: 'msg_user',
        role: 'assistant',
        content_json: JSON.stringify([
          { type: 'text', text: 'The workspace has the finished game.' },
          {
            type: 'work',
            duration_ms: 90_000,
            reasoning: '',
            events,
            events_truncated: false
          },
          {
            type: 'coding_result',
            workspace_id: workspaceId,
            workspace_title: 'Pizza game workspace',
            summary: summaryPayload,
            changed_files: changedFiles,
            changed_files_total: 73,
            artifacts: ['pizza-game.zip', 'README.md'],
            elapsed_seconds: 84,
            warnings: ['The CodeGG event stream had a gap.', 'The artifact manifest is missing.']
          }
        ]),
        created_at_ms: 2
      }
    ],
    branches: [{
      id: 'branch_fixture',
      conversation_id: conversation.id,
      name: 'Main',
      tip_message_id: 'msg_assistant',
      created_at_ms: 1
    }]
  };

  await page.route(/\/api\/v1\/conversations\/[^/]+$/, route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(detail) })
  );
  await page.route(/\/api\/v1\/coding\/workspaces\?include_deleted=/, route =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        workspaces: [{
          id: workspaceId,
          title: 'Pizza game workspace',
          state: 'stopped',
          conversation_id: conversation.id,
          runtime_version: null,
          bytes: 4096,
          bytes_measured_at_ms: null,
          created_at_ms: 1,
          last_used_at_ms: 2,
          deleted_at_ms: null,
          last_error: null,
          active: false
        }]
      })
    })
  );
  await page.route(/\/api\/v1\/coding\/workspaces\/storage$/, route =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ live: 1, running: 0, deleted: 0, bytes: 4096 })
    })
  );

  await page.goto(`/#/chat/${conversation.id}`);
  await waitForShell(page);

  const card = page.getByRole('region', { name: 'Coding result' });
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card.getByRole('heading', { name: 'Pizza game workspace' })).toBeVisible();
  await expect(card.getByText(summaryPayload)).toBeVisible();
  await expect(card.getByText('Finished in 1m 24s')).toBeVisible();
  await expect(card.locator('img')).toHaveCount(0);
  await expect(card.getByText('Showing the first 50 of 73 changed files.')).toBeVisible();
  await expect(card.getByRole('region', { name: 'Changed files' }).locator('li')).toHaveCount(50);
  await expect(card.getByText('pizza-game.zip')).toBeVisible();
  await expect(card.getByText('README.md')).toBeVisible();
  await expect(card.getByRole('region', { name: 'Coding warnings' })).toContainText('event stream had a gap');
  await expect(card.getByRole('region', { name: 'Coding warnings' })).toContainText('artifact manifest is missing');

  const panel = page.locator('details.work-panel');
  await expect(panel).toBeVisible();
  await panel.locator('summary').click();
  await expect(panel.locator('.work-events li')).toHaveCount(121);
  await expect(panel.locator('.work-events li.is-coding')).toHaveCount(120);
  await expect(panel.locator('.work-phase').first()).toHaveText('Coding');
  await expect(panel.getByText('Additional steps are omitted.')).toBeVisible();
  const firstCodingLabel = await panel.locator('.work-events li.is-coding span:not(.work-phase)').first().innerText();
  expect(Array.from(firstCodingLabel)).toHaveLength(240);

  await card.getByRole('button', { name: 'Open workspace' }).click();
  await expect(page.locator('.workspace-manager')).toBeVisible({ timeout: 15_000 });
  await expect(page.locator(`.workspace-manager li[data-workspace-id="${workspaceId}"]`)).toBeFocused({ timeout: 15_000 });
  await expect(page.getByRole('heading', { name: 'Coding workspaces', exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.workspace-manager')).toHaveCount(0);
});
