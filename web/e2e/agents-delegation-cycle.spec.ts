import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type APIRequestContext } from '@playwright/test';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const fixtureModel = 'a004-delegation-cycle-fixture';

// The agent wake scheduler claims one wake per tick, and that tick also runs
// the bot maintenance pass, so a loaded or mid-compaction server can take far
// longer than the nominal 15s. This scenario crosses six hops (delegate,
// delegate, question, answer, report, retry, report) and is therefore paced by
// the tick, not by provider latency. The budgets below are sized for a tick
// that slips several-fold; they cost nothing when the chain is healthy, which
// is ~100s.
test.describe.configure({ timeout: 900_000 });

const ROOT_MARKER = '[A004_ROOT_DELEGATE]';
const LEAD_TITLE = 'A004 cycle lead';
const CHILD_TITLE = 'A004 cycle producer';

type BotRecord = { id: string; conversation_id: string };
type AgentRecord = {
  id: string;
  bot_id: string | null;
  parent_agent_id: string | null;
  kind: string;
  name: string;
  conversation_id: string | null;
  model_connection_id: string | null;
  model_id: string | null;
  slot_budget: number;
  children: AgentRecord[];
};
type TaskItem = {
  id: string;
  title: string;
  state: string;
  verification: string;
  assignee_agent_id: string | null;
  verified_by_agent_id: string | null;
  attempts: number;
  waived_by_owner: boolean;
};
type TaskEvent = { id: string; item_id: string | null; agent_id: string | null; kind: string; body: string };
type GroupDetail = { group: { id: string; title: string }; items: TaskItem[]; events: TaskEvent[] };
type QueueRow = { id: string; kind: string; item_id: string | null; reason: string };
type ChatMessage = { role?: string; content?: unknown; name?: string; tool_calls?: Array<{ function?: { name?: string } }> };
type ToolCall = { name: string; arguments: Record<string, unknown> };

async function reset(request: APIRequestContext): Promise<void> {
  const bots = await (await request.get('/api/v1/bots')).json() as Array<{ id: string }>;
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
}

test.beforeEach(async ({ request }) => reset(request));

// The agent entries share provider-facing wires, so a round offers
// `agent_lifecycle` rather than the entry id the fixture calls. The calls
// below keep the entry id: dispatch resolves one through its family.
const WIRE_OF: Record<string, string> = {
  delegate_agent: 'agent_lifecycle',
  task_verify: 'agent_lifecycle',
  read_task_result: 'agent_lifecycle',
  ask_parent: 'agent_messages',
  answer_agent: 'agent_messages',
  report_parent: 'agent_messages',
  request_capability: 'agent_capabilities',
  grant_capability: 'agent_capabilities',
  revoke_capability: 'agent_capabilities',
  resolve_capability_request: 'agent_capabilities',
  request_budget: 'agent_budget',
  request_slots: 'agent_budget'
};

/** Whether this round offers the tool an entry id names. */
function offered(toolNames: string[], id: string): boolean {
  return toolNames.includes(WIRE_OF[id] ?? id);
}

function messageText(message: ChatMessage | undefined): string {
  if (typeof message?.content === 'string') return message.content;
  if (Array.isArray(message?.content)) {
    return message.content.map(part => (part && typeof part === 'object' && 'text' in part && typeof part.text === 'string' ? part.text : '')).join('');
  }
  return '';
}

