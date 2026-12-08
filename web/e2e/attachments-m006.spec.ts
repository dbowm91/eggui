import { mkdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const mockRoot = mockProviderUrl.replace(/\/v1$/, '');
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/attachments/006/screenshots');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');

function fixture(name: string) {
  return readFileSync(resolve(fixtures, name));
}

async function createConnection(request: APIRequestContext, name: string) {
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name, base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; name: string };
}

async function chooseModel(page: Page, connectionName: string, modelId: string) {
  await page.locator('.model-picker-trigger').click();
  const picker = page.locator('.model-picker-content');
  await expect(picker).toBeVisible();
  const connections = picker.locator('.model-picker-connections button');
  const connection = connections.filter({ hasText: connectionName }).first();
  await (await connection.count() ? connection : connections.first()).dispatchEvent('click');
  const option = picker.locator('.model-option').filter({ hasText: modelId }).first();
  await expect(option).toBeVisible({ timeout: 15_000 });
  await option.dispatchEvent('click');
  await expect(picker).toHaveCount(0);
}

async function newChat(page: Page, request: APIRequestContext) {
  await page.locator('.sidebar-primary').getByRole('button', { name: 'New chat', exact: true }).click();
  await expect(page).toHaveURL(/#\/chat$/);
  const created = await request.post('/api/v1/conversations', { headers, data: {} });
  expect(created.status()).toBe(201);
  const conversation = await created.json() as { id: string };
  await page.goto(`/#/chat/${conversation.id}`);
  // The client binds the conversation only after it has applied the route.
  // A message sent before that lands on a conversation the client makes for
  // itself, so wait for the header that marks the route as applied.
  await expect(page.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
}

async function startWithModel(page: Page, request: APIRequestContext) {
  const connection = await createConnection(request, `M006 mock ${Date.now()}-${Math.random().toString(16).slice(2, 8)}`);
  await page.goto('/');
  await newChat(page, request);
  await chooseModel(page, connection.name, 'attachment-citation-model');
}

async function attach(page: Page) {
  await page.getByLabel('Attach files').setInputFiles([
    { name: 'm006-report.pdf', mimeType: 'application/pdf', buffer: fixture('m003-report.pdf') },
    { name: 'm006-notes.md', mimeType: 'text/markdown', buffer: fixture('notes.md') },
    {
      name: 'm006-document.docx',
      mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
      buffer: fixture('document.docx')
    }
  ]);
  await expect(page.locator('.attachment-chip')).toHaveCount(3, { timeout: 30_000 });
}

async function send(page: Page) {
  await expect(page.locator('.attachment-chip').filter({ hasText: 'Reading…' })).toHaveCount(0, { timeout: 30_000 });
  await page.locator('#message-draft').fill('What is the budget on page 2?');
  await page.getByRole('button', { name: 'Send message' }).click();
}

async function upload(
  request: APIRequestContext,
  name: string,
  mediaType: string,
  body: Buffer
): Promise<{ id: string; sha256: string; bytes: number }> {
  const created = await request.post('/api/v1/attachments', {
    headers: { Origin: origin, 'x-eggui-filename': name, 'Content-Type': mediaType },
    data: body
  });
  expect(created.status()).toBe(201);
  return await created.json() as { id: string; sha256: string; bytes: number };
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

test('PDF and Markdown open in chat while downloads and Office fallback remain available', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(`${mockRoot}/__test/reset`);
  await startWithModel(page, request);
  await attach(page);
  await send(page);

  const userMessage = page.locator('.message--user').last();
  const pdfOpen = userMessage.getByRole('button', { name: 'Open m006-report.pdf' });
  await expect(pdfOpen).toBeVisible();
  const pdfDownload = userMessage.getByRole('link', { name: 'Download m006-report.pdf' });
  await expect(pdfDownload).toHaveAttribute('download', 'm006-report.pdf');
  await expect(userMessage.getByRole('button', { name: 'Open m006-document.docx' })).toHaveCount(0);
  await expect(userMessage.getByRole('link', { name: 'Download m006-document.docx' })).toBeVisible();

  await pdfOpen.click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.locator('iframe')).toHaveAttribute('src', /\/api\/v1\/attachments\/[^/]+\/view$/);
  await expect(dialog.getByText(/If the preview does not load/)).toBeVisible();
  await expect(dialog.getByRole('link', { name: 'Download m006-report.pdf' })).toHaveAttribute('href', /\/api\/v1\/attachments\//);
  await page.screenshot({ path: resolve(evidence, 'm006-pdf-panel.png'), fullPage: true });
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(pdfOpen).toBeFocused();

  const answer = page.locator('.message--assistant').last();
  await expect(answer).toContainText('The page two budget is 84 units.', { timeout: 30_000 });
  const citation = answer.locator('.markdown a[href$="#page=2"]').first();
  await expect(citation).toBeVisible();
  await citation.click();
  await expect(dialog).toBeVisible();
  await expect(dialog.locator('iframe')).toHaveAttribute('src', /\/api\/v1\/attachments\/[^/]+\/view#page=2$/);
  await page.screenshot({ path: resolve(evidence, 'm006-pdf-page-two.png'), fullPage: true });
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(citation).toBeFocused();

  await userMessage.getByRole('button', { name: 'Open m006-notes.md' }).click();
  await expect(dialog.locator('.document-viewer-markdown h1')).toHaveText('Fixture notes');
  await expect(dialog.getByRole('link', { name: 'Download m006-notes.md' })).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'm006-markdown-panel.png'), fullPage: true });
});

