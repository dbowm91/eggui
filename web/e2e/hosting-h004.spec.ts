import { expect, test, type APIRequestContext, type APIResponse, type Browser, type BrowserContext, type Response } from '@playwright/test';
import {
  CHANGED_PASSWORD,
  SESSION_COOKIE,
  loginAsAdmin,
  origin,
  sessionCookie
} from './auth';
import { mockProviderUrl } from './test-config';

const jsonHeaders = { Origin: origin(), 'Content-Type': 'application/json' };
const cookieHeaders = (cookie: string) => ({
  ...jsonHeaders,
  Cookie: SESSION_COOKIE + '=' + cookie
});
const secretFieldName = /"(?:api[_-]?key(?:_env)?|secret|secrets|authorization|credentials?|password|headers)"\s*:/i;

async function assertRedacted(response: APIResponse | Response, sentinel: string, label: string): Promise<string> {
  if (response.status() === 204) return '';
  const body = await response.text();
  // Assert booleans only: a regression must not echo the credential in test output.
  expect(body.includes(sentinel), label + ' must redact credential material').toBe(false);
  expect(secretFieldName.test(body), label + ' must not expose secret field names').toBe(false);
  return body;
}

async function createAccountSession(
  request: APIRequestContext,
  adminCookie: string,
  username: string,
  password: string,
  role = 'user'
): Promise<{ id: string; cookie: string }> {
  const created = await request.post('/api/v1/admin/accounts', {
    headers: cookieHeaders(adminCookie),
    data: { username, password, display_name: 'H004 provider recipient', role }
  });
  expect(created.status()).toBe(201);
  const createdBody = await created.json() as { account: { id: string } };

  const firstLogin = await request.post('/api/v1/auth/login', {
    headers: jsonHeaders,
    data: { username, password }
  });
  expect(firstLogin.ok()).toBe(true);
  const firstCookie = sessionCookie(firstLogin);
  if (!firstCookie) throw new Error('The H004 recipient login did not set a session cookie.');

  const nextPassword = password + '-changed';
  const changed = await request.post('/api/v1/auth/password', {
    headers: cookieHeaders(firstCookie),
    data: { current_password: password, new_password: nextPassword }
  });
  expect(changed.ok()).toBe(true);

  const secondLogin = await request.post('/api/v1/auth/login', {
    headers: jsonHeaders,
    data: { username, password: nextPassword }
  });
  expect(secondLogin.ok()).toBe(true);
  const cookie = sessionCookie(secondLogin);
  if (!cookie) throw new Error('The changed-password H004 login did not set a session cookie.');
  return { id: createdBody.account.id, cookie };
}

async function contextWithCookie(browser: Browser, cookie: string): Promise<BrowserContext> {
  const context = await browser.newContext({
    baseURL: origin(),
    storageState: { cookies: [], origins: [] }
  });
  await context.addCookies([{
    name: SESSION_COOKIE,
    value: cookie,
    url: origin(),
    httpOnly: true,
    sameSite: 'Lax',
    secure: false
  }]);
  return context;
}

function pathIs(response: Response, method: string, path: string): boolean {
  return response.request().method() === method && new URL(response.url()).pathname === path;
}

type QuotaDimension = 'global_daily_token_budget' | 'storage_bytes' | 'coding_workspaces';
type QuotaLimits = {
  global_daily_token_budget: number | null;
  storage_bytes: number | null;
  coding_workspaces: number | null;
};

async function setAccountQuota(
  request: APIRequestContext,
  headers: Record<string, string>,
  accountId: string,
  quota: QuotaLimits
): Promise<void> {
  const response = await request.put('/api/v1/admin/quotas/' + encodeURIComponent(accountId), { headers, data: quota });
  expect(response.status()).toBe(200);
  expect(await response.json()).toMatchObject({ account_id: accountId, ...quota });
}

async function expectQuotaExceeded(response: APIResponse, dimension: QuotaDimension): Promise<void> {
  expect(response.status()).toBe(403);
  const body = await response.json() as { code?: unknown; message?: unknown };
  expect(body.code).toBe('quota_exceeded');
  expect(typeof body.message === 'string' && body.message.includes(dimension)).toBe(true);
}

