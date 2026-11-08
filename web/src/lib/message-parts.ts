import type { BundleClaim, BundleCoverage, BundleSource, ResearchBundlePart } from './api';

export const maxDisplayedGaps = 8;
export const maxDisplayedGapChars = 300;
export const maxDisplayedIncompleteChars = 300;
export const maxDisplayedResearchBundles = 4;
export const maxBundleSummaryChars = 2_000;
export const maxBundleClaims = 12;
export const maxBundleClaimChars = 1_000;
export const maxBundleClaimSources = 24;
export const maxBundleSources = 12;
export const maxBundleSourceTitleChars = 500;
export const maxBundleSourceUrlChars = 2_048;
export const maxBundleExcerptChars = 500;
export const maxBundleGaps = 12;
export const maxBundleGapChars = 300;
export const maxBundleCoverage = 8;
export const maxBundleCoverageChars = 300;

type MessagePart = {
  type?: unknown;
  items?: unknown;
  code?: unknown;
  message?: unknown;
  bundle_id?: unknown;
  question?: unknown;
  aspect?: unknown;
  tier?: unknown;
  summary?: unknown;
  claims?: unknown;
  sources?: unknown;
  coverage?: unknown;
  gaps?: unknown;
  source_count?: unknown;
  elapsed_ms?: unknown;
};

function parseParts(contentJson: string): MessagePart[] {
  try {
    const parsed = JSON.parse(contentJson) as unknown;
    return Array.isArray(parsed) ? parsed as MessagePart[] : [];
  } catch {
    return [];
  }
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

function boundedText(value: unknown, limit: number): string {
  if (typeof value !== 'string') return '';
  const text = Array.from(value.trim());
  return text.length > limit ? text.slice(0, limit).join('') : text.join('');
}

function boundedTextList(value: unknown, limit: number, charLimit: number): string[] {
  if (!Array.isArray(value)) return [];
  const items: string[] = [];
  const seen = new Set<string>();
  for (const candidate of value) {
    const text = boundedText(candidate, charLimit);
    if (!text || seen.has(text)) continue;
    seen.add(text);
    items.push(text);
    if (items.length >= limit) break;
  }
  return items;
}

function boundedCount(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? Math.floor(value)
    : fallback;
}

function parseClaim(value: unknown): BundleClaim | null {
  const claim = asRecord(value);
  if (!claim) return null;
  const text = boundedText(claim.text, maxBundleClaimChars);
  if (!text) return null;
  const parsed: BundleClaim = {
    text,
    source_ids: boundedTextList(claim.source_ids, maxBundleClaimSources, 200),
    confidence: boundedText(claim.confidence, 80)
  };
  const conflicts = boundedTextList(claim.conflicts, 8, maxBundleGapChars);
  if (conflicts.length) parsed.conflicts = conflicts;
  return parsed;
}

function parseSource(value: unknown): BundleSource | null {
  const source = asRecord(value);
  if (!source) return null;
  const id = boundedText(source.id, 200);
  const title = boundedText(source.title, maxBundleSourceTitleChars);
  const url = boundedText(source.url, maxBundleSourceUrlChars);
  if (!id && !title && !url) return null;
  const parsed: BundleSource = {
    id,
    title,
    url,
    role: boundedText(source.role, 80),
    authority: boundedText(source.authority, 80),
    confidence: boundedText(source.confidence, 80)
  };
  const relevance = boundedText(source.relevance, 80);
  if (relevance) parsed.relevance = relevance;
  const excerpt = boundedText(source.excerpt, maxBundleExcerptChars);
  if (excerpt) parsed.excerpt = excerpt;
  return parsed;
}

function parseCoverage(value: unknown): BundleCoverage | null {
  const coverage = asRecord(value);
  if (!coverage) return null;
  const aspect = boundedText(coverage.aspect, maxBundleCoverageChars);
  const status = boundedText(coverage.status, 40);
  if (!aspect && !status) return null;
  const parsed: BundleCoverage = { aspect, status: status || 'missing' };
  const note = boundedText(coverage.note, maxBundleCoverageChars);
  if (note) parsed.note = note;
  return parsed;
}

function parseResearchBundle(value: unknown): ResearchBundlePart | null {
  const part = asRecord(value);
  if (!part) return null;
  const claims: BundleClaim[] = [];
  if (Array.isArray(part.claims)) {
    for (const candidate of part.claims.slice(0, maxBundleClaims)) {
      const claim = parseClaim(candidate);
      if (claim) claims.push(claim);
    }
  }
  const sources: BundleSource[] = [];
  if (Array.isArray(part.sources)) {
    for (const candidate of part.sources.slice(0, maxBundleSources)) {
      const source = parseSource(candidate);
      if (source) sources.push(source);
    }
  }
  const coverage: BundleCoverage[] = [];
  if (Array.isArray(part.coverage)) {
    for (const candidate of part.coverage.slice(0, maxBundleCoverage)) {
      const item = parseCoverage(candidate);
      if (item) coverage.push(item);
    }
  }
  const tier = boundedText(part.tier, 40) === 'thorough' ? 'thorough' : 'standard';
  const aspect = boundedText(part.aspect, maxBundleCoverageChars);
  return {
    type: 'research_bundle',
    bundle_id: boundedText(part.bundle_id, 200),
    question: boundedText(part.question, maxBundleSourceTitleChars),
    aspect: aspect || null,
    tier,
    summary: boundedText(part.summary, maxBundleSummaryChars),
    claims,
    sources,
    coverage,
    gaps: boundedTextList(part.gaps, maxBundleGaps, maxBundleGapChars),
    source_count: boundedCount(part.source_count, sources.length),
    elapsed_ms: boundedCount(part.elapsed_ms)
  };
}

/** Extract the bounded display gaps from a message's `gaps` part. */
export function messageGaps(contentJson: string): string[] {
  const part = parseParts(contentJson).find(candidate => candidate.type === 'gaps');
  if (!part || !Array.isArray(part.items)) return [];
  const gaps: string[] = [];
  const seen = new Set<string>();
  for (const item of part.items) {
    const gap = boundedText(item, maxDisplayedGapChars);
    if (!gap || seen.has(gap)) continue;
    seen.add(gap);
    gaps.push(gap);
    if (gaps.length >= maxDisplayedGaps) break;
  }
  return gaps;
}

/** Extract the neutral failure notice from a message's `generation_incomplete` part. */
export function messageIncomplete(contentJson: string): { code: string; message: string } | null {
  const part = parseParts(contentJson).find(candidate => candidate.type === 'generation_incomplete');
  if (!part) return null;
  const code = boundedText(part.code, maxDisplayedIncompleteChars);
  const message = boundedText(part.message, maxDisplayedIncompleteChars);
  return code || message ? { code, message } : null;
}

/** Extract every bounded `research_bundle` part from a message. */
export function messageResearchBundles(contentJson: string): ResearchBundlePart[] {
  const bundles: ResearchBundlePart[] = [];
  for (const part of parseParts(contentJson)) {
    if (!part || part.type !== 'research_bundle') continue;
    const bundle = parseResearchBundle(part);
    if (!bundle) continue;
    bundles.push(bundle);
    if (bundles.length >= maxDisplayedResearchBundles) break;
  }
  return bundles;
}
