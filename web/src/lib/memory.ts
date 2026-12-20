import type {
  MemoryEvidenceRole,
  MemoryItem,
  MemoryJobCounts,
  MemoryJobState,
  MemoryMaintenanceCounts,
  MemorySupersededReason,
  MemoryKind,
  MemoryMode,
  MemoryOrigin,
  MemorySensitivity,
  MemoryScope,
  MemorySourceRef,
  MemoryStatus
} from './api';

export const memoryTitleLimitBytes = 200;
export const memoryContentLimitBytes = 4096;
export const memorySourceLabelLimitBytes = 300;
export const memorySourceExcerptLimitBytes = 512;
export const memoryRetrievalKeysLimitBytes = 1024;
export const memoryListLimit = 100;

export const memoryScopeLabels: Record<MemoryScope, string> = {
  global: 'Global',
  project: 'Project'
};

export const memoryKindLabels: Record<MemoryKind, string> = {
  profile: 'Profile',
  preference: 'Preference',
  fact: 'Fact',
  relationship: 'Relationship',
  goal: 'Goal',
  decision: 'Decision',
  constraint: 'Constraint',
  other: 'Other'
};

export const memoryOriginLabels: Record<MemoryOrigin, string> = {
  manual: 'Added manually',
  explicit: 'Remembered from chat',
  import: 'Imported',
  inferred: 'Automatic'
};

export const memoryEvidenceRoleLabels: Record<MemoryEvidenceRole, string> = {
  owner: 'Owner-stated',
  assistant: 'Assistant-inferred',
  mixed: 'Owner and assistant',
  unknown: 'Unverified'
};

/**
 * The badge shown next to `Owner-edited`. Only `assistant` and `unknown` get one:
 * an owner-stated item needs no extra label, and `mixed` already contains owner
 * evidence.
 */
export function memoryEvidenceBadge(
  item: Pick<MemoryItem, 'evidence_role'>
): { label: string; tone: 'accent' | 'warning' } | null {
  if (item.evidence_role === 'assistant') {
    return { label: memoryEvidenceRoleLabels.assistant, tone: 'accent' };
  }
  if (item.evidence_role === 'unknown') {
    return { label: memoryEvidenceRoleLabels.unknown, tone: 'warning' };
  }
  return null;
}

/**
 * True when the stored excerpt is verifiable evidence rather than the generic
 * transcript tail written before schema 16. Pre-0016 items are `unknown` and
 * must never be presented as exact evidence.
 */
export function hasVerbatimEvidence(
  item: Pick<MemoryItem, 'evidence_role' | 'source_excerpt'>
): boolean {
  return item.evidence_role !== 'unknown' && Boolean(item.source_excerpt);
}

export const verbatimEvidenceNote =
  'Exact stored evidence: this quote is the verbatim sentence the memory was extracted from.';

export const unverifiedEvidenceNote =
  'Stored excerpt from an older capture. It was not verified against the quoted sentence, so treat it as unverified.';

export const memoryModeLabels: Record<MemoryMode, string> = {
  project_only: 'Project only',
  inherit_global: 'Inherit global',
  off: 'Off'
};

export const memoryModeOptions = Object.entries(memoryModeLabels) as Array<[MemoryMode, string]>;

export const memoryModeExplanations: Record<MemoryMode, string> = {
  project_only:
    'Project chats read and write this project’s memory and project summary only. Global memory is never read or written here.',
  inherit_global:
    'Project chats read this project’s memory and project summary first, then eligible global memory. Global memory is never written from a project chat.',
  off: 'Project chats read and write no memory. Existing project memory and summaries are kept but ignored by chats in this project.'
};

export const memoryModeChangeNote =
  'Mode changes affect future runs only. Existing memories are never deleted or re-scoped.';

export const memoryJobStateLabels: Record<MemoryJobState, string> = {
  queued: 'Queued',
  running: 'Running',
  failed: 'Failed',
  done: 'Done',
  cancelled: 'Cancelled'
};

export const memoryJobStateOrder: MemoryJobState[] = ['queued', 'running', 'failed', 'done', 'cancelled'];

