import type {
  CodingDelegationSettings,
  CodingNetworkMode,
  CodingResultPart,
  Connection,
  Model,
  WorkEvent
} from './api';

/**
 * Coding M003: the exact ranges the server validates for CodeGG delegation.
 * Settings must not accept anything outside them.
 */
export const codingDelegationRanges = {
  turnTimeoutSeconds: { min: 60, max: 3600, step: 1 },
  maxCallsPerRun: { min: 1, max: 5, step: 1 }
} as const;

export const codingNetworkModes: Array<{
  value: CodingNetworkMode;
  label: string;
  hint: string;
}> = [
  {
    value: 'allow',
    label: 'Allow',
    hint: 'The workspace VM can reach the network. This is the default.'
  },
  {
    value: 'proxy',
    label: 'Proxy',
    hint: 'The workspace VM reaches the network through one proxy URL.'
  },
  {
    value: 'offline',
    label: 'Offline',
    hint: 'The workspace VM has no network access; package installation fails.'
  }
];

/** One activity row is a short label, never tool arguments or raw output. */
export const codingActivityLabelLimit = 240;
/** The server sends at most 120 rows per call; rendering enforces it again. */
export const codingActivityRowLimit = 120;

export const codingResultSummaryLimit = 4_000;
export const codingResultChangedFileLimit = 50;
export const codingResultChangedFileChars = 300;
export const codingResultArtifactLimit = 20;
export const codingResultArtifactChars = 200;
export const codingResultWarningLimit = 8;
export const codingResultWarningChars = 300;

function draftInteger(value: number | string | undefined): number | null {
  if (typeof value === 'undefined' || value === '') return null;
  if (typeof value === 'number') return Number.isInteger(value) ? value : null;
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) ? parsed : null;
}

function boundedInteger(value: number | string | undefined, minimum: number, maximum: number): number | null {
  const parsed = draftInteger(value);
  return parsed !== null && parsed >= minimum && parsed <= maximum ? parsed : null;
}

/**
 * `<connection_id>::<model_id>`. The double-colon separator keeps model IDs
 * that contain `/` unambiguous; everything after the first separator is model.
 */
export type CodingModelSelection = { connectionId: string; modelId: string };

export function parseCodingModel(value: string): CodingModelSelection | null {
  const trimmed = value.trim();
  const separator = trimmed.indexOf('::');
  if (separator <= 0) return null;
  const connectionId = trimmed.slice(0, separator).trim();
  const modelId = trimmed.slice(separator + 2).trim();
  if (!connectionId || !modelId) return null;
  if (Array.from(trimmed).length > 400) return null;
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) return null;
  return { connectionId, modelId };
}

export function codingModelValue(connectionId: string, modelId: string): string {
  return `${connectionId.trim()}::${modelId.trim()}`;
}

/** `localhost`, IPv4 127/8 and IPv6 loopback count as local, matching the server. */
export function isLoopbackHost(hostname: string): boolean {
  const host = hostname.trim().toLowerCase().replace(/^\[|\]$/g, '');
  if (!host) return false;
  if (host === 'localhost') return true;
  if (/^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)) return true;
  if (host === '::1' || host === '0:0:0:0:0:0:0:1') return true;
  if (/^::ffff:127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)) return true;
  return false;
}

/**
 * The proxy URL rule the server enforces: http only for loopback, https
 * otherwise, and never credentials in the URL (the helper's argv is visible).
 */
export function validateCodingProxyUrl(value: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) return 'Enter the proxy URL this workspace should use.';
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return 'Enter a full proxy URL such as https://proxy.example:8443.';
  }
  if (url.username || url.password) {
    return 'Remove the username and password from the proxy URL; credentials are not supported.';
  }
  if (!url.hostname) return 'The proxy URL needs a host name.';
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    return 'Use an http or https proxy URL.';
  }
  if (url.protocol === 'http:' && !isLoopbackHost(url.hostname)) {
    return 'Use https for a remote proxy. Plain http is allowed only for localhost or a loopback address.';
  }
  return null;
}

