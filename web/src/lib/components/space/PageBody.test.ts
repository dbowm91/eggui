import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import PageBody from './PageBody.svelte';
import { splitPageBodySegments } from './page-body-segments';

afterEach(() => cleanup());

const chart = '{"version":1,"type":"bar","title":"Revenue","x":{"key":"month"},"y":{"key":"revenue"},"data":{"values":[{"month":"Jan","revenue":10}]}}';
const fence = (info: string, raw: string, marker = '\x60\x60\x60') => marker + info + '\n' + raw + '\n' + marker;

function props(overrides: Record<string, unknown> = {}) {
  return {
    body: '',
    pageId: 'page-42',
    sectionKey: '2|forecast|1',
    agentWriting: false,
    onChatAboutPrompt: vi.fn(),
    ...overrides
  };
}

describe('PageBody', () => {
  it('mounts ChartView with a page-scoped message id and snapshots disabled', () => {
    const { container } = render(PageBody, { props: props({ body: fence('chart', chart) }) });

    expect(container.querySelector('.page-chart[data-page-chart-message-id="page:page-42:2|forecast|1"]')).not.toBeNull();
    expect(container.querySelector('.page-chart[data-allow-snapshot="false"]')).not.toBeNull();
    expect(container.querySelector('figure.chart-view .chart-title')?.textContent).toBe('Revenue');
  });

  it('renders a ui segment as a labelled code block with one chat-only explanation and no widget', () => {
    const { container } = render(PageBody, { props: props({ body: fence('ui', '{"surface":"example"}') }) });
    const block = container.querySelector('.page-ui-block');

    expect(block?.querySelector('.code-language')?.textContent).toBe('ui');
    expect(block?.querySelector('code')?.textContent).toBe('{"surface":"example"}');
    expect(block?.querySelector('.page-ui-explanation')?.textContent).toBe('Widgets need a chat to run.');
    expect(block?.querySelectorAll('.page-ui-explanation')).toHaveLength(1);
    expect(container.querySelector('.widget-surface')).toBeNull();
  });

  it('shows the generating chart card only while an agent is writing', () => {
    const body = '\x60\x60\x60chart\n{"version":1';
    const generating = render(PageBody, { props: props({ body, agentWriting: true }) });
    expect(generating.container.querySelector('.chart-skeleton')?.getAttribute('aria-label')).toBe('Chart is being generated');
    expect(generating.container.querySelector('.chart-view--error')).toBeNull();
    cleanup();

    const final = render(PageBody, { props: props({ body, agentWriting: false }) });
    expect(final.container.querySelector('.chart-skeleton')).toBeNull();
    expect(final.container.querySelector('.chart-view--error .chart-title')?.textContent).toBe('Chart incomplete');
    expect(final.container.textContent).toContain('ended before this chart finished generating');
  });

  it('names and caps invalid chart errors, with the raw fence behind a disclosure', () => {
    const duplicateKey = 'x'.repeat(2_000);
    const invalid = '{"' + duplicateKey + '":1,"' + duplicateKey + '":2}';
    const { container } = render(PageBody, { props: props({ body: fence('chart', invalid) }) });
    const error = container.querySelector('.widget-error-message')?.textContent ?? '';
    const details = container.querySelector('.widget-error-details') as HTMLDetailsElement | null;

    expect(container.querySelector('.page-chart')).toBeNull();
    expect(error).toContain('repeats the key');
    expect(new TextEncoder().encode(error).byteLength).toBeLessThanOrEqual(1024);
    expect(details?.open).toBe(false);
    expect(details?.querySelector('summary')?.textContent).toBe('Raw chart fence');
    expect(details?.querySelector('pre')?.textContent).toContain('\x60\x60\x60chart');
    expect(details?.querySelector('pre')?.textContent).toContain(duplicateKey);
  });

  it('renders a prompt card and dispatches its exact text to the callback', async () => {
    const onChatAboutPrompt = vi.fn();
    const promptText = 'Draft a short report about page analytics.';
    render(PageBody, { props: props({
      body: fence('prompt', promptText),
      onChatAboutPrompt
    }) });

    expect(screen.getByText('Prompt')).toBeTruthy();
    expect(screen.getByText(promptText)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Chat about this' }));
    expect(onChatAboutPrompt).toHaveBeenCalledWith(promptText);
  });

  it('addresses a checklist item after a chart fence by its line in the page body', () => {
    const body = ['# Title', '', fence('chart', chart), '', '- [ ] Task after the chart'].join('\n');
    const { container } = render(PageBody, { props: props({ body, lineOffset: 10 }) });
    const input = container.querySelector('input.page-task-item');

    expect(input?.getAttribute('data-task-line')).toBe('16');
    expect(input?.getAttribute('aria-label')).toBe('Task after the chart');
  });

  it('keeps a chart fence nested inside another fence as ordinary text', () => {
    const nested = ['~~~~markdown', '\x60\x60\x60chart', chart, '\x60\x60\x60', '~~~~'].join('\n');
    const segments = splitPageBodySegments(nested);
    const { container } = render(PageBody, { props: props({ body: nested }) });

    expect(segments.some(segment => segment.kind === 'chart')).toBe(false);
    expect(container.querySelector('.page-chart, .chart-view')).toBeNull();
    expect(container.textContent).toContain('Revenue');
  });
});