export const automaticCaptureDescription =
  'When on, EggUI may extract durable facts and decisions from eligible user and assistant messages after a response completes and the chat goes idle. Extraction runs in the background and never delays, alters, or fails a chat response.';

export const sensitiveAutoCaptureWarning =
  'Opt-in only. Sensitive-topic capture may store health, financial, relationship, or belief details in plain text in the local data directory. Automatic capture can still miss or misread context, so review learned items before relying on them. Credentials, passwords, API keys, and private keys are still refused.';

export const summarySourceNote =
  'Conversation and project summaries are derived from eligible messages and memories. They may be stale, incomplete, or rebuilt, and they do not replace conversation history.';

export type MemoryJobSummary = {
  counts: Record<MemoryJobState, number>;
  total: number;
  headline: string;
  failureNote: string | null;
};

export function summarizeMemoryJobs(jobs: MemoryJobCounts | null | undefined): MemoryJobSummary {
  const counts = {
    queued: jobs?.queued ?? 0,
    running: jobs?.running ?? 0,
    failed: jobs?.failed ?? 0,
    done: jobs?.done ?? 0,
    cancelled: jobs?.cancelled ?? 0
  };
  const total = memoryJobStateOrder.reduce((sum, state) => sum + counts[state], 0);
  const headline = counts.running > 0
    ? 'Automatic capture is running.'
    : counts.queued > 0
      ? 'Automatic capture is queued.'
      : counts.failed > 0
        ? 'Some automatic captures failed.'
        : counts.done > 0
          ? 'Automatic capture is up to date.'
          : counts.cancelled > 0
            ? 'Only cancelled automatic captures are recorded.'
            : 'No automatic captures yet.';
  return {
    counts,
    total,
    headline,
    failureNote: counts.failed > 0
      ? 'Failed automatic captures are diagnostics only. They are not chat failures and do not affect responses; EggUI retries with a bounded backoff.'
      : null
  };
}

export function isSummarySource(item: MemorySourceRef): boolean {
  return item.kind === 'summary';
}

export function memorySourceKindLabel(item: MemorySourceRef): string {
  return item.kind === 'summary' ? 'Summary' : memoryKindLabels[item.kind];
}

export function memorySourceScopeLabel(item: MemorySourceRef): string {
  if (item.kind === 'summary') return item.scope === 'conversation' ? 'Conversation summary' : 'Project summary';
  return item.scope === 'project' ? 'Project memory' : 'Global memory';
}

export function hasSummarySources(items: MemorySourceRef[]): boolean {
  return items.some(isSummarySource);
}

export function hasInheritedGlobalSources(items: MemorySourceRef[]): boolean {
  return items.some(item => item.kind !== 'summary' && item.scope === 'global');
}

export type ProjectMemoryCount = {
  active: number;
  superseded: number;
  total: number;
};

export function countProjectMemories(items: MemoryItem[], folderId: string): ProjectMemoryCount {
  const scoped = items.filter(item => item.scope === 'project' && item.folder_id === folderId);
  const active = scoped.filter(item => item.status === 'active').length;
  return { active, superseded: scoped.length - active, total: scoped.length };
}

export const memoryStatusLabels: Record<MemoryStatus, string> = {
  active: 'Active',
  superseded: 'Superseded',
  quarantined: 'Quarantined'
};

export type ArchivedMemory = Pick<MemoryItem, 'status'> & {
  superseded_reason?: MemorySupersededReason | null;
};

/**
 * Superseded rows keep a specific label when the archive reason is recorded.
 * Historical rows predate the reason column and must say so rather than
 * guessing why they were replaced.
 */
export function memorySupersededLabel(item: ArchivedMemory): string {
  if (item.status !== 'superseded') return memoryStatusLabels[item.status];
  if (item.superseded_reason === 'duplicate') return 'Archived as duplicate';
  if (item.superseded_reason === 'contradicted') return 'Replaced by a newer memory';
  return 'Replaced (reason not recorded)';
}

