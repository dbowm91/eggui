import { describe, expect, it } from 'vitest';
import { renderMarkdown } from './markdown';

describe('the task list renderer', () => {
  it('leaves a chat message unchanged by default', () => {
    const html = renderMarkdown('- [ ] alpha');
    expect(html).toContain('[ ] alpha');
    expect(html).not.toContain('<input');
  });

  it('renders a task item as a checkbox with its line', () => {
    const html = renderMarkdown('- [ ] alpha', [], { taskList: true });
    expect(html).toContain('<input type="checkbox"');
    expect(html).toContain('data-task-line="0"');
    expect(html).toContain('alpha');
    expect(html).not.toContain('[ ]');
  });

  it('marks a checked item', () => {
    const html = renderMarkdown('- [x] beta', [], { taskList: true });
    expect(html).toContain('checked');
    expect(html).toContain('data-task-line="0"');
  });

  it('numbers nested items by their own line', () => {
    const html = renderMarkdown('- [ ] outer\n  - [x] inner\n', [], { taskList: true });
    expect(html).toContain('data-task-line="0"');
    expect(html).toContain('data-task-line="1"');
  });

  it('leaves a task item inside a code fence alone', () => {
    const html = renderMarkdown('```\n- [ ] hidden\n```\n', [], { taskList: true });
    expect(html).not.toContain('<input');
  });

  it('offsets the line numbers by the slice start', () => {
    const html = renderMarkdown('- [ ] alpha', [], { taskList: true, lineOffset: 7 });
    expect(html).toContain('data-task-line="7"');
  });

  it('gives the checkbox an accessible name from the item text', () => {
    const html = renderMarkdown('- [ ] alpha task', [], { taskList: true });
    expect(html).toContain('aria-label="alpha task"');
  });

  it('escapes the accessible name', () => {
    const html = renderMarkdown('- [ ] a "quoted" task', [], { taskList: true });
    expect(html).toContain('aria-label="a &quot;quoted&quot; task"');
  });
});
