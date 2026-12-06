export type ViewerMode = 'pdf' | 'markdown';

/** Client affordance only; the view route remains the authority. */
export function viewerModeFor(name: string, mediaType?: string | null): ViewerMode | null {
  const filename = name.trimEnd().toLowerCase();
  const type = (mediaType ?? '').split(';', 1)[0].trim().toLowerCase();
  if (filename.endsWith('.pdf') || type === 'application/pdf') return 'pdf';
  if (filename.endsWith('.md') || filename.endsWith('.markdown') || type === 'text/markdown') return 'markdown';
  return null;
}

export function viewerUrl(id: string, page?: number | null): string {
  const path = '/api/v1/attachments/' + encodeURIComponent(id) + '/view';
  return page === undefined || page === null ? path : path + '#page=' + page;
}

export function downloadUrl(id: string): string {
  return '/api/v1/attachments/' + encodeURIComponent(id);
}

export function parseAttachmentHref(href: string): { id: string; page: number | null } | null {
  const origin = typeof window === 'undefined' ? 'http://localhost' : window.location.origin;
  let url: URL;
  try {
    url = new URL(href, origin);
  } catch {
    return null;
  }
  if (url.origin !== origin || url.search) return null;

  const match = url.pathname.match(/^\/api\/v1\/attachments\/([^/]+)$/);
  if (!match) return null;
  let id: string;
  try {
    id = decodeURIComponent(match[1]);
  } catch {
    return null;
  }
  if (!/^[A-Za-z0-9_-]{1,256}$/.test(id)) return null;

  let page: number | null = null;
  if (url.hash) {
    const pageMatch = url.hash.match(/^#page=(\d+)$/);
    if (!pageMatch) return null;
    const parsedPage = Number(pageMatch[1]);
    if (!Number.isSafeInteger(parsedPage) || parsedPage < 1) return null;
    page = parsedPage;
  }
  return { id, page };
}