test('the view route answers the disposition, framing and status matrix', async ({ request }) => {
  test.setTimeout(120_000);

  const pdf = await upload(request, 'matrix-report.pdf', 'application/pdf', fixture('m003-report.pdf'));
  const markdown = await upload(request, 'matrix-notes.md', 'text/markdown', fixture('notes.md'));
  const docx = await upload(
    request,
    'matrix-document.docx',
    'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    fixture('document.docx')
  );
  const text = await upload(request, 'matrix-notes.txt', 'text/plain', Buffer.from('plain text\n'));
  const png = await upload(request, 'matrix-image.png', 'image/png', fixture('large-image.png'));
  const huge = await upload(
    request,
    'matrix-huge.md',
    'text/markdown',
    Buffer.alloc(2 * 1024 * 1024 + 4096, 'a')
  );

  const view = await request.head(`/api/v1/attachments/${pdf.id}/view`, { headers: { Origin: origin } });
  expect(view.status()).toBe(200);
  expect(view.headers()['content-type']).toContain('application/pdf');
  expect(view.headers()['content-disposition']).toContain('inline');
  expect(view.headers()['x-content-type-options']).toBe('nosniff');
  expect(view.headers()['content-security-policy']).toContain("frame-ancestors 'self'");
  expect(view.headers()['content-security-policy']).not.toContain("frame-ancestors 'none'");

  const download = await request.head(`/api/v1/attachments/${pdf.id}`, { headers: { Origin: origin } });
  expect(download.status()).toBe(200);
  expect(download.headers()['content-disposition']).toContain('attachment');
  expect(download.headers()['content-security-policy']).toContain("frame-ancestors 'none'");

  const shell = await request.get('/', { headers: { Origin: origin } });
  expect(shell.status()).toBe(200);
  expect(shell.headers()['content-security-policy']).toContain("frame-ancestors 'none'");

  const markdownView = await request.get(`/api/v1/attachments/${markdown.id}/view`, { headers: { Origin: origin } });
  expect(markdownView.status()).toBe(200);
  expect(markdownView.headers()['content-type']).toContain('text/plain');

  for (const refused of [docx, text, png]) {
    const response = await request.get(`/api/v1/attachments/${refused.id}/view`, { headers: { Origin: origin } });
    expect(response.status()).toBe(415);
    expect((await response.json()).code).toBe('attachment_not_viewable');
  }

  const missing = await request.get('/api/v1/attachments/att_missing_id/view', { headers: { Origin: origin } });
  expect(missing.status()).toBe(404);

  const tooLarge = await request.get(`/api/v1/attachments/${huge.id}/view`, { headers: { Origin: origin } });
  expect(tooLarge.status()).toBe(413);
  expect((await tooLarge.json()).code).toBe('attachment_view_too_large');
  const hugeDownload = await request.get(`/api/v1/attachments/${huge.id}`, { headers: { Origin: origin } });
  expect(hugeDownload.status()).toBe(200);
});

test('a download returns the uploaded bytes unchanged', async ({ request }) => {
  test.setTimeout(60_000);
  const pdf = await upload(request, 'hash-report.pdf', 'application/pdf', fixture('m003-report.pdf'));
  const response = await request.get(`/api/v1/attachments/${pdf.id}`, { headers: { Origin: origin } });
  expect(response.status()).toBe(200);
  const body = await response.body();
  expect(createHash('sha256').update(body).digest('hex')).toBe(pdf.sha256);
  expect(body.length).toBe(pdf.bytes);
});

