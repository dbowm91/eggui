import { expect, test, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const previewOrigin = `http://127.0.0.1:${process.env.EGGUI_WIDGET_PORT ?? '4175'}`;

// Coding M004: a fixture artifact renders, previews lazily in the sandbox,
// plays one keyboard action, downloads, focuses Library and continues editing.
test.describe.configure({ timeout: 180_000 });

const gameHtml = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Pizza Flappy Bird</title></head>
<body>
  <div id="ready">ready</div>
  <div id="score">0</div>
  <script>
    let score = 0;
    window.addEventListener('keydown', function (event) {
      if (event.key === 'ArrowUp') {
        score += 1;
        document.getElementById('score').textContent = String(score);
      }
    });
  </script>
</body>
</html>`;

const htmlArtifact = {
  type: 'coding_artifact',
  artifact_id: 'art_fixture',
  attachment_id: 'att_fixture',
  library_asset_id: 'lib_fixture',
  workspace_id: 'ws_fixture',
  workspace_title: 'Pizza game workspace',
  title: 'Pizza Flappy Bird',
  kind: 'html',
  bytes: 2_048,
  entrypoint: true,
  previewable: true
};

const hostileTitle = 'Build log <img src=x onerror="globalThis.__artifactXss=1">';
const hostileArtifact = {
  type: 'coding_artifact',
  artifact_id: 'art_hostile',
  attachment_id: 'att_hostile',
  library_asset_id: null,
  workspace_id: null,
  workspace_title: '',
  title: hostileTitle,
  kind: 'file',
  bytes: 512,
  entrypoint: false,
  previewable: false
};

const libraryAsset = {
  id: 'lib_fixture',
  attachment_id: 'att_fixture',
  origin: 'generated',
  kind: 'text',
  title: 'Pizza Flappy Bird',
  source_conversation_id: null,
  source_conversation_title: null,
  source_message_id: null,
  source_run_id: null,
  favorite: false,
  saved_at_ms: 1,
  deleted_at_ms: null,
  name: 'index.html',
  media_type: 'text/html',
  bytes: 2_048,
  sha256: 'a'.repeat(64)
};

async function waitForShell(page: Page) {
  await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible({ timeout: 30_000 });
}

test('renders the artifact card, previews lazily, downloads, focuses Library and continues editing', async ({ page, request }) => {
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.ok()).toBe(true);
  const conversation = await created.json() as { id: string; title: string };

  const detail = {
    conversation: {
      id: conversation.id,
      title: 'Coding artifacts fixture',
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
          { type: 'text', text: 'The game is ready.' },
          htmlArtifact,
          hostileArtifact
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

  let previewGrants = 0;
  let previewDocuments = 0;
  await page.route(/\/api\/v1\/coding\/artifacts\/[^/]+\/preview$/, route => {
    previewGrants += 1;
    return route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        // The backend advertises the sandbox origin with the grant.
        url: '/preview/e2e-token/',
        origin: previewOrigin,
        expires_at_ms: Date.now() + 3_600_000
      })
    });
  });
  await page.route(`${previewOrigin}/preview/**`, route => {
    previewDocuments += 1;
    return route.fulfill({ status: 200, contentType: 'text/html', body: gameHtml });
  });

  await page.route(/\/api\/v1\/attachments\/att_(fixture|hostile)$/, route => route.fulfill({
    status: 200,
    contentType: 'text/html',
    headers: { 'Content-Disposition': 'attachment; filename="Pizza Flappy Bird.html"' },
    body: gameHtml
  }));

  await page.route(/\/api\/v1\/conversations\/[^/]+$/, route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(detail) })
  );
  await page.route(/\/api\/v1\/coding\/workspaces\?include_deleted=/, route =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        workspaces: [{
          id: 'ws_fixture',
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

  // Library focus: the list, the single-asset lookup and the storage summary.
  await page.route(/\/api\/v1\/library\/assets(\?.*)?$/, route =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify([libraryAsset]) })
  );
  await page.route(/\/api\/v1\/library\/assets\/[^/?]+$/, route => {
    if (route.request().url().endsWith('/lib_fixture')) {
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(libraryAsset) });
    }
    return route.fulfill({
      status: 404,
      contentType: 'application/json',
      body: JSON.stringify({ version: 1, code: 'library_asset_not_found', message: 'Not found.' })
    });
  });
  await page.route(/\/api\/v1\/library\/storage$/, route =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        library_bytes: 2048,
        trash_bytes: 0,
        library_objects: 1,
        store_bytes: 2048,
        store_objects: 1,
        limit_bytes: 1024 * 1024,
        limit_objects: 512
      })
    })
  );

  await page.goto(`/#/chat/${conversation.id}`);
  await waitForShell(page);

  const card = page.locator('section.coding-artifact[data-artifact-id="art_fixture"]');
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card.getByRole('heading', { name: 'Pizza Flappy Bird' })).toBeVisible();
  await expect(card.getByText('HTML page', { exact: false })).toBeVisible();
  await expect(card.getByText('2 KiB')).toBeVisible();
  await expect(card.getByRole('link', { name: 'Open in Library' }))
    .toHaveAttribute('href', '#/library?asset=lib_fixture');
  await expect(card.getByRole('link', { name: 'Download' }))
    .toHaveAttribute('href', '/api/v1/attachments/att_fixture');

  // A hostile title is text, never markup.
  const hostileCard = page.locator('section.coding-artifact[data-artifact-id="art_hostile"]');
  await expect(hostileCard.getByRole('heading', { name: hostileTitle })).toBeVisible();
  await expect(hostileCard.locator('img')).toHaveCount(0);
  await expect(hostileCard.getByRole('button', { name: 'Preview' })).toHaveCount(0);
  await expect(hostileCard.getByText('Removed from Library')).toBeVisible();
  await expect(hostileCard.getByRole('status')).toContainText('Source unavailable; download still works');

  // Lazy by contract: nothing is requested and no iframe exists yet.
  await expect(card.locator('iframe[data-preview-frame]')).toHaveCount(0);
  expect(previewGrants).toBe(0);
  expect(previewDocuments).toBe(0);

  await card.getByRole('button', { name: 'Preview' }).click();
  const frame = card.locator('iframe[data-preview-frame]');
  await expect(frame).toHaveCount(1);
  expect(previewGrants).toBe(1);
  await expect(frame).toHaveAttribute('sandbox', 'allow-scripts allow-pointer-lock');
  await expect(frame).toHaveAttribute('title', 'Preview of Pizza Flappy Bird');
  await expect(frame).toHaveAttribute('src', `${previewOrigin}/preview/e2e-token/`);

  // The fixture page loads in the sandboxed frame and accepts one key press.
  const game = page.frameLocator('iframe[data-preview-frame]');
  await expect(game.locator('#ready')).toHaveText('ready', { timeout: 20_000 });
  expect(previewDocuments).toBe(1);
  await game.locator('body').click();
  await page.keyboard.press('ArrowUp');
  await expect(game.locator('#score')).toHaveText('1');

  const [download] = await Promise.all([
    page.waitForEvent('download'),
    card.getByRole('link', { name: 'Download' }).click()
  ]);
  expect(download.suggestedFilename()).toContain('Pizza');

  await card.getByRole('button', { name: 'Continue editing' }).click();
  await expect(page.locator('#message-draft'))
    .toHaveValue('Continue editing Pizza Flappy Bird in its workspace: ');

  await card.getByRole('link', { name: 'Open in Library' }).click();
  await expect(page).toHaveURL(/#\/space\/files\?asset=lib_fixture$/);
  const focusedRow = page.locator('[data-library-asset-id="lib_fixture"]');
  await expect(focusedRow).toHaveAttribute('data-focused', 'true', { timeout: 20_000 });
  await expect(focusedRow.locator('.library-card-open')).toHaveAttribute('aria-current', 'true');
  await expect(page.locator('.library-detail')).toBeVisible();

  // An unknown focus id is neutral: the status banner, never the error banner.
  await page.goto(`/#/library?asset=lib_missing`);
  await expect(page.getByText(/isn.t in your Library/)).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.library-focus-missing')).toHaveAttribute('role', 'status');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.locator('[data-library-asset-id="lib_fixture"]')).toHaveCount(1);
});
