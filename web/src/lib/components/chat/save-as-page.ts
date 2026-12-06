import type { CreatePageInput, Page } from '../../space-api';

export const PAGE_MAX_TITLE_CHARS = 160;

export type SaveAsPageRequest = {
  body: string;
  conversationTitle?: string | null;
};

export type SaveAsPageResult =
  | { status: 'created'; page: Page }
  | { status: 'empty' }
  | { status: 'pending' }
  | { status: 'failed'; error: unknown };

export function saveAsPageTitle(conversationTitle: string | null | undefined, body: string): string {
  const firstLine = body.split(/\r\n|\r|\n/, 1)[0]?.trim() ?? '';
  const title = conversationTitle?.trim() || firstLine;
  return Array.from(title).slice(0, PAGE_MAX_TITLE_CHARS).join('');
}

export function pageRouteHref(pageId: string): string {
  return '#/space/pages/' + encodeURIComponent(pageId);
}

/**
 * The action is blocked while a create is in flight and while the page tree
 * is loading: a tree that arrives after the create could miss the new page,
 * so the owner waits for the load rather than racing it.
 */
export function saveAsPageBlocked(pending: boolean, treeLoading: boolean): boolean {
  return pending || treeLoading;
}

export function createSaveAsPageAction(
  createPage: (input: CreatePageInput) => Promise<Page>,
  onPendingChange: (pending: boolean) => void = () => {}
): (request: SaveAsPageRequest) => Promise<SaveAsPageResult> {
  let pending = false;

  return async request => {
    if (pending) return { status: 'pending' };
    if (!request.body.trim()) return { status: 'empty' };

    pending = true;
    try {
      onPendingChange(true);
      const page = await createPage({
        title: saveAsPageTitle(request.conversationTitle, request.body),
        body_md: request.body
      });
      return { status: 'created', page };
    } catch (error) {
      return { status: 'failed', error };
    } finally {
      pending = false;
      onPendingChange(false);
    }
  };
}
