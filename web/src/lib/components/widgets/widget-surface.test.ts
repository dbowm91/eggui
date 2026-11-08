import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import WidgetSurface from './WidgetSurface.svelte';
import WidgetSurfaceView from './WidgetSurfaceView.svelte';
import { parseA2UI } from '../../widgets/a2ui';
import { app } from '../../app-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import type { Conversation } from '../../api';

const conversation: Conversation = {
  id: 'conv-widget',
  title: 'Widget chat',
  created_at_ms: 1,
  updated_at_ms: 1,
  selected_branch_id: 'branch',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null
};

beforeAll(() => {
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    callback(0);
    return 0;
  });
  vi.stubGlobal('cancelAnimationFrame', () => {});
});

afterEach(() => {
  cleanup();
  confirmDialog.cancel();
  app.messageDraft = '';
  vi.restoreAllMocks();
});

function widget(components: unknown[], dataModel: Record<string, unknown> = {}): string {
  return [
    JSON.stringify({
      version: '1.0',
      createSurface: { surfaceId: 's1', catalogId: 'eggui.native/1', dataModel }
    }),
    JSON.stringify({ version: '1.0', updateComponents: { surfaceId: 's1', components } })
  ].join('\n');
}

function dashboard(): string {
  return widget([
    { id: 'root', component: 'Column', children: ['heading', 'row', 'list', 'callout', 'metric', 'table', 'progress', 'tabs', 'chart', 'divider'] },
    { id: 'heading', component: 'Text', text: '**Hello** [site](https://example.com) [bad](javascript:alert(1)) <script>alert(1)</script>', variant: 'title' },
    { id: 'row', component: 'Row', children: ['card'], gap: 'md', align: 'stretch' },
    { id: 'card', component: 'Card', title: 'A card', children: ['cardText'] },
    { id: 'cardText', component: 'Text', text: '<img src=x onerror=alert(1)>' },
    { id: 'list', component: 'List', children: ['listA', 'listB'], ordered: true },
    { id: 'listA', component: 'Text', text: 'First item' },
    { id: 'listB', component: 'Text', text: 'Second item' },
    { id: 'callout', component: 'Callout', text: '<img src=x onerror=alert(1)>', tone: 'danger' },
    { id: 'metric', component: 'Metric', label: 'Revenue', value: 120000, format: 'currency', delta: '+5%' },
    { id: 'table', component: 'Table', columns: ['Name', 'Value'], rows: [['A', 1], ['B', 2]], caption: 'Fixture table' },
    { id: 'progress', component: 'Progress', value: 40, max: 100, label: 'Progress' },
    { id: 'tabs', component: 'Tabs', tabs: [
      { id: 'one', title: 'One', child: 'tabOne' },
      { id: 'two', title: 'Two', child: 'tabTwo' }
    ] },
    { id: 'tabOne', component: 'Text', text: 'First tab' },
    { id: 'tabTwo', component: 'Text', text: 'Second tab' },
    { id: 'chart', component: 'Chart', spec: {
      version: 1,
      type: 'bar',
      title: 'Widget chart',
      x: { key: 'x' },
      y: { key: 'y' },
      data: { values: [{ x: 'A', y: 2 }] }
    } },
    { id: 'divider', component: 'Divider' }
  ]);
}

function form(): string {
  return widget([
    { id: 'root', component: 'Column', children: ['name', 'notes', 'check', 'choice', 'slider', 'insert', 'send', 'unknown'] },
    { id: 'name', component: 'TextField', label: 'Name', value: { '@path': '/name' }, checks: [{ kind: 'required', message: 'Name required' }] },
    { id: 'notes', component: 'TextField', label: 'Notes', variant: 'textarea' },
    { id: 'check', component: 'CheckBox', label: 'Include me', value: { '@path': '/include' } },
    { id: 'choice', component: 'ChoicePicker', label: 'Level', options: ['Low', 'High'], value: { '@path': '/level' } },
    { id: 'slider', component: 'Slider', label: 'Guests', min: 1, max: 5, value: { '@path': '/guests' } },
    { id: 'insert', component: 'Button', label: 'Insert summary', action: { event: { name: 'insert_text', context: { summary: 'Inserted from widget' } } } },
    { id: 'send', component: 'Button', label: 'Send it', action: { event: { name: 'send_message', context: { summary: 'Exact send text' } } } },
    { id: 'unknown', component: 'Button', label: 'Unknown action', action: { event: { name: 'explode' } } }
  ], { name: '', include: false, level: 'Low', guests: 2 });
}

function prepareApp() {
  app.online = true;
  app.selectedConversationId = conversation.id;
  app.selectedConnectionId = 'connection-1';
  app.selectedModelId = 'fixture-model';
  app.conversations = [conversation];
  app.conversationDetail = null;
  app.activeRun = null;
  app.editingMessageId = '';
  app.messageDraft = '';
}

