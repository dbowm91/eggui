export type ComposerToolKind = 'research' | 'attachment';

export type ComposerTool = {
  id: string;
  mention: string;
  label: string;
  description: string;
  kind: ComposerToolKind;
  default?: boolean;
};

export const composerTools: ComposerTool[] = [
  {
    id: 'deepresearch',
    mention: 'deepresearch',
    label: 'Deep research',
    description: 'Exhaustive multi-source research. Can take 10–20+ minutes; evidence breadth and citation auditing take priority over speed.',
    kind: 'research',
    default: true
  },
  {
    id: 'attach',
    mention: 'attach',
    label: 'Attach files',
    description: 'Add images or local files to your next message.',
    kind: 'attachment'
  }
];

export type MentionQuery = { start: number; query: string };

export function mentionAt(value: string, cursor: number): MentionQuery | null {
  const prefix = value.slice(0, Math.max(0, cursor));
  const at = prefix.lastIndexOf('@');
  if (at < 0) return null;
  if (at > 0 && !/[\s([{]/.test(prefix[at - 1])) return null;
  const query = prefix.slice(at + 1);
  if (!/^[a-z0-9_-]*$/i.test(query)) return null;
  return { start: at, query };
}

export function filterTools(query: string): ComposerTool[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return composerTools;
  return composerTools.filter(tool =>
    `${tool.id} ${tool.mention} ${tool.label} ${tool.description}`.toLowerCase().includes(needle)
  );
}

export function toolMention(tool: ComposerTool): string {
  return `@${tool.mention} `;
}

export function hasDeepResearchMention(value: string): boolean {
  return /(^|[\s([{])@deepresearch(?=$|[\s.,!?;:)}\]])/i.test(value);
}

export function withoutDeepResearchMention(value: string): string {
  return value
    .replace(/(^|[\s([{])@deepresearch(?=$|[\s.,!?;:)}\]])/gi, '$1')
    .replace(/[ \t]{2,}/g, ' ')
    .trim();
}

export function splitDeepResearchMention(value: string): { content: string; tool?: 'deepresearch' } {
  if (!hasDeepResearchMention(value)) return { content: value };
  return { content: withoutDeepResearchMention(value), tool: 'deepresearch' };
}
