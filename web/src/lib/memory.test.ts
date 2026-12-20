import { describe, expect, it } from 'vitest';
import type { MemoryItem, MemorySourceRef } from './api';
import {
  countProjectMemories,
  credentialLikeContent,
  credentialRefusalMessage,
  emptyMemoryDraft,
  hasInheritedGlobalSources,
  hasSummarySources,
  hasVerbatimEvidence,
  isSummarySource,
  memoryEvidenceBadge,
  memoryEvidenceRoleLabels,
  memoryDraftErrorMessages,
  memoryDraftErrors,
  memoryModeChangeNote,
  memoryModeExplanations,
  memoryModeLabels,
  memoryOriginLabels,
  memoryScopeForConversation,
  memorySourceKindLabel,
  memorySourceScopeLabel,
  memorySupersededLabel,
  parseMemorySources,
  summarizeMemoryJobs,
  titleFromMessage,
  truncateUtf8
} from './memory';

function contentJson(parts: unknown[]): string {
  return JSON.stringify(parts);
}

function memoryItem(overrides: Partial<MemoryItem> = {}): MemoryItem {
  return {
    id: 'memory-1',
    scope: 'project',
    folder_id: 'folder-1',
    kind: 'fact',
    title: 'Fact',
    content: 'Content',
    retrieval_keys: '',
    confidence: 0.8,
    importance: 3,
    sensitivity: 'normal',
    pinned: false,
    origin: 'manual',
    status: 'active',
    cold: false,
    cold_at_ms: null,
    valid_from_ms: 1,
    valid_to_ms: null,
    superseded_by: null,
    source_conversation_id: null,
    source_message_id: null,
    source_run_id: null,
    source_label: null,
    source_excerpt: null,
    evidence_role: 'owner',
    entities: [],
    created_at_ms: 1,
    updated_at_ms: 1,
    last_used_at_ms: null,
    use_count: 0,
    user_edited: false,
    ...overrides
  };
}

describe('sqlite-backed memory labels', () => {
  it('archived_duplicate_label_renders', () => {
    expect(memorySupersededLabel({ status: 'superseded', superseded_reason: 'duplicate' })).toBe(
      'Archived as duplicate'
    );
    expect(memorySupersededLabel({ status: 'superseded', superseded_reason: 'contradicted' })).toBe(
      'Replaced by a newer memory'
    );
    expect(memorySupersededLabel({ status: 'superseded', superseded_reason: null })).toBe(
      'Replaced (reason not recorded)'
    );
    expect(memorySupersededLabel({ status: 'active' })).toBe('Active');
    expect(memorySupersededLabel({ status: 'quarantined' })).toBe('Quarantined');
  });
});

describe('message memory sources', () => {
  it('parses display-only memory source parts', () => {
    const sources = parseMemorySources(contentJson([
      { type: 'text', text: 'Hello' },
      {
        type: 'memory_sources',
        items: [
          { id: 'm1', title: 'Likes Rust', kind: 'preference', scope: 'global' },
          { id: 'm2', title: 'Project uses SQLite', kind: 'fact', scope: 'project' }
        ]
      }
    ]));
    expect(sources).toEqual([
      { id: 'm1', title: 'Likes Rust', kind: 'preference', scope: 'global' },
      { id: 'm2', title: 'Project uses SQLite', kind: 'fact', scope: 'project' }
    ]);
  });

  it('ignores malformed content, parts, and items', () => {
    expect(parseMemorySources('not json')).toEqual([]);
    expect(parseMemorySources('{"type":"memory_sources"}')).toEqual([]);
    expect(parseMemorySources(contentJson([
      { type: 'memory_sources', items: 'nope' },
      { type: 'memory_sources', items: [null, { id: 'm1' }, { id: 'm2', title: 'Bad kind', kind: 'secret', scope: 'global' }] },
      { type: 'text', text: 'plain' }
    ]))).toEqual([]);
  });

  it('deduplicates repeated source ids across multiple parts', () => {
    const sources = parseMemorySources(contentJson([
      { type: 'memory_sources', items: [{ id: 'm1', title: 'One', kind: 'fact', scope: 'global' }] },
      { type: 'memory_sources', items: [{ id: 'm1', title: 'One again', kind: 'fact', scope: 'global' }] }
    ]));
    expect(sources).toEqual([{ id: 'm1', title: 'One', kind: 'fact', scope: 'global' }]);
  });

  it('parses conversation and project summary sources distinctly', () => {
    const sources = parseMemorySources(contentJson([
      {
        type: 'memory_sources',
        items: [
          { id: 'summary:conversation:c1', title: 'Conversation summary', kind: 'summary', scope: 'conversation' },
          { id: 'summary:project:Alpha', title: 'Project summary: Alpha', kind: 'summary', scope: 'project' },
          { id: 'm1', title: 'Likes Rust', kind: 'preference', scope: 'global' }
        ]
      }
    ]));
    expect(sources).toHaveLength(3);
    expect(sources[0]).toEqual({ id: 'summary:conversation:c1', title: 'Conversation summary', kind: 'summary', scope: 'conversation' });
    expect(isSummarySource(sources[0]!)).toBe(true);
    expect(isSummarySource(sources[2]!)).toBe(false);
    expect(memorySourceKindLabel(sources[0]!)).toBe('Summary');
    expect(memorySourceKindLabel(sources[2]!)).toBe('Preference');
    expect(memorySourceScopeLabel(sources[0]!)).toBe('Conversation summary');
    expect(memorySourceScopeLabel(sources[1]!)).toBe('Project summary');
    expect(memorySourceScopeLabel(sources[2]!)).toBe('Global memory');
    expect(hasSummarySources(sources)).toBe(true);
  });

  it('rejects summary items with a non-summary scope and memory items with conversation scope', () => {
    const sources = parseMemorySources(contentJson([
      {
        type: 'memory_sources',
        items: [
          { id: 'bad-summary', title: 'Global summary', kind: 'summary', scope: 'global' },
          { id: 'bad-memory', title: 'Chat memory', kind: 'fact', scope: 'conversation' }
        ]
      }
    ]));
    expect(sources).toEqual([]);
  });
});