test('the Markdown panel drops relative resources and keeps external links safe', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(`${mockRoot}/__test/reset`);
  await startWithModel(page, request);

  const hostile = [
    '# Sanitizer heading',
    '',
    '![relative](./relative.png)',
    '',
    '[script link](javascript:alert(1))',
    '',
    '[external link](https://example.com/docs)',
    '',
    '| a | b |',
    '|---|---|',
    '| 1 | 2 |',
    '',
    '```js',
    'const x = 1;',
    '```',
    ''
  ].join('\n');

  await page.getByLabel('Attach files').setInputFiles([
    { name: 'm006-hostile.md', mimeType: 'text/markdown', buffer: Buffer.from(hostile, 'utf8') }
  ]);
  await expect(page.locator('.attachment-chip')).toHaveCount(1, { timeout: 30_000 });
  await send(page);

  await page.locator('.message--user').last().getByRole('button', { name: 'Open m006-hostile.md' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  const markdown = dialog.locator('.document-viewer-markdown');
  await expect(markdown.locator('h1')).toHaveText('Sanitizer heading');
  await expect(markdown.locator('table')).toHaveCount(1);
  await expect(markdown.locator('pre code')).toHaveCount(1);
  await expect(markdown.locator('img[src]')).toHaveCount(0);
  await expect(markdown.locator('a[href^="javascript:"]')).toHaveCount(0);
  const external = markdown.locator('a[href="https://example.com/docs"]');
  await expect(external).toHaveCount(1);
  await expect(external).toHaveAttribute('target', '_blank');
  await expect(external).toHaveAttribute('rel', /noopener/);
  await page.screenshot({ path: resolve(evidence, 'm006-markdown-sanitized.png'), fullPage: true });
});

test('a Markdown file over 2 MiB opens in the too-large state and still downloads', async ({ page, request }) => {
  test.setTimeout(120_000);
  await request.post(`${mockRoot}/__test/reset`);
  await startWithModel(page, request);

  // 2 MiB + 4096 bytes is one block over MAX_MARKDOWN_VIEW_BYTES.
  await page.getByLabel('Attach files').setInputFiles([
    { name: 'm006-huge.md', mimeType: 'text/markdown', buffer: Buffer.alloc(2 * 1024 * 1024 + 4096, 'a') }
  ]);
  await expect(page.locator('.attachment-chip')).toHaveCount(1, { timeout: 30_000 });
  await send(page);

  await page.locator('.message--user').last().getByRole('button', { name: 'Open m006-huge.md' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('This file is too large to preview.')).toBeVisible();
  await expect(dialog.getByRole('link', { name: 'Download m006-huge.md' })).toBeVisible();
  await page.screenshot({ path: resolve(evidence, 'm006-too-large.png'), fullPage: true });
});

test('the shell refuses to be framed while the view route is framable', async ({ page, request }) => {
  const markdown = await upload(request, 'framing-notes.md', 'text/markdown', fixture('notes.md'));
  const consoleErrors: string[] = [];
  page.on('console', message => {
    if (message.type() === 'error') consoleErrors.push(message.text());
  });

  await page.goto('/');
  await page.evaluate(({ origin, id }) => {
    const shell = document.createElement('iframe');
    shell.id = 'm006-shell-frame';
    shell.src = origin + '/';
    document.body.appendChild(shell);
    const view = document.createElement('iframe');
    view.id = 'm006-view-frame';
    view.src = origin + '/api/v1/attachments/' + id + '/view';
    document.body.appendChild(view);
  }, { origin, id: markdown.id });

  // The view route carries frame-ancestors 'self', so the same-origin frame loads.
  await expect.poll(() => page.frames().filter(frame => frame.url().includes('/api/v1/attachments/')).length).toBe(1);
  const viewFrame = page.frames().find(frame => frame.url().includes('/api/v1/attachments/'))!;
  await expect(viewFrame.locator('body')).toContainText('Fixture notes');

  // The shell carries frame-ancestors 'none', so the browser refuses to frame it.
  await expect.poll(() => consoleErrors.filter(text => /frame-ancestors/i.test(text)).length).toBeGreaterThan(0);
  const shellFrames = page.frames().filter(
    frame => frame !== page.mainFrame() && frame.url().replace(/#.*$/, '') === origin + '/'
  );
  expect(shellFrames).toHaveLength(0);
});
