import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import WidgetSurface from './WidgetSurface.svelte';
import WidgetSurfaceView from './WidgetSurfaceView.svelte';
import { parseA2UI } from '../../widgets/a2ui';
import { app } from '../../app-state.svelte';
import { confirmDialog } from '../../confirm.svelte';
import type { Conversation } from '../../api';
import { readFileSync } from 'node:fs';

const failingPayload = readFileSync(
  process.cwd() + '/src/lib/components/widgets/fixtures/ui-m008-failing-payload.jsonl',
  'utf8'
).trim();

const conversation: Conversation = {
  id: 'conv-widget',
  title: 'Widget chat',
  created_at_ms: 1,
  updated_at_ms: 1,
  selected_branch_id: 'branch',
  archived: false,
  pinned: false,
  folder_id: null,
  folder_name: null,
  page_id: null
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

function emptySurface(): string {
  return JSON.stringify({
    version: '1.0',
    createSurface: { surfaceId: 'empty', catalogId: 'eggui.native/1' }
  });
}

function duplicateSurfaceErrors(count: number): string {
  const line = JSON.stringify({
    version: '1.0',
    createSurface: { surfaceId: '💡'.repeat(100), catalogId: 'eggui.native/1' }
  });
  return Array.from({ length: count }, () => line).join('\n');
}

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

function formSurface(dataModel: Record<string, unknown> = { name: '', note: '' }) {
  return parseA2UI(widget([
    { id: 'root', component: 'Column', children: ['name', 'note'] },
    { id: 'name', component: 'TextField', label: 'Name', value: { '@path': '/name' } },
    { id: 'note', component: 'TextField', label: 'Note', value: { '@path': '/note' } }
  ], dataModel)).surfaces[0];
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
    expect(name.getAttribute('aria-invalid')).toBeNull();
    expect(name.getAttribute('aria-describedby')).toBeNull();
    expect(container.querySelector('.widget-field-error')).toBeNull();
    await fireEvent.blur(name);
    expect(name.getAttribute('aria-invalid')).toBe('true');
    const errorId = name.getAttribute('aria-describedby');
    expect(errorId).toBeTruthy();
    expect(container.querySelector(`#${errorId}`)?.textContent).toBe('Name required');
    await fireEvent.input(name, { target: { value: 'Ada' } });
    expect(name.value).toBe('Ada');
    expect(name.getAttribute('aria-invalid')).toBeNull();
    expect(name.getAttribute('aria-describedby')).toBeNull();
    expect(container.querySelector('.widget-field-error')).toBeNull();
    // After the first blur the field stays touched, so a later edit re-checks.
    await fireEvent.input(name, { target: { value: '' } });
    expect(name.getAttribute('aria-invalid')).toBe('true');
    expect(container.querySelector('.widget-field-error')?.textContent).toBe('Name required');
    await fireEvent.input(name, { target: { value: 'Ada' } });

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
    expect(bad.container.textContent).toContain('Widget could not be parsed');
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


  it('caps inline table rows at 200 and mounts the full table only after opening', async () => {
    const rows = Array.from({ length: 201 }, (_, index) => [`Row ${index}`, index]);
    const raw = widget([
      { id: 'root', component: 'Table', columns: ['Name', 'Value'], rows, caption: 'Long table' }
    ]);
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.querySelectorAll('.widget-table')).toHaveLength(1);
    expect(container.querySelector('.widget-table tbody')?.querySelectorAll('tr')).toHaveLength(200);
    expect(container.querySelector('.widget-table-full summary')?.textContent).toContain('201');

    const details = container.querySelector('details') as HTMLDetailsElement;
    expect(details.open).toBe(false);
    details.open = true;
    await fireEvent(details, new Event('toggle'));
    await tick();

    const tables = container.querySelectorAll('.widget-table');
    expect(tables).toHaveLength(2);
    expect(tables[1].querySelectorAll('tbody tr')).toHaveLength(201);

    // The full view stays mounted after the disclosure closes, so reopening
    // does not rebuild 2,000 rows.
    details.open = false;
    await fireEvent(details, new Event('toggle'));
    await tick();
    expect(details.open).toBe(false);
    expect(container.querySelectorAll('.widget-table')).toHaveLength(2);
  });

  it('renders a missing required property as a bounded node error', () => {
    const raw = widget([{ id: 'root', component: 'Text' }]);
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.querySelector('.widget-node-error')?.textContent).toContain('missing');
  });

  it('renders an unsupported catalog without raw JSON', () => {
    const raw = JSON.stringify({
      version: '1.0',
      createSurface: { surfaceId: 's1', catalogId: 'other.catalog/9', components: [{ id: 'root', component: 'Text', text: 'Unsupported' }] }
    });
    const { container } = render(WidgetSurface, { props: { raw } });
    expect(container.textContent).toContain('Unsupported catalog');
    expect(container.textContent).toContain('other.catalog/9');
  });


  it('keeps an edited value and reports the conflict when the answer updates it', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    await fireEvent.input(view.getByLabelText('Name'), { target: { value: 'Local edit' } });

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'From the answer', note: 'Noted' } },
      onAction: () => null
    });
    await tick();

    expect((view.getByLabelText('Name') as HTMLInputElement).value).toBe('Local edit');
    // A path the owner did not edit is still applied.
    expect((view.getByLabelText('Note') as HTMLInputElement).value).toBe('Noted');
    const bars = view.container.querySelectorAll('.widget-conflict');
    expect(bars).toHaveLength(1);
    expect(bars[0].querySelector('[role="status"]')?.textContent?.trim())
      .toBe('The answer updated 1 field you edited.');
    expect(view.getByRole('button', { name: 'Keep mine' })).toBeTruthy();
    expect(view.getByRole('button', { name: 'Use the answer' })).toBeTruthy();
  });

  it('counts every edited field the answer changed and keeps them all on request', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    const name = view.getByLabelText('Name') as HTMLInputElement;
    const note = view.getByLabelText('Note') as HTMLInputElement;
    await fireEvent.input(name, { target: { value: 'Local name' } });
    await fireEvent.input(note, { target: { value: 'Local note' } });

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'Answer name', note: 'Answer note' } },
      onAction: () => null
    });
    await tick();

    expect(name.value).toBe('Local name');
    expect(note.value).toBe('Local note');
    expect(view.container.querySelector('[role="status"]')?.textContent?.trim())
      .toBe('The answer updated 2 fields you edited.');

    await fireEvent.click(view.getByRole('button', { name: 'Keep mine' }));
    await tick();
    expect(name.value).toBe('Local name');
    expect(note.value).toBe('Local note');
    expect(view.container.querySelector('.widget-conflict')).toBeNull();
  });

  it('applies the answer value and clears the edited path when the owner chooses it', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    const name = view.getByLabelText('Name') as HTMLInputElement;
    await fireEvent.input(name, { target: { value: 'Local edit' } });

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'From the answer', note: '' } },
      onAction: () => null
    });
    await tick();
    await fireEvent.click(view.getByRole('button', { name: 'Use the answer' }));
    await tick();

    expect(name.value).toBe('From the answer');
    expect(view.container.querySelector('.widget-conflict')).toBeNull();

    // The owner accepted the answer, so the path is no longer owner-edited.
    await view.rerender({
      surface: { ...surface, dataModel: { name: 'Later answer', note: '' } },
      onAction: () => null
    });
    await tick();
    expect(name.value).toBe('Later answer');
    expect(view.container.querySelector('.widget-conflict')).toBeNull();
  });

  it('keeps the local value and dismisses the bar when the owner chooses it', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    const name = view.getByLabelText('Name') as HTMLInputElement;
    await fireEvent.input(name, { target: { value: 'Local edit' } });

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'From the answer', note: '' } },
      onAction: () => null
    });
    await tick();
    await fireEvent.click(view.getByRole('button', { name: 'Keep mine' }));
    await tick();

    expect(name.value).toBe('Local edit');
    expect(view.container.querySelector('.widget-conflict')).toBeNull();
  });

  it('treats a path removed by the answer as a conflict and applies the removal on request', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    const name = view.getByLabelText('Name') as HTMLInputElement;
    await fireEvent.input(name, { target: { value: 'Local edit' } });

    await view.rerender({
      surface: { ...surface, dataModel: { note: 'Only a note' } },
      onAction: () => null
    });
    await tick();

    expect(name.value).toBe('Local edit');
    expect(view.container.querySelector('[role="status"]')?.textContent?.trim())
      .toBe('The answer updated 1 field you edited.');

    await fireEvent.click(view.getByRole('button', { name: 'Use the answer' }));
    await tick();
    expect(name.value).toBe('');
    expect(view.container.querySelector('.widget-conflict')).toBeNull();
  });

  it('merges a later answer update without overwriting the pending edit or stacking bars', async () => {
    const surface = formSurface();
    const view = render(WidgetSurfaceView, { props: { surface, onAction: () => null } });
    const name = view.getByLabelText('Name') as HTMLInputElement;
    await fireEvent.input(name, { target: { value: 'Mine' } });

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'First answer', note: 'note one' } },
      onAction: () => null
    });
    await tick();
    expect(name.value).toBe('Mine');
    expect(view.container.querySelectorAll('.widget-conflict')).toHaveLength(1);

    await view.rerender({
      surface: { ...surface, dataModel: { name: 'Second answer', note: 'note two' } },
      onAction: () => null
    });
    await tick();

    expect(name.value).toBe('Mine');
    expect((view.getByLabelText('Note') as HTMLInputElement).value).toBe('note two');
    expect(view.container.querySelectorAll('.widget-conflict')).toHaveLength(1);
    expect(view.container.querySelector('[role="status"]')?.textContent?.trim())
      .toBe('The answer updated 1 field you edited.');

    // "Use the answer" applies the latest incoming value, not the first one.
    await fireEvent.click(view.getByRole('button', { name: 'Use the answer' }));
    await tick();
    expect(name.value).toBe('Second answer');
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

  it('replays the stored 2026-12-06 payload with the parse cause before the fatal symptom', () => {
    const { container } = render(WidgetSurface, { props: { raw: failingPayload } });
    const card = container.querySelector('.widget-error');
    const message = card?.querySelector('.widget-error-message')?.textContent ?? '';

    expect(card?.querySelector('.widget-error-title')?.textContent).toBe('Widget could not be parsed');
    expect(message.startsWith('Widget line 2 is not valid JSON.')).toBe(true);
    expect(message).not.toContain('This surface has no components.');
    expect(card?.querySelector('.widget-note')?.textContent).toBe('This surface has no components.');

    const repaired = parseA2UI(failingPayload.replace('] Laguna}', ']}'));
    expect(repaired.errors).toEqual([]);
    expect(repaired.surfaces[0].componentOrder).toHaveLength(20);
    expect(repaired.surfaces[0].fatal).toBeNull();
  });

  it('reports a genuinely empty surface without attributing it to a line or rendering a widget', () => {
    const { container, queryByRole } = render(WidgetSurface, { props: { raw: emptySurface() } });
    const card = container.querySelector('.widget-error');

    expect(container.querySelector('.widget-surface')).toBeNull();
    expect(card?.querySelector('.widget-error-title')?.textContent).toBe('Empty widget surface');
    expect(card?.querySelector('.widget-error-message')?.textContent).toBe('This surface declared no components.');
    expect(card?.textContent).not.toContain('line ');
    expect(queryByRole('button', { name: 'Ask the model to fix this widget' })).toBeNull();
  });

  it('keeps bounded parse errors visible when no surface was created', () => {
    const raw = Array.from({ length: 40 }, (_, index) => '{"bad": ' + index).join('\n');
    const { container } = render(WidgetSurface, { props: { raw } });
    const message = container.querySelector('.widget-error-message')?.textContent ?? '';
    const messageBytes = new TextEncoder().encode(message).byteLength;

    expect(container.querySelectorAll('.widget-surface')).toHaveLength(0);
    expect(message).toContain('Widget line 1 is not valid JSON.');
    expect(message).toContain('Widget line 3 is not valid JSON.');
    expect(message).not.toContain('Widget line 4 is not valid JSON.');
    expect(messageBytes).toBeLessThanOrEqual(1024);
  });

  it('bounds the displayed text for many long parse errors to 1 KiB', () => {
    const { container } = render(WidgetSurface, { props: { raw: duplicateSurfaceErrors(30) } });
    const message = container.querySelector('.widget-error-message')?.textContent ?? '';
    const messageBytes = new TextEncoder().encode(message).byteLength;

    expect(message).toContain('Widget line 2 creates surface');
    expect(message).not.toContain('Widget line 5 creates surface');
    expect(messageBytes).toBeLessThanOrEqual(1024);
  });

  it('renders a valid surface with its existing widget frame and no error note', () => {
    const { container } = render(WidgetSurface, {
      props: { raw: widget([{ id: 'root', component: 'Text', text: 'Valid dashboard' }]) }
    });

    expect(container.querySelector('.widget-surface')).not.toBeNull();
    expect(container.querySelector('.widget-error')).toBeNull();
    expect(container.querySelector('.widget-note')).toBeNull();
    expect(container.textContent).toContain('Valid dashboard');
  });

  it('quotes the recorded parse error in the repair draft', async () => {
    prepareApp();
    const { getByRole } = render(WidgetSurface, { props: { raw: failingPayload } });

    await fireEvent.click(getByRole('button', { name: 'Ask the model to fix this widget' }));
    expect(app.messageDraft).toContain('Widget line 2 is not valid JSON.');
    expect(app.messageDraft).toContain('Please resend the ui fence with valid JSON.');
  });

  it('caps repair drafts at 4 KiB when every error is long', async () => {
    prepareApp();
    const { getByRole } = render(WidgetSurface, { props: { raw: duplicateSurfaceErrors(30) } });

    await fireEvent.click(getByRole('button', { name: 'Ask the model to fix this widget' }));
    const draft = app.messageDraft;
    const draftBytes = new TextEncoder().encode(draft).byteLength;

    expect(draft).toContain('Widget line 2 creates surface');
    expect(draft).toContain('Please resend the ui fence with valid JSON.');
    expect(draftBytes).toBeGreaterThan(3500);
    expect(draftBytes).toBeLessThanOrEqual(4 * 1024);
  });

  it('does not send or start a run when the repair action is clicked', async () => {
    prepareApp();
    const sendSpy = vi.spyOn(app, 'sendMessage').mockResolvedValue(undefined);
    const { getByRole } = render(WidgetSurface, { props: { raw: failingPayload } });

    await fireEvent.click(getByRole('button', { name: 'Ask the model to fix this widget' }));
    expect(app.messageDraft).toContain('Widget line 2 is not valid JSON.');
    expect(sendSpy).not.toHaveBeenCalled();
    expect(app.activeRun).toBeNull();
  });
});