describe('memory source inheritance', () => {
  const projectMemory: MemorySourceRef = { id: 'm1', title: 'Project fact', kind: 'fact', scope: 'project' };
  const globalMemory: MemorySourceRef = { id: 'm2', title: 'Global preference', kind: 'preference', scope: 'global' };
  const projectSummary: MemorySourceRef = { id: 'summary:project:Alpha', title: 'Project summary', kind: 'summary', scope: 'project' };

  it('detects inherited global memory sources', () => {
    expect(hasInheritedGlobalSources([projectMemory, globalMemory])).toBe(true);
    expect(hasInheritedGlobalSources([projectMemory, projectSummary])).toBe(false);
  });

  it('does not treat summary scopes as inherited global memory', () => {
    expect(hasInheritedGlobalSources([
      { id: 'summary:conversation:c1', title: 'Conversation summary', kind: 'summary', scope: 'conversation' }
    ])).toBe(false);
  });

  it('labels the automatic origin without implying verification', () => {
    expect(memoryOriginLabels.inferred).toBe('Automatic');
    expect(memoryOriginLabels.manual).toBe('Added manually');
  });
});

describe('project memory mode copy', () => {
  it('labels every server mode with an explanation', () => {
    expect(memoryModeLabels).toEqual({
      project_only: 'Project only',
      inherit_global: 'Inherit global',
      off: 'Off'
    });
    for (const explanation of Object.values(memoryModeExplanations)) {
      expect(explanation.length).toBeGreaterThan(20);
    }
    expect(memoryModeExplanations.inherit_global).toContain('global memory');
    expect(memoryModeExplanations.project_only).toContain('Global memory is never read or written');
    expect(memoryModeExplanations.off).toContain('no memory');
  });

  it('states that mode changes affect future runs only and keep memory', () => {
    expect(memoryModeChangeNote).toContain('future runs');
    expect(memoryModeChangeNote).toContain('never deleted');
  });
});

describe('memory job status aggregation', () => {
  it('normalizes missing job states to zero', () => {
    const summary = summarizeMemoryJobs(undefined);
    expect(summary.counts).toEqual({ queued: 0, running: 0, failed: 0, done: 0, cancelled: 0 });
    expect(summary.total).toBe(0);
    expect(summary.headline).toBe('No automatic captures yet.');
    expect(summary.failureNote).toBeNull();
  });

  it('prioritizes running work over queued and completed work', () => {
    const summary = summarizeMemoryJobs({ queued: 2, running: 1, failed: 0, done: 4, cancelled: 0 });
    expect(summary.total).toBe(7);
    expect(summary.headline).toBe('Automatic capture is running.');
  });

  it('reports failed captures as diagnostics rather than chat failures', () => {
    const summary = summarizeMemoryJobs({ failed: 3, done: 1 });
    expect(summary.counts.failed).toBe(3);
    expect(summary.counts.cancelled).toBe(0);
    expect(summary.headline).toBe('Some automatic captures failed.');
    expect(summary.failureNote).toContain('not chat failures');
    expect(summary.failureNote).toContain('bounded backoff');
  });

  it('reports completed work when nothing is pending', () => {
    const summary = summarizeMemoryJobs({ done: 5, cancelled: 1 });
    expect(summary.headline).toBe('Automatic capture is up to date.');
    expect(summary.total).toBe(6);
  });
});

describe('project memory counts', () => {
  it('filters by project and status', () => {
    const items = [
      memoryItem({ id: 'a', folder_id: 'folder-1', status: 'active' }),
      memoryItem({ id: 'b', folder_id: 'folder-1', status: 'superseded' }),
      memoryItem({ id: 'c', folder_id: 'folder-2', status: 'active' }),
      memoryItem({ id: 'd', folder_id: null, scope: 'global', status: 'active' })
    ];
    expect(countProjectMemories(items, 'folder-1')).toEqual({ active: 1, superseded: 1, total: 2 });
    expect(countProjectMemories(items, 'folder-2')).toEqual({ active: 1, superseded: 0, total: 1 });
    expect(countProjectMemories(items, 'folder-3')).toEqual({ active: 0, superseded: 0, total: 0 });
  });
});

