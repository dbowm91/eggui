import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type APIRequestContext, type Page } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const fixtureModel = 'a007-memory-queue-fixture';

type BotRecord = { id: string; conversation_id: string };
type AgentRecord = { id: string; bot_id: string | null; conversation_id: string | null; name: string };
type AgentNode = AgentRecord & { children: AgentNode[] };
type GroupRecord = { id: string; state: string; title: string };
type TaskItem = { id: string; title: string; state: string; waived_by_owner: boolean; assignee_agent_id?: string | null };
type QuarantineItem = { id: string; title: string; status: string; updated_at_ms: number };
type AgentMemory = { id: string; status: string };
type AgentAudit = { kind: string; outcome: string; detail_json: string };
type OwnerQueueRow = { id: string; kind: string; capability?: string; item_id?: string | null; group_id?: string | null };
type FixtureMessage = { role?: string; content?: string | Array<{ text?: string }> };
type FixtureToolCall = { name: string; arguments: Record<string, unknown> };
type FixturePlan = { calls: FixtureToolCall[]; content?: string };

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext): Promise<void> {
  const bots = await (await request.get('/api/v1/bots')).json() as Array<{ id: string }>;
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

async function createFixtureProvider(
  plans: Record<string, FixturePlan>,
  gatedMarker: string
): Promise<{
  baseUrl: string;
  childIsWaiting: () => boolean;
  setPlan: (marker: string, plan: FixturePlan) => void;
  releaseChild: () => void;
  close: () => Promise<void>;
}> {
  const sent = new Set<string>();
  let childWaiting = false;
  let releaseChild!: () => void;
  const childGate = new Promise<void>(resolve => { releaseChild = resolve; });
  const server: Server = createServer((request, response) => {
    void (async () => {
      if (request.method === 'GET' && request.url?.startsWith('/v1/models')) {
        response.writeHead(200, { 'Content-Type': 'application/json' });
        response.end(JSON.stringify({ data: [{ id: fixtureModel, owned_by: 'eggui-e2e' }] }));
        return;
      }
      if (request.method !== 'POST' || !request.url?.startsWith('/v1/chat/completions')) {
        response.writeHead(404).end('not found');
        return;
      }
      const chunks: Uint8Array[] = [];
      for await (const chunk of request) chunks.push(typeof chunk === 'string' ? Buffer.from(chunk) : chunk);
      const payload = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { messages?: FixtureMessage[] };
      const messages = payload.messages ?? [];
      const latestUser = [...messages].reverse().find(message => message.role === 'user');
      const prompt = typeof latestUser?.content === 'string'
        ? latestUser.content
        : Array.isArray(latestUser?.content)
          ? latestUser.content.map(part => part.text ?? '').join('')
          : '';
      const action = Object.entries(plans).find(([marker]) => prompt.includes(marker));

      const writeEvent = (event: unknown) => response.write('data: ' + JSON.stringify(event) + '\n\n');
      if (action && !sent.has(action[0])) {
        const marker = action[0];
        if (marker === gatedMarker) {
          childWaiting = true;
          await childGate;
        }
        sent.add(marker);
        const plan = plans[marker];
        response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' });
        if (plan.calls.length) {
          const toolCalls = plan.calls.map((call, index) => ({
            index,
            id: 'call_' + marker.replace(/[^a-z0-9]/gi, '_') + '_' + index,
            type: 'function',
            function: { name: call.name, arguments: JSON.stringify(call.arguments) }
          }));
          writeEvent({ choices: [{ delta: { tool_calls: toolCalls } }] });
          writeEvent({ choices: [{ delta: {}, finish_reason: 'tool_calls' }] });
        } else {
          writeEvent({ choices: [{ delta: { content: plan.content ?? 'A007 fixture action completed.' }, finish_reason: null }] });
          writeEvent({ choices: [{ delta: {}, finish_reason: 'stop' }] });
        }
      } else {
        response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' });
        writeEvent({ choices: [{ delta: { content: 'A007 fixture action completed.' }, finish_reason: null }] });
        writeEvent({ choices: [{ delta: {}, finish_reason: 'stop' }] });
      }
      response.end('data: [DONE]\n\n');
    })().catch(error => {
      if (!response.headersSent) response.writeHead(500);
      response.end(String(error));
    });
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const address = server.address() as AddressInfo | null;
  if (!address) throw new Error('The fixture provider did not bind a local port.');
  return {
    baseUrl: 'http://127.0.0.1:' + address.port + '/v1',
    childIsWaiting: () => childWaiting,
    setPlan: (marker, plan) => { plans[marker] = plan; },
    releaseChild,
    close: () => new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()))
  };
}

async function createTaskItem(
  request: APIRequestContext,
  groupId: string,
  assigneeAgentId: string,
  title: string,
  goal: string,
  acceptance: string
): Promise<TaskItem> {
  const response = await request.post('/api/v1/task-groups/' + groupId + '/items', {
    headers,
    data: { parent_item_id: null, title, goal, acceptance, assignee_agent_id: assigneeAgentId, budget_tokens: 100, deadline_ms: null }
  });
  expect(response.status(), await response.text()).toBe(201);
  return await response.json() as TaskItem;
}

async function attachStoredEvidence(request: APIRequestContext, itemId: string, quote: string | string[]): Promise<void> {
  const response = await request.patch('/api/v1/task-items/' + itemId, {
    headers,
    data: { result_json: JSON.stringify({ evidence: Array.isArray(quote) ? quote : [quote] }) }
  });
  expect(response.ok(), await response.text()).toBe(true);
}

async function runRootConversationFixture(
  request: APIRequestContext,
  conversationId: string,
  connectionId: string,
  marker: string
): Promise<void> {
  const response = await request.post('/api/v1/conversations/' + conversationId + '/runs', {
    headers,
    data: { user_content: marker, model_connection_id: connectionId, model_id: fixtureModel }
  });
  expect(response.status(), await response.text()).toBe(202);
  const run = await response.json() as { id: string };
  await expect.poll(async () => {
    const status = await request.get('/api/v1/runs/' + run.id);
    if (!status.ok()) return 'missing';
    return ((await status.json()) as { status: string }).status;
  }, { timeout: 45_000, intervals: [250, 500, 1000] }).toBe('completed');
}

function memoryCard(page: Page, id: string) {
  return page.locator('article.queue-card').filter({ has: page.locator('#quarantine-title-' + id) });
}

test('A007 owner resolves capability requests, promotes and rejects quarantined memories, waives review, and downloads the group archive', async ({ page, request }) => {
  let provider: Awaited<ReturnType<typeof createFixtureProvider>> | undefined;
  let connectionId = '';
  let botId = '';
  try {
    const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'A007 queue root' } });
    expect(botResponse.status()).toBe(201);
    const bot = await botResponse.json() as BotRecord;
    botId = bot.id;
    // This case covers the owner queue, so the main agent of this bot does
    // not answer its own capability requests.
    const autonomy = await request.post('/api/v1/bots/' + bot.id + '/autonomy', {
      headers, data: { autonomous: false }
    });
    expect(autonomy.ok(), await autonomy.text()).toBe(true);
    const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
    const root = roots.find(agent => agent.bot_id === bot.id);
    expect(root).toBeDefined();
    const rootBudget = await request.patch('/api/v1/agents/' + root!.id, {
      headers,
      // The root covers the 250,000-token delegation floor plus the child's
       // budget.
      data: { slot_budget: 20, daily_token_budget: 1_000_000 }
    });
    expect(rootBudget.ok(), await rootBudget.text()).toBe(true);

    const promoteQuote = 'Evidence quote supporting promoted memory.';
    const rejectQuote = 'Evidence quote supporting rejected memory.';
    const parentMarker = '[A007_PARENT_DELEGATE]';
    const childMarker = '[A007_CHILD_SEED]';
    const childTitle = childMarker + ' A007 memory queue worker';
    const grantCapability = 'tool:a007.queue.grant';
    const denyCapability = 'tool:a007.queue.deny';
    provider = await createFixtureProvider({
      [parentMarker]: {
        calls: [
          {
            name: 'delegate_agent',
            arguments: {
              kind: 'lead',
              lifetime: 'persistent',
              title: childTitle,
              goal: 'Store two verified task facts in quarantined memory.',
              acceptance: 'Both facts are quarantined for owner review.',
              // No explicit tool list: the child inherits its own agent surface
              // rather than being restricted to this run's set. A root with bot
              // autonomy off holds only the proposal path, so naming
              // memory_remember here would (correctly) be refused as wider than
              // the parent; inherited, the child's quarantined write path stands.
              slot_budget: 0,
              budget_tokens: 600_000,
              deadline_ms: null,
              idempotency_key: 'a007-owner-queue-memory-seed'
            }
          },
          {
            name: 'request_capability',
            arguments: { capability: grantCapability, rationale: 'A007 browser fixture asks for a grant.' }
          },
          {
            name: 'request_capability',
            arguments: { capability: denyCapability, rationale: 'A007 browser fixture asks for a denial.' }
          }
        ]
      },
      [childMarker]: { calls: [] }
    }, childMarker);
    const connectionResponse = await request.post('/api/v1/connections', {
      headers,
      data: { name: 'A007 owner queue fixture', base_url: provider.baseUrl }
    });
    expect(connectionResponse.status(), await connectionResponse.text()).toBe(201);
    const connection = await connectionResponse.json() as { id: string };
    connectionId = connection.id;
    const binding = await request.patch('/api/v1/agents/' + root!.id, {
      headers,
      data: { model_connection_id: connection.id, model_id: fixtureModel }
    });
    expect(binding.ok(), await binding.text()).toBe(true);

    // The owner/root turn delegates the persistent child. Its queued agent wake
    // creates the attributed run that is allowed to call memory_remember.
    await runRootConversationFixture(request, bot.conversation_id, connection.id, parentMarker);
    await expect.poll(() => provider!.childIsWaiting(), { timeout: 30_000, intervals: [250, 500, 1000] }).toBe(true);

    const groupsResponse = await request.get('/api/v1/task-groups?lead_agent_id=' + root!.id);
    expect(groupsResponse.ok(), await groupsResponse.text()).toBe(true);
    const groups = await groupsResponse.json() as GroupRecord[];
    const group = groups.find(item => item.title === 'Delegated: ' + childTitle);
    expect(group).toBeDefined();
    const groupDetailResponse = await request.get('/api/v1/task-groups/' + group!.id);
    expect(groupDetailResponse.ok(), await groupDetailResponse.text()).toBe(true);
    const groupDetail = await groupDetailResponse.json() as { items: TaskItem[] };
    const seedTask = groupDetail.items.find(item => item.title === childTitle);
    expect(seedTask?.assignee_agent_id).toBeTruthy();
    const childAgentId = seedTask!.assignee_agent_id!;
    await attachStoredEvidence(request, seedTask!.id, [promoteQuote, rejectQuote]);
    provider.setPlan(childMarker, {
      calls: [
        {
          name: 'memory_remember',
          arguments: {
            item_id: seedTask!.id,
            title: 'A007 promoted memory',
            content: 'This quarantined memory will be promoted.',
            kind: 'fact',
            quote: promoteQuote,
            rationale: 'A007 owner-queue browser fixture.'
          }
        },
        {
          name: 'memory_remember',
          arguments: {
            item_id: seedTask!.id,
            title: 'A007 rejected memory',
            content: 'This quarantined memory will be rejected.',
            kind: 'fact',
            quote: rejectQuote,
            rationale: 'A007 owner-queue browser fixture.'
          }
        }
      ]
    });
    provider.releaseChild();

    await expect.poll(async () => {
      const response = await request.get('/api/v1/agent-memories/quarantined');
      if (!response.ok()) return false;
      const items = await response.json() as QuarantineItem[];
      return items.some(item => item.title === 'A007 promoted memory' && item.status === 'quarantined')
        && items.some(item => item.title === 'A007 rejected memory' && item.status === 'quarantined');
    }, { timeout: 45_000, intervals: [250, 500, 1000] }).toBe(true);
    const initialQuarantine = await (await request.get('/api/v1/agent-memories/quarantined')).json() as QuarantineItem[];
    const promoteMemory = initialQuarantine.find(item => item.title === 'A007 promoted memory');
    const rejectMemory = initialQuarantine.find(item => item.title === 'A007 rejected memory');
    expect(promoteMemory?.status).toBe('quarantined');
    expect(rejectMemory?.status).toBe('quarantined');

    const promoteTask = await createTaskItem(request, group!.id, childAgentId, 'A007 promote evidence', 'Store evidence for the promoted proposal.', promoteQuote);
    const rejectTask = await createTaskItem(request, group!.id, childAgentId, 'A007 reject evidence', 'Store evidence for the rejected proposal.', rejectQuote);
    const waiverTask = await createTaskItem(request, group!.id, childAgentId, 'A007 waiver candidate', 'Owner can waive this review item.', 'The owner reviewed this item.');
    for (const state of ['queued', 'running', 'review']) {
      const updated = await request.patch('/api/v1/task-items/' + waiverTask.id, { headers, data: { state } });
      expect(updated.ok(), await updated.text()).toBe(true);
    }

    const ownerQueueResponse = await request.get('/api/v1/owner-queue?root_agent_id=' + root!.id);
    expect(ownerQueueResponse.ok(), await ownerQueueResponse.text()).toBe(true);
    const ownerQueue = await ownerQueueResponse.json() as OwnerQueueRow[];
    const grantRequest = ownerQueue.find(row => row.kind === 'agent_request' && row.capability === grantCapability);
    const denyRequest = ownerQueue.find(row => row.kind === 'agent_request' && row.capability === denyCapability);
    expect(grantRequest).toBeDefined();
    expect(denyRequest).toBeDefined();

    await page.goto('/#/queue');
    await expect(page.getByRole('heading', { name: 'Owner queue', exact: true })).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Quarantined memories', exact: true })).toBeVisible();

    const grantCard = page.locator('article.queue-card').filter({ hasText: 'A007 browser fixture asks for a grant.' });
    await expect(grantCard).toBeVisible();
    const grantResponsePromise = page.waitForResponse(response =>
      response.request().method() === 'POST' && response.url().includes('/api/v1/agents/' + root!.id + '/capability-requests/' + grantRequest!.id)
    );
    await grantCard.getByRole('button', { name: 'Grant capability', exact: true }).click();
    const grantResponse = await grantResponsePromise;
    expect(grantResponse.status()).toBe(200);
    expect(await grantResponse.json()).toMatchObject({ resolved: true, decision: 'grant' });

    const denyCard = page.locator('article.queue-card').filter({ hasText: 'A007 browser fixture asks for a denial.' });
    await expect(denyCard).toBeVisible();
    const denyResponsePromise = page.waitForResponse(response =>
      response.request().method() === 'POST' && response.url().includes('/api/v1/agents/' + root!.id + '/capability-requests/' + denyRequest!.id)
    );
    await denyCard.getByRole('button', { name: 'Deny request', exact: true }).click();
    const denyResponse = await denyResponsePromise;
    expect(denyResponse.status()).toBe(200);
    expect(await denyResponse.json()).toMatchObject({ resolved: true, decision: 'deny' });

    const grantsResponse = await request.get('/api/v1/agents/' + root!.id + '/grants');
    expect(grantsResponse.ok(), await grantsResponse.text()).toBe(true);
    const grantsPayload = await grantsResponse.json() as Array<{ agent_id: string; capability: string; revoked_at_ms: number | null }> | { grants?: Array<{ agent_id: string; capability: string; revoked_at_ms: number | null }> };
    const grants = Array.isArray(grantsPayload) ? grantsPayload : grantsPayload.grants ?? [];
    expect(grants).toContainEqual(expect.objectContaining({ agent_id: root!.id, capability: grantCapability, revoked_at_ms: null }));
    expect(grants.some(grant => grant.capability === denyCapability)).toBe(false);
    const messagesResponse = await request.get('/api/v1/agents/' + root!.id + '/messages?viewer_agent_id=' + root!.id);
    expect(messagesResponse.ok(), await messagesResponse.text()).toBe(true);
    const messages = await messagesResponse.json() as Array<{ id: string; kind: string; status: string }>;
    expect(messages.find(message => message.id === grantRequest!.id)).toMatchObject({ kind: 'request', status: 'closed' });
    expect(messages.find(message => message.id === denyRequest!.id)).toMatchObject({ kind: 'request', status: 'closed' });

    const promoteCard = memoryCard(page, promoteMemory!.id);
    await expect(promoteCard).toBeVisible();
    const promoteResponsePromise = page.waitForResponse(response =>
      response.request().method() === 'POST' && response.url().includes('/api/v1/agent-memories/quarantined/' + promoteMemory!.id + '/promote')
    );
    await promoteCard.getByRole('button', { name: 'Promote', exact: true }).click();
    expect((await promoteResponsePromise).status()).toBe(200);

    const afterPromote = await (await request.get('/api/v1/agent-memories/quarantined')).json() as QuarantineItem[];
    expect(afterPromote.some(item => item.id === promoteMemory!.id)).toBe(false);
    const memoryBundle = await (await request.get('/api/v1/agents/' + childAgentId + '/memory?viewer_agent_id=' + root!.id)).json() as { memories: AgentMemory[] };
    expect(memoryBundle.memories).toContainEqual(expect.objectContaining({ id: promoteMemory!.id, status: 'active' }));

    const rejectCard = memoryCard(page, rejectMemory!.id);
    await expect(rejectCard).toBeVisible();
    let rejectionPrompt = '';
    page.once('dialog', dialog => {
      rejectionPrompt = dialog.message();
      void dialog.accept('Rejected in the A007 browser test.');
    });
    const rejectResponsePromise = page.waitForResponse(response =>
      response.request().method() === 'POST' && response.url().includes('/api/v1/agent-memories/quarantined/' + rejectMemory!.id + '/reject')
    );
    await rejectCard.getByRole('button', { name: 'Reject', exact: true }).click();
    expect(rejectionPrompt).toContain('Reason for rejecting');
    expect((await rejectResponsePromise).status()).toBe(200);

    const afterReject = await (await request.get('/api/v1/agent-memories/quarantined')).json() as QuarantineItem[];
    expect(afterReject.some(item => item.id === rejectMemory!.id)).toBe(false);
    const afterRejectBundle = await (await request.get('/api/v1/agents/' + childAgentId + '/memory?viewer_agent_id=' + root!.id)).json() as { memories: AgentMemory[] };
    expect(afterRejectBundle.memories).toContainEqual(expect.objectContaining({ id: rejectMemory!.id, status: 'superseded' }));
    const audit = await (await request.get('/api/v1/agents/' + root!.id + '/audit?limit=200')).json() as AgentAudit[];
    expect(audit.some(entry => entry.kind === 'memory_rejected' && entry.outcome === 'rejected' && JSON.parse(entry.detail_json).memory_id === rejectMemory!.id)).toBe(true);

    const reviewRows = ownerQueue.filter(row => row.kind === 'work_review' || row.kind === 'work_blocked');
    expect(reviewRows.some(row => row.item_id === waiverTask.id)).toBe(true);
    for (const row of reviewRows) {
      if (!row.item_id) continue;
      await expect(page.locator('.queue-card a[href*="item=' + row.item_id + '"]')).toHaveCount(1);
    }
    const waiverLink = page.locator('.queue-card a[href*="item=' + waiverTask.id + '"]');
    await expect(waiverLink).toHaveText('Open in Work items');
    await waiverLink.click();
    await expect(page.getByRole('heading', { name: 'Work items', exact: true })).toBeVisible();
    await expect(page.getByRole('heading', { name: waiverTask.title, exact: true })).toBeVisible();
    const waiverResponse = page.waitForResponse(response => response.request().method() === 'POST'
      && response.url().endsWith('/api/v1/task-items/' + waiverTask.id + '/waive'));
    await page.getByRole('button', { name: 'Waive verification', exact: true }).click();
    expect((await waiverResponse).ok()).toBe(true);
    // The click posts the waiver; the read model reports it a moment later.
    await expect.poll(async () => {
      const afterWaiver = await (await request.get('/api/v1/task-groups/' + group!.id)).json() as { items: TaskItem[] };
      return afterWaiver.items.find(item => item.id === waiverTask.id);
    }, { timeout: 10_000 }).toMatchObject({ state: 'done', waived_by_owner: true });

    await page.goto('/#/groups/' + group!.id);
    await expect(page.getByRole('heading', { name: group!.title, exact: true })).toBeVisible();
    const exportResponsePromise = page.waitForResponse(response =>
      response.request().method() === 'GET' && response.url().includes('/api/v1/task-groups/' + group!.id + '/export?format=json')
    );
    const downloadPromise = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Download JSON', exact: true }).click();
    const [exportResponse, download] = await Promise.all([exportResponsePromise, downloadPromise]);
    expect(exportResponse.status()).toBe(200);
    expect(exportResponse.headers()['content-type']).toContain('application/json');
    expect(download.suggestedFilename()).toBe('task-group-' + group!.id + '.json');
    const archive = await exportResponse.json() as { group: { id: string }; items: Array<{ title: string }> };
    expect(archive.group.id).toBe(group!.id);
    expect(archive.items.map(item => item.title)).toEqual(expect.arrayContaining([
      childTitle, 'A007 promote evidence', 'A007 reject evidence', 'A007 waiver candidate'
    ]));
  } finally {
    if (provider) provider.releaseChild();
    if (connectionId) await request.delete('/api/v1/connections/' + connectionId, { headers: { Origin: origin } });
    if (botId) await request.delete('/api/v1/bots/' + botId, { headers: { Origin: origin } });
    if (provider) await provider.close();
  }
});