/// A scripted provider for the four agent roles in one delegation cycle.
///
/// The server tells each role apart by the wake brief it writes, so this
/// fixture dispatches on the brief text and on the tools already used in the
/// current turn — never on a marker it hopes to see.
function createCycleProvider(): Promise<{ baseUrl: string; close: () => Promise<void> }> {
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
      const payload = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { messages?: ChatMessage[]; tools?: Array<{ function?: { name?: string } }> };
      const messages = payload.messages ?? [];
      const toolNames = (payload.tools ?? []).map(tool => tool.function?.name ?? '').filter(Boolean);
      let lastUser = -1;
      for (let index = 0; index < messages.length; index += 1) if (messages[index].role === 'user') lastUser = index;
      const userText = lastUser >= 0 ? messageText(messages[lastUser]) : '';
      const turn = messages.slice(lastUser + 1);
      const turnTools = new Set<string>();
      for (const message of turn) {
        for (const call of Array.isArray(message.tool_calls) ? message.tool_calls : []) {
          const name = call.function?.name;
          if (typeof name === 'string') turnTools.add(name);
        }
      }

      const writeEvent = (event: unknown) => response.write('data: ' + JSON.stringify(event) + '\n\n');
      const finish = async (event: unknown) => {
        writeEvent(event);
        response.end('data: [DONE]\n\n');
      };
      const answer = async (text: string) => {
        writeEvent({ choices: [{ delta: { content: text }, finish_reason: null }] });
        await finish({ choices: [{ delta: {}, finish_reason: 'stop' }] });
      };
      const call = async (name: string, args: Record<string, unknown>) => {
        writeEvent({
          choices: [{
            delta: {
              tool_calls: [{
                index: 0,
                id: 'call_' + name + '_' + messages.length,
                type: 'function',
                function: { name, arguments: JSON.stringify(args) }
              }]
            }
          }]
        });
        await finish({ choices: [{ delta: {}, finish_reason: 'tool_calls' }] });
      };

      response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' });
      // Playwright shows a failing test's stdout, so an unexpected branch or a
      // missing tool names itself instead of only timing out.
      console.log('[a004 turn]', JSON.stringify({
        brief: userText.replace(/\s+/g, ' ').slice(0, 150),
        tools: toolNames.filter(name => !name.startsWith('mcp__')).slice(0, 40),
        used: [...turnTools]
      }));

      // The owner's own turn: the root delegates the lead.
      if (userText.includes(ROOT_MARKER)) {
        if (offered(toolNames, 'delegate_agent') && !turnTools.has('delegate_agent')) {
          await call('delegate_agent', {
            kind: 'lead',
            lifetime: 'persistent',
            title: LEAD_TITLE,
            goal: 'Run one bounded check through a producer and verify its result independently.',
            acceptance: 'The producer reports evidence and a validation result.',
            // A child can only grant what its parent holds, so the lead is given
            // the protocol tools it must hand to the producer as well.
            tools: ['delegate_agent', 'task_verify', 'answer_agent', 'ask_parent', 'report_parent'],
            slot_budget: 2,
            budget_tokens: 600_000,
            deadline_ms: null,
            idempotency_key: 'a004-browser-cycle-lead'
          });
          return;
        }
        await answer('The cycle lead was delegated.');
        return;
      }

      // A root bot wake is not part of this cycle: answer it and stop, so the
      // fixture can never start a second delegation from the wrong role.
      if (userText.includes('[bot-wake-brief]')) {
        await answer('No autonomous work is due for this root.');
        return;
      }
      if (!userText.includes('[agent-wake]')) {
        await answer('Unrecognized turn for the A004 cycle fixture.');
        return;
      }

      // Every role is identified by the wake brief the server wrote for it.
      // Tool availability cannot identify a role: a lead holds ask_parent and
      // report_parent too, because they are protocol tools its children need.
      if (userText.includes('Delegated task: ' + LEAD_TITLE)) {
        if (offered(toolNames, 'delegate_agent') && !turnTools.has('delegate_agent')) {
          await call('delegate_agent', {
            kind: 'subagent',
            lifetime: 'persistent',
            title: CHILD_TITLE,
            goal: 'Prepare a concise evidence-backed result and report it to the parent.',
            acceptance: 'The parent receives a structured report with evidence and a validation result.',
            tools: ['ask_parent', 'report_parent'],
            slot_budget: 0,
            budget_tokens: 300_000,
            deadline_ms: null,
            idempotency_key: 'a004-browser-cycle-producer'
          });
          return;
        }
        await answer('The lead delegated the producer.');
        return;
      }

      if (userText.includes('Delegated task: ' + CHILD_TITLE)) {
        // ask_parent resumes this same run when the parent answers in time, so
        // the report follows the answer inside one turn. A run that ends here
        // without a report is failed by the wake watchdog as missing_report.
        if (!turnTools.has('ask_parent')) {
          await call('ask_parent', {
            question: 'Should the report include both the evidence source and the validation result?',
            options: ['Yes, include both'],
            context: 'I am preparing the delegated result for independent review.'
          });
          return;
        }
        if (!turnTools.has('report_parent')) {
          await call('report_parent', {
            summary: 'The delegated check completed with the requested evidence and validation result.',
            artifacts: [],
            evidence: ['Fixture evidence: the required source was checked.', 'Fixture validation: the expected result was observed.'],
            claims: ['The bounded check passed its stated acceptance criterion.'],
            open_questions: [],
            cost: 25
          });
          return;
        }
        await answer('The delegated report was sent to the parent.');
        return;
      }

      // The producer reports twice: once, and again after the rejection.
      const answered = userText.includes('Your parent answered your question');
      const rejected = userText.includes('was rejected and returned to the queue');
      if (answered || rejected) {
        if (!turnTools.has('report_parent')) {
          await call('report_parent', {
            summary: rejected
              ? 'The updated delegated check completed with the requested evidence and validation result.'
              : 'The delegated check completed with the requested evidence and validation result.',
            artifacts: [],
            evidence: ['Fixture evidence: the required source was checked.', 'Fixture validation: the expected result was observed.'],
            claims: ['The bounded check passed its stated acceptance criterion.'],
            open_questions: [],
            cost: 25
          });
          return;
        }
        await answer(rejected ? 'The updated report was sent to the parent.' : 'The delegated report was sent to the parent.');
        return;
      }

      // The report is checked before the question on purpose. The server
      // coalesces a message into the agent's one open wake, so a report that
      // arrives while the lead is still answering a question produces a single
      // brief carrying both lines. Matching the question first made the lead
      // answer again and never verify, which is what left the item in review.
      if (userText.includes('Internal report from agent') && offered(toolNames, 'task_verify')) {
        const itemId = userText.match(/, item\s+([^,)]+)\)/)?.[1]?.trim();
        if (itemId && !turnTools.has('task_verify')) {
          await call('task_verify', {
            item_id: itemId,
            decision: 'rejected',
            notes: 'Add the missing evidence line before this can be accepted.'
          });
          return;
        }
        await answer('The report was reviewed.');
        return;
      }

      // The lead answers its child's question.
      if (userText.includes('Internal question from agent') && offered(toolNames, 'answer_agent')) {
        const messageId = userText.match(/\(message\s+([^,)]+)/)?.[1]?.trim();
        if (messageId && !turnTools.has('answer_agent')) {
          await call('answer_agent', {
            message_id: messageId,
            answer: 'Include the exact evidence and the observed validation result in the bounded report.'
          });
          return;
        }
        await answer('I answered the producer question.');
        return;
      }

      await answer('The A004 cycle fixture reached an unscripted agent turn.');
    })().catch(error => {
      if (!response.headersSent) response.writeHead(500);
      response.end(String(error));
    });
  });

  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address() as AddressInfo | null;
      if (!address) {
        reject(new Error('The cycle fixture provider did not bind a local port.'));
        return;
      }
      resolve({
        baseUrl: 'http://127.0.0.1:' + address.port + '/v1',
        close: () => new Promise<void>((done, fail) => server.close(error => (error ? fail(error) : done())))
      });
    });
  });
}