describe('memory scope defaulting', () => {
  it('defaults to project memory for a project chat', () => {
    expect(memoryScopeForConversation({ folder_id: 'folder-1' })).toEqual({ scope: 'project', folderId: 'folder-1' });
  });

  it('defaults to global memory outside a project', () => {
    expect(memoryScopeForConversation({ folder_id: null })).toEqual({ scope: 'global', folderId: '' });
    expect(memoryScopeForConversation(null)).toEqual({ scope: 'global', folderId: '' });
  });
});

describe('memory draft helpers', () => {
  it('builds a title from the first line within 200 bytes', () => {
    expect(titleFromMessage('# Weekly review\nDetails here')).toBe('Weekly review');
    expect(titleFromMessage('   ')).toBe('Remembered note');
    const title = titleFromMessage('😀'.repeat(150));
    expect(new TextEncoder().encode(title).length).toBeLessThanOrEqual(200);
    expect(title.endsWith('\uFFFD')).toBe(false);
  });

  it('truncates without splitting a multi-byte character', () => {
    const truncated = truncateUtf8('😀😀😀', 5);
    expect(truncated).toBe('😀');
  });

  it('requires a project folder for project memory', () => {
    const draft = { ...emptyMemoryDraft(), title: 'Note', content: 'Body' };
    expect(memoryDraftErrors(draft).folderId).toBeUndefined();
    draft.scope = 'project';
    expect(memoryDraftErrors(draft).folderId).toBe('Choose a project for project memory.');
  });

  it('requires explicit confirmation for sensitive memory', () => {
    const draft = { ...emptyMemoryDraft(), title: 'Private note', content: 'Sensitive detail', sensitivity: 'sensitive' as const };
    expect(memoryDraftErrors(draft).sensitivity).toBeDefined();
    draft.sensitiveConfirmed = true;
    expect(memoryDraftErrors(draft).sensitivity).toBeUndefined();
  });

  it('refuses credential-like content with clear copy', () => {
    expect(credentialLikeContent('my favourite api documentation')).toBe(false);
    expect(credentialLikeContent('api_key = sk-abcdefghijklmnopqrstuvwxyz')).toBe(true);
    const draft = { ...emptyMemoryDraft(), title: 'Key', content: 'token: ghp_abcdefghijklmnopqrstuvwxyz1234' };
    expect(memoryDraftErrors(draft).credential).toBe(credentialRefusalMessage);
    expect(memoryDraftErrorMessages(draft)).toContain(credentialRefusalMessage);
  });

  it('validates title and content byte limits', () => {
    const draft = { ...emptyMemoryDraft(), title: '😀'.repeat(60), content: 'Body' };
    expect(memoryDraftErrors(draft).title).toContain('200 bytes');
    draft.title = 'Short';
    draft.content = 'a'.repeat(4097);
    expect(memoryDraftErrors(draft).content).toContain('4,096 bytes');
  });

  it('accepts a complete manual draft', () => {
    const draft = { ...emptyMemoryDraft(), title: 'Time zone', content: 'The owner works in UTC.' };
    expect(memoryDraftErrorMessages(draft)).toEqual([]);
  });
});

describe('memory evidence role', () => {
  it('labels every role and badges only assistant and unknown items', () => {
    expect(memoryEvidenceRoleLabels.owner).toBe('Owner-stated');
    expect(memoryEvidenceRoleLabels.assistant).toBe('Assistant-inferred');
    expect(memoryEvidenceRoleLabels.unknown).toBe('Unverified');
    expect(memoryEvidenceBadge(memoryItem({ evidence_role: 'owner' }))).toBeNull();
    expect(memoryEvidenceBadge(memoryItem({ evidence_role: 'mixed' }))).toBeNull();
    expect(memoryEvidenceBadge(memoryItem({ evidence_role: 'assistant' }))).toEqual({
      label: 'Assistant-inferred',
      tone: 'accent'
    });
    expect(memoryEvidenceBadge(memoryItem({ evidence_role: 'unknown' }))).toEqual({
      label: 'Unverified',
      tone: 'warning'
    });
  });

  it('never presents a pre-0016 excerpt as verified evidence', () => {
    expect(
      hasVerbatimEvidence(
        memoryItem({ evidence_role: 'unknown', source_excerpt: 'tail of the transcript' })
      )
    ).toBe(false);
    expect(
      hasVerbatimEvidence(
        memoryItem({ evidence_role: 'owner', source_excerpt: 'The owner deploys on Tuesdays.' })
      )
    ).toBe(true);
    expect(
      hasVerbatimEvidence(memoryItem({ evidence_role: 'assistant', source_excerpt: 'quoted' }))
    ).toBe(true);
    expect(hasVerbatimEvidence(memoryItem({ evidence_role: 'owner', source_excerpt: null }))).toBe(
      false
    );
  });
});
