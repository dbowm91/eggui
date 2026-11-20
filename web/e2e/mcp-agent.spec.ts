import { resolve } from 'node:path';
import { expect, test, type APIRequestContext } from '@playwright/test';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = `http://127.0.0.1:${port}`;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const fixture = resolve(process.cwd(), 'e2e/fixture-mcp-server.mjs');
const serverId = 'a006fixture';
const toolName = 'search_notes';
const modelId = 'agent-delegation-cycle-model';

type BotRecord = { id: string; conversation_id: string };
type AgentRecord = { id: string; bot_id: string | null; name: string };
type AgentNode = AgentRecord & { children: AgentNode[] };

test.describe.configure({ timeout: 120_000 });

async function reset(request: APIRequestContext): Promise<void> {
  const bots = await (await request.get('/api/v1/bots')).json() as Array<{ id: string }>;
  for (const bot of bots) await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
  }
}

async function addServerViaApi(request: APIRequestContext): Promise<void> {
  const created = await request.post('/api/v1/mcp/servers', {
    headers,
    data: {
      id: serverId,
      name: 'A006 fixture MCP',
      transport: 'stdio',
      command: 'node',
      args: [fixture],
      env: {},
      enabled: true
    }
  });
  expect(created.status(), await created.text()).toBe(201);
}

async function approveToolViaApi(request: APIRequestContext): Promise<void> {
  const review = await request.post(`/api/v1/mcp/servers/${serverId}/review`, { headers });
  expect(review.status(), await review.text()).toBe(200);
  const body = await review.json() as { tools: Array<{ name: string; metadata_hash: string }> };
  const row = body.tools.find(candidate => candidate.name === toolName);
  expect(row, `${toolName} should be observed on the registered server`).toBeTruthy();
  const approved = await request.post(
    `/api/v1/mcp/servers/${serverId}/tools/${encodeURIComponent(toolName)}/approve`,
    { headers, data: { metadata_hash: row!.metadata_hash } }
  );
  expect(approved.status(), await approved.text()).toBe(200);
}

async function rootAgentFor(request: APIRequestContext, name: string): Promise<{ bot: BotRecord; root: AgentRecord }> {
  const botResponse = await request.post('/api/v1/bots', { headers, data: { name } });
  expect(botResponse.status(), await botResponse.text()).toBe(201);
  const bot = await botResponse.json() as BotRecord;
  const roots = await (await request.get('/api/v1/agents')).json() as AgentNode[];
  const root = roots.find(agent => agent.bot_id === bot.id);
  expect(root, 'the bot is backfilled as a root agent').toBeDefined();
  return { bot, root: root! };
}

test('A006 the owner registers an MCP server, grants the tree access, and the agent calls it without a per-call owner prompt', async ({ request }) => {
  await reset(request);
  try {
    await addServerViaApi(request);
    await approveToolViaApi(request);

    const { bot, root } = await rootAgentFor(request, 'A006 MCP root');

    // The owner grants the root the attenuated MCP capability for that server.
    const grant = await request.post('/api/v1/agents/' + root.id + '/grants', {
      headers,
      data: { capability: 'mcp_server:' + serverId, scope: {} }
    });
    expect(grant.status(), await grant.text()).toBe(201);
    const grants = await (await request.get('/api/v1/agents/' + root.id + '/grants')).json() as Array<{ capability: string }>;
    expect(grants.map(entry => entry.capability)).toContain('mcp_server:' + serverId);

    const connection = await request.post('/api/v1/connections', {
      headers,
      data: { name: 'A006 MCP mock', base_url: mockProviderUrl }
    });
    expect(connection.status(), await connection.text()).toBe(201);
    const connectionId = (await connection.json() as { id: string }).id;

    // The root agent runs with the MCP tool advertised; the provider calls it.
    const run = await request.post('/api/v1/conversations/' + bot.conversation_id + '/runs', {
      headers,
      data: { user_content: 'Use the notes tool to look up Berlin.', model_connection_id: connectionId, model_id: modelId }
    });
    expect(run.status(), await run.text()).toBe(202);
    const runId = (await run.json() as { id: string }).id;
    await expect.poll(async () => {
      const status = await request.get('/api/v1/runs/' + runId);
      if (!status.ok()) return 'missing';
      return ((await status.json()) as { status: string }).status;
    }, { timeout: 60_000, intervals: [250, 500, 1000] }).toBe('completed');

    const conversation = await (await request.get('/api/v1/conversations/' + bot.conversation_id)).json() as {
      messages?: Array<{ role: string; content?: unknown }>;
    };
    const assistantText = JSON.stringify(conversation.messages ?? []).replace(/\\n/g, ' ');
    expect(assistantText, 'the MCP tool result reached the agent').toContain('MCP tool result for Berlin');

    // The call is audited without its argument values.
    const auditResponse = await request.get('/api/v1/agents/' + root.id + '/audit');
    expect(auditResponse.ok(), await auditResponse.text()).toBe(true);
    const auditText = await auditResponse.text();
    expect(auditText, 'the MCP call is in the agent audit').toContain(toolName);
    expect(auditText, 'the audit carries no argument values').not.toContain('Berlin');

    // The owner was not prompted per call: no review or approval row is open.
    const queue = await (await request.get('/api/v1/owner-queue?root_agent_id=' + root.id)).json() as Array<{ kind: string }>;
    const openKinds = queue.map(row => row.kind);
    expect(openKinds).not.toContain('mcp_review');
    expect(openKinds).not.toContain('mcp_server_review');
    expect(openKinds).not.toContain('grant_request');
    expect(openKinds).not.toContain('agent_request');
  } finally {
    await request.delete('/api/v1/mcp/servers/' + serverId, { headers: { Origin: origin } });
  }
});
