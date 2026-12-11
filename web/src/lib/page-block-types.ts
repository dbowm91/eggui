/**
 * Space M014: the block types the type menu offers.
 *
 * The menu mirrors the reference: text, three heading levels, a bulleted list,
 * a numbered list, a checklist and a quote.
 */
export type PageBlockType =
  | 'text'
  | 'heading1'
  | 'heading2'
  | 'heading3'
  | 'bulleted'
  | 'numbered'
  | 'checklist'
  | 'quote';
