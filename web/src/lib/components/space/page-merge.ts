/**
 * Space M007: the merge rule for an agent write that lands beside an open
 * page.
 *
 * This is the one place where a client change touches the owner's text, so
 * the rule is a pure function with its own tests. The new head must extend
 * the body the draft was built from; anything else is a conflict, not a
 * merge.
 */

export type AppendMerge =
  | { ok: true; merged: string; appended: string }
  | { ok: false; reason: 'not_an_append' | 'nothing_appended' | 'already_reloaded' };

/**
 * Merge an append-only agent write into the owner's draft.
 *
 * `base` is the body the draft was built from, `head` is the new page head
 * and `draft` is what the owner has on screen. The merge happens only when
 * `head` starts with `base`, so the agent only added at the end and changed
 * nothing the owner was looking at.
 *
 * The merge is refused when the head is not an append of the base, when the
 * head adds nothing, or when the draft is already the head.
 */
export function mergeAppendedDraft(base: string, head: string, draft: string): AppendMerge {
  if (draft === head) return { ok: false, reason: 'already_reloaded' };
  if (!head.startsWith(base)) return { ok: false, reason: 'not_an_append' };
  const appended = head.slice(base.length);
  if (!appended) return { ok: false, reason: 'nothing_appended' };
  return { ok: true, merged: draft + appended, appended };
}

/** The words the page shows when a write was merged into the owner's draft. */
export function appendedDraftNotice(author: string, revision: number): string {
  return author + ' wrote revision ' + revision + ' and it was appended to your draft.';
}
