import { describe, expect, it } from 'vitest';
import { citedSources, faviconUrl, remoteImageUrl, sourceDomain, sourceLabel } from './sources';
import type { WebEvidence } from './api';

function evidence(id: string, url: string): WebEvidence {
  return {
    id,
    conversation_id: 'conversation',
    title: `Title ${id}`,
    url,
    snippet: '',
    trust: 'external_untrusted',
    content_snapshot: null,
    snapshot_sha256: null,
    created_at_ms: 1,
    fetched_at_ms: null
  };
}

describe('source citations', () => {
  it('numbers cited sources by first use and ignores unknown ids', () => {
    const sources = citedSources(
      'Two [source:src_b] then one [source:src_a] then two again [source:src_b] and unknown [source:missing]',
      [evidence('src_a', 'https://www.example.com/a'), evidence('src_b', 'https://docs.rs/tokio')]
    );
    expect(sources.map(source => [source.evidence.id, source.domain]))
      .toEqual([['src_b', 'docs.rs'], ['src_a', 'example.com']]);
  });

  it('falls back to a neutral domain for invalid URLs', () => {
    expect(sourceDomain('not a url')).toBe('source');
    expect(sourceLabel('not a url', '')).toBe('source');
    expect(sourceLabel('https://example.com/a', 'A title')).toBe('A title');
  });

  it('builds same-origin encoded asset URLs', () => {
    expect(faviconUrl('https://example.com/a?b=c')).toBe('/api/v1/favicons?url=https%3A%2F%2Fexample.com%2Fa%3Fb%3Dc');
    expect(remoteImageUrl('https://example.com/a.png')).toBe('/api/v1/images?url=https%3A%2F%2Fexample.com%2Fa.png');
  });
});