export function memoryMaintenanceStateLabel(
  counts: MemoryMaintenanceCounts | null | undefined
): string {
  if (!counts) return 'No maintenance runs yet.';
  if (counts.running > 0) return 'Consolidating…';
  if (counts.queued > 0) return counts.done > 0 ? 'Queued after an earlier run.' : 'Queued.';
  if (counts.failed > 0 && counts.done === 0) return 'The last run failed.';
  if (counts.done > 0) return 'Idle.';
  return 'No maintenance runs yet.';
}

export const memorySensitivityLabels: Record<MemorySensitivity, string> = {
  normal: 'Normal',
  sensitive: 'Sensitive'
};

export const memoryKindOptions = Object.entries(memoryKindLabels) as Array<[MemoryKind, string]>;

export const sensitiveMemoryWarning =
  'Sensitive memories are stored in plain text in the local EggUI data directory and may be included in exports. Mark sensitive only when you intend to keep this item.';

export const credentialRefusalMessage =
  'This looks like a credential or secret. EggUI memory is not a password manager: remove API keys, passwords, tokens, and private keys before saving.';

export type MemoryDraftErrors = {
  folderId?: string;
  title?: string;
  content?: string;
  retrievalKeys?: string;
  confidence?: string;
  importance?: string;
  sensitivity?: string;
  credential?: string;
};

export type MemoryDraft = {
  id: string;
  scope: MemoryScope;
  folderId: string;
  scopeLocked: boolean;
  kind: MemoryKind;
  title: string;
  content: string;
  retrievalKeys: string;
  confidence: number;
  importance: number;
  sensitivity: MemorySensitivity;
  pinned: boolean;
  entities: string;
  sensitiveConfirmed: boolean;
  origin: MemoryOrigin;
  userEdited: boolean;
  sourceConversationId: string | null;
  sourceMessageId: string | null;
  sourceRunId: string | null;
  sourceLabel: string | null;
  sourceExcerpt: string | null;
};

export function emptyMemoryDraft(scope: MemoryScope = 'global', folderId = ''): MemoryDraft {
  return {
    id: '',
    scope,
    folderId: scope === 'project' ? folderId : '',
    scopeLocked: false,
    kind: 'fact',
    title: '',
    content: '',
    retrievalKeys: '',
    confidence: 0.8,
    importance: 3,
    sensitivity: 'normal',
    pinned: false,
    entities: '',
    sensitiveConfirmed: false,
    origin: 'manual',
    userEdited: false,
    sourceConversationId: null,
    sourceMessageId: null,
    sourceRunId: null,
    sourceLabel: null,
    sourceExcerpt: null
  };
}

export function parseMemorySources(contentJson: string): MemorySourceRef[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(contentJson);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const sources: MemorySourceRef[] = [];
  const seen = new Set<string>();
  for (const part of parsed) {
    if (!isRecord(part) || part.type !== 'memory_sources' || !Array.isArray(part.items)) continue;
    for (const item of part.items) {
      if (!isRecord(item)) continue;
      const id = readString(item.id);
      const title = readString(item.title);
      const kind = readString(item.kind);
      const scope = readString(item.scope);
      if (!id || !title || !kind || !scope || !isMemorySourceKind(kind) || !isMemorySourceScope(scope)) continue;
      if (kind === 'summary') {
        if (scope !== 'conversation' && scope !== 'project') continue;
        if (seen.has(id)) continue;
        seen.add(id);
        sources.push({ id, title, kind, scope });
        continue;
      }
      if (scope !== 'global' && scope !== 'project') continue;
      if (seen.has(id)) continue;
      seen.add(id);
      sources.push({ id, title, kind, scope });
    }
  }
  return sources;
}

export function truncateUtf8(value: string, maxBytes: number): string {
  const encoder = new TextEncoder();
  if (encoder.encode(value).length <= maxBytes) return value;
  let used = 0;
  let result = '';
  for (const character of value) {
    const size = encoder.encode(character).length;
    if (used + size > maxBytes) break;
    used += size;
    result += character;
  }
  return result;
}

