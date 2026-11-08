export class AttachmentLoadError extends Error {
  readonly status: number;

  constructor(status: number) {
    super(status === 404
      ? 'Data source unavailable.'
      : 'The attachment could not be read.');
    this.name = 'AttachmentLoadError';
    this.status = status;
  }
}

const cache = new Map<string, Promise<ArrayBuffer>>();
const MAX_CACHED_ATTACHMENTS = 8;

/** Shares attachment byte fetches between query charts using the same source. */
export function loadAttachmentBytes(attachmentId: string): Promise<ArrayBuffer> {
  const existing = cache.get(attachmentId);
  if (existing) return existing.then(buffer => buffer.slice(0));
  const promise = fetch(`/api/v1/attachments/${encodeURIComponent(attachmentId)}`)
    .then(async response => {
      if (!response.ok) throw new AttachmentLoadError(response.status);
      return response.arrayBuffer();
    })
    .catch(error => {
      cache.delete(attachmentId);
      throw error;
    });
  cache.set(attachmentId, promise);
  while (cache.size > MAX_CACHED_ATTACHMENTS) {
    const oldest = cache.keys().next().value;
    if (!oldest) break;
    cache.delete(oldest);
  }
  return promise.then(buffer => buffer.slice(0));
}

export function clearAttachmentCacheForTests(): void {
  cache.clear();
}
