import type { WebEvidence } from './api';

const sourceToken = /\[source:([A-Za-z0-9_-]{1,128})\]/g;

export type CitedSource = {
  evidence: WebEvidence;
  domain: string;
};

export function citedSources(content: string, evidence: WebEvidence[]): CitedSource[] {
  const seen = new Set<string>();
  const result: CitedSource[] = [];
  const pattern = new RegExp(sourceToken.source, 'g');
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(content))) {
    const id = match[1];
    if (seen.has(id)) continue;
    const item = evidence.find(source => source.id === id);
    if (!item) continue;
    seen.add(id);
    result.push({
      evidence: item,
      domain: sourceDomain(item.url)
    });
  }
  return result;
}

export function sourceDomain(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./i, '') || 'source';
  } catch {
    return 'source';
  }
}

export function sourceLabel(url: string, title: string): string {
  return title.trim() || sourceDomain(url);
}

export function faviconUrl(url: string): string {
  return `/api/v1/favicons?url=${encodeURIComponent(url)}`;
}

export function remoteImageUrl(url: string): string {
  return `/api/v1/images?url=${encodeURIComponent(url)}`;
}
