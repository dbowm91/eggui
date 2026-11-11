/**
 * Attachments M003: assistant answers cite local excerpts as `[A1 p.3]`.
 * Aliases are assigned by the server in branch order (oldest first), so the
 * same deduplicated attachment list that the transcript already uses is the
 * alias authority here. Unknown aliases stay as literal text; an alias is
 * never guessed from a filename.
 */

export type CitationAttachment = {
  attachment_id?: string;
  name?: string;
};

const citationToken = /\[A(\d+)(?: p\.(\d+))?\]/g;

function escapeLinkLabel(value: string): string {
  return value.replace(/([\\[\]])/g, '\\$1');
}

function linkFor(attachment: CitationAttachment & { attachment_id: string }, page: string | undefined): string {
  const name = (attachment.name ?? 'attachment').trim() || 'attachment';
  const label = `${name}${page ? ` p.${page}` : ''}`;
  const target = `/api/v1/attachments/${encodeURIComponent(attachment.attachment_id)}${page ? `#page=${page}` : ''}`;
  return `[${escapeLinkLabel(label)}](${target})`;
}

/**
 * Rewrite known citation tokens outside fenced code blocks. Fenced blocks are
 * copied byte-for-byte so a code sample that happens to contain `[A1 p.2]`
 * is never turned into a link.
 */
export function rewriteAttachmentCitations(
  markdown: string,
  attachments: CitationAttachment[]
): string {
  if (!attachments.length || !markdown.includes('[A')) return markdown;
  const lines = markdown.split('\n');
  let fence: string | null = null;
  const output: string[] = [];
  for (const line of lines) {
    const trimmed = line.trimStart();
    const fenceMatch = trimmed.match(/^(`{3,}|~{3,})/);
    if (fenceMatch) {
      const marker = fenceMatch[1][0];
      if (fence === null) {
        fence = marker;
      } else if (fence === marker) {
        fence = null;
      }
      output.push(line);
      continue;
    }
    if (fence !== null) {
      output.push(line);
      continue;
    }
    output.push(
      line.replace(citationToken, (token, aliasText: string, page?: string) => {
        const index = Number.parseInt(aliasText, 10);
        const attachment = index > 0 ? attachments[index - 1] : undefined;
        return attachment?.attachment_id
          ? linkFor(attachment as CitationAttachment & { attachment_id: string }, page)
          : token;
      })
    );
  }
  return output.join('\n');
}
