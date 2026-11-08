import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import MessageBody from './MessageBody.svelte';

afterEach(() => cleanup());

const chart = '{"version":1,"type":"bar","title":"Revenue","x":{"key":"month"},"y":{"key":"revenue"},"data":{"values":[{"month":"Jan","revenue":10},{"month":"Feb","revenue":20}]}}';

function fence(raw = chart): string {
  return `\`\`\`chart\n${raw}\n\`\`\``;
}

describe('MessageBody', () => {
  it('renders prose, chart and prose in order without leaking the JSON', () => {
    const source = `Intro paragraph.\n\n${fence()}\n\nOutro paragraph.`;
    const { container } = render(MessageBody, { props: { source, messageId: 'message-1' } });

    const blocks = Array.from(container.querySelectorAll('.markdown, figure.chart-view'));
    expect(blocks[0].classList.contains('markdown')).toBe(true);
    expect(blocks[1].classList.contains('chart-view')).toBe(true);
    expect(blocks[2].classList.contains('markdown')).toBe(true);
    expect(blocks[0].textContent).toContain('Intro paragraph.');
    expect(blocks[2].textContent).toContain('Outro paragraph.');
    expect(container.textContent).not.toContain('"version"');
    expect(container.querySelector('.chart-title')?.textContent).toBe('Revenue');
  });

  it('does not remount a chart when a text delta leaves the fence unchanged', async () => {
    const source = `Intro.\n\n${fence()}\n\nOutro.`;
    const { container, rerender } = render(MessageBody, { props: { source, messageId: 'stable' } });
    const figure = container.querySelector('figure.chart-view');
    expect(figure).not.toBeNull();

    await rerender({ source: `${source} More text.`, messageId: 'stable' });
    expect(container.querySelector('figure.chart-view')).toBe(figure);
  });

  it('shows a skeleton while a chart fence is open', () => {
    const { container } = render(MessageBody, {
      props: { source: 'Start.\n\n```chart\n{"version":1', messageId: 'streaming', streaming: true }
    });
    expect(container.querySelector('.chart-skeleton')).not.toBeNull();
    expect(container.querySelector('figure.chart-view')).toBeNull();
  });

  it('shows an incomplete card instead of a skeleton once a run is final', () => {
    const { container } = render(MessageBody, {
      props: { source: 'Start.\n\n```chart\n{"version":1', messageId: 'interrupted' }
    });
    expect(container.querySelector('.chart-skeleton')).toBeNull();
    expect(container.querySelector('.chart-title')?.textContent).toBe('Chart incomplete');
    expect(container.textContent).toContain('ended before this chart finished');
  });

  it('keeps charts beyond the fourth as code blocks with a note', () => {
    const source = Array.from({ length: 5 }, () => fence()).join('\n\n');
    const { container } = render(MessageBody, { props: { source, messageId: 'many' } });

    expect(container.querySelectorAll('figure.chart-view')).toHaveLength(4);
    expect(container.querySelectorAll('.chart-overflow')).toHaveLength(1);
    expect(container.textContent).toContain('Only the first 4 interactive widgets in a message are rendered.');
    expect(container.querySelector('.chart-overflow')?.textContent).toContain('"version"');
  });

  it('keeps a closed ui fence as a native surface', () => {
    const ui = [
      '```ui',
      '{"version":"1.0","createSurface":{"surfaceId":"s1","catalogId":"eggui.native/1"}}',
      '{"version":"1.0","updateComponents":{"surfaceId":"s1","components":[{"id":"root","component":"Text","text":"Hello"}]}}',
      '```'
    ].join('\n');
    const { container } = render(MessageBody, { props: { source: ui, messageId: 'ui' } });
    expect(container.querySelector('.widget-surface')).not.toBeNull();
    expect(container.textContent).toContain('Hello');
  });

  it('shows a widget skeleton while streaming and an incomplete card once final', () => {
    const source = 'Start.\n\n```ui\n{"version":"1.0","createSurface":{"surfaceId":"s1"';
    const streaming = render(MessageBody, { props: { source, messageId: 'widget-stream', streaming: true } });
    expect(streaming.container.querySelector('.chart-skeleton')).not.toBeNull();
    cleanup();

    const final = render(MessageBody, { props: { source, messageId: 'widget-final' } });
    expect(final.container.querySelector('.chart-skeleton')).toBeNull();
    expect(final.container.textContent).toContain('Widget incomplete');
  });

  it('keeps the fifth widget fence as code with a note', () => {
    const ui = [
      '```ui',
      '{"version":"1.0","createSurface":{"surfaceId":"s1","catalogId":"eggui.native/1"}}',
      '{"version":"1.0","updateComponents":{"surfaceId":"s1","components":[{"id":"root","component":"Text","text":"Hello"}]}}',
      '```'
    ].join('\n');
    const source = Array.from({ length: 5 }, () => ui).join('\n\n');
    const { container } = render(MessageBody, { props: { source, messageId: 'widget-overflow' } });
    expect(container.querySelectorAll('.widget-surface')).toHaveLength(4);
    expect(container.querySelectorAll('.chart-overflow')).toHaveLength(1);
    expect(container.textContent).toContain('Only the first 4 interactive widgets');
  });

  it('keeps prose readable when a widget surface fails', () => {
    const source = 'Before.\n\n```ui\nnot json\n```\n\nAfter.';
    const { container } = render(MessageBody, { props: { source, messageId: 'widget-bad' } });
    expect(container.textContent).toContain('Before.');
    expect(container.textContent).toContain('After.');
    expect(container.querySelector('.widget-error')).not.toBeNull();
  });
});
