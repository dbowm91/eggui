import type { WebEvidence } from './api';

const sourceToken = /\[source:([A-Za-z0-9_-]{1,128})\]/g;

export type CitedSource = {
  evidence: WebEvidence;
  number: number;
  domain: string;
  initial: string;
  tone: number;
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
      number: result.length + 1,
      domain: sourceDomain(item.url),
      initial: sourceInitial(item.url),
      tone: sourceTone(item.url)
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

function sourceInitial(url: string): string {
  const letter = sourceDomain(url).match(/[a-z0-9]/i)?.[0];
  return (letter ?? '?').toUpperCase();
}

function sourceTone(url: string): number {
  let hash = 0;
  for (let index = 0; index < url.length; index += 1) hash = ((hash << 5) - hash + url.charCodeAt(index)) | 0;
  return Math.abs(hash) % 6;
}
