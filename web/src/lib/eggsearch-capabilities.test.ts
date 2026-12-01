import { describe, expect, it } from 'vitest';
import { deepResearchAvailable, knowledgeBriefAvailable } from './eggsearch-capabilities';

// The same vector table the server test uses. One table, two implementations.
const TOOLS_0_4_4 = ['web_search', 'web_fetch', 'research_search', 'batch_fetch', 'provider_status'];
const TOOLS_0_4_5 = [
  'build_evidence_bundle',
  'fetch',
  'knowledge_brief',
  'provider_status',
  'repo_map',
  'repo_search',
  'research_search',
  'security_search',
  'web_search'
];
const TOOLS_0_4_5_CODE_PRESET = [
  'build_evidence_bundle',
  'fetch',
  'provider_status',
  'repo_map',
  'repo_search',
  'web_search'
];

describe('deep research availability', () => {
  it('is available on a 0.4.4 server that advertises the legacy names', () => {
    expect(deepResearchAvailable(TOOLS_0_4_4)).toBe(true);
  });

  it('is available on a 0.4.5 server through the canonical fetch name', () => {
    expect(deepResearchAvailable(TOOLS_0_4_5)).toBe(true);
  });

  it('is unavailable when a preset hides research_search', () => {
    expect(deepResearchAvailable(TOOLS_0_4_5_CODE_PRESET)).toBe(false);
  });

  it('is unavailable when the search capability itself is missing', () => {
    expect(deepResearchAvailable(['research_search'])).toBe(false);
    expect(deepResearchAvailable([])).toBe(false);
  });
});

describe('knowledge brief availability', () => {
  it('is available only when the tool is advertised', () => {
    expect(knowledgeBriefAvailable(TOOLS_0_4_5)).toBe(true);
    expect(knowledgeBriefAvailable(TOOLS_0_4_4)).toBe(false);
    expect(knowledgeBriefAvailable(TOOLS_0_4_5_CODE_PRESET)).toBe(false);
  });
});