async function expectQuotaUnavailable(response: APIResponse, dimension: QuotaDimension): Promise<void> {
  expect(response.status()).toBe(503);
  const body = await response.json() as { code?: unknown; message?: unknown };
  expect(body.code).toBe('quota_unavailable');
  expect(typeof body.message === 'string' && body.message.includes(dimension)).toBe(true);
}

test('H004 grants a shared provider to one account and refuses guessed or revoked access', async ({ page, browser, request }) => {
  test.setTimeout(180_000);
  const adminCookie = await loginAsAdmin(request);
  const adminHeaders = cookieHeaders(adminCookie);
  const suffix = Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 7);
  const username = 'h004_recipient_' + suffix;
  const initialPassword = CHANGED_PASSWORD + '-h004-' + suffix;
  // Submitted only as the provider API key; never log or interpolate it into failure messages.
  const sentinelCredential = 'H004_SECRET_SENTINEL_' + suffix;
  const permissionRoleName = 'h004-provider-reader-' + suffix;
  const permissionUsername = 'h004_reader_' + suffix;
  const permissionPassword = CHANGED_PASSWORD + '-h004-reader-' + suffix;
  const byoConnectionName = 'H004 BYO provider ' + suffix;
  const providerListResponses: Response[] = [];
  let accountId: string | undefined;
  let recipientHeaders: Record<string, string> | undefined;
  let providerId: string | undefined;
  let grantId: string | undefined;
  let grantRevoked = false;
  let adminConversationId: string | undefined;
  let recipientConversationId: string | undefined;
  let recipientConnectionId: string | undefined;
  let byoConversationId: string | undefined;
  let permissionAccountId: string | undefined;
  let permissionRoleId: string | undefined;
  let permissionContext: BrowserContext | undefined;
  let recipientContext: BrowserContext | undefined;
  const createdWorkspaceIds: string[] = [];

  page.on('response', response => {
    if (pathIs(response, 'GET', '/api/v1/admin/providers')) providerListResponses.push(response);
  });

  try {
    const permissionRole = await request.post('/api/v1/admin/roles', {
      headers: adminHeaders,
      data: { name: permissionRoleName, permissions: ['accounts.read', 'providers.global.read'] }
    });
    expect(permissionRole.status()).toBe(201);
    permissionRoleId = (await permissionRole.json() as { role: { id: string } }).role.id;
    const permissionAccount = await createAccountSession(
      request, adminCookie, permissionUsername, permissionPassword, permissionRoleName
    );
    permissionAccountId = permissionAccount.id;
    permissionContext = await contextWithCookie(browser, permissionAccount.cookie);
    const permissionPage = await permissionContext.newPage();
    await permissionPage.goto('/#/admin/providers');
    await expect(permissionPage.getByRole('tab', { name: 'Providers', exact: true })).toHaveCount(0);
    await expect(permissionPage.getByRole('heading', { name: 'Global providers', exact: true })).toHaveCount(0);

    const recipient = await createAccountSession(request, adminCookie, username, initialPassword);
    const recipientAccountId = recipient.id;
    const recipientRequestHeaders = cookieHeaders(recipient.cookie);
    accountId = recipientAccountId;
    recipientHeaders = recipientRequestHeaders;

    const initialProviderList = page.waitForResponse(response => pathIs(response, 'GET', '/api/v1/admin/providers'));
    await page.goto('/#/admin/providers');
    await expect(page.getByRole('heading', { name: 'Global providers', exact: true })).toBeVisible();
    await assertRedacted(await initialProviderList, sentinelCredential, 'GET /api/v1/admin/providers (initial)');

    let providerName = 'H004 mock provider ' + suffix;
    await page.getByLabel('Name', { exact: true }).fill(providerName);
    await page.getByLabel('Provider type').fill('openai-compatible');
    await page.getByLabel('Base URL').fill(mockProviderUrl);
    await page.getByLabel('API key', { exact: true }).fill(sentinelCredential);
    const createResponsePromise = page.waitForResponse(response => pathIs(response, 'POST', '/api/v1/admin/providers'));
    const createListResponsePromise = page.waitForResponse(response => pathIs(response, 'GET', '/api/v1/admin/providers'));
    await page.getByRole('button', { name: 'Create provider', exact: true }).click();
    const createResponse = await createResponsePromise;
    expect(createResponse.status()).toBe(201);
    const createdProviderText = await assertRedacted(createResponse, sentinelCredential, 'POST /api/v1/admin/providers');
    const createdProvider = JSON.parse(createdProviderText) as { id: string };
    const currentProviderId = createdProvider.id;
    providerId = currentProviderId;
    expect(currentProviderId).toBeTruthy();
    await expect(page.getByRole('status')).toHaveText('Global provider created.');
    await assertRedacted(await createListResponsePromise, sentinelCredential, 'GET /api/v1/admin/providers (after create)');

    let providerCard = page.getByRole('heading', { name: providerName, exact: false }).locator('xpath=..');
    await providerCard.getByRole('button', { name: 'Edit', exact: true }).click();
    const updatedProviderName = providerName + ' updated';
    await page.getByLabel('Name', { exact: true }).fill(updatedProviderName);
    const providerPath = '/api/v1/admin/providers/' + encodeURIComponent(currentProviderId);
    const updateResponsePromise = page.waitForResponse(response => pathIs(response, 'PUT', providerPath));
    await page.getByRole('button', { name: 'Save provider', exact: true }).click();
    const updateResponse = await updateResponsePromise;
    expect(updateResponse.status()).toBe(200);
    await assertRedacted(updateResponse, sentinelCredential, 'PUT /api/v1/admin/providers/{id}');
    await expect(page.getByRole('status')).toHaveText('Global provider updated.');
    providerName = updatedProviderName;
    providerCard = page.getByRole('heading', { name: providerName, exact: false }).locator('xpath=..');
    await expect(providerCard).toContainText('Credentials configured');

    const disableResponsePromise = page.waitForResponse(response => pathIs(response, 'PATCH', providerPath));
    await providerCard.getByRole('button', { name: 'Disable', exact: true }).click();
    const disableResponse = await disableResponsePromise;
    expect(disableResponse.status()).toBe(200);
    await assertRedacted(disableResponse, sentinelCredential, 'PATCH /api/v1/admin/providers/{id} (disable)');
    await expect(page.getByRole('status')).toHaveText('Global provider disabled.');
    const enableResponsePromise = page.waitForResponse(response => pathIs(response, 'PATCH', providerPath));
    await providerCard.getByRole('button', { name: 'Enable', exact: true }).click();
    const enableResponse = await enableResponsePromise;
    expect(enableResponse.status()).toBe(200);
    await assertRedacted(enableResponse, sentinelCredential, 'PATCH /api/v1/admin/providers/{id} (enable)');
    await expect(page.getByRole('status')).toHaveText('Global provider enabled.');

    const providerGrantPath = providerPath + '/grants';
    await providerCard.getByLabel('Account or role ID').fill(recipientAccountId);
    const grantCreateResponsePromise = page.waitForResponse(response => pathIs(response, 'POST', providerGrantPath));
    await providerCard.getByRole('button', { name: 'Grant access', exact: true }).click();
    const grantCreateResponse = await grantCreateResponsePromise;
    expect(grantCreateResponse.status()).toBe(201);
    await assertRedacted(grantCreateResponse, sentinelCredential, 'POST /api/v1/admin/providers/{id}/grants');
    await expect(page.getByRole('status')).toHaveText('Provider grant added.');
    await expect(providerCard).toContainText('account: ' + recipientAccountId);

    const listedProviders = await request.get('/api/v1/admin/providers', { headers: adminHeaders });
    expect(listedProviders.ok()).toBe(true);
    const listedProvidersText = await assertRedacted(listedProviders, sentinelCredential, 'GET /api/v1/admin/providers (grant lookup)');
    const providerEnvelope = JSON.parse(listedProvidersText) as {
      providers: Array<{
        id: string;
        authentication_configured: boolean;
        grants: Array<{ id: string; subject_type: string; subject_id: string }>;
      }>;
    };
    const providerView = providerEnvelope.providers.find(provider => provider.id === currentProviderId);
    expect(providerView?.authentication_configured).toBe(true);
    const grant = providerView?.grants.find(entry =>
      entry.subject_type === 'account' && entry.subject_id === recipientAccountId
    );
    expect(grant, 'the grant is stored for the recipient account').toBeTruthy();
    grantId = grant!.id;

    const quotaPath = '/api/v1/admin/quotas/' + encodeURIComponent(recipientAccountId);
    await page.getByLabel('Account ID', { exact: true }).fill(recipientAccountId);
    const quotaReadPromise = page.waitForResponse(response => pathIs(response, 'GET', quotaPath));
    await page.getByRole('button', { name: 'Load quota', exact: true }).click();
    const quotaRead = await quotaReadPromise;
    expect(quotaRead.status()).toBe(200);
    const quotaReadText = await assertRedacted(quotaRead, sentinelCredential, 'GET /api/v1/admin/quotas/{account_id}');
    expect((JSON.parse(quotaReadText) as { account_id: string }).account_id).toBe(recipientAccountId);
    await page.getByLabel('Global daily token budget').fill('0');
    await page.getByLabel('Storage bytes').fill('0');
    await page.getByLabel('Coding workspaces').fill('0');
    const quotaWritePromise = page.waitForResponse(response => pathIs(response, 'PUT', quotaPath));
    await page.getByRole('button', { name: 'Save quotas', exact: true }).click();
    const quotaWrite = await quotaWritePromise;
    expect(quotaWrite.status()).toBe(200);
    const quotaWriteText = await assertRedacted(quotaWrite, sentinelCredential, 'PUT /api/v1/admin/quotas/{account_id}');
    expect(JSON.parse(quotaWriteText)).toMatchObject({
      account_id: recipientAccountId,
      global_daily_token_budget: 0,
      storage_bytes: 0,
      coding_workspaces: 0
    });
    await expect(page.getByRole('status')).toHaveText('Account quotas updated.');
    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: null, storage_bytes: null, coding_workspaces: null
    });

    // The administrator knows the id, but creation is not an access grant.
    const adminConversation = await request.post('/api/v1/conversations', {
      headers: adminHeaders,
      data: {}
    });
    expect(adminConversation.status()).toBe(201);
    adminConversationId = (await adminConversation.json() as { id: string }).id;
    const guessedProvider = await request.post('/api/v1/conversations/' + adminConversationId + '/runs', {
      headers: adminHeaders,
      data: { user_content: 'Try the guessed global provider.', model_connection_id: currentProviderId, model_id: 'fixture-model' }
    });
    expect(guessedProvider.status()).toBe(403);
    const guessedProviderText = await assertRedacted(guessedProvider, sentinelCredential, 'POST /api/v1/conversations/{id}/runs (ungranted)');
    expect((JSON.parse(guessedProviderText) as { code: string }).code).toBe('provider_not_allowed');

    const connectionsResponse = await request.get('/api/v1/connections', { headers: recipientRequestHeaders });
    expect(connectionsResponse.ok()).toBe(true);
    const connectionsText = await assertRedacted(connectionsResponse, sentinelCredential, 'GET /api/v1/connections (granted account)');
    const connections = JSON.parse(connectionsText) as Array<{ id: string; name: string; provider_origin?: string }>;
    expect(connections).toContainEqual(expect.objectContaining({
      id: currentProviderId,
      name: 'Server · ' + providerName,
      provider_origin: 'global'
    }));

    recipientContext = await contextWithCookie(browser, recipient.cookie);
    const recipientPage = await recipientContext.newPage();
    const modelPath = '/api/v1/connections/' + encodeURIComponent(currentProviderId) + '/models';
    const recipientProviderResponses: Response[] = [];
    recipientPage.on('response', response => {
      if (pathIs(response, 'GET', '/api/v1/connections') || pathIs(response, 'GET', modelPath)) {
        recipientProviderResponses.push(response);
      }
    });
    await recipientPage.goto('/');
    await expect(recipientPage.getByRole('region', { name: 'Chat workspace' })).toBeVisible();
    const modelResponsePromise = recipientPage.waitForResponse(response => pathIs(response, 'GET', modelPath));
    await recipientPage.locator('.model-picker-trigger').first().click();
    await expect(recipientPage.getByRole('button', { name: 'Server · ' + providerName, exact: true })).toBeVisible();
    const fixtureModel = recipientPage.getByRole('option', { name: 'fixture-model', exact: true });
    await expect(fixtureModel).toBeVisible({ timeout: 30_000 });
    const modelsResponse = await modelResponsePromise;
    expect(modelsResponse.status()).toBe(200);
    const modelsText = await assertRedacted(modelsResponse, sentinelCredential, 'GET /api/v1/connections/{id}/models (granted account)');
    const models = JSON.parse(modelsText) as Array<{ id: string }>;
    expect(models.some(model => model.id === 'fixture-model')).toBe(true);
    await fixtureModel.click();

    const recipientConversation = await request.post('/api/v1/conversations', {
      headers: recipientRequestHeaders,
      data: {}
    });
    expect(recipientConversation.status()).toBe(201);
    recipientConversationId = (await recipientConversation.json() as { id: string }).id;
    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: 0, storage_bytes: null, coding_workspaces: null
    });
    const zeroBudgetRefusal = await request.post('/api/v1/conversations/' + recipientConversationId + '/runs', {
      headers: recipientRequestHeaders,
      data: { user_content: 'Check the zero global-token budget before any provider call.', model_connection_id: currentProviderId, model_id: 'fixture-model' }
    });
    await expectQuotaExceeded(zeroBudgetRefusal, 'global_daily_token_budget');
    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: null, storage_bytes: null, coding_workspaces: null
    });
    await recipientPage.goto('/#/chat/' + recipientConversationId);
    await expect(recipientPage.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
    const dispatchResponsePromise = recipientPage.waitForResponse(response =>
      response.request().method() === 'POST' && /^\/api\/v1\/conversations\/[^/]+\/runs$/.test(new URL(response.url()).pathname)
    );
    const streamResponsePromise = recipientPage.waitForResponse(response =>
      response.request().method() === 'GET' && /^\/api\/v1\/runs\/[^/]+\/events$/.test(new URL(response.url()).pathname)
    );
    await recipientPage.locator('#message-draft').fill('Use the granted shared model provider.');
    await recipientPage.getByRole('button', { name: 'Send message' }).click();
    const dispatchResponse = await dispatchResponsePromise;
    expect(dispatchResponse.status()).toBe(202);
    await assertRedacted(dispatchResponse, sentinelCredential, 'POST /api/v1/conversations/{id}/runs (granted)');
    await expect(recipientPage.locator('.message--assistant').last()).toContainText('streamed fixture', { timeout: 60_000 });
    const streamResponse = await streamResponsePromise;
    expect(streamResponse.status()).toBe(200);
    await assertRedacted(streamResponse, sentinelCredential, 'GET /api/v1/runs/{id}/events');
    for (const response of recipientProviderResponses) {
      await assertRedacted(response, sentinelCredential, 'GET /api/v1/connections provider picker response');
    }

    const byoConnection = await request.post('/api/v1/connections', {
      headers: recipientRequestHeaders,
      data: { name: byoConnectionName, base_url: mockProviderUrl }
    });
    expect(byoConnection.status()).toBe(201);
    recipientConnectionId = (await byoConnection.json() as { id: string }).id;
    expect(recipientConnectionId).toBeTruthy();
    const refreshedConnectionsResponsePromise = recipientPage.waitForResponse(response => pathIs(response, 'GET', '/api/v1/connections'));
    await recipientPage.reload();
    await expect(recipientPage.getByRole('region', { name: 'Chat workspace' })).toBeVisible();
    const refreshedConnectionsResponse = await refreshedConnectionsResponsePromise;
    expect(refreshedConnectionsResponse.status()).toBe(200);
    await assertRedacted(refreshedConnectionsResponse, sentinelCredential, 'GET /api/v1/connections (BYO provider refresh)');

    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: 0, storage_bytes: null, coding_workspaces: null
    });
    const tokenQuotaRefusal = await request.post('/api/v1/conversations/' + recipientConversationId + '/runs', {
      headers: recipientRequestHeaders,
      data: { user_content: 'Check the global token boundary.', model_connection_id: currentProviderId, model_id: 'fixture-model' }
    });
    await expectQuotaUnavailable(tokenQuotaRefusal, 'global_daily_token_budget');

    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: null, storage_bytes: 0, coding_workspaces: null
    });
    const storageQuotaRefusal = await request.post('/api/v1/coding/workspaces', {
      headers: recipientRequestHeaders,
      data: { title: 'H004 storage boundary ' + suffix }
    });
    if (storageQuotaRefusal.status() === 201) {
      const unexpectedWorkspace = await storageQuotaRefusal.json() as { id?: string };
      if (unexpectedWorkspace.id) createdWorkspaceIds.push(unexpectedWorkspace.id);
    }
    await expectQuotaExceeded(storageQuotaRefusal, 'storage_bytes');

    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: null, storage_bytes: null, coding_workspaces: 0
    });
    const workspaceQuotaRefusal = await request.post('/api/v1/coding/workspaces', {
      headers: recipientRequestHeaders,
      data: { title: 'H004 workspace boundary ' + suffix }
    });
    if (workspaceQuotaRefusal.status() === 201) {
      const unexpectedWorkspace = await workspaceQuotaRefusal.json() as { id?: string };
      if (unexpectedWorkspace.id) createdWorkspaceIds.push(unexpectedWorkspace.id);
    }
    await expectQuotaExceeded(workspaceQuotaRefusal, 'coding_workspaces');

    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: 0, storage_bytes: 0, coding_workspaces: 0
    });
    const byoConversation = await request.post('/api/v1/conversations', {
      headers: recipientRequestHeaders,
      data: {}
    });
    expect(byoConversation.status()).toBe(201);
    byoConversationId = (await byoConversation.json() as { id: string }).id;
    await recipientPage.goto('/#/chat/' + byoConversationId);
    await expect(recipientPage.locator('.chat-header')).toBeVisible({ timeout: 30_000 });
    await recipientPage.locator('.model-picker-trigger').first().click();
    const picker = recipientPage.locator('.model-picker-content');
    const byoConnectionChip = picker.locator('.model-picker-connections').getByRole('button', { name: byoConnectionName, exact: true });
    await expect(byoConnectionChip).toBeVisible();
    await byoConnectionChip.click();
    const byoModel = recipientPage.getByRole('option', { name: 'fixture-model', exact: true });
    await expect(byoModel).toBeVisible({ timeout: 30_000 });
    await byoModel.click();
    const byoRunPath = '/api/v1/conversations/' + byoConversationId + '/runs';
    const byoDispatchResponsePromise = recipientPage.waitForResponse(response => pathIs(response, 'POST', byoRunPath));
    const byoStreamResponsePromise = recipientPage.waitForResponse(response =>
      response.request().method() === 'GET' && new URL(response.url()).pathname.startsWith('/api/v1/runs/')
      && new URL(response.url()).pathname.endsWith('/events')
    );
    await recipientPage.locator('#message-draft').fill('Use my own provider with all quotas at zero.');
    await recipientPage.getByRole('button', { name: 'Send message' }).click();
    const byoDispatchResponse = await byoDispatchResponsePromise;
    expect(byoDispatchResponse.status()).toBe(202);
    const byoDispatchPayload = byoDispatchResponse.request().postDataJSON() as { model_connection_id?: string };
    expect(byoDispatchPayload.model_connection_id).toBe(recipientConnectionId);
    await assertRedacted(byoDispatchResponse, sentinelCredential, 'POST /api/v1/conversations/{id}/runs (BYO at zero quotas)');
    await expect(recipientPage.locator('.message--assistant').last()).toContainText('streamed fixture', { timeout: 60_000 });
    const byoStreamResponse = await byoStreamResponsePromise;
    expect(byoStreamResponse.status()).toBe(200);
    await assertRedacted(byoStreamResponse, sentinelCredential, 'GET /api/v1/runs/{id}/events (BYO at zero quotas)');

    await setAccountQuota(request, adminHeaders, recipientAccountId, {
      global_daily_token_budget: null, storage_bytes: null, coding_workspaces: null
    });

    const revokePath = providerGrantPath + '/' + encodeURIComponent(grantId!);
    const revokeResponsePromise = page.waitForResponse(response => pathIs(response, 'DELETE', revokePath));
    await providerCard.getByRole('button', { name: 'Revoke', exact: true }).click();
    const revokeResponse = await revokeResponsePromise;
    expect(revokeResponse.status()).toBe(204);
    await assertRedacted(revokeResponse, sentinelCredential, 'DELETE /api/v1/admin/providers/{id}/grants/{grant_id}');
    grantRevoked = true;
    await expect(page.getByRole('status')).toHaveText('Provider grant revoked.');

    const unavailableConnections = await request.get('/api/v1/connections', { headers: recipientRequestHeaders });
    expect(unavailableConnections.ok()).toBe(true);
    const unavailableConnectionsText = await assertRedacted(unavailableConnections, sentinelCredential, 'GET /api/v1/connections (after revoke)');
    expect(unavailableConnectionsText).not.toContain(currentProviderId);

    const revokedDispatch = await request.post('/api/v1/conversations/' + recipientConversationId + '/runs', {
      headers: recipientRequestHeaders,
      data: { user_content: 'Try again after grant revocation.', model_connection_id: currentProviderId, model_id: 'fixture-model' }
    });
    expect(revokedDispatch.status()).toBe(403);
    const revokedDispatchText = await assertRedacted(revokedDispatch, sentinelCredential, 'POST /api/v1/conversations/{id}/runs (revoked)');
    expect((JSON.parse(revokedDispatchText) as { code: string }).code).toBe('provider_not_allowed');

    expect(providerListResponses.length).toBeGreaterThan(0);
    for (const response of providerListResponses) {
      await assertRedacted(response, sentinelCredential, 'GET /api/v1/admin/providers (browser response)');
    }
  } finally {
    await recipientContext?.close();
    await permissionContext?.close();
    if (providerId) {
      if (grantId && !grantRevoked) {
        const grantCleanup = await request.delete('/api/v1/admin/providers/' + providerId + '/grants/' + grantId, {
          headers: adminHeaders
        }).catch(() => undefined);
        if (grantCleanup) await assertRedacted(grantCleanup, sentinelCredential, 'DELETE /api/v1/admin/providers/{id}/grants/{grant_id} (cleanup)');
      }
      // Provider deletion is not part of the supported admin flow; leave the test row disabled and ungranted.
      const providerCleanup = await request.patch('/api/v1/admin/providers/' + providerId, {
        headers: adminHeaders,
        data: { enabled: false }
      }).catch(() => undefined);
      if (providerCleanup) await assertRedacted(providerCleanup, sentinelCredential, 'PATCH /api/v1/admin/providers/{id} (cleanup)');
    }
    if (recipientConnectionId && recipientHeaders) {
      await request.delete('/api/v1/connections/' + encodeURIComponent(recipientConnectionId), { headers: recipientHeaders }).catch(() => undefined);
    }
    if (recipientHeaders) {
      for (const workspaceId of createdWorkspaceIds) {
        await request.delete('/api/v1/coding/workspaces/' + encodeURIComponent(workspaceId), { headers: recipientHeaders }).catch(() => undefined);
      }
    }
    if (recipientConversationId && recipientHeaders) {
      await request.delete('/api/v1/conversations/' + recipientConversationId, { headers: recipientHeaders }).catch(() => undefined);
    }
    if (byoConversationId && recipientHeaders) {
      await request.delete('/api/v1/conversations/' + byoConversationId, { headers: recipientHeaders }).catch(() => undefined);
    }
    if (adminConversationId) {
      await request.delete('/api/v1/conversations/' + adminConversationId, { headers: adminHeaders }).catch(() => undefined);
    }
    if (accountId) {
      await setAccountQuota(request, adminHeaders, accountId, {
        global_daily_token_budget: null, storage_bytes: null, coding_workspaces: null
      }).catch(() => undefined);
      await request.patch('/api/v1/admin/accounts/' + encodeURIComponent(accountId), {
        headers: adminHeaders,
        data: { state: 'disabled' }
      }).catch(() => undefined);
    }
    if (permissionAccountId) {
      const limitedAccountCleanup = await request.patch('/api/v1/admin/accounts/' + encodeURIComponent(permissionAccountId), {
        headers: adminHeaders,
        data: { password: null, role: 'user', state: 'disabled' }
      }).catch(() => undefined);
      if (!limitedAccountCleanup?.ok()) {
        await request.patch('/api/v1/admin/accounts/' + encodeURIComponent(permissionAccountId), {
          headers: adminHeaders,
          data: { state: 'disabled' }
        }).catch(() => undefined);
      }
    }
    if (permissionRoleId) {
      await request.delete('/api/v1/admin/roles/' + encodeURIComponent(permissionRoleId), { headers: adminHeaders }).catch(() => undefined);
    }
  }
});
