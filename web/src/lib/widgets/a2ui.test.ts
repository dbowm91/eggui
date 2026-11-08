import { describe, expect, it } from 'vitest';
import {
  A2UI_CATALOG,
  A2UI_LIMITS,
  actionContextText,
  applyDataModelUpdate,
  bindingPath,
  parseA2UI,
  parseJsonPointer,
  resolveJsonPointer,
  resolveWidgetValue,
  type JsonValue
} from './a2ui';

function line(value: unknown): string {
  return JSON.stringify(value);
}

function create(surfaceId = 's1', extra: Record<string, unknown> = {}): string {
  return line({
    version: '1.0',
    createSurface: { surfaceId, catalogId: A2UI_CATALOG, ...extra }
  });
}

function update(surfaceId: string, components: unknown[]): string {
  return line({ version: '1.0', updateComponents: { surfaceId, components } });
}

function data(surfaceId: string, path: string, value: unknown): string {
  return line({ version: '1.0', updateDataModel: { surfaceId, path, value } });
}

describe('A2UI envelope validation', () => {
  it('accepts each supported envelope', () => {
    const created = parseA2UI(create());
    expect(created.ok).toBe(true);
    expect(created.surfaces).toHaveLength(1);

    const components = parseA2UI(`${create()}\n${update('s1', [
      { id: 'root', component: 'Text', text: 'Hello' }
    ])}`);
    expect(components.surfaces[0].components.root.props.text).toBe('Hello');

    const model = parseA2UI(`${create('s1', { dataModel: { guests: 2 } })}\n${data('s1', '/guests', 4)}`);
    expect(resolveJsonPointer(model.surfaces[0].dataModel, '/guests').value).toBe(4);

    const deleted = parseA2UI(`${create()}\n${line({ version: '1.0', deleteSurface: { surfaceId: 's1' } })}`);
    expect(deleted.surfaces).toHaveLength(0);
    expect(deleted.ok).toBe(false);
  });

  it('rejects version mismatch, sendDataModel and renderer functions', () => {
    const version = parseA2UI(line({ version: '2.0', createSurface: { surfaceId: 's1' } }));
    expect(version.ok).toBe(false);
    expect(version.errors.join(' ')).toContain('version');

    const send = parseA2UI(line({ version: '1.0', sendDataModel: true, createSurface: { surfaceId: 's1' } }));
    expect(send.errors.join(' ')).toContain('sendDataModel');

    const call = parseA2UI(line({ version: '1.0', callRendererFunction: { surfaceId: 's1' } }));
    expect(call.errors.join(' ')).toContain('renderer function');

    const agent = parseA2UI(line({ version: '1.0', agentFunctionResponse: { surfaceId: 's1' } }));
    expect(agent.errors.join(' ')).toContain('renderer function');
  });

  it('marks an unsupported catalog instead of rendering raw JSON', () => {
    const result = parseA2UI(line({
      version: '1.0',
      createSurface: { surfaceId: 's1', catalogId: 'other.catalog/99' }
    }));
    expect(result.surfaces).toHaveLength(1);
    expect(result.surfaces[0].unsupportedCatalog).toBe(true);
    expect(result.surfaces[0].catalogId).toBe('other.catalog/99');
  });

  it('enforces create-before-update, duplicate create and delete tombstones', () => {
    expect(parseA2UI(update('s1', [])).errors.join(' ')).toContain('before it is created');
    expect(parseA2UI(`${create()}\n${create()}`).errors.join(' ')).toContain('more than once');
    const deleted = parseA2UI(`${create()}\n${line({ version: '1.0', deleteSurface: { surfaceId: 's1' } })}\n${update('s1', [])}`);
    expect(deleted.errors.join(' ')).toContain('deleted surface');
    const recreated = parseA2UI(`${create()}\n${line({ version: '1.0', deleteSurface: { surfaceId: 's1' } })}\n${create()}`);
    expect(recreated.surfaces).toHaveLength(1);
  });

  it('allows progressive child references and upserts by id', () => {
    const result = parseA2UI([
      create(),
      update('s1', [{ id: 'root', component: 'Row', children: ['a'] }]),
      update('s1', [{ id: 'a', component: 'Text', text: 'first' }]),
      update('s1', [{ id: 'a', component: 'Text', text: 'second' }])
    ].join('\n'));
    expect(result.surfaces[0].fatal).toBeNull();
    expect(result.surfaces[0].components.a.props.text).toBe('second');
    expect(result.surfaces[0].components.a.error).toBeNull();
  });

  it('keeps two surfaces independent and rejects a third', () => {
    const result = parseA2UI([
      create('s1'),
      create('s2'),
      create('s3'),
      update('s1', [{ id: 'root', component: 'Text', text: 'one' }]),
      update('s2', [{ id: 'root', component: 'Text', text: 'two' }])
    ].join('\n'));
    expect(result.surfaces).toHaveLength(2);
    expect(result.surfaces[0].components.root.props.text).toBe('one');
    expect(result.surfaces[1].components.root.props.text).toBe('two');
    expect(result.errors.join(' ')).toContain('limited to 2');
  });

  it('fails a cycle and a tree deeper than 12', () => {
    const cycle = parseA2UI([
      create(),
      update('s1', [
        { id: 'root', component: 'Column', children: ['a'] },
        { id: 'a', component: 'Column', children: ['root'] }
      ])
    ].join('\n'));
    expect(cycle.surfaces[0].fatal).toContain('cycle');

    const chain = Array.from({ length: 13 }, (_, index) => ({
      id: `c${index + 1}`,
      component: index < 12 ? 'Column' : 'Text',
      ...(index < 12 ? { children: [`c${index + 2}`] } : { text: 'end' })
    }));
    const deep = parseA2UI(`${create()}\n${update('s1', [{ id: 'root', component: 'Column', children: ['c1'] }, ...chain])}`);
    expect(deep.surfaces[0].fatal).toContain('deeper than 12');
  });

  it('caps components, text fields and payloads', () => {
    const many = Array.from({ length: 299 }, (_, index) => ({ id: `c${index}`, component: 'Text', text: 'x' }));
    const accepted = parseA2UI([
      create(),
      update('s1', [{ id: 'root', component: 'Column', children: many.map(item => item.id) }, ...many])
    ].join('\n'));
    expect(accepted.surfaces[0].fatal).toBeNull();

    const tooMany = parseA2UI([
      create(),
      update('s1', [
        { id: 'root', component: 'Column', children: [...many.map(item => item.id), 'c299'] },
        ...many,
        { id: 'c299', component: 'Text', text: 'x' }
      ])
    ].join('\n'));
    expect(tooMany.surfaces[0].fatal).toContain('300 components');

    const longText = parseA2UI(`${create()}\n${update('s1', [{ id: 'root', component: 'Text', text: 'x'.repeat(9_000) }])}`);
    expect((longText.surfaces[0].components.root.props.text as string).length).toBeLessThanOrEqual(8 * 1024);
    expect(longText.surfaces[0].warnings.join(' ')).toContain('shortened');

    const lineTooLong = parseA2UI(line({
      version: '1.0',
      createSurface: { surfaceId: 's1', dataModel: { blob: 'x'.repeat(A2UI_LIMITS.lineBytes + 1) } }
    }));
    expect(lineTooLong.errors.join(' ')).toContain('16 KiB');

    expect(parseA2UI('x'.repeat(A2UI_LIMITS.messageBytes + 1)).errors.join(' ')).toContain('128 KiB');
  });

  it('rejects an oversized data model built through updates', () => {
    const chunks = Array.from({ length: 9 }, (_, index) => data('s1', `/blob${index}`, 'x'.repeat(8 * 1024)));
    const result = parseA2UI([create(), update('s1', [{ id: 'root', component: 'Text', text: 'ok' }]), ...chunks].join('\n'));
    expect(result.surfaces[0].fatal).toContain('64 KiB');
  });

  it('keeps unknown components inline and ignores unknown properties', () => {
    const result = parseA2UI(`${create()}\n${update('s1', [
      { id: 'root', component: 'Column', children: ['bad', 'text'] },
      { id: 'bad', component: 'Sparkline' },
      { id: 'proto', component: '__proto__' },
      { id: 'text', component: 'Text', text: 'ok', surprise: 'ignored' }
    ])}`);
    const surface = result.surfaces[0];
    expect(surface.fatal).toBeNull();
    expect(surface.components.bad.unsupported).toBe(true);
    expect(surface.components.bad.error).toBe('Unsupported widget');
    expect(surface.components.text.props.surprise).toBeUndefined();
    expect(surface.components.proto.unsupported).toBe(true);
    expect(surface.warnings.join(' ')).toContain('Unknown property "surprise"');
  });

  it('does not mutate the input and survives hostile/deep JSON', () => {
    const raw = '{"version":"1.0","createSurface":{"surfaceId":"s1","catalogId":"eggui.native/1","dataModel":{"__proto__":{"polluted":true}}}}';
    const result = parseA2UI(raw);
    expect(({} as { polluted?: boolean }).polluted).toBeUndefined();
    expect(result.surfaces).toHaveLength(1);

    const nested = `{"version":"1.0","createSurface":{"surfaceId":"s1","dataModel":${'['.repeat(20_000)}null${']'.repeat(20_000)}}}`;
    expect(() => parseA2UI(nested)).not.toThrow();
    expect(() => parseA2UI('x'.repeat(10 * 1024 * 1024))).not.toThrow();
  });
});

