// Attachments M005: pure helpers for the persisted `document` message part.
// Every field is untrusted: parsing bounds text, drops an unknown format and
// never builds markup. The card renders plain interpolations only.

import type { DocumentFormat, DocumentPart } from './api';
import { formatBytes } from './format';

export const documentIdLimit = 200;
export const documentNameLimit = 200;
export const documentTitleLimit = 120;
export const documentWarningLimit = 200;
export const documentMaxWarnings = 8;
/** A message never renders more than this many document cards. */
export const documentMaxPerMessage = 8;

const knownFormats: DocumentFormat[] = ['docx', 'xlsx', 'pptx', 'md'];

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
  const text = boundedText(value, documentIdLimit);
  return text || null;
}

function boundedBytes(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

/**
 * Parse one untrusted `document` part. A part without an attachment id, with
 * an unknown format or with an oversized name cannot be downloaded or linked,
 * so it is dropped rather than guessed.
 */
export function parseDocumentPart(value: unknown): DocumentPart | null {
  const record = asRecord(value);
  if (!record || record.type !== 'document') return null;
  const attachmentId = boundedText(record.attachment_id, documentIdLimit);
  if (!attachmentId) return null;
  const rawFormat = typeof record.format === 'string' ? record.format.trim().toLowerCase() : '';
  if (!knownFormats.includes(rawFormat as DocumentFormat)) return null;
  if (typeof record.name === 'string' && Array.from(record.name.trim()).length > documentNameLimit) {
    return null;
  }
  const name = boundedText(record.name, documentNameLimit);
  const title = boundedText(record.title, documentTitleLimit) || name || 'Document';
  if (!name) return null;
  const rawWarnings = Array.isArray(record.warnings) ? record.warnings : [];
  const warnings: string[] = [];
  for (const warning of rawWarnings) {
    if (warnings.length >= documentMaxWarnings) break;
    const text = boundedText(warning, documentWarningLimit);
    if (text) warnings.push(text);
  }
  return {
    type: 'document',
    attachment_id: attachmentId,
    library_asset_id: optionalId(record.library_asset_id),
    name,
    media_type: boundedText(record.media_type, 100) || 'application/octet-stream',
    bytes: boundedBytes(record.bytes),
    format: rawFormat as DocumentFormat,
    title,
    warnings
  };
}

/** Every distinct document part in a persisted message, capped and bounded. */
export function documentsFromContent(contentJson: string): DocumentPart[] {
  let parts: unknown;
  try {
    parts = JSON.parse(contentJson) as unknown;
  } catch {
    return [];
  }
  if (!Array.isArray(parts)) return [];
  const documents: DocumentPart[] = [];
  const seen = new Set<string>();
  for (const part of parts) {
    const parsed = parseDocumentPart(part);
    if (!parsed || seen.has(parsed.attachment_id)) continue;
    seen.add(parsed.attachment_id);
    if (documents.length >= documentMaxPerMessage) break;
    documents.push(parsed);
  }
  return documents;
}

export function documentFormatLabel(format: DocumentFormat): string {
  switch (format) {
    case 'docx':
      return 'Word document';
    case 'xlsx':
      return 'Excel workbook';
    case 'pptx':
      return 'PowerPoint deck';
    case 'md':
      return 'Markdown';
    default:
      return 'Document';
  }
}

export function documentFormatExtension(format: DocumentFormat): string {
  return format === 'md' ? 'md' : format;
}

export function documentSizeLabel(bytes: number): string {
  return formatBytes(bytes);
}

/** Every generated document downloads through the existing attachment route. */
export function documentDownloadUrl(attachmentId: string): string {
  return `/api/v1/attachments/${encodeURIComponent(attachmentId)}`;
}

/** The in-app Library focus link; Library selects and highlights the row. */
export function documentLibraryHref(libraryAssetId: string): string {
  return `#/library?asset=${encodeURIComponent(libraryAssetId)}`;
}
