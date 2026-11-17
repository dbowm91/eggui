// Integration M015: presentation and parsing helpers for the MCP server
// section. Everything here is pure so it can be tested without a browser or a
// server. The secret maps are parsed from text into objects; nothing in this
// module ever renders a value back into the page.

import type {
  McpReviewTool,
  McpServerInput,
  McpServerPatch,
  McpServerSummary,
  McpToolState
} from './api';

export const MCP_ID_PATTERN = /^[a-z0-9_-]{1,64}$/;
const ENV_KEY_PATTERN = /^[A-Z_][A-Z0-9_]*$/;
const HEADER_NAME_PATTERN = /^[A-Za-z0-9!#$%&'*+.^_`|~-]+$/;

export type ParsedLines = {
  values: Record<string, string>;
  errors: string[];
};

/** One `KEY=value` per line. Blank lines and `#` comments are ignored. */
export function parseEnvLines(text: string): ParsedLines {
  const values: Record<string, string> = {};
  const errors: string[] = [];
  for (const [index, raw] of text.split('\n').entries()) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const split = line.indexOf('=');
    if (split <= 0) {
      errors.push(`Line ${index + 1}: expected KEY=value.`);
      continue;
    }
    const key = line.slice(0, split).trim();
    const value = line.slice(split + 1);
    if (!ENV_KEY_PATTERN.test(key)) {
      errors.push(`Line ${index + 1}: a key must match [A-Z_][A-Z0-9_]*.`);
      continue;
    }
    values[key] = value;
  }
  return { values, errors };
}

/** One `Name: value` per line. A header value is never echoed by the server. */
export function parseHeaderLines(text: string): ParsedLines {
  const values: Record<string, string> = {};
  const errors: string[] = [];
  for (const [index, raw] of text.split('\n').entries()) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const split = line.indexOf(':');
    if (split <= 0) {
      errors.push(`Line ${index + 1}: expected Name: value.`);
      continue;
    }
    const name = line.slice(0, split).trim();
    const value = line.slice(split + 1).trim();
    if (!HEADER_NAME_PATTERN.test(name)) {
      errors.push(`Line ${index + 1}: that header name is not valid.`);
      continue;
    }
    values[name] = value;
  }
  return { values, errors };
}

/** One argument per line; never a shell string. */
export function parseArgLines(text: string): string[] {
  return text
    .split('\n')
    .map(line => line.trim())
    .filter(line => line.length > 0);
}

export function formatEnvLines(values: Record<string, string>): string {
  return Object.entries(values)
    .map(([key, value]) => `${key}=${value}`)
    .join('\n');
}

export function formatHeaderLines(values: Record<string, string>): string {
  return Object.entries(values)
    .map(([name, value]) => `${name}: ${value}`)
    .join('\n');
}

export type ServerDraft = {
  id: string;
  name: string;
  transport: 'stdio' | 'http';
  command: string;
  argsText: string;
  envText: string;
  url: string;
  headersText: string;
  enabled: boolean;
};

export function emptyDraft(): ServerDraft {
  return {
    id: '',
    name: '',
    transport: 'stdio',
    command: '',
    argsText: '',
    envText: '',
    url: '',
    headersText: '',
    enabled: true
  };
}

export type DraftResult =
  | { ok: true; input: McpServerInput }
  | { ok: false; errors: string[] };

/**
 * Validates a form and produces the write-only payload. The id is immutable
 * once a server exists; the component passes an empty id for a new server.
 */
export function draftToInput(draft: ServerDraft): DraftResult {
  const errors: string[] = [];
  if (!MCP_ID_PATTERN.test(draft.id.trim())) {
    errors.push('The id must be 1-64 lowercase letters, digits, "-" or "_".');
  }
  const name = draft.name.trim();
  if (!name || name.length > 80) {
    errors.push('The name must be 1-80 characters.');
  }
  const env = parseEnvLines(draft.envText);
  const headers = parseHeaderLines(draft.headersText);
  errors.push(...env.errors, ...headers.errors);
  if (draft.transport === 'stdio') {
    const command = draft.command.trim();
    if (!command) {
      errors.push('A stdio server needs a command.');
    }
    if (draft.url.trim()) {
      errors.push('A stdio server cannot have a url.');
    }
    if (errors.length) return { ok: false, errors };
    return {
      ok: true,
      input: {
        id: draft.id.trim(),
        name,
        transport: 'stdio',
        command,
        args: parseArgLines(draft.argsText),
        env: env.values,
        enabled: draft.enabled
      }
    };
  }
  const url = draft.url.trim();
  if (!validHttpUrl(url)) {
    errors.push('Use https, or plain http on 127.0.0.1, ::1 or localhost with a port.');
  }
  if (draft.command.trim()) {
    errors.push('An HTTP server cannot have a command.');
  }
  if (errors.length) return { ok: false, errors };
  return {
    ok: true,
    input: {
      id: draft.id.trim(),
      name,
      transport: 'http',
      url,
      headers: headers.values,
      enabled: draft.enabled
    }
  };
}

