// Coding M004: pure helpers for the persisted `coding_artifact` message part.
// Every field is untrusted: parsing bounds text, drops unknown kinds and never
// builds markup. The card renders plain interpolations only.

import type { CodingArtifactKind, CodingArtifactPart, CodingPreviewGrant } from './api';
import { formatBytes } from './format';

export const codingArtifactTitleLimit = 120;
export const codingArtifactTextLimit = 200;
/** The manifest caps a run at 32 deliverables; a message never renders more. */
export const codingArtifactMaxPerMessage = 32;

const knownKinds: CodingArtifactKind[] = ['html', 'image', 'pdf', 'file', 'archive'];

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

function optionalId(value: unknown): string | null {
  const text = boundedText(value, codingArtifactTextLimit);
  return text || null;
}

function boundedBytes(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

/**
 * Parse one untrusted `coding_artifact` part. An artifact without an id, an
 * attachment or a title cannot be downloaded or linked, so it is dropped.
 * An unknown kind degrades to `file` (download-only) rather than guessing.
 */
export function parseCodingArtifactPart(value: unknown): CodingArtifactPart | null {
  const record = asRecord(value);
  if (!record || record.type !== 'coding_artifact') return null;
  const artifactId = boundedText(record.artifact_id, codingArtifactTextLimit);
  const attachmentId = boundedText(record.attachment_id, codingArtifactTextLimit);
  const title = boundedText(record.title, codingArtifactTitleLimit);
  if (!artifactId || !attachmentId || !title) return null;
  const rawKind = typeof record.kind === 'string' ? record.kind.trim().toLowerCase() : '';
  const kind = knownKinds.includes(rawKind as CodingArtifactKind)
    ? rawKind as CodingArtifactKind
    : 'file';
  return {
    type: 'coding_artifact',
    artifact_id: artifactId,
    attachment_id: attachmentId,
    library_asset_id: optionalId(record.library_asset_id),
    workspace_id: optionalId(record.workspace_id),
    workspace_title: boundedText(record.workspace_title, codingArtifactTextLimit),
    title,
    kind,
    bytes: boundedBytes(record.bytes),
    entrypoint: record.entrypoint === true,
    // The server states previewability explicitly; a hand-written fixture may
    // omit it, in which case only an HTML deliverable is a candidate.
    previewable: typeof record.previewable === 'boolean' ? record.previewable : kind === 'html'
  };
}

/** Every distinct artifact part in a persisted message, capped and bounded. */
export function codingArtifactsFromContent(contentJson: string): CodingArtifactPart[] {
  let parts: unknown;
  try {
    parts = JSON.parse(contentJson) as unknown;
  } catch {
    return [];
  }
  if (!Array.isArray(parts)) return [];
  const artifacts: CodingArtifactPart[] = [];
  const seen = new Set<string>();
  for (const part of parts) {
    const parsed = parseCodingArtifactPart(part);
    if (!parsed || seen.has(parsed.artifact_id)) continue;
    seen.add(parsed.artifact_id);
    if (artifacts.length >= codingArtifactMaxPerMessage) break;
    artifacts.push(parsed);
  }
  return artifacts;
}

export function codingArtifactKindLabel(kind: CodingArtifactKind): string {
  switch (kind) {
    case 'html':
      return 'HTML page';
    case 'image':
      return 'Image';
    case 'pdf':
      return 'PDF';
    case 'archive':
      return 'Archive';
    default:
      return 'File';
  }
}

export function codingArtifactSizeLabel(bytes: number): string {
  return formatBytes(bytes);
}

/** The preview is opt-in, HTML-only and requires a server-declared source. */
export function codingArtifactCanPreview(part: CodingArtifactPart): boolean {
  return part.kind === 'html' && part.previewable;
}

/** A raster image may render inline; PDFs, archives and files are download-only. */
export function codingArtifactIsImage(part: CodingArtifactPart): boolean {
  return part.kind === 'image';
}

/** Every artifact downloads through the existing attachment route. */
export function codingArtifactDownloadUrl(attachmentId: string): string {
  return `/api/v1/attachments/${encodeURIComponent(attachmentId)}`;
}

export function codingArtifactAttachmentUrl(part: CodingArtifactPart): string {
  return codingArtifactDownloadUrl(part.attachment_id);
}

/** The in-app Library focus link; Library selects and highlights the row. */
export function codingArtifactLibraryHref(libraryAssetId: string): string {
  return `#/library?asset=${encodeURIComponent(libraryAssetId)}`;
}

/** Prefills the composer and leaves the owner to finish the sentence. */
export function codingArtifactContinuePrompt(title: string): string {
  return `Continue editing ${title} in its workspace: `;
}

function loopbackHost(hostname: string): boolean {
  return hostname === '127.0.0.1' || hostname === 'localhost' || hostname === '[::1]';
}

/**
 * The sandbox preview origin exactly as the server advertises it. Only an
 * absolute loopback HTTP(S) origin is accepted: no path, query, credentials or
 * wildcard, and never an app-origin URL.
 */
export function normalizePreviewOrigin(value: unknown): string {
  if (typeof value !== 'string') return '';
  const text = value.trim();
  if (!text) return '';
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return '';
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return '';
  if (!loopbackHost(url.hostname)) return '';
  if (url.username || url.password) return '';
  return url.origin;
}

/**
 * Build the absolute iframe URL from the relative grant. Protocol-relative and
 * non-HTTP values are rejected so a grant can never point the frame elsewhere.
 * An absolute loopback URL is accepted only when it matches the known origin.
 */
export function resolvePreviewUrl(relative: unknown, origin: unknown): string {
  const raw = typeof relative === 'string' ? relative.trim() : '';
  if (!raw || raw.startsWith('//')) return '';
  const base = normalizePreviewOrigin(origin);
  if (raw.startsWith('/')) return base ? new URL(raw, base).toString() : '';
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return '';
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return '';
  if (!loopbackHost(url.hostname)) return '';
  if (!base) return url.toString();
  return url.origin === base ? url.toString() : '';
}

/** Guard the preview response; a malformed grant becomes an error state. */
export function parsePreviewGrant(value: unknown): CodingPreviewGrant | null {
  const record = asRecord(value);
  if (!record) return null;
  const url = typeof record.url === 'string' ? record.url.trim() : '';
  const expiresAt = record.expires_at_ms;
  if (!url) return null;
  if (typeof expiresAt !== 'number' || !Number.isFinite(expiresAt) || expiresAt <= 0) return null;
  return {
    url: url.slice(0, 2_048),
    // The grant carries its own origin; the runtime status is only a fallback.
    origin: normalizePreviewOrigin(record.origin),
    expires_at_ms: Math.floor(expiresAt)
  };
}

export function previewGrantIsExpired(grant: CodingPreviewGrant, now = Date.now()): boolean {
  return grant.expires_at_ms <= now;
}

/**
 * Error codes that prove the artifact's source is gone (a deleted workspace or
 * a missing root). Those degrade to the honest "Source unavailable" note; every
 * other failure keeps a retryable error.
 */
const sourceUnavailableCodes = new Set([
  'artifact_unavailable',
  'coding_artifact_source_unavailable',
  'preview_unavailable',
  'source_unavailable',
  'workspace_deleted',
  'workspace_unavailable'
]);

export function previewFailureIsSourceUnavailable(cause: unknown): boolean {
  if (!cause || typeof cause !== 'object') return false;
  const candidate = cause as { code?: unknown; status?: unknown };
  if (candidate.status === 410) return true;
  return typeof candidate.code === 'string' && sourceUnavailableCodes.has(candidate.code);
}
