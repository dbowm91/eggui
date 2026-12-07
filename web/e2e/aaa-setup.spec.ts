import { expect, test } from '@playwright/test';
import { authCookieHeader } from './auth';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
// H001: the Playwright request fixture has no browser context, so it does
// not read the stored session. The cookie rides along explicitly.
const sessionHeaders = { Origin: origin, ...authCookieHeader() };
const headers = { ...sessionHeaders, 'Content-Type': 'application/json' };

test('disable background memory extraction for deterministic browser fixtures', async ({ request }) => {
  const response = await request.patch('/api/v1/settings', {
    headers,
    data: {
      web_search_enabled: true,
      memory_enabled: true,
      memory_auto_capture: false,
      memory_sensitive_auto_capture: false
    }
  });
  expect(response.ok()).toBe(true);
  const settings = await response.json() as { memory_auto_capture: boolean };
  expect(settings.memory_auto_capture).toBe(false);

  // Clearing conversations cascades any queued extraction jobs from earlier runs.
  const prior = await (await request.get('/api/v1/conversations?include_archived=true&limit=100&offset=0')).json() as Array<{ id: string }>;
  for (const item of prior) {
    await request.delete(`/api/v1/conversations/${item.id}`, { headers: sessionHeaders });
  }
  // Projects survive conversation cleanup. Remove them so sidebar project rows,
  // pinned projects, and project memory counts stay deterministic across runs.
  const folders = await (await request.get('/api/v1/folders')).json() as Array<{ id: string }>;
  for (const folder of folders) {
    const deleted = await request.delete(`/api/v1/folders/${folder.id}`, { headers: sessionHeaders });
    if (!deleted.ok() && deleted.status() !== 404) {
      throw new Error(`Folder cleanup failed for ${folder.id}: ${deleted.status()}`);
    }
  }
  // A failed test can leave provider connections behind; a long model-picker
  // list can then push a fixture connection outside the popover viewport.
  const connections = await (await request.get('/api/v1/connections')).json() as Array<{ id: string }>;
  for (const connection of connections) {
    await request.delete(`/api/v1/connections/${connection.id}`, { headers: sessionHeaders });
  }
  // Scheduled tasks are durable background work: delete them (which cancels an
  // active run) and clear notifications so a failed prior run cannot drive the
  // fixture provider while this one runs.
  const tasks = await (await request.get('/api/v1/scheduled-tasks')).json() as Array<{ id: string }>;
  for (const task of tasks) {
    const deleted = await request.delete(`/api/v1/scheduled-tasks/${task.id}`, { headers: sessionHeaders });
    if (!deleted.ok() && deleted.status() !== 404) {
      throw new Error(`Scheduled task cleanup failed for ${task.id}: ${deleted.status()}`);
    }
  }
  const notifications = await (await request.get('/api/v1/notifications?limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const notification of notifications) {
    await request.delete(`/api/v1/notifications/${notification.id}`, { headers: sessionHeaders });
  }
  const scheduledSettings = await request.patch('/api/v1/settings', {
    headers,
    data: {
      scheduled_tasks_enabled: true,
      scheduled_task_model_creation: true,
      task_notifications_enabled: true,
      timezone: 'America/New_York'
    }
  });
  expect(scheduledSettings.ok()).toBe(true);
  // Let a job recovered from a prior run finish before scripted provider fixtures start.
  await new Promise(resolve => setTimeout(resolve, 2_500));
});