function findAgent(nodes: AgentRecord[], predicate: (agent: AgentRecord) => boolean): AgentRecord | undefined {
  for (const node of nodes) {
    if (predicate(node)) return node;
    const child = findAgent(node.children ?? [], predicate);
    if (child) return child;
  }
  return undefined;
}

async function agentTree(request: APIRequestContext): Promise<AgentRecord[]> {
  const response = await request.get('/api/v1/agents');
  expect(response.ok(), await response.text()).toBe(true);
  return await response.json() as AgentRecord[];
}

async function groupDetail(request: APIRequestContext, groupId: string): Promise<GroupDetail> {
  const response = await request.get('/api/v1/task-groups/' + groupId);
  expect(response.ok(), await response.text()).toBe(true);
  return await response.json() as GroupDetail;
}

async function runRootTurn(request: APIRequestContext, conversationId: string, connectionId: string): Promise<void> {
  const response = await request.post('/api/v1/conversations/' + conversationId + '/runs', {
    headers,
    data: { user_content: ROOT_MARKER, model_connection_id: connectionId, model_id: fixtureModel }
  });
  expect(response.status(), await response.text()).toBe(202);
  const run = await response.json() as { id: string };
  await expect.poll(async () => {
    const status = await request.get('/api/v1/runs/' + run.id);
    if (!status.ok()) return 'missing';
    return ((await status.json()) as { status: string }).status;
  }, { timeout: 60_000, intervals: [250, 500, 1000] }).toBe('completed');
}