describe('JSON Pointer and bindings', () => {
  const model: JsonValue = { reservation: { guests: 2 }, list: [1, 2], 'a/b': 3, 'a~b': 4 };

  it('resolves pointers and escapes', () => {
    expect(parseJsonPointer('/reservation/guests')).toEqual(['reservation', 'guests']);
    expect(parseJsonPointer('/a~1b')).toEqual(['a/b']);
    expect(parseJsonPointer('/a~0b')).toEqual(['a~b']);
    expect(parseJsonPointer('reservation')).toBeNull();
    expect(parseJsonPointer('/a~2')).toBeNull();
    expect(resolveJsonPointer(model, '/reservation/guests')).toEqual({ found: true, value: 2 });
    expect(resolveJsonPointer(model, '/missing').found).toBe(false);
    expect(resolveJsonPointer(model, '/list/1')).toEqual({ found: true, value: 2 });
  });

  it('upserts and deletes without mutating the source', () => {
    const added = applyDataModelUpdate(model, '/reservation/guests', 5);
    expect(added.error).toBeNull();
    expect(resolveJsonPointer(added.model, '/reservation/guests').value).toBe(5);
    expect(resolveJsonPointer(model, '/reservation/guests').value).toBe(2);

    const removed = applyDataModelUpdate(added.model, '/reservation', null);
    expect(resolveJsonPointer(removed.model, '/reservation').found).toBe(false);

    const root = applyDataModelUpdate(model, '', { replaced: true });
    expect(root.model).toEqual({ replaced: true });
  });

  it('fails a single surface over the 64 KiB cap', () => {
    const body = 'x'.repeat(8 * 1024);
    const lines = [
      JSON.stringify({ version: '1.0', createSurface: { surfaceId: 's1', catalogId: 'eggui.native/1' } }),
      ...Array.from({ length: 9 }, (_, index) => JSON.stringify({
        version: '1.0',
        updateComponents: {
          surfaceId: 's1',
          components: [{ id: `text${index}`, component: 'Text', text: body }]
        }
      }))
    ];
    const parsed = parseA2UI(lines.join('\n'));
    const surface = parsed.surfaces.find(item => item.surfaceId === 's1');
    expect(surface?.fatal).toContain('64 KiB');
  });

  it('rejects sparse array expansion instead of allocating a huge array', () => {
    const base: JsonValue = { list: [] };
    const huge = applyDataModelUpdate(base, '/list/1000000000', 1);
    expect(huge.error).toBeTruthy();
    expect(huge.model).toEqual(base);

    const append = applyDataModelUpdate(base, '/list/0', 1);
    expect(append.error).toBeNull();
    expect(append.model).toEqual({ list: [1] });

    const gap = applyDataModelUpdate({ list: [1] }, '/list/3', 2);
    expect(gap.error).toBeTruthy();
    expect(gap.model).toEqual({ list: [1] });
  });

  it('resolves @path bindings with missing/null semantics', () => {
    expect(bindingPath({ '@path': '/reservation/guests' })).toBe('/reservation/guests');
    expect(bindingPath({ '@path': '/reservation/guests', extra: true })).toBeNull();
    expect(resolveWidgetValue({ '@path': '/reservation/guests' }, model)).toBe(2);
    expect(resolveWidgetValue({ '@path': '/missing' }, model)).toBeNull();
    expect(resolveWidgetValue({ '@path': '/nullish' }, { nullish: null })).toBeNull();
    expect(resolveWidgetValue('literal', model)).toBe('literal');
  });

  it('raises the non-blocking conflict flag when a model update overwrites a user edit', () => {
    const updated = applyDataModelUpdate(model, '/reservation/guests', 6, new Set(['/reservation/guests']));
    expect(updated.overriddenUserEdit).toBe(true);
    expect(resolveJsonPointer(updated.model, '/reservation/guests').value).toBe(6);
    expect(applyDataModelUpdate(model, '/reservation/guests', 6, new Set(['/other'])).overriddenUserEdit).toBe(false);
  });

  it('renders deterministic action context text', () => {
    expect(actionContextText({ summary: 'Send this' }, model)).toBe('Send this');
    expect(actionContextText({ '@path': '/reservation/guests' }, model)).toBe('2');
    expect(actionContextText({ guests: { '@path': '/reservation/guests' }, note: 'ok' }, model)).toBe('guests: 2\nnote: ok');
    expect(actionContextText(['a', 'b'], model)).toBe('a\nb');
  });
});