export type CodingDelegationSettingsField =
  | 'model'
  | 'agent'
  | 'networkMode'
  | 'proxyUrl'
  | 'turnTimeoutSeconds'
  | 'maxCallsPerRun';

export type CodingDelegationSettingsDraft = {
  model: string;
  agent: string;
  networkMode: string;
  proxyUrl: string;
  turnTimeoutSeconds: number | string | undefined;
  maxCallsPerRun: number | string | undefined;
};

export type CodingDelegationSettingsErrors = Partial<Record<CodingDelegationSettingsField, string>>;

export type CodingDelegationSettingsValues = {
  model: string;
  agent: string;
  networkMode: CodingNetworkMode;
  proxyUrl: string;
  turnTimeoutSeconds: number;
  maxCallsPerRun: number;
};

const agentNamePattern = /^[A-Za-z0-9_-]+$/;

/** Every invalid field and why; an empty object means the draft is valid. */
export function validateCodingDelegationSettings(
  draft: CodingDelegationSettingsDraft
): CodingDelegationSettingsErrors {
  const errors: CodingDelegationSettingsErrors = {};

  const model = draft.model.trim();
  if (model && !parseCodingModel(model)) {
    errors.model = 'Use <connection id>::<model id>, or choose “Same as chat”.';
  }

  const agent = draft.agent.trim();
  if (!agent) {
    errors.agent = 'Enter an agent name. The default is build.';
  } else if (agent.length > 64 || !agentNamePattern.test(agent)) {
    errors.agent = 'Use letters, digits, dashes or underscores (up to 64 characters).';
  }

  const mode = draft.networkMode;
  if (mode !== 'allow' && mode !== 'proxy' && mode !== 'offline') {
    errors.networkMode = 'Choose Allow, Proxy or Offline.';
  }

  const proxyUrl = draft.proxyUrl.trim();
  if (mode === 'proxy') {
    const proxyError = validateCodingProxyUrl(proxyUrl);
    if (proxyError) errors.proxyUrl = proxyError;
  } else if (proxyUrl) {
    // A saved value is kept when the mode is not Proxy, but it must still be
    // valid because the server may reuse it when the mode changes back.
    const proxyError = validateCodingProxyUrl(proxyUrl);
    if (proxyError) errors.proxyUrl = proxyError;
  }

  const timeout = boundedInteger(
    draft.turnTimeoutSeconds,
    codingDelegationRanges.turnTimeoutSeconds.min,
    codingDelegationRanges.turnTimeoutSeconds.max
  );
  if (timeout === null) {
    errors.turnTimeoutSeconds = 'Use whole seconds from 60 to 3600.';
  }

  const calls = boundedInteger(
    draft.maxCallsPerRun,
    codingDelegationRanges.maxCallsPerRun.min,
    codingDelegationRanges.maxCallsPerRun.max
  );
  if (calls === null) {
    errors.maxCallsPerRun = 'Use a whole number from 1 to 5.';
  }

  return errors;
}

export function codingDelegationSettingsValues(
  draft: CodingDelegationSettingsDraft
): CodingDelegationSettingsValues {
  const model = draft.model.trim();
  const agent = draft.agent.trim();
  return {
    model,
    agent,
    networkMode: draft.networkMode === 'proxy' || draft.networkMode === 'offline'
      ? draft.networkMode
      : 'allow',
    proxyUrl: draft.proxyUrl.trim(),
    turnTimeoutSeconds: boundedInteger(
      draft.turnTimeoutSeconds,
      codingDelegationRanges.turnTimeoutSeconds.min,
      codingDelegationRanges.turnTimeoutSeconds.max
    ) ?? 1_800,
    maxCallsPerRun: boundedInteger(
      draft.maxCallsPerRun,
      codingDelegationRanges.maxCallsPerRun.min,
      codingDelegationRanges.maxCallsPerRun.max
    ) ?? 3
  };
}