test('A004 delegates through a lead, rejects twice independently, retries once, then the owner waives the review item', async ({ page, request }) => {
  const provider = await createCycleProvider();
  try {
    const connectionResponse = await request.post('/api/v1/connections', {
      headers,
      data: { name: 'A004 cycle fixture ' + Date.now(), base_url: provider.baseUrl }
    });
    expect(connectionResponse.status(), await connectionResponse.text()).toBe(201);
    const connection = await connectionResponse.json() as { id: string; name: string };

    const botResponse = await request.post('/api/v1/bots', { headers, data: { name: 'A004 cycle root' } });
    expect(botResponse.status(), await botResponse.text()).toBe(201);
    const bot = await botResponse.json() as BotRecord;
    const root = findAgent(await agentTree(request), agent => agent.bot_id === bot.id);
    expect(root).toBeDefined();
    // The lead consumes three root slots (its own + its budget of two) and the
    // delegation copies the root's model binding onto every descendant.
    const configured = await request.patch('/api/v1/agents/' + root!.id, {
      headers,
      // Delegation keeps a 250,000-token floor for the parent and a floor plus
       // the child's budget for the allowance, and the lead delegates in turn, so
       // the root covers two floors and two budgets.
      data: { slot_budget: 6, daily_token_budget: 1_000_000, model_connection_id: connection.id, model_id: fixtureModel }
    });
    expect(configured.ok(), await configured.text()).toBe(true);

    await runRootTurn(request, bot.conversation_id, connection.id);

    let lead: AgentRecord | undefined;
    await expect.poll(async () => {
      lead = findAgent(await agentTree(request), agent => agent.name === LEAD_TITLE);
      return lead?.id ?? null;
    }, { timeout: 90_000, intervals: [500, 1000, 2000] }).not.toBeNull();
    expect(lead!.parent_agent_id).toBe(root!.id);
    expect(lead).toMatchObject({ model_connection_id: connection.id, model_id: fixtureModel });

    let producer: AgentRecord | undefined;
    await expect.poll(async () => {
      producer = findAgent(await agentTree(request), agent => agent.name === CHILD_TITLE);
      return producer?.id ?? null;
    }, { timeout: 120_000, intervals: [500, 1000, 2000] }).not.toBeNull();
    expect(producer!.parent_agent_id).toBe(lead!.id);

    let groupId = '';
    await expect.poll(async () => {
      const groups = await (await request.get('/api/v1/task-groups?lead_agent_id=' + lead!.id)).json() as Array<{ id: string; title: string }>;
      groupId = groups.find(group => group.title === 'Delegated: ' + CHILD_TITLE)?.id ?? '';
      return groupId;
    }, { timeout: 120_000, intervals: [500, 1000, 2000] }).not.toBe('');

    let itemId = '';
    await expect.poll(async () => {
      const detail = await groupDetail(request, groupId);
      itemId = detail.items.find(item => item.assignee_agent_id === producer!.id)?.id ?? '';
      return itemId;
    }, { timeout: 60_000, intervals: [500, 1000, 2000] }).not.toBe('');

    // The lead rejects the first report; the store returns the item to the
    // queue and wakes the producer, so a second report arrives on its own.
    await expect.poll(async () => (await groupDetail(request, groupId)).events
      .filter(event => event.item_id === itemId && event.kind === 'rejected').length,
      { timeout: 300_000, intervals: [1000, 2000, 4000] }).toBe(1);
    let detail = await groupDetail(request, groupId);
    const firstRejection = detail.events.find(event => event.item_id === itemId && event.kind === 'rejected');
    expect(firstRejection?.agent_id).toBe(lead!.id);
    expect(firstRejection?.agent_id).not.toBe(producer!.id);
    expect(detail.items.find(item => item.id === itemId)?.state).toBe('queued');

    // The second rejection parks the item in review for the owner. It proves
    // the retry actually ran: nothing else would produce a second report.
    await expect.poll(async () => (await groupDetail(request, groupId)).events
      .filter(event => event.item_id === itemId && event.kind === 'rejected').length,
      { timeout: 360_000, intervals: [1000, 2000, 4000] }).toBe(2);
    await expect.poll(async () => (await groupDetail(request, groupId)).items.find(item => item.id === itemId)?.state ?? null,
      { timeout: 60_000, intervals: [500, 1000, 2000] }).toBe('review');

    detail = await groupDetail(request, groupId);
    const reviewed = detail.items.find(item => item.id === itemId)!;
    expect(reviewed).toMatchObject({
      state: 'review', verification: 'rejected', assignee_agent_id: producer!.id, waived_by_owner: false
    });
    expect(reviewed.attempts).toBeGreaterThanOrEqual(2);
    const rejections = detail.events.filter(event => event.item_id === itemId && event.kind === 'rejected');
    expect(rejections).toHaveLength(2);
    expect(rejections.every(event => event.agent_id === lead!.id)).toBe(true);

    // A child question never reaches the owner queue; only the review row does.
    const queueResponse = await request.get('/api/v1/owner-queue?root_agent_id=' + encodeURIComponent(root!.id));
    expect(queueResponse.ok(), await queueResponse.text()).toBe(true);
    const queue = await queueResponse.json() as QueueRow[];
    expect(queue.find(row => row.item_id === itemId)).toMatchObject({ kind: 'work_review', item_id: itemId });
    expect(queue.some(row => row.kind === 'root_question')).toBe(false);

    await page.goto('/#/queue');
    await expect(page.getByRole('heading', { name: 'Owner queue', exact: true })).toBeVisible();
    const reviewCard = page.locator('.queue-card').filter({ hasText: CHILD_TITLE });
    await expect(reviewCard).toBeVisible();
    const workItemsLink = reviewCard.getByRole('link', { name: 'Open in Work items', exact: true });
    await expect(workItemsLink).toHaveAttribute('href', '#/tasks?group=' + groupId + '&state=review&item=' + itemId);
    await workItemsLink.click();
    await expect(page.getByRole('heading', { name: 'Work items', exact: true })).toBeVisible();
    await expect(page.getByRole('heading', { name: reviewed.title, exact: true })).toBeVisible();
    const waiveResponse = page.waitForResponse(response => response.request().method() === 'POST'
      && response.url().endsWith('/api/v1/task-items/' + itemId + '/waive'));
    await page.getByRole('button', { name: 'Waive verification', exact: true }).click();
    expect((await waiveResponse).ok()).toBe(true);

    await expect.poll(async () => (await groupDetail(request, groupId)).items.find(item => item.id === itemId)?.state ?? null,
      { timeout: 30_000, intervals: [250, 500, 1000] }).toBe('done');
    detail = await groupDetail(request, groupId);
    expect(detail.items.find(item => item.id === itemId)).toMatchObject({
      state: 'done', verification: 'verified', verified_by_agent_id: null, waived_by_owner: true
    });
    const remaining = await (await request.get('/api/v1/owner-queue?root_agent_id=' + encodeURIComponent(root!.id))).json() as QueueRow[];
    expect(remaining.some(row => row.item_id === itemId)).toBe(false);
  } finally {
    await provider.close();
  }
});