describe('WidgetSurface catalog rendering', () => {
  it('renders layout, content, table, metric, callout, tabs, progress and chart', async () => {
    const { container, getByRole, getByText } = render(WidgetSurface, { props: { raw: dashboard() } });

    expect(container.querySelector('.widget-surface')).not.toBeNull();
    expect(container.querySelector('.widget-card-title')?.textContent).toBe('A card');
    expect(container.querySelector('.widget-metric-value')?.textContent).toContain('120,000');
    expect(container.querySelector('.widget-callout')?.getAttribute('role')).toBe('alert');
    expect(container.querySelectorAll('.widget-table tbody tr')).toHaveLength(2);
    expect(container.querySelector('progress')?.getAttribute('value')).toBe('40');
    expect(container.querySelector('.chart-view')).not.toBeNull();
    expect(container.querySelector('.widget-divider')).not.toBeNull();
    expect(container.querySelector('ol.widget-list')?.textContent).toContain('First item');
    expect(container.querySelector('[style]')).toBeNull();

    const link = container.querySelector('a');
    expect(link?.getAttribute('href')).toBe('https://example.com');
    expect(container.querySelector('a[href^="javascript"]')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
    expect(container.querySelector('img')).toBeNull();
    expect(container.textContent).toContain('<script>alert(1)</script>');

    await fireEvent.click(getByRole('tab', { name: 'Two' }));
    await tick();
    expect(getByText('Second tab')).toBeTruthy();
  });

  it('supports the input form, labels and validation association', async () => {
    prepareApp();
    const { container, getByLabelText, getByText, getAllByRole } = render(WidgetSurface, { props: { raw: form() } });

    const name = getByLabelText('Name') as HTMLInputElement;
    expect(name.getAttribute('aria-invalid')).toBe('true');
    const errorId = name.getAttribute('aria-describedby');
    expect(errorId).toBeTruthy();
    expect(container.querySelector(`#${errorId}`)?.textContent).toBe('Name required');
    await fireEvent.input(name, { target: { value: 'Ada' } });
    expect(name.value).toBe('Ada');
    expect(name.getAttribute('aria-describedby')).toBeNull();

    const check = getByLabelText('Include me') as HTMLInputElement;
    await fireEvent.click(check);
    expect(check.checked).toBe(true);

    const high = getByLabelText('High') as HTMLInputElement;
    await fireEvent.click(high);
    expect(high.checked).toBe(true);

    const slider = getByLabelText('Guests') as HTMLInputElement;
    await fireEvent.input(slider, { target: { value: '4' } });
    expect(slider.value).toBe('4');
    expect(container.querySelector('.widget-slider-value')?.textContent).toBe('4');

    expect(getAllByRole('textbox').length).toBeGreaterThanOrEqual(2);
    expect(getByText('Notes')).toBeTruthy();
  });

  it('inserts action text without sending and reports unknown actions', async () => {
    prepareApp();
    const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
    const textarea = document.createElement('textarea');
    textarea.id = 'message-draft';
    document.body.appendChild(textarea);
    app.messageDraft = 'Start: ';
    textarea.value = app.messageDraft;
    textarea.focus();
    textarea.setSelectionRange(7, 7);

    const { getByRole, getByText } = render(WidgetSurface, { props: { raw: form() } });
    await fireEvent.click(getByRole('button', { name: 'Insert summary' }));
    expect(app.messageDraft).toContain('Start: Inserted from widget');
    expect(document.activeElement).toBe(textarea);
    expect(sendSpy).not.toHaveBeenCalled();

    await fireEvent.click(getByRole('button', { name: 'Unknown action' }));
    expect(getByText('Unsupported action "explode".')).toBeTruthy();
    expect(sendSpy).not.toHaveBeenCalled();
    textarea.remove();
  });

  it('confirms sends, shows the exact text, and cancels without sending', async () => {
    prepareApp();
    const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
    const { getByRole } = render(WidgetSurface, { props: { raw: form() } });
    const send = getByRole('button', { name: 'Send it' }) as HTMLButtonElement;
    send.focus();

    await fireEvent.click(send);
    expect(confirmDialog.open).toBe(true);
    expect(confirmDialog.message).toContain('Exact send text');
    expect(confirmDialog.message).toContain('Widget chat');
    expect(confirmDialog.message).toContain('fixture-model');
    confirmDialog.cancel();
    expect(sendSpy).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(send);

    await fireEvent.click(send);
    confirmDialog.accept();
    await new Promise(resolve => setTimeout(resolve, 0));
    await tick();
    expect(sendSpy).toHaveBeenCalledTimes(1);
    expect(app.messageDraft).toBe('Exact send text');
  });

  it('renders an unsupported widget inline, a missing component after a frame, and an error card for bad input', async () => {
    const unsupported = widget([
      { id: 'root', component: 'Column', children: ['bad', 'missing'] },
      { id: 'bad', component: 'Sparkline' }
    ]);
    const { container, getByText } = render(WidgetSurface, { props: { raw: unsupported } });
    expect(getByText('Unsupported widget')).toBeTruthy();
    await new Promise(resolve => setTimeout(resolve, 20));
    expect(container.textContent).toContain('Missing component');
    cleanup();

    const bad = render(WidgetSurface, { props: { raw: 'not a widget line' } });
    expect(bad.container.querySelector('.widget-error')).not.toBeNull();
    expect(bad.container.textContent).toContain('Widget unavailable');
    expect(bad.container.querySelector('details')).not.toBeNull();
  });

  it('fails a cyclic surface only, with a raw payload disclosure', () => {
    const cycle = widget([
      { id: 'root', component: 'Column', children: ['a'] },
      { id: 'a', component: 'Column', children: ['root'] }
    ]);
    const { container } = render(WidgetSurface, { props: { raw: cycle } });
    expect(container.querySelector('.widget-error')).not.toBeNull();
    expect(container.textContent).toContain('cycle');
    expect(container.querySelector('.widget-raw')).not.toBeNull();
  });


  it('caps inline table rows at 200 and offers the full table disclosure', () => {
    const rows = Array.from({ length: 201 }, (_, index) => [`Row ${index}`, index]);
    const raw = widget([
      { id: 'root', component: 'Table', columns: ['Name', 'Value'], rows, caption: 'Long table' }
    ]);
    const { container } = render(WidgetSurface, { props: { raw } });
    const tables = container.querySelectorAll('.widget-table');
    expect(tables).toHaveLength(2);
    expect(tables[0].querySelectorAll('tbody tr')).toHaveLength(200);
    expect(tables[1].querySelectorAll('tbody tr')).toHaveLength(201);
    expect(container.querySelector('.widget-table-full summary')?.textContent).toContain('201');
  });

  it('renders a missing required property as a bounded node error', () => {
    const raw = widget([{ id: 'root', component: 'Text' }]);
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.querySelector('.widget-node-error')?.textContent).toContain('missing');
  });

  it('renders an unsupported catalog without raw JSON', () => {
    const raw = JSON.stringify({
      version: '1.0',
      createSurface: { surfaceId: 's1', catalogId: 'other.catalog/9' }
    });
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.textContent).toContain('Unsupported catalog');
    expect(container.textContent).toContain('other.catalog/9');
  });


  it('notes a model data update after the user edited the same path', async () => {
    const raw = widget([
      { id: 'root', component: 'TextField', label: 'Name', value: { '@path': '/name' } }
    ], { name: '' });
    const surface = parseA2UI(raw).surfaces[0];
    const { container, getByLabelText, rerender } = render(WidgetSurfaceView, {
      props: { surface, onAction: () => null }
    });
    await fireEvent.input(getByLabelText('Name'), { target: { value: 'Local edit' } });
    await rerender({
      surface: { ...surface, dataModel: { name: 'From the answer' } },
      onAction: () => null
    });
    await tick();
    expect(container.textContent).toContain('Updated by the answer.');
    expect((getByLabelText('Name') as HTMLInputElement).value).toBe('From the answer');
  });


  it('renders a 300-component surface', () => {
    const children = Array.from({ length: 299 }, (_, index) => `c${index}`);
    const raw = widget([
      { id: 'root', component: 'Column', children },
      ...children.map(id => ({ id, component: 'Text', text: 'x' }))
    ]);
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.querySelectorAll('.widget-text')).toHaveLength(299);
    expect(container.querySelector('.widget-node-error')).toBeNull();
  });


  it('renders multiple surfaces independently when one fails', () => {
    const raw = [
      JSON.stringify({ version: '1.0', createSurface: { surfaceId: 's1', catalogId: 'eggui.native/1' } }),
      JSON.stringify({ version: '1.0', createSurface: { surfaceId: 's2', catalogId: 'eggui.native/1' } }),
      JSON.stringify({ version: '1.0', updateComponents: { surfaceId: 's1', components: [{ id: 'root', component: 'Text', text: 'Good' }] } }),
      JSON.stringify({ version: '1.0', updateComponents: { surfaceId: 's2', components: [{ id: 'root', component: 'Column', children: ['root'] }] } })
    ].join('\n');
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.querySelectorAll('.widget-surface')).toHaveLength(1);
    expect(container.textContent).toContain('Good');
    expect(container.querySelectorAll('.widget-error')).toHaveLength(1);
    expect(container.textContent).toContain('cycle');
  });

  it('renders long text as text and leaves unsafe links inert', () => {
    const raw = widget([
      { id: 'root', component: 'Text', text: 'x'.repeat(9_000) }
    ]);
    const { container } = render(WidgetSurface, { props: { raw } });
    expect((container.querySelector('.widget-text')?.textContent ?? '').length).toBeLessThanOrEqual(8 * 1024);
    expect(container.querySelector('a')).toBeNull();
  });
});