/** Only changed fields, so an unrelated save cannot overwrite a concurrent edit. */
export function codingDelegationSettingsPatch(
  draft: CodingDelegationSettingsDraft,
  current: CodingDelegationSettingsValues
): CodingDelegationSettings {
  const values = codingDelegationSettingsValues(draft);
  const patch: CodingDelegationSettings = {};
  if (values.model !== current.model) patch.coding_model = values.model;
  if (values.agent !== current.agent) patch.coding_agent = values.agent;
  if (values.networkMode !== current.networkMode) patch.coding_network_mode = values.networkMode;
  if (values.proxyUrl !== current.proxyUrl) patch.coding_proxy_url = values.proxyUrl;
  if (values.turnTimeoutSeconds !== current.turnTimeoutSeconds) {
    patch.coding_turn_timeout_seconds = values.turnTimeoutSeconds;
  }
  if (values.maxCallsPerRun !== current.maxCallsPerRun) {
    patch.coding_max_calls_per_run = values.maxCallsPerRun;
  }
  return patch;
}

export type CodingModelOption = {
  value: string;
  label: string;
  connectionId: string;
  modelId: string;
};

export type CodingModelGroup = {
  connectionId: string;
  connectionName: string;
  options: CodingModelOption[];
};

/**
 * Connection-scoped model choices for the coding picker. The "Same as chat"
 * entry is rendered by the picker itself; a saved value that discovery no
 * longer lists stays selectable so editing another field cannot drop it.
 */
export function codingModelGroups(
  connections: Array<Pick<Connection, 'id' | 'name'>>,
  modelsByConnection: Record<string, Array<Pick<Model, 'id'>>>,
  current: string
): CodingModelGroup[] {
  const groups: CodingModelGroup[] = [];
  const seen = new Set<string>();

  for (const connection of connections) {
    const options: CodingModelOption[] = [];
    for (const model of modelsByConnection[connection.id] ?? []) {
      const modelId = model.id.trim();
      if (!modelId) continue;
      const value = codingModelValue(connection.id, modelId);
      if (seen.has(value)) continue;
      seen.add(value);
      options.push({
        value,
        label: modelId,
        connectionId: connection.id,
        modelId
      });
    }
    if (options.length) {
      groups.push({ connectionId: connection.id, connectionName: connection.name, options });
    }
  }

  const saved = parseCodingModel(current);
  if (saved) {
    const value = codingModelValue(saved.connectionId, saved.modelId);
    if (!seen.has(value)) {
      const connection = connections.find(item => item.id === saved.connectionId);
      groups.push({
        connectionId: saved.connectionId,
        connectionName: connection ? `${connection.name} (saved)` : 'Saved model',
        options: [{
          value,
          label: saved.modelId,
          connectionId: saved.connectionId,
          modelId: saved.modelId
        }]
      });
    }
  }

  return groups;
}

function redactActivityLabel(label: string): string {
  return label
    .replace(/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*/gi, '[redacted]')
    .replace(/\b(Bearer)\s+[A-Za-z0-9._~+/=-]{8,}/gi, '$1 [redacted]')
    .replace(
      /\b(api[_-]?key|access[_-]?token|auth[_-]?token|secret|password|authorization)\b\s*[:=]\s*\S+/gi,
      '$1 [redacted]'
    );
}

/**
 * A coding activity row is one short, plain-text label. Newlines and control
 * characters are flattened so raw output cannot become a multi-line dump, and
 * obvious credential assignments are redacted as a second line of defence.
 */
