import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';
import ChartView from './ChartView.svelte';
import type { ChartType } from '../../chart-spec';
import { app } from '../../app-state.svelte';
import { clearAttachmentCacheForTests } from '../../data/attachment-cache';
import { chartWidgetIdentity } from '../../data/snapshot';
import { computeDataQuery } from '../../data/transform';

vi.mock('../../data/worker-client', () => ({ computeData: vi.fn() }));
import { computeData } from '../../data/worker-client';

const computeMock = vi.mocked(computeData);
// Vitest serves modules over an internal URL, so read the stylesheet from the
// package root that `npm --prefix web run test` runs in.
const appCss = readFileSync(`${process.cwd()}/src/app.css`, 'utf8');

beforeEach(() => {
  app.widgetSnapshots = {};
  app.messageDraft = '';
  computeMock.mockReset();
  clearAttachmentCacheForTests();
});

afterEach(() => {
  cleanup();
  app.widgetSnapshots = {};
  app.messageDraft = '';
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

type FixtureOverrides = Record<string, unknown>;

function spec(type: ChartType, overrides: FixtureOverrides = {}): Record<string, unknown> {
  const values = type === 'scatter'
    ? [{ month: 1, revenue: 10 }, { month: 2, revenue: 20 }, { month: 3, revenue: 15 }]
    : [{ month: 'Jan', revenue: 120 }, { month: 'Feb', revenue: 90 }, { month: 'Mar', revenue: 140 }];
  return {
    version: 1,
    type,
    title: 'Revenue by month',
    subtitle: 'Fixture data',
    x: { key: 'month', label: 'Month', ...(type === 'scatter' ? { type: 'number' } : {}) },
    y: { key: 'revenue', label: 'Revenue', format: 'currency' },
    data: { values },
    ...overrides
  };
}

function raw(type: ChartType, overrides: FixtureOverrides = {}): string {
  return JSON.stringify(spec(type, overrides));
}

const allTypes: ChartType[] = ['bar', 'line', 'area', 'scatter', 'pie', 'donut'];

describe('ChartView', () => {
  it.each(allTypes)('renders a %s chart with a figure, image label and data table', type => {
    const { container } = render(ChartView, { props: { raw: raw(type), locale: 'en-US' } });

    expect(container.querySelector('figure.chart-view')).not.toBeNull();
    expect(container.querySelector('figcaption .chart-title')?.textContent).toBe('Revenue by month');
    expect(container.querySelector('figcaption .chart-kicker')?.textContent).toContain('chart');

    const image = container.querySelector('[role="img"]');
    expect(image).not.toBeNull();
    expect(image?.getAttribute('aria-label')).toContain('chart titled "Revenue by month"');
    if (type === 'pie' || type === 'donut') {
      expect(image?.getAttribute('aria-label')).toContain('3 slices');
    } else {
      expect(image?.getAttribute('aria-label')).toContain('3 points');
    }
    expect(image?.getAttribute('tabindex')).toBe('0');

    expect(container.querySelector('svg')).not.toBeNull();
    expect(container.querySelector('table.chart-table')).not.toBeNull();
    expect(container.querySelector('details.chart-table-toggle summary')?.textContent).toContain('Data table');
    expect(container.querySelectorAll('figcaption button[aria-label="Copy data"]')).toHaveLength(1);
    expect(container.querySelectorAll('figcaption button[aria-label="Copy chart spec"]')).toHaveLength(1);
    expect(container.querySelector('.chart-toolbar')).toBeNull();
    expect(container.textContent).not.toContain('Copy full data');
    expect(container.querySelector('[style]')).toBeNull();
    expect(container.querySelectorAll('[style]')).toHaveLength(0);
  });

  it('caps a pie at 12 slices including Other and toggles slices', async () => {
    const values = Array.from({ length: 13 }, (_, index) => ({ month: `Slice ${index + 1}`, revenue: index + 1 }));
    const { container } = render(ChartView, {
      props: { raw: raw('pie', { data: { values } }), locale: 'en-US' }
    });

    expect(container.querySelectorAll('path.chart-slice')).toHaveLength(12);
    expect(container.querySelector('.chart-legend')?.textContent).toContain('Other');
    expect(container.querySelectorAll('tbody tr')).toHaveLength(13);
    expect(container.querySelector('table caption')?.textContent).toContain('13 rows');

    const legendButtons = Array.from(container.querySelectorAll<HTMLButtonElement>('button.chart-legend-item'));
    expect(legendButtons).toHaveLength(12);
    await fireEvent.click(legendButtons[0]);
    expect(legendButtons[0].getAttribute('aria-pressed')).toBe('false');
    expect(container.querySelectorAll('path.chart-slice')).toHaveLength(11);
  });

  it('renders stacked bars and toggles a series from the legend', async () => {
    const series = [
      { key: 'revenue', name: 'Revenue' },
      { key: 'cost', name: 'Cost' }
    ];
    const values = [
      { month: 'Jan', revenue: 10, cost: 4 },
      { month: 'Feb', revenue: 8, cost: 3 },
      { month: 'Mar', revenue: 12, cost: 5 }
    ];
    const { container, getAllByRole } = render(ChartView, {
      props: {
        raw: raw('bar', { series, y: undefined, options: { stacked: true }, data: { values } }),
        locale: 'en-US'
      }
    });

    expect(container.querySelectorAll('rect.chart-bar')).toHaveLength(6);
    const legendButtons = getAllByRole('button').filter(button => button.classList.contains('chart-legend-item'));
    expect(legendButtons).toHaveLength(2);
    expect(legendButtons[0].getAttribute('aria-pressed')).toBe('true');
    await fireEvent.click(legendButtons[0]);
    expect(legendButtons[0].getAttribute('aria-pressed')).toBe('false');
    expect(container.querySelectorAll('rect.chart-bar')).toHaveLength(3);
  });

  it('renders a single row as one mark for bar, line and pie', () => {
    const values = [{ month: 'Jan', revenue: 42 }];
    const bar = render(ChartView, {
      props: { raw: raw('bar', { data: { values } }), locale: 'en-US' }
    });
    expect(bar.container.querySelectorAll('rect.chart-bar')).toHaveLength(1);
    cleanup();

    const line = render(ChartView, {
      props: { raw: raw('line', { data: { values } }), locale: 'en-US' }
    });
    expect(line.container.querySelectorAll('circle.chart-dot').length).toBeGreaterThan(0);
    cleanup();

    const pie = render(ChartView, {
      props: { raw: raw('pie', { data: { values } }), locale: 'en-US' }
    });
    expect(pie.container.querySelectorAll('path.chart-slice')).toHaveLength(1);
  });

  it('renders horizontal bars and safe all-negative and all-zero axes', () => {
    const horizontal = render(ChartView, {
      props: { raw: raw('bar', { options: { horizontal: true } }), locale: 'en-US' }
    });
    expect(horizontal.container.querySelectorAll('rect.chart-bar')).toHaveLength(3);
    cleanup();

    const negative = render(ChartView, {
      props: {
        raw: raw('line', { data: { values: [{ month: 'Jan', revenue: -10 }, { month: 'Feb', revenue: -20 }] } }),
        locale: 'en-US'
      }
    });
    expect(negative.container.querySelector('svg')).not.toBeNull();
    expect(negative.container.querySelector('.chart-empty')).toBeNull();
    cleanup();

    const zero = render(ChartView, {
      props: {
        raw: raw('bar', { data: { values: [{ month: 'Jan', revenue: 0 }, { month: 'Feb', revenue: 0 }] } }),
        locale: 'en-US'
      }
    });
    expect(zero.container.querySelectorAll('rect.chart-bar')).toHaveLength(2);
    expect(zero.container.textContent).toContain('0');
  });

  it('shows a readable no-data state', () => {
    const values = [
      { month: 'Jan', revenue: null },
      { month: 'Feb', revenue: null }
    ];
    const { container } = render(ChartView, {
      props: { raw: raw('line', { data: { values } }), locale: 'en-US' }
    });
    expect(container.querySelector('.chart-empty')?.textContent).toContain('No data to display');
    expect(container.querySelector('table')).not.toBeNull();
  });

  it('renders a 2,000-point line chart without a timeout', () => {
    const values = Array.from({ length: 2_000 }, (_, index) => ({
      month: index,
      revenue: Math.round(Math.sin(index / 24) * 100)
    }));
    const started = performance.now();
    const { container } = render(ChartView, {
      props: { raw: raw('line', { data: { values } }), locale: 'en-US' }
    });
    const elapsed = performance.now() - started;
    expect(container.querySelectorAll('path.chart-line').length).toBe(1);
    expect(container.querySelectorAll('tbody tr')).toHaveLength(200);
    expect(container.querySelector('table caption')?.textContent).toContain('first 200 of 2,000');
    expect(elapsed).toBeLessThan(4_000);
  });

  it('keeps HTML-like titles as text', () => {
    const { container } = render(ChartView, {
      props: { raw: raw('bar', { title: '<img src=x onerror=alert(1)>' }), locale: 'en-US' }
    });
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('.chart-title')?.textContent).toBe('<img src=x onerror=alert(1)>');
  });

  it('shows a hover tooltip for the active category', async () => {
    const { container } = render(ChartView, { props: { raw: raw('bar'), locale: 'en-US' } });
    const bands = container.querySelectorAll('rect.chart-band');
    expect(bands.length).toBeGreaterThan(1);
    await fireEvent.pointerEnter(bands[1]);
    const tip = container.querySelector('.chart-tip');
    expect(tip?.textContent).toContain('Feb');
    expect(tip?.textContent).toContain('Revenue');
  });


  const queryRaw = JSON.stringify({
    version: 1,
    type: 'bar',
    title: 'Revenue by region',
    x: { key: 'region', label: 'Region' },
    y: { key: 'revenue', label: 'Revenue', format: 'currency' },
    series: [{ key: 'revenue', name: 'Revenue' }],
    data: {
      query: {
        version: 1,
        source: { attachment_id: 'attachment_1' },
        group_by: ['region'],
        aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }]
      }
    }
  });
  const attachments = [{ attachment_id: 'attachment_1', name: 'sales.csv', media_type: 'text/plain', bytes: 40 }];
  function mockComputation() {
    computeMock.mockImplementation(async (bytes, dataQuery, format) => computeDataQuery(bytes, dataQuery, format));
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      arrayBuffer: async () => new TextEncoder().encode('region,revenue\nEast,10\nWest,20').buffer as ArrayBuffer
    } as Response));
  }

  it('computes a data.query chart, labels the source and renders the table', async () => {
    mockComputation();
    const { container } = render(ChartView, {
      props: {
        raw: queryRaw,
        locale: 'en-US',
        messageId: 'message-1',
        attachments,
        fenceIndex: 0
      }
    });

    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    expect(container.textContent).toContain('Source: sales.csv · computed locally');
    expect(container.textContent).toContain('East');
    expect(container.querySelector('table.chart-table')).not.toBeNull();
    expect(container.textContent).toContain('View query');
    expect(container.textContent).toContain('"attachment_id"');
    expect(computeMock).toHaveBeenCalledWith(expect.anything(), expect.anything(), 'csv');
  });

  it('prefers a matching snapshot without fetching or computing', async () => {
    const identity = chartWidgetIdentity(0, queryRaw);
    app.widgetSnapshots = {
      [`message-2:${identity.widget_id}`]: {
        message_id: 'message-2',
        widget_id: identity.widget_id,
        spec_sha256: identity.spec_sha256,
        columns: ['region', 'revenue'],
        rows: [{ region: 'Saved', revenue: 5 }],
        row_count: 1,
        truncated: false,
        computed_at_ms: 1
      }
    };
    const fetchSpy = vi.fn();
    vi.stubGlobal('fetch', fetchSpy);
    const { container } = render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-2', attachments: [], fenceIndex: 0 }
    });
    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    expect(container.textContent).toContain('Saved');
    expect(fetchSpy).not.toHaveBeenCalled();
    expect(computeMock).not.toHaveBeenCalled();
  });

  it('ignores a stale snapshot and reports a missing source', async () => {
    const identity = chartWidgetIdentity(0, queryRaw);
    app.widgetSnapshots = {
      [`message-3:${identity.widget_id}`]: {
        message_id: 'message-3',
        widget_id: identity.widget_id,
        spec_sha256: 'b'.repeat(64),
        columns: ['region', 'revenue'],
        rows: [{ region: 'Stale', revenue: 1 }],
        row_count: 1,
        truncated: false,
        computed_at_ms: 1
      }
    };
    const { container } = render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-3', attachments: [], fenceIndex: 0 }
    });
    await waitFor(() => expect(container.querySelector('.chart-data-error')).not.toBeNull());
    expect(container.textContent).toContain('Data source unavailable.');
    expect(container.textContent).not.toContain('Stale');
    cleanup();

    mockComputation();
    const recovered = render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-3', attachments, fenceIndex: 0 }
    });
    await waitFor(() => expect(recovered.container.querySelector('.chart-svg')).not.toBeNull());
    expect(computeMock).toHaveBeenCalled();
    expect(recovered.container.textContent).toContain('Source: sales.csv');
  });

  it('writes a snapshot only when the message is committed and snapshots are allowed', async () => {
    mockComputation();
    const writeSpy = vi.spyOn(app, 'writeWidgetSnapshot').mockResolvedValue(undefined);
    render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-4', attachments, fenceIndex: 0, allowSnapshot: true }
    });
    await waitFor(() => expect(writeSpy).toHaveBeenCalledTimes(1));
    cleanup();

    mockComputation();
    render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-5', attachments, fenceIndex: 0, allowSnapshot: false }
    });
    await new Promise(resolve => setTimeout(resolve, 30));
    expect(writeSpy).toHaveBeenCalledTimes(1);
  });

  it('fails only the chart when the worker rejects', async () => {
    computeMock.mockRejectedValue(new Error('Aggregate column contains a non-number value.'));
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true,
      status: 200,
      arrayBuffer: async () => new ArrayBuffer(8)
    } as Response));
    const { container } = render(ChartView, {
      props: { raw: queryRaw, locale: 'en-US', messageId: 'message-6', attachments, fenceIndex: 0 }
    });
    await waitFor(() => expect(container.querySelector('.chart-data-error')).not.toBeNull());
    expect(container.textContent).toContain('Aggregate column contains a non-number value.');
    expect(container.querySelector('.chart-title')?.textContent).toBe('Revenue by region');
  });


  it('fails only the chart for an invalid data.query spec', () => {
    const invalid = JSON.stringify({
      version: 1,
      type: 'bar',
      title: 'Bad query',
      x: { key: 'region' },
      y: { key: 'revenue' },
      data: { query: { version: 1, source: { attachment_id: 'attachment_1' }, filter: [{ column: 'region', op: 'like', value: 'West' }] } }
    });
    const { container } = render(ChartView, { props: { raw: invalid, locale: 'en-US' } });
    expect(container.querySelector('.chart-view--error')).not.toBeNull();
    expect(container.textContent?.toLowerCase()).toContain('unsupported op');
    expect(computeMock).not.toHaveBeenCalled();
  });

  it('announces keyboard point navigation through the live region', async () => {
    const { container, getByRole } = render(ChartView, { props: { raw: raw('bar'), locale: 'en-US' } });
    const image = getByRole('img');
    await fireEvent.focus(image);
    await fireEvent.keyDown(image, { key: 'ArrowRight' });
    expect(container.querySelector('.chart-live')?.textContent).toContain('Feb');
    expect(container.querySelector('.chart-live')?.textContent).toContain('Revenue: $90');

    await fireEvent.keyDown(image, { key: 'ArrowLeft' });
    expect(container.querySelector('.chart-live')?.textContent).toContain('Jan');
  });

  it('fails only the segment for a malformed spec and can be dismissed', async () => {
    const { container, getByRole } = render(ChartView, {
      props: { raw: '{"version":1,"type":"bar"}', locale: 'en-US' }
    });
    expect(container.querySelector('.chart-view--error')).not.toBeNull();
    expect(container.textContent).toContain('Chart unavailable');
    expect(container.textContent).toContain('title');

    await fireEvent.click(getByRole('button', { name: 'Dismiss' }));
    expect(container.textContent).toContain('Chart omitted.');
    expect(container.querySelector('.chart-title')).toBeNull();
  });

  it('renders exactly one copy and one copy-spec control per chart', () => {
    const { container, getByRole } = render(ChartView, { props: { raw: raw('bar'), locale: 'en-US' } });
    expect(getByRole('button', { name: 'Copy data' })).toBeTruthy();
    expect(getByRole('button', { name: 'Copy chart spec' })).toBeTruthy();
    expect(container.querySelectorAll('button[aria-label="Copy data"]')).toHaveLength(1);
    expect(container.querySelectorAll('button[aria-label="Copy chart spec"]')).toHaveLength(1);
  });

  it('copies the full TSV with headers and every row, not the display subset', async () => {
    const copy = vi.spyOn(app, 'copyMessage').mockResolvedValue(undefined);
    const values = Array.from({ length: 300 }, (_, index) => ({ month: `M${index}`, revenue: index }));
    const { container, getByRole } = render(ChartView, {
      props: { raw: raw('bar', { data: { values } }), locale: 'en-US' }
    });
    expect(container.querySelectorAll('tbody tr')).toHaveLength(200);

    await fireEvent.click(getByRole('button', { name: 'Copy data' }));
    expect(copy).toHaveBeenCalledTimes(1);
    const lines = copy.mock.calls[0][0].split('\n');
    expect(lines).toHaveLength(301);
    expect(lines[0]).toBe('Month\tRevenue');
    expect(lines[1]).toBe('M0\t0');
    expect(lines[300]).toBe('M299\t299');
  });

  it('copies the raw spec from the same action surface', async () => {
    const copy = vi.spyOn(app, 'copyMessage').mockResolvedValue(undefined);
    const source = raw('line');
    const { getByRole } = render(ChartView, { props: { raw: source, locale: 'en-US' } });
    await fireEvent.click(getByRole('button', { name: 'Copy chart spec' }));
    expect(copy).toHaveBeenCalledWith(source.trim());
  });

  it('keeps error recovery actions visible and never offers copy-data there', () => {
    const { container, getByRole } = render(ChartView, {
      props: { raw: '{"version":1,"type":"bar"}', locale: 'en-US' }
    });
    const actions = container.querySelector('.chart-view--error .chart-actions');
    expect(actions?.classList.contains('chart-actions--always')).toBe(true);
    expect(getByRole('button', { name: 'Copy chart spec' })).toBeTruthy();
    expect(getByRole('button', { name: 'Dismiss' })).toBeTruthy();
    expect(container.querySelector('button[aria-label="Copy data"]')).toBeNull();
  });

  it('reveals chart actions on hover and focus and always on touch or narrow screens', () => {
    expect(appCss).toMatch(/\.chart-view:hover \.chart-actions/);
    expect(appCss).toMatch(/\.chart-view:focus-within \.chart-actions/);
    expect(appCss).toMatch(/@media \(hover: none\), \(max-width: 720px\) \{\s*\.chart-actions \{\s*opacity: 1;/);
    expect(appCss).toMatch(/@media \(pointer: coarse\) \{\s*\.chart-actions \.btn \{\s*width: 44px;/);
    expect(appCss).toContain('.chart-actions .btn {\n  width: 32px;');
    expect(appCss).not.toContain('.chart-toolbar');
    expect(appCss).not.toContain('.chart-table-actions');
  });
});

describe('series encoding', () => {
  const series = [
    { key: 'revenue', name: 'Revenue' },
    { key: 'cost', name: 'Cost' }
  ];
  const values = [
    { month: 'Jan', revenue: 10, cost: 4 },
    { month: 'Feb', revenue: 8, cost: 3 },
    { month: 'Mar', revenue: 12, cost: 5 }
  ];
  const twoSeries = (type: ChartType) =>
    raw(type, { series, y: undefined, data: { values } });

  it('gives a bar legend the same hatch angle and colors as the plot', () => {
    const { container, getByRole } = render(ChartView, {
      props: { raw: twoSeries('bar'), locale: 'en-US' }
    });
    const plotPatterns = Array.from(container.querySelectorAll('.chart-svg pattern'));
    const legendPatterns = Array.from(container.querySelectorAll('.chart-legend pattern'));
    expect(plotPatterns).toHaveLength(2);
    expect(legendPatterns).toHaveLength(2);
    expect(legendPatterns.map(pattern => pattern.getAttribute('patternTransform')))
      .toEqual(plotPatterns.map(pattern => pattern.getAttribute('patternTransform')));
    expect(legendPatterns[0].getAttribute('patternTransform')).toBe('rotate(30)');
    expect(legendPatterns[1].getAttribute('patternTransform')).toBe('rotate(51)');
    expect(legendPatterns[0].getAttribute('width')).toBe('6');
    expect(legendPatterns[0].getAttribute('height')).toBe('6');
    expect(legendPatterns[0].querySelector('.chart-pattern-bg')?.getAttribute('class')).toContain('chart-color-1');
    expect(legendPatterns[0].querySelector('.chart-pattern-line')).not.toBeNull();

    // Series remain identifiable without color: the name is the button text.
    expect(getByRole('button', { name: /Revenue/ })).toBeTruthy();
    expect(getByRole('button', { name: /Cost/ })).toBeTruthy();
  });

  it('keeps line and dot swatches for line and scatter and hatches areas', () => {
    const line = render(ChartView, { props: { raw: twoSeries('line'), locale: 'en-US' } });
    expect(line.container.querySelectorAll('.chart-legend .chart-swatch--line')).toHaveLength(2);
    expect(line.container.querySelectorAll('.chart-legend pattern')).toHaveLength(0);
    cleanup();

    const scatter = render(ChartView, { props: { raw: raw('scatter'), locale: 'en-US' } });
    expect(scatter.container.querySelectorAll('.chart-legend .chart-swatch--dot')).toHaveLength(1);
    cleanup();

    const area = render(ChartView, { props: { raw: twoSeries('area'), locale: 'en-US' } });
    const swatches = Array.from(area.container.querySelectorAll('.chart-legend .chart-swatch-svg'));
    expect(swatches).toHaveLength(2);
    for (const swatch of swatches) {
      expect(swatch.querySelector('pattern')).not.toBeNull();
      expect(swatch.querySelector('.chart-swatch-line')).not.toBeNull();
    }
  });

  it('fills every pie slice and pie legend from its own hatch pattern', () => {
    const { container } = render(ChartView, { props: { raw: raw('pie'), locale: 'en-US' } });
    const slices = Array.from(container.querySelectorAll('path.chart-slice'));
    expect(slices).toHaveLength(3);
    const ids = slices.map(slice => {
      const match = /^url\(#(.+)\)$/.exec(slice.getAttribute('fill') ?? '');
      expect(match).not.toBeNull();
      return (match as RegExpExecArray)[1];
    });
    expect(new Set(ids).size).toBe(3);
    for (const id of ids) {
      const pattern = container.querySelector(`pattern[id="${id}"]`);
      expect(pattern).not.toBeNull();
      expect(pattern?.querySelector('.chart-pattern-bg')).not.toBeNull();
      expect(pattern?.querySelector('.chart-pattern-line')).not.toBeNull();
    }
    expect(container.querySelectorAll('.chart-legend pattern')).toHaveLength(3);
  });

  it('collapses patterns to system colors under forced colors', () => {
    const forced = appCss.slice(appCss.indexOf('@media (forced-colors: active) {'));
    expect(forced).toContain('.chart-pattern-bg {');
    expect(forced).toContain('fill: Canvas;');
    expect(forced).toContain('.chart-pattern-line {');
    expect(forced).toContain('stroke: CanvasText;');
    expect(forced).toContain('.chart-slice {');
  });

  describe('Ask about this', () => {
    const feedbackQuery = JSON.stringify({
      version: 1,
      type: 'bar',
      title: 'Revenue by region',
      x: { key: 'region', label: 'Region' },
      y: { key: 'revenue', label: 'Revenue', format: 'currency' },
      series: [{ key: 'revenue', name: 'Revenue' }],
      data: {
        query: {
          version: 1,
          source: { attachment_id: 'attachment_1' },
          group_by: ['region'],
          aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }]
        }
      }
    });
    const feedbackAttachments = [
      { attachment_id: 'attachment_1', name: 'sales.csv', media_type: 'text/plain', bytes: 40 }
    ];

    function composer(): HTMLTextAreaElement {
      const textarea = document.createElement('textarea');
      textarea.id = 'message-draft';
      document.body.appendChild(textarea);
      textarea.focus();
      return textarea;
    }

    it('inserts one editable parse-error draft without creating a run', async () => {
      const textarea = composer();
      const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
      const invalid = '{"version":1,"type":"bar"}';
      const { container, getByRole } = render(ChartView, {
        props: { raw: invalid, locale: 'en-US' }
      });
      expect(container.querySelector('.chart-view--error')).not.toBeNull();

      await fireEvent.click(getByRole('button', { name: 'Ask about this' }));
      await waitFor(() => expect(document.activeElement).toBe(textarea));
      const draft = app.messageDraft;
      expect(draft.split('The chart failed with:')).toHaveLength(2);
      expect(draft).toContain('Chart spec:\n```chart\n');
      expect(draft).toContain(invalid);
      expect(draft).toContain('Please correct the chart.');
      expect(sendSpy).not.toHaveBeenCalled();
      textarea.remove();
    });

    it('appends to an existing draft with two newlines', async () => {
      const textarea = composer();
      app.messageDraft = 'Existing note';
      textarea.value = app.messageDraft;
      textarea.setSelectionRange(0, 0);
      const { getByRole } = render(ChartView, {
        props: { raw: '{"version":1,"type":"bar"}', locale: 'en-US' }
      });

      await fireEvent.click(getByRole('button', { name: 'Ask about this' }));
      await waitFor(() => expect(document.activeElement).toBe(textarea));
      expect(app.messageDraft.startsWith('Existing note\n\nThe chart failed with:')).toBe(true);
      expect(app.messageDraft.split('The chart failed with:')).toHaveLength(2);
      textarea.remove();
    });

    it('inserts a bounded query-error block with the source name and no attachment bytes', async () => {
      const textarea = composer();
      const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
      computeMock.mockRejectedValue(new Error('Aggregate column contains a non-number value.'));
      vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
        ok: true,
        status: 200,
        arrayBuffer: async () => new TextEncoder().encode('region,revenue\nEast,10\nWest,20').buffer as ArrayBuffer
      } as Response));
      const { container, getByRole } = render(ChartView, {
        props: { raw: feedbackQuery, locale: 'en-US', messageId: 'ask-query-error', attachments: feedbackAttachments, fenceIndex: 0 }
      });
      await waitFor(() => expect(container.querySelector('.chart-data-error')).not.toBeNull());

      await fireEvent.click(getByRole('button', { name: 'Ask about this' }));
      await waitFor(() => expect(document.activeElement).toBe(textarea));
      const draft = app.messageDraft;
      expect(draft.split('The chart query failed with:')).toHaveLength(2);
      expect(draft).toContain('Aggregate column contains a non-number value.');
      expect(draft).toContain('Source: sales.csv');
      expect(draft).toContain('"attachment_id":"attachment_1"');
      expect(draft).toContain('Please correct the query.');
      expect(draft).not.toContain('region,revenue');
      expect(draft).not.toContain('East,10');
      expect(sendSpy).not.toHaveBeenCalled();
      textarea.remove();
    });

    it('inserts a bounded empty-result block with the query JSON', async () => {
      const textarea = composer();
      const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
      computeMock.mockResolvedValue({ columns: ['region', 'revenue'], rows: [], row_count: 0, truncated: false, warnings: [] });
      vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
        ok: true,
        status: 200,
        arrayBuffer: async () => new ArrayBuffer(8)
      } as Response));
      const { container, getByRole } = render(ChartView, {
        props: { raw: feedbackQuery, locale: 'en-US', messageId: 'ask-empty', attachments: feedbackAttachments, fenceIndex: 0 }
      });
      await waitFor(() => expect(container.querySelector('.chart-feedback-row')).not.toBeNull());
      expect(container.textContent).toContain('The query returned no rows.');

      await fireEvent.click(getByRole('button', { name: 'Ask about this' }));
      await waitFor(() => expect(document.activeElement).toBe(textarea));
      const draft = app.messageDraft;
      expect(draft.split('The chart query returned no rows.')).toHaveLength(2);
      expect(draft).toContain('Source: sales.csv');
      expect(draft).toContain('"attachment_id":"attachment_1"');
      expect(draft).toContain('Please correct the query.');
      expect(sendSpy).not.toHaveBeenCalled();
      textarea.remove();
    });

    it('truncates an oversized spec to the 4 KiB insertion bound', async () => {
      const textarea = composer();
      const oversized = `{"version":1,"type":"bar","title":"${'x'.repeat(5_000)}`;
      const { getByRole } = render(ChartView, {
        props: { raw: oversized, locale: 'en-US' }
      });

      await fireEvent.click(getByRole('button', { name: 'Ask about this' }));
      await waitFor(() => expect(document.activeElement).toBe(textarea));
      const draft = app.messageDraft;
      expect(new TextEncoder().encode(draft).byteLength).toBeLessThanOrEqual(4 * 1024);
      expect(draft).not.toContain('x'.repeat(3_000));
      expect(draft).toContain('x'.repeat(1_900));
      textarea.remove();
    });
  });
});