export function titleFromMessage(content: string): string {
  const firstLine = content.trim().split(/\r?\n/, 1)[0]?.trim() ?? '';
  const title = firstLine.replace(/^#{1,6}\s+/, '').trim();
  return truncateUtf8(title || 'Remembered note', memoryTitleLimitBytes).replace(/\s+$/, '');
}

export function memoryScopeForConversation(conversation: { folder_id?: string | null } | null | undefined): {
  scope: MemoryScope;
  folderId: string;
} {
  const folderId = conversation?.folder_id ?? '';
  return folderId ? { scope: 'project', folderId } : { scope: 'global', folderId: '' };
}

export function credentialLikeContent(value: string): boolean {
  return credentialPatterns.some(pattern => pattern.test(value));
}

export function memoryDraftErrors(draft: MemoryDraft): MemoryDraftErrors {
  const errors: MemoryDraftErrors = {};
  const title = draft.title.trim();
  const content = draft.content.trim();
  if (draft.scope === 'project' && !draft.folderId) {
    errors.folderId = 'Choose a project for project memory.';
  }
  if (!title) {
    errors.title = 'Add a title.';
  } else if (byteLength(title) > memoryTitleLimitBytes) {
    errors.title = `Keep the title to ${memoryTitleLimitBytes.toLocaleString()} bytes or fewer.`;
  }
  if (!content) {
    errors.content = 'Add memory content.';
  } else if (byteLength(content) > memoryContentLimitBytes) {
    errors.content = `Keep memory content to ${memoryContentLimitBytes.toLocaleString()} bytes or fewer.`;
  }
  if (byteLength(draft.retrievalKeys) > memoryRetrievalKeysLimitBytes) {
    errors.retrievalKeys = `Keep retrieval keys to ${memoryRetrievalKeysLimitBytes.toLocaleString()} bytes or fewer.`;
  }
  if (!Number.isFinite(draft.confidence) || draft.confidence < 0 || draft.confidence > 1) {
    errors.confidence = 'Confidence must be a number between 0 and 1.';
  }
  if (!Number.isInteger(draft.importance) || draft.importance < 1 || draft.importance > 5) {
    errors.importance = 'Importance must be a whole number from 1 to 5.';
  }
  if (draft.sensitivity === 'sensitive' && !draft.sensitiveConfirmed) {
    errors.sensitivity = 'Confirm that you intend to store this item as sensitive before saving.';
  }
  if (credentialLikeContent(`${title}\n${content}\n${draft.retrievalKeys}`)) {
    errors.credential = credentialRefusalMessage;
  }
  return errors;
}

export function memoryDraftErrorMessages(draft: MemoryDraft): string[] {
  return Object.values(memoryDraftErrors(draft)).filter((message): message is string => Boolean(message));
}

function byteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

const credentialPatterns: RegExp[] = [
  /\bsk-[A-Za-z0-9_-]{16,}\b/,
  /\bAKIA[0-9A-Z]{16}\b/,
  /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b/,
  /\bgithub_pat_[A-Za-z0-9_]{20,}\b/,
  /\bxox[baprs]-[A-Za-z0-9-]{10,}\b/,
  /\beyJ[A-Za-z0-9._=-]{16,}/,
  /\b(?:api[ _-]?key|apikey|access[ _-]?token|refresh[ _-]?token|client[ _-]?secret|password|passwd|passphrase|secret)\s*[:=]\s*\S{8,}/i,
  /\bBearer\s+[A-Za-z0-9._~+/-]{20,}=*/i,
  /-----BEGIN [A-Z ]*PRIVATE KEY-----/
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function readString(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value : null;
}

function isMemoryKind(value: string): value is MemoryKind {
  return Object.prototype.hasOwnProperty.call(memoryKindLabels, value);
}

function isMemorySourceKind(value: string): value is MemorySourceRef['kind'] {
  return value === 'summary' || isMemoryKind(value);
}

function isMemorySourceScope(value: string): value is MemorySourceRef['scope'] {
  return value === 'global' || value === 'project' || value === 'conversation';
}