export function codingActivityLabel(value: string): string {
  const clean = redactActivityLabel(value)
    .replace(/[\u0000-\u001f\u007f]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  if (!clean) return 'Working';
  const characters = Array.from(clean);
  if (characters.length <= codingActivityLabelLimit) return characters.join('');
  return `${characters.slice(0, codingActivityLabelLimit - 1).join('')}…`;
}

export type WorkEventPresentation = {
  /** The rows that may be rendered, in their original order. */
  events: WorkEvent[];
  /** Coding rows omitted by the per-call render cap. */
  omitted: number;
  hasCoding: boolean;
};

/**
 * Present activity for the existing work panel. Coding rows are trimmed and
 * capped at 120 contiguous rows (one call); other phases pass through
 * unchanged. The server already enforces the same bound.
 */
export function presentWorkEvents(events: WorkEvent[]): WorkEventPresentation {
  const presented: WorkEvent[] = [];
  let callRows = 0;
  let omitted = 0;
  let hasCoding = false;

  for (const event of events) {
    if (event.phase === 'coding') {
      hasCoding = true;
      if (callRows < codingActivityRowLimit) {
        presented.push({ ...event, label: codingActivityLabel(event.label) });
        callRows += 1;
      } else {
        omitted += 1;
      }
      continue;
    }
    callRows = 0;
    presented.push(event);
  }

  return { events: presented, omitted, hasCoding };
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

function boundedText(value: unknown, limit: number): string {
  if (typeof value !== 'string') return '';
  const characters = Array.from(value.trim());
  return characters.length > limit ? characters.slice(0, limit).join('') : characters.join('');
}

function readStringList(
  value: unknown,
  limit: number,
  charLimit: number
): { values: string[]; total: number } {
  if (!Array.isArray(value)) return { values: [], total: 0 };
  const values: string[] = [];
  const seen = new Set<string>();
  for (const candidate of value) {
    const text = boundedText(candidate, charLimit);
    if (!text || seen.has(text)) continue;
    seen.add(text);
    if (values.length < limit) values.push(text);
  }
  return { values, total: Math.max(value.length, values.length) };
}

function readCount(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? Math.floor(value)
    : null;
}

/**
 * Parse one untrusted `coding_result` part. Returns null when the part cannot
 * name a workspace, because the card's only action would be unusable.
 */
export function parseCodingResultPart(value: unknown): CodingResultPart | null {
  const record = asRecord(value);
  if (!record || record.type !== 'coding_result') return null;
  const workspaceId = boundedText(record.workspace_id, 200);
  if (!workspaceId) return null;

  const summary = boundedText(record.summary, codingResultSummaryLimit);
  const changed = readStringList(
    record.changed_files,
    codingResultChangedFileLimit,
    codingResultChangedFileChars
  );
  const declaredFiles = readCount(record.changed_files_total);
  const changedTruncated = record.changed_truncated === true
    || changed.total > changed.values.length
    || (declaredFiles !== null && declaredFiles > changed.values.length);
  // A full array beyond the display cap proves its own total; a pre-truncated
  // array without a declared total does not, so the card says "more omitted".
  const changedTotal = declaredFiles
    ?? (changed.total > changed.values.length ? changed.total : null);
  const artifacts = readStringList(
    record.artifacts,
    codingResultArtifactLimit,
    codingResultArtifactChars
  );
  const warnings = readStringList(
    record.warnings,
    codingResultWarningLimit,
    codingResultWarningChars
  );
  // Accept the server outcome's `elapsed_ms` as well as the card's seconds.
  const elapsed = typeof record.elapsed_seconds === 'number'
    && Number.isFinite(record.elapsed_seconds)
    && record.elapsed_seconds >= 0
    ? Math.floor(record.elapsed_seconds)
    : (() => {
        const elapsedMs = readCount(record.elapsed_ms);
        return elapsedMs === null ? null : Math.floor(elapsedMs / 1_000);
      })();

  return {
    type: 'coding_result',
    workspace_id: workspaceId,
    workspace_title: boundedText(record.workspace_title, 200),
    summary,
    summary_truncated: typeof record.summary === 'string' && Array.from(record.summary.trim()).length > codingResultSummaryLimit,
    changed_files: changed.values,
    changed_files_total: changedTotal,
    changed_files_truncated: changedTruncated,
    artifacts: artifacts.values,
    artifacts_truncated: artifacts.total > artifacts.values.length,
    elapsed_seconds: elapsed,
    warnings: warnings.values,
    warnings_truncated: warnings.total > warnings.values.length
  };
}

/** The first `coding_result` part in a persisted message, bounded. */
export function codingResultFromContent(contentJson: string): CodingResultPart | null {
  try {
    const parts = JSON.parse(contentJson) as unknown;
    if (!Array.isArray(parts)) return null;
    for (const part of parts) {
      const record = asRecord(part);
      if (record?.type !== 'coding_result') continue;
      return parseCodingResultPart(record);
    }
    return null;
  } catch {
    return null;
  }
}