export type PatchResult =
  | { ok: true; patch: McpServerPatch }
  | { ok: false; errors: string[] };

/**
 * An edit never repopulates a secret box. An empty box means "keep what is
 * stored"; typing replaces the map. The transport and id are immutable.
 */
export function draftToPatch(draft: ServerDraft): PatchResult {
  const errors: string[] = [];
  const name = draft.name.trim();
  if (!name || name.length > 80) {
    errors.push('The name must be 1-80 characters.');
  }
  const patch: McpServerPatch = { name, enabled: draft.enabled };
  if (draft.transport === 'stdio') {
    const command = draft.command.trim();
    if (!command) errors.push('A stdio server needs a command.');
    if (draft.url.trim()) errors.push('A stdio server cannot have a url.');
    if (errors.length) return { ok: false, errors };
    patch.command = command;
    patch.args = parseArgLines(draft.argsText);
    if (draft.envText.trim()) {
      const env = parseEnvLines(draft.envText);
      errors.push(...env.errors);
      if (errors.length) return { ok: false, errors };
      patch.env = env.values;
    }
    return { ok: true, patch };
  }
  const url = draft.url.trim();
  if (!validHttpUrl(url)) {
    errors.push('Use https, or plain http on 127.0.0.1, ::1 or localhost with a port.');
  }
  if (draft.command.trim()) errors.push('An HTTP server cannot have a command.');
  if (errors.length) return { ok: false, errors };
  patch.url = url;
  if (draft.headersText.trim()) {
    const headers = parseHeaderLines(draft.headersText);
    errors.push(...headers.errors);
    if (errors.length) return { ok: false, errors };
    patch.headers = headers.values;
  }
  return { ok: true, patch };
}

/** Mirrors the server's URL rule so the form can refuse before a round trip. */
export function validHttpUrl(raw: string): boolean {
  if (!raw || /\s/.test(raw)) return false;
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    return false;
  }
  if (parsed.username || parsed.password) return false;
  if (parsed.search || parsed.hash) return false;
  if (parsed.protocol === 'https:') return true;
  if (parsed.protocol !== 'http:') return false;
  const host = parsed.hostname;
  const loopback = host === '127.0.0.1' || host === '::1' || host === '[::1]' || host === 'localhost';
  return loopback && parsed.port !== '';
}

export function draftFromServer(server: McpServerSummary): ServerDraft {
  return {
    id: server.id,
    name: server.name,
    transport: server.transport,
    command: server.command ?? '',
    argsText: formatArgs(server.args),
    // Secrets are write-only: an edit never repopulates them. Leaving the box
    // empty keeps the stored values; typing replaces them.
    envText: '',
    url: server.url ?? '',
    headersText: '',
    enabled: server.enabled
  };
}

export function formatArgs(args: string[]): string {
  return args.join('\n');
}

export function displayTarget(server: McpServerSummary): string {
  if (server.transport === 'stdio') {
    return server.args.length ? `${server.command ?? ''} ${server.args.join(' ')}` : server.command ?? '';
  }
  return server.url ?? '';
}

export function statusLabel(server: McpServerSummary): string {
  if (!server.enabled) return 'Off';
  switch (server.status) {
    case 'ready':
      return 'Ready';
    case 'connecting':
      return 'Connecting';
    case 'failed':
      return 'Failed';
    default:
      return 'Not connected';
  }
}

export function statusTone(server: McpServerSummary): 'ok' | 'warn' | 'off' {
  if (!server.enabled) return 'off';
  if (server.status === 'failed') return 'warn';
  if (server.status === 'ready') return 'ok';
  return 'off';
}

export function toolStateLabel(state: McpToolState, changed: boolean): string {
  if (state === 'approved') return 'Approved';
  if (changed) return 'Needs review — metadata changed';
  return 'Review required';
}

export function toolStateTone(state: McpToolState): 'ok' | 'warn' {
  return state === 'approved' ? 'ok' : 'warn';
}

/** A review row that is safe to render: the description verbatim, bounded. */
export function reviewDescription(tool: McpReviewTool): string {
  const text = tool.description.trim();
  return text ? text.slice(0, 2_048) : 'No description provided.';
}

export function approvedCount(server: McpServerSummary): number {
  return server.tools.filter(tool => tool.state === 'approved').length;
}
