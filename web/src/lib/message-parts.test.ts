import { describe, expect, it } from 'vitest';
import {
  maxBundleClaimChars,
  maxBundleClaims,
  maxBundleCoverage,
  maxBundleExcerptChars,
  maxBundleGapChars,
  maxBundleGaps,
  maxBundleSourceTitleChars,
  maxBundleSources,
  maxBundleSummaryChars,
  maxDisplayedGapChars,
  maxDisplayedGaps,
  maxDisplayedResearchBundles,
  messageGaps,
  messageIncomplete,
  messageResearchBundles
} from './message-parts';

function content(...parts: unknown[]): string {
  return JSON.stringify(parts);
}

describe('message gaps', () => {
  it('extracts trimmed gaps and drops duplicates', () => {
    const gaps = messageGaps(content(
      { type: 'text', text: 'Answer' },
      { type: 'gaps', items: [' First gap ', 'Second gap', ' First gap ', ''] }
    ));
    expect(gaps).toEqual(['First gap', 'Second gap']);
  });

  it('bounds the displayed count and each gap length', () => {
    const items = Array.from({ length: maxDisplayedGaps + 3 }, (_, index) => `gap ${index}`);
    items.push('🙂'.repeat(maxDisplayedGapChars + 50));
    const gaps = messageGaps(content({ type: 'gaps', items }));
    expect(gaps).toHaveLength(maxDisplayedGaps);
    expect(gaps).toEqual(items.slice(0, maxDisplayedGaps));
    expect(messageGaps(content({ type: 'gaps', items: ['🙂'.repeat(maxDisplayedGapChars + 50)] })))
      .toEqual(['🙂'.repeat(maxDisplayedGapChars)]);
  });

  it('ignores non-string items and malformed content', () => {
    expect(messageGaps(content({ type: 'gaps', items: ['kept', 42, null, { text: 'no' }] }))).toEqual(['kept']);
    expect(messageGaps('not json')).toEqual([]);
    expect(messageGaps(content({ type: 'text', text: 'no gaps part' }))).toEqual([]);
    expect(messageGaps(content({ type: 'gaps', items: 'not an array' }))).toEqual([]);
  });
});

describe('incomplete message notices', () => {
  it('extracts and bounds the code and message', () => {
    const incomplete = messageIncomplete(content({
      type: 'generation_incomplete',
      code: 'x'.repeat(400),
      message: '🙂'.repeat(400)
    }));
    expect(incomplete).toEqual({
      code: 'x'.repeat(300),
      message: '🙂'.repeat(300)
    });
  });

  it('allows a missing code when a message exists', () => {
    expect(messageIncomplete(content({ type: 'generation_incomplete', message: 'Finalization failed.' })))
      .toEqual({ code: '', message: 'Finalization failed.' });
  });

  it('returns null for absent, empty, or malformed parts', () => {
    expect(messageIncomplete(content({ type: 'gaps', items: ['gap'] }))).toBeNull();
    expect(messageIncomplete(content({ type: 'generation_incomplete', code: ' ', message: '  ' }))).toBeNull();
    expect(messageIncomplete('not json')).toBeNull();
    expect(messageIncomplete('{}')).toBeNull();
  });
});

