import MarkdownIt from 'markdown-it';

type MarkdownItInstance = InstanceType<typeof MarkdownIt>;

export type TaskListEnv = {
  /** Render task items as checkboxes. Off by default, so chat is unchanged. */
  taskList?: boolean;
  /** Lines before the rendered slice in the whole page body, for line addressing. */
  lineOffset?: number;
  /** Render the checkboxes disabled, so the control cannot be used. */
  taskListDisabled?: boolean;
};

type MarkdownToken = {
  type: string;
  content: string;
  map: [number, number] | null;
  children: MarkdownToken[] | null;
};

const TASK_MARKER = /^\[([ xX])\]/;

/** The markdown-it token that opens a list item. It is a renderer token, not a
 * content part, so it never reaches the shared content-part model. */
const LIST_ITEM_OPEN = 'list_item_open';

function escapeAttribute(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/"/g, '&quot;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
};

function inlineAfter(tokens: MarkdownToken[], index: number): MarkdownToken | null {
  for (let cursor = index + 1; cursor < tokens.length; cursor += 1) {
    const token = tokens[cursor];
    if (token.type === 'list_item_close') return null;
    if (token.type === 'inline') return token;
  }
  return null;
};

/**
 * Space M008: render a Markdown task item as a checkbox input.
 *
 * The plugin is registered on the shared renderer but only acts when the render
 * environment asks for it, so a chat message keeps rendering the same
 * characters it renders today. The checkbox carries the line number of the
 * item in the page body, which is how a toggle addresses the line.
 */
export function taskListPlugin(md: MarkdownItInstance): void {
  md.core.ruler.push('eggui_task_list', state => {
    const env = state.env as TaskListEnv | undefined;
    if (!env?.taskList) return;
    const tokens = state.tokens as unknown as MarkdownToken[];
    for (let index = 0; index < tokens.length; index += 1) {
      const entry = tokens[index];
      if (entry.type !== LIST_ITEM_OPEN) continue;
      const inline = inlineAfter(tokens, index);
      if (!inline) continue;
      const match = TASK_MARKER.exec(inline.content);
      if (!match) continue;
      const markerText = match[0];
      const checked = match[1] !== ' ';
      const rest = inline.content.slice(markerText.length);
      const trimmedRest = rest.startsWith(' ') ? rest.slice(1) : rest;
      inline.content = trimmedRest;
      const children = inline.children;
      if (children && children.length && children[0].type === 'text' && children[0].content.startsWith(markerText)) {
        const childRest = children[0].content.slice(markerText.length);
        children[0].content = childRest.startsWith(' ') ? childRest.slice(1) : childRest;
      }
      const line = (entry.map ? entry.map[0] : 0) + (env.lineOffset ?? 0);
      const label = trimmedRest.split('\n')[0].trim().slice(0, 200);
      // Space M015: the input is the target and the mark is painted, so a
      // phone shows a small box in a 44 pixel target rather than a native
      // 44 pixel tick.
      const html =
        '<span class="page-task">' +
        '<input type="checkbox" class="page-task-item" data-task-line="' +
        line +
        '"' +
        (checked ? ' checked' : '') +
        (env.taskListDisabled ? ' disabled' : '') +
        ' aria-label="' +
        escapeAttribute(label || 'Checklist item') +
        '">' +
        '<span class="page-task-mark" aria-hidden="true"></span>' +
        '</span>';
      const token = new state.Token('html_inline', '', 0);
      token.content = html;
      if (inline.children) inline.children.unshift(token as unknown as MarkdownToken);
    }
  });
};
