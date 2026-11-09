import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, waitFor } from '@testing-library/svelte';
import WidgetSurface from './WidgetSurface.svelte';
import MessageBody from '../chat/MessageBody.svelte';
import { app } from '../../app-state.svelte';
import { clearAttachmentCacheForTests } from '../../data/attachment-cache';
import { chartComponentIdentity, chartWidgetIdentity } from '../../data/snapshot';
import { computeDataQuery } from '../../data/transform';

vi.mock('../../data/worker-client', () => ({ computeData: vi.fn() }));
import { computeData } from '../../data/worker-client';

const computeMock = vi.mocked(computeData);

beforeEach(() => {
  app.widgetSnapshots = {};
  computeMock.mockReset();
  computeMock.mockImplementation(async (bytes, dataQuery, format) =>
    computeDataQuery(bytes, dataQuery, format)
  );
  clearAttachmentCacheForTests();
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
    ok: true,
    status: 200,
    arrayBuffer: async () => new TextEncoder().encode('region,revenue\nEast,10\nWest,20').buffer as ArrayBuffer
  } as Response));
});

afterEach(() => {
  cleanup();
  app.widgetSnapshots = {};
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const querySpec = {
  version: 1,
  type: 'bar',
  title: 'Widget revenue',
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
};

const attachments = [
  { attachment_id: 'attachment_1', name: 'sales.csv', media_type: 'text/plain', bytes: 40 }
];

function uiSurface(componentId = 'chart'): string {
  return [
    '```ui',
    JSON.stringify({
      version: '1.0',
      createSurface: { surfaceId: 'surface-1', catalogId: 'eggui.native/1' }
    }),
    JSON.stringify({
      version: '1.0',
      updateComponents: {
        surfaceId: 'surface-1',
        components: [{ id: componentId, component: 'Chart', spec: querySpec }]
      }
    }),
    '```'
  ].join('\n');
}

function identityFor(componentId = 'chart', messageId = 'message-1') {
  return chartComponentIdentity(0, 'surface-1', componentId, JSON.stringify(querySpec));
}

describe('WidgetSurface chart snapshots', () => {
  it('writes a snapshot for a ui Chart with the component-derived identity', async () => {
    const write = vi.spyOn(app, 'writeWidgetSnapshot').mockResolvedValue(undefined);
    const identity = identityFor();
    const { container } = render(WidgetSurface, {
      props: {
        raw: uiSurface(),
        messageId: 'message-1',
        attachments,
        fenceIndex: 0,
        allowSnapshot: true
      }
    });

    await waitFor(() => expect(write).toHaveBeenCalledTimes(1));
    const [messageId, input] = write.mock.calls[0];
    expect(messageId).toBe('message-1');
    expect(input.widget_id).toBe(identity.widget_id);
    expect(input.spec_sha256).toBe(identity.spec_sha256);
    expect(input.rows).toEqual([
      { region: 'East', revenue: 10 },
      { region: 'West', revenue: 20 }
    ]);
    expect(container.textContent).toContain('East');
  });

  it('does not write when the message is still streaming', async () => {
    const write = vi.spyOn(app, 'writeWidgetSnapshot').mockResolvedValue(undefined);
    const { container } = render(WidgetSurface, {
      props: {
        raw: uiSurface(),
        messageId: 'message-live',
        attachments,
        fenceIndex: 0,
        allowSnapshot: false
      }
    });

    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    await new Promise(resolve => setTimeout(resolve, 20));
    expect(write).not.toHaveBeenCalled();
  });

  it('renders from the stored snapshot on mount instead of recomputing', async () => {
    const identity = identityFor('chart', 'message-reload');
    app.widgetSnapshots = {
      [`message-reload:${identity.widget_id}`]: {
        message_id: 'message-reload',
        widget_id: identity.widget_id,
        spec_sha256: identity.spec_sha256,
        columns: ['region', 'revenue'],
        rows: [{ region: 'Reloaded', revenue: 7 }],
        row_count: 1,
        truncated: false,
        computed_at_ms: 1
      }
    };
    const { container } = render(WidgetSurface, {
      props: {
        raw: uiSurface(),
        messageId: 'message-reload',
        attachments,
        fenceIndex: 0,
        allowSnapshot: true
      }
    });

    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    expect(container.textContent).toContain('Reloaded');
    expect(computeMock).not.toHaveBeenCalled();
    expect(container.textContent).toContain('Showing a saved local result.');
  });

  it('renders an imported snapshot with the source attachment removed', async () => {
    const identity = identityFor('chart', 'message-2');
    app.widgetSnapshots = {
      [`message-2:${identity.widget_id}`]: {
        message_id: 'message-2',
        widget_id: identity.widget_id,
        spec_sha256: identity.spec_sha256,
        columns: ['region', 'revenue'],
        rows: [{ region: 'Saved by export', revenue: 5 }],
        row_count: 1,
        truncated: false,
        computed_at_ms: 1
      }
    };
    const fetchSpy = vi.fn();
    vi.stubGlobal('fetch', fetchSpy);
    const { container } = render(WidgetSurface, {
      props: {
        raw: uiSurface(),
        messageId: 'message-2',
        attachments: [],
        fenceIndex: 0,
        allowSnapshot: false
      }
    });

    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    expect(container.textContent).toContain('Saved by export');
    expect(computeMock).not.toHaveBeenCalled();
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it('does not reuse a chart fence snapshot for a ui chart', async () => {
    // A snapshot written for the chart fence at index 0 must not render under
    // a ui component at the same fence index.
    const fenceIdentity = chartWidgetIdentity(0, JSON.stringify(querySpec));
    app.widgetSnapshots = {
      [`message-3:${fenceIdentity.widget_id}`]: {
        message_id: 'message-3',
        widget_id: fenceIdentity.widget_id,
        spec_sha256: fenceIdentity.spec_sha256,
        columns: ['region', 'revenue'],
        rows: [{ region: 'Wrong', revenue: 1 }],
        row_count: 1,
        truncated: false,
        computed_at_ms: 1
      }
    };
    const write = vi.spyOn(app, 'writeWidgetSnapshot').mockResolvedValue(undefined);
    const { container } = render(WidgetSurface, {
      props: {
        raw: uiSurface('other'),
        messageId: 'message-3',
        attachments,
        fenceIndex: 0,
        allowSnapshot: true
      }
    });

    await waitFor(() => expect(container.querySelector('.chart-svg')).not.toBeNull());
    expect(container.textContent).not.toContain('Wrong');
    await waitFor(() => expect(write).toHaveBeenCalledTimes(1));
    expect(write.mock.calls[0][1].widget_id).toBe(identityFor('other', 'message-3').widget_id);
  });
});

describe('MessageBody widget snapshot threading', () => {
  it('uses the per-kind ui fence index, not the interactive ordinal', async () => {
    const textSurface = [
      '```ui',
      JSON.stringify({
        version: '1.0',
        createSurface: { surfaceId: 'surface-0', catalogId: 'eggui.native/1' }
      }),
      JSON.stringify({
        version: '1.0',
        updateComponents: {
          surfaceId: 'surface-0',
          components: [{ id: 'root', component: 'Text', text: 'First widget' }]
        }
      }),
      '```'
    ].join('\n');
    // A chart fence before the ui fences shifts the interactive ordinal to 2
    // while the `ui` kind index stays 1.
    const inlineChart = [
      '```chart',
      JSON.stringify({
        version: 1,
        type: 'bar',
        title: 'Inline',
        x: { key: 'm' },
        series: [{ key: 'v' }],
        data: { values: [{ m: 'A', v: 1 }] }
      }),
      '```'
    ].join('\n');
    const write = vi.spyOn(app, 'writeWidgetSnapshot').mockResolvedValue(undefined);
    render(MessageBody, {
      props: {
        source: `Intro.\n\n${inlineChart}\n\n${textSurface}\n\n${uiSurface()}\n\nOutro.`,
        messageId: 'message-index',
        attachments,
        allowSnapshot: true
      }
    });

    await waitFor(() => expect(write).toHaveBeenCalledTimes(1));
    expect(write.mock.calls[0][1].widget_id).toBe(
      chartComponentIdentity(1, 'surface-1', 'chart', JSON.stringify(querySpec)).widget_id
    );
  });
});
