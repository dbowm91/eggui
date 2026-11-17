// Integration M015: parsing and presentation helpers for the MCP section.

import { describe, expect, it } from 'vitest';
import {
  approvedCount,
  displayTarget,
  draftFromServer,
  draftToInput,
  draftToPatch,
  emptyDraft,
  formatArgs,
  parseArgLines,
  parseEnvLines,
  parseHeaderLines,
  reviewDescription,
  statusLabel,
  statusTone,
  toolStateLabel,
  validHttpUrl
} from './mcp-settings';
import type { McpReviewTool, McpServerSummary } from './api';

function server(overrides: Partial<McpServerSummary> = {}): McpServerSummary {
  return {
    id: 'notes',
    name: 'Local notes',
    transport: 'stdio',
    enabled: true,
    command: 'uvx',
    args: ['mcp-server-notes'],
    url: null,
    has_env: true,
    has_headers: false,
    status: 'ready',
    last_error: null,
    tool_count: 2,
    approved_count: 1,
    tools: [
      { name: 'search', state: 'approved', changed: false, approved_at_ms: 1 },
      { name: 'delete', state: 'quarantined', changed: false, approved_at_ms: null }
    ],
    ...overrides
  };
}

describe('mcp-settings parsing', () => {
  it('parses env lines and refuses a bad key', () => {
    const parsed = parseEnvLines('NOTES_DIR=/Users/me/notes\n\n# comment\n9BAD=x\nNO_EQUALS');
    expect(parsed.values).toEqual({ NOTES_DIR: '/Users/me/notes' });
    expect(parsed.errors).toHaveLength(2);
    expect(parsed.errors[0]).toContain('Line 4');
  });

  it('parses headers with a colon and refuses an invalid name', () => {
    const parsed = parseHeaderLines('Authorization: Bearer abc\nBad Name: x\nMissing');
    expect(parsed.values).toEqual({ Authorization: 'Bearer abc' });
    expect(parsed.errors).toHaveLength(2);
  });

  it('parses arguments one per line and never a shell string', () => {
    expect(parseArgLines('  mcp-server-notes \n\n--flag=x\n')).toEqual([
      'mcp-server-notes',
      '--flag=x'
    ]);
    expect(formatArgs(['a', 'b'])).toBe('a\nb');
  });
});

describe('mcp-settings drafts', () => {
  it('builds a stdio input and refuses a missing command or a bad id', () => {
    const draft = { ...emptyDraft(), id: 'notes', name: 'Notes', command: 'uvx', argsText: 'mcp' };
    const result = draftToInput(draft);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.input).toMatchObject({
        id: 'notes',
        transport: 'stdio',
        command: 'uvx',
        args: ['mcp']
      });
      expect(result.input.url).toBeUndefined();
    }
    expect(draftToInput({ ...draft, id: 'Notes' }).ok).toBe(false);
    expect(draftToInput({ ...draft, command: '' }).ok).toBe(false);
  });

  it('builds an HTTP input and enforces the transport rules', () => {
    const draft = {
      ...emptyDraft(),
      id: 'issues',
      name: 'Issues',
      transport: 'http' as const,
      url: 'https://mcp.example.com/mcp',
      headersText: 'Authorization: Bearer token'
    };
    const result = draftToInput(draft);
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.input.headers).toEqual({ Authorization: 'Bearer token' });
      expect(result.input.command).toBeUndefined();
    }
    expect(draftToInput({ ...draft, url: 'http://mcp.example.com/mcp' }).ok).toBe(false);
    expect(draftToInput({ ...draft, command: 'uvx' }).ok).toBe(false);
  });

  it('allows plain http only on a loopback host with a port', () => {
    expect(validHttpUrl('https://mcp.example.com/mcp')).toBe(true);
    expect(validHttpUrl('http://127.0.0.1:8080/mcp')).toBe(true);
    expect(validHttpUrl('http://localhost:8080/mcp')).toBe(true);
    expect(validHttpUrl('http://[::1]:8080/mcp')).toBe(true);
    expect(validHttpUrl('http://example.com/mcp')).toBe(false);
    expect(validHttpUrl('http://127.0.0.1/mcp')).toBe(false);
    expect(validHttpUrl('https://user:pass@example.com/mcp')).toBe(false);
    expect(validHttpUrl('https://example.com/mcp?token=x')).toBe(false);
  });

  it('keeps stored secrets when an edit leaves the boxes empty', () => {
    const existing = server();
    const draft = draftFromServer(existing);
    expect(draft.envText).toBe('');
    const patch = draftToPatch(draft);
    expect(patch.ok).toBe(true);
    if (patch.ok) {
      expect(patch.patch.env).toBeUndefined();
      expect(patch.patch.headers).toBeUndefined();
      expect(patch.patch.command).toBe('uvx');
    }
    const replaced = draftToPatch({ ...draft, envText: 'NOTES_DIR=/tmp' });
    expect(replaced.ok).toBe(true);
    if (replaced.ok) expect(replaced.patch.env).toEqual({ NOTES_DIR: '/tmp' });
  });
});

describe('mcp-settings presentation', () => {
  it('labels status and tools without exposing a value', () => {
    expect(statusLabel(server())).toBe('Ready');
    expect(statusTone(server())).toBe('ok');
    expect(statusLabel(server({ enabled: false }))).toBe('Off');
    expect(statusTone(server({ status: 'failed' }))).toBe('warn');
    expect(toolStateLabel('approved', false)).toBe('Approved');
    expect(toolStateLabel('changed', true)).toContain('metadata changed');
    expect(toolStateLabel('quarantined', false)).toBe('Review required');
    expect(displayTarget(server())).toBe('uvx mcp-server-notes');
    expect(displayTarget(server({ transport: 'http', command: null, args: [], url: 'https://x.example/mcp' }))).toBe(
      'https://x.example/mcp'
    );
    expect(approvedCount(server())).toBe(1);
  });

  it('bounds a review description', () => {
    const tool: McpReviewTool = {
      name: 'search',
      description: 'x'.repeat(4_000),
      input_schema: {},
      metadata_hash: 'hash',
      state: 'quarantined',
      approved_at_ms: null,
      changed: false
    };
    expect(reviewDescription(tool)).toHaveLength(2_048);
    expect(reviewDescription({ ...tool, description: '   ' })).toBe('No description provided.');
  });
});