describe('research bundles', () => {
  it('extracts every bundle while ignoring other parts', () => {
    const bundles = messageResearchBundles(content(
      { type: 'text', text: 'Answer' },
      {
        type: 'research_bundle',
        bundle_id: 'bundle-1',
        question: 'Which runtime?',
        tier: 'standard',
        summary: 'The standard runtime is sufficient.',
        claims: [],
        sources: [],
        coverage: [],
        gaps: [],
        source_count: 3,
        elapsed_ms: 1_200
      },
      { type: 'gaps', items: ['A gap'] },
      {
        type: 'research_bundle',
        bundle_id: 'bundle-2',
        question: 'How is it configured?',
        aspect: 'Configuration',
        tier: 'thorough',
        summary: 'Configuration is explicit.',
        claims: [{ text: 'Configuration is explicit.', source_ids: ['src-1'], confidence: 'high', conflicts: ['A competing claim'] }],
        sources: [{
          id: 'src-1',
          title: 'Configuration docs',
          url: 'https://example.test/config',
          role: 'documentation',
          authority: 'official',
          confidence: 'high',
          relevance: 'strong',
          excerpt: 'Set the option explicitly.'
        }],
        coverage: [{ aspect: 'Configuration', status: 'covered', note: 'Official docs found.' }],
        gaps: ['No live benchmark.'],
        source_count: 1,
        elapsed_ms: 5_000
      }
    ));

    expect(bundles.map(bundle => bundle.bundle_id)).toEqual(['bundle-1', 'bundle-2']);
    expect(bundles[0].aspect).toBeNull();
    expect(bundles[1]).toMatchObject({
      aspect: 'Configuration',
      tier: 'thorough',
      source_count: 1,
      elapsed_ms: 5_000
    });
    expect(bundles[1].claims[0]).toEqual({
      text: 'Configuration is explicit.',
      source_ids: ['src-1'],
      confidence: 'high',
      conflicts: ['A competing claim']
    });
    expect(bundles[1].sources[0]).toMatchObject({ id: 'src-1', relevance: 'strong' });
    expect(bundles[1].coverage[0]).toEqual({ aspect: 'Configuration', status: 'covered', note: 'Official docs found.' });
  });

  it('normalizes missing fields to a safe empty bundle', () => {
    expect(messageResearchBundles(content({ type: 'research_bundle' }))).toEqual([{
      type: 'research_bundle',
      bundle_id: '',
      question: '',
      aspect: null,
      tier: 'standard',
      summary: '',
      claims: [],
      sources: [],
      coverage: [],
      gaps: [],
      source_count: 0,
      elapsed_ms: 0
    }]);
  });

  it('ignores malformed content and non-array bundle fields', () => {
    expect(messageResearchBundles('not json')).toEqual([]);
    expect(messageResearchBundles('{}')).toEqual([]);
    expect(messageResearchBundles(content({ type: 'text', text: 'No bundle here.' }))).toEqual([]);
    expect(messageResearchBundles(content(
      null,
      42,
      { type: 'research_bundle', claims: 'not-an-array', sources: null, coverage: 7, gaps: { item: 'no' } }
    ))[0]).toMatchObject({ claims: [], sources: [], coverage: [], gaps: [] });
  });

  it('bounds each displayed field and the number of bundles', () => {
    const claims = [
      { text: '🙂'.repeat(maxBundleClaimChars + 20), source_ids: ['src-1'], confidence: 'high' },
      ...Array.from({ length: maxBundleClaims + 2 }, (_, index) => ({
        text: `claim ${index}`,
        source_ids: ['src-1'],
        confidence: 'medium'
      }))
    ];
    const sources = [
      {
        id: 'src-1',
        title: '🙂'.repeat(maxBundleSourceTitleChars + 20),
        url: 'https://example.test/one',
        role: 'documentation',
        authority: 'official',
        confidence: 'high',
        excerpt: '🙂'.repeat(maxBundleExcerptChars + 20)
      },
      ...Array.from({ length: maxBundleSources + 2 }, (_, index) => ({
        id: `src-${index + 2}`,
        title: `Source ${index}`,
        url: `https://example.test/${index}`,
        role: 'reference',
        authority: 'medium',
        confidence: 'medium'
      }))
    ];
    const gaps = [
      '🙂'.repeat(maxBundleGapChars + 20),
      ...Array.from({ length: maxBundleGaps + 2 }, (_, index) => `gap ${index}`)
    ];
    const coverage = Array.from({ length: maxBundleCoverage + 2 }, (_, index) => ({
      aspect: `aspect ${index}`,
      status: 'partial'
    }));

    const [bundle] = messageResearchBundles(content({
      type: 'research_bundle',
      bundle_id: 'bounded',
      question: 'Q',
      tier: 'unknown-tier',
      summary: '🙂'.repeat(maxBundleSummaryChars + 20),
      claims,
      sources,
      gaps,
      coverage,
      source_count: 99,
      elapsed_ms: 12_345
    }));

    expect(Array.from(bundle.summary)).toHaveLength(maxBundleSummaryChars);
    expect(bundle.claims).toHaveLength(maxBundleClaims);
    expect(Array.from(bundle.claims[0].text)).toHaveLength(maxBundleClaimChars);
    expect(bundle.sources).toHaveLength(maxBundleSources);
    expect(Array.from(bundle.sources[0].title)).toHaveLength(maxBundleSourceTitleChars);
    expect(Array.from(bundle.sources[0].excerpt ?? '')).toHaveLength(maxBundleExcerptChars);
    expect(bundle.gaps).toHaveLength(maxBundleGaps);
    expect(Array.from(bundle.gaps[0])).toHaveLength(maxBundleGapChars);
    expect(bundle.coverage).toHaveLength(maxBundleCoverage);
    expect(bundle.tier).toBe('standard');
    expect(bundle.source_count).toBe(99);
    expect(bundle.elapsed_ms).toBe(12_345);

    const many = Array.from({ length: maxDisplayedResearchBundles + 2 }, (_, index) => ({
      type: 'research_bundle',
      bundle_id: `bundle-${index}`
    }));
    expect(messageResearchBundles(content(...many))).toHaveLength(maxDisplayedResearchBundles);
  });

  it('reads a bundle-only message with no text part', () => {
    const bundles = messageResearchBundles(content({
      type: 'research_bundle',
      bundle_id: 'only-bundle',
      question: 'What changed?',
      summary: 'Only the bundle is present.',
      sources: [{ id: 'src-1', title: 'Release notes', url: 'https://example.test/notes', role: 'release', authority: 'official', confidence: 'high' }],
      source_count: 1
    }));
    expect(bundles).toHaveLength(1);
    expect(bundles[0]).toMatchObject({ bundle_id: 'only-bundle', summary: 'Only the bundle is present.', source_count: 1 });
    expect(bundles[0].sources).toHaveLength(1);
  });
});
