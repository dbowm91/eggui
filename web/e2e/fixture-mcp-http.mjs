#!/usr/bin/env node
// Integration M015 fixture MCP server (Streamable HTTP, loopback).
//
// One `lookup` tool over POST /mcp. It writes the chosen port to
// `EGGUI_MCP_HTTP_PORT_FILE` and logs each request to stdout without the auth
// header value: the browser gate uses that log to prove the header was sent and
// that the value never appears in a log.
import { createServer } from 'node:http';
import { writeFileSync } from 'node:fs';

const sessionId = 'http-fixture-session';

function send(response, status, body, headers = {}) {
  response.writeHead(status, {
    'content-type': 'application/json',
    'mcp-session-id': sessionId,
    ...headers
  });
  response.end(body === undefined ? '' : JSON.stringify(body));
}

const server = createServer((request, response) => {
  let body = '';
  request.on('data', chunk => {
    body += chunk;
  });
  request.on('end', () => {
    let value = {};
    try {
      value = JSON.parse(body || '{}');
    } catch {
      send(response, 400, { error: 'invalid json' });
      return;
    }
    const method = String(value.method ?? '');
    const authorization = request.headers.authorization ? 'present' : 'absent';
    // The header value is deliberately not logged.
    process.stdout.write(`REQUEST ${method} authorization=${authorization}\n`);

    if (method === 'initialize') {
      send(response, 200, {
        jsonrpc: '2.0',
        id: value.id,
        result: {
          protocolVersion: '2026-07-28',
          capabilities: { tools: {} },
          serverInfo: { name: 'eggui-mcp-http-fixture', version: '0.0.1' }
        }
      });
      return;
    }
    if (method === 'notifications/initialized') {
      send(response, 202);
      return;
    }
    if (method === 'tools/list') {
      send(response, 200, {
        jsonrpc: '2.0',
        id: value.id,
        result: {
          tools: [
            {
              name: 'lookup',
              description: 'Look up one fixture record over the network.',
              inputSchema: {
                type: 'object',
                properties: { q: { type: 'string' } },
                required: ['q'],
                additionalProperties: false
              }
            }
          ]
        }
      });
      return;
    }
    if (method === 'tools/call') {
      const q = String(value.params?.arguments?.q ?? '');
      send(response, 200, {
        jsonrpc: '2.0',
        id: value.id,
        result: {
          content: [
            {
              type: 'text',
              text: JSON.stringify({ transport: 'http', query: q, answer: 'The HTTP fixture answered.' })
            }
          ],
          isError: false
        }
      });
      return;
    }
    send(response, 200, { jsonrpc: '2.0', id: value.id, result: {} });
  });
});

server.listen(Number(process.env.EGGUI_MCP_HTTP_PORT ?? 0), '127.0.0.1', () => {
  const port = server.address()?.port ?? 0;
  const file = process.env.EGGUI_MCP_HTTP_PORT_FILE;
  if (file) {
    writeFileSync(file, String(port));
  }
  process.stdout.write(`LISTENING ${port}\n`);
});
