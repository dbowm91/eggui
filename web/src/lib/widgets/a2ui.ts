import { normalizeComponent } from './catalog';

/** A2UI v1.0 subset used by EggUI's native catalog. */

export const A2UI_VERSION = '1.0';
export const A2UI_CATALOG = 'eggui.native/1';

export const A2UI_LIMITS = {
  lineBytes: 16 * 1024,
  messageBytes: 128 * 1024,
  dataModelBytes: 64 * 1024,
  surfaceBytes: 64 * 1024,
  surfaces: 2,
  components: 300,
  depth: 12,
  textBytes: 8 * 1024
} as const;

export type JsonPrimitive = string | number | boolean | null;
export type JsonValue = JsonPrimitive | JsonValue[] | { [key: string]: JsonValue };
export type JsonObject = { [key: string]: JsonValue };

export type WidgetComponentNode = {
  id: string;
  component: string;
  props: JsonObject;
  children: string[];
  error: string | null;
  unsupported: boolean;
};

export type WidgetSurfaceData = {
  surfaceId: string;
  catalogId: string;
  unsupportedCatalog: boolean;
  components: Record<string, WidgetComponentNode>;
  componentOrder: string[];
  root: string | null;
  dataModel: JsonValue;
  errors: string[];
  warnings: string[];
  fatal: string | null;
};

export type A2UIResult = {
  ok: boolean;
  surfaces: WidgetSurfaceData[];
  errors: string[];
};

export function isJsonObject(value: unknown): value is JsonObject {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export function isJsonArray(value: unknown): value is JsonValue[] {
  return Array.isArray(value);
}

export function byteSize(value: string): number {
  return new TextEncoder().encode(value).byteLength;
}

export function cloneJson<T extends JsonValue>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/** Serialized component adjacency + data model for one surface. */
function surfaceBytes(surface: WidgetSurfaceData): number {
  try {
    return byteSize(JSON.stringify({ components: surface.components, dataModel: surface.dataModel }));
  } catch {
    return Number.POSITIVE_INFINITY;
  }
}

/** Decode a JSON Pointer, returning null when the syntax is invalid. */
export function parseJsonPointer(path: string): string[] | null {
  if (path === '') return [];
  if (!path.startsWith('/')) return null;
  const segments = path.slice(1).split('/');
  for (const segment of segments) {
    if (/~(?![01])/.test(segment)) return null;
  }
  return segments.map(segment => segment.replace(/~1/g, '/').replace(/~0/g, '~'));
}

export function resolveJsonPointer(
  model: JsonValue,
  path: string
): { found: boolean; value: JsonValue | null } {
  const segments = parseJsonPointer(path);
  if (segments === null) return { found: false, value: null };
  let current: JsonValue = model;
  for (const segment of segments) {
    if (Array.isArray(current)) {
      if (!/^\d+$/.test(segment)) return { found: false, value: null };
      const index = Number(segment);
      if (index >= current.length) return { found: false, value: null };
      current = current[index];
      continue;
    }
    if (!isJsonObject(current) || !Object.prototype.hasOwnProperty.call(current, segment)) {
      return { found: false, value: null };
    }
    current = current[segment];
  }
  return { found: true, value: current };
}

function writePointer(
  current: JsonValue,
  segments: string[],
  index: number,
  value: JsonValue
): { value: JsonValue; error: string | null } {
  if (index >= segments.length) return { value, error: null };
  const segment = segments[index];

  if (Array.isArray(current)) {
    if (!/^\d+$/.test(segment)) {
      return { value: current, error: `"${segment}" is not an array index.` };
    }
    const position = Number(segment);
    // JSON Pointer may append at `length`, but it must not create sparse
    // arrays. A model-authored index such as /1000000000 would otherwise
    // allocate a huge array on the UI thread before the size caps run.
    if (!Number.isSafeInteger(position) || position > current.length) {
      return { value: current, error: `"${segment}" is not an array index.` };
    }
    const copy = current.slice();
    const child = writePointer(copy[position] ?? null, segments, index + 1, value);
    if (child.error) return { value: current, error: child.error };
    copy[position] = child.value;
    return { value: copy, error: null };
  }

  const source = isJsonObject(current) ? current : {};
  const copy: JsonObject = Object.assign(Object.create(null) as JsonObject, source);
  const child = writePointer(
    Object.prototype.hasOwnProperty.call(source, segment) ? source[segment] : null,
    segments,
    index + 1,
    value
  );
  if (child.error) return { value: current, error: child.error };
  copy[segment] = child.value;
  return { value: copy, error: null };
}

function deletePointer(
  current: JsonValue,
  segments: string[],
  index: number
): { value: JsonValue; error: string | null } {
  if (index >= segments.length) return { value: null, error: null };
  const segment = segments[index];

  if (Array.isArray(current)) {
    if (!/^\d+$/.test(segment)) {
      return { value: current, error: `"${segment}" is not an array index.` };
    }
    const position = Number(segment);
    if (position >= current.length) return { value: current, error: null };
    if (index === segments.length - 1) {
      const copy = current.slice();
      copy.splice(position, 1);
      return { value: copy, error: null };
    }
    const copy = current.slice();
    const child = deletePointer(copy[position], segments, index + 1);
    if (child.error) return { value: current, error: child.error };
    copy[position] = child.value;
    return { value: copy, error: null };
  }

  if (!isJsonObject(current) || !Object.prototype.hasOwnProperty.call(current, segment)) {
    return { value: current, error: null };
  }
  const copy: JsonObject = Object.assign(Object.create(null) as JsonObject, current);
  if (index === segments.length - 1) {
    delete copy[segment];
    return { value: copy, error: null };
  }
  const child = deletePointer(copy[segment], segments, index + 1);
  if (child.error) return { value: current, error: child.error };
  copy[segment] = child.value;
  return { value: copy, error: null };
}

function pathWasEdited(path: string, editedPaths: ReadonlySet<string>): boolean {
  for (const edited of editedPaths) {
    if (edited === path || path.startsWith(`${edited}/`) || edited.startsWith(`${path}/`)) return true;
  }
  return false;
}

/**
 * JSON Pointer upsert/delete with a non-blocking conflict flag for the model
 * overwriting a path the user edited locally.
 */
export function applyDataModelUpdate(
  model: JsonValue,
  path: string,
  value: JsonValue,
  editedPaths: ReadonlySet<string> = new Set()
): { model: JsonValue; error: string | null; overriddenUserEdit: boolean } {
  const segments = parseJsonPointer(path);
  if (segments === null) return { model, error: `Invalid data path "${path}".`, overriddenUserEdit: false };
  const overriddenUserEdit = pathWasEdited(path, editedPaths);
  const result = value === null
    ? deletePointer(model, segments, 0)
    : writePointer(model, segments, 0, cloneJson(value));
  return { model: result.error ? model : result.value, error: result.error, overriddenUserEdit };
}

/** A binding is exactly `{"@path":"/..."}`. */
export function bindingPath(value: JsonValue | undefined): string | null {
  if (!isJsonObject(value)) return null;
  const keys = Object.keys(value);
  if (keys.length !== 1 || keys[0] !== '@path' || typeof value['@path'] !== 'string') return null;
  return value['@path'];
}

export function resolveWidgetValue(value: JsonValue | undefined, model: JsonValue): JsonValue {
  if (value === undefined) return null;
  const path = bindingPath(value);
  if (path === null) return value;
  const resolved = resolveJsonPointer(model, path);
  return resolved.found ? (resolved.value ?? null) : null;
}

function resolveDeep(value: JsonValue | undefined, model: JsonValue): JsonValue | undefined {
  if (value === undefined) return undefined;
  const path = bindingPath(value);
  if (path !== null) {
    const resolved = resolveJsonPointer(model, path);
    return resolved.found ? (resolved.value ?? null) : null;
  }
  if (Array.isArray(value)) return value.map(item => resolveDeep(item, model) ?? null);
  if (isJsonObject(value)) {
    const result: JsonObject = Object.create(null) as JsonObject;
    for (const [key, child] of Object.entries(value)) result[key] = resolveDeep(child, model) ?? null;
    return result;
  }
  return value;
}

function scalarText(value: JsonValue): string {
  if (value === null) return '';
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return JSON.stringify(value);
}

/**
 * Deterministic text for an action context. `text`/`summary` win, otherwise a
 * key/value rendering is used so the confirmation shows exactly what is sent.
 */
export function actionContextText(context: JsonValue | undefined, model: JsonValue): string {
  const resolved = resolveDeep(context, model);
  if (resolved === undefined || resolved === null) return '';
  if (typeof resolved === 'string') return resolved;
  if (Array.isArray(resolved)) return resolved.map(scalarText).join('\n');
  if (!isJsonObject(resolved)) return scalarText(resolved);

  if (typeof resolved.text === 'string') return resolved.text;
  if (typeof resolved.summary === 'string') return resolved.summary;

  const lines: string[] = [];
  for (const [key, value] of Object.entries(resolved)) {
    if (value === null) continue;
    lines.push(`${key}: ${scalarText(value)}`);
  }
  return lines.join('\n');
}

type MutableSurface = WidgetSurfaceData;

function newSurface(surfaceId: string, catalogId: string, dataModel: JsonValue): MutableSurface {
  return {
    surfaceId,
    catalogId,
    unsupportedCatalog: catalogId !== A2UI_CATALOG,
    components: Object.create(null) as Record<string, WidgetComponentNode>,
    componentOrder: [],
    root: null,
    dataModel,
    errors: [],
    warnings: [],
    fatal: null
  };
}

function applyComponents(
  surface: MutableSurface,
  components: JsonValue,
  errors: string[]
): void {
  if (!Array.isArray(components)) {
    surface.errors.push('updateComponents.components must be an array.');
    return;
  }
  for (const entry of components) {
    if (!isJsonObject(entry)) {
      surface.errors.push('Every component must be an object.');
      continue;
    }
    const id = typeof entry.id === 'string' ? entry.id.trim() : '';
    const component = typeof entry.component === 'string' ? entry.component.trim() : '';
    if (!id || id.length > 200) {
      surface.errors.push('Every component needs a non-empty id up to 200 characters.');
      continue;
    }
    if (!component || component.length > 100) {
      surface.errors.push(`Component "${id}" needs a component name.`);
      continue;
    }
    if (!Object.prototype.hasOwnProperty.call(surface.components, id)
      && Object.keys(surface.components).length >= A2UI_LIMITS.components) {
      surface.fatal = `A surface is limited to ${A2UI_LIMITS.components} components.`;
      return;
    }

    const rawProps: JsonObject = Object.create(null) as JsonObject;
    for (const [key, value] of Object.entries(entry)) {
      if (key === 'id' || key === 'component') continue;
      rawProps[key] = value;
    }
    let normalized: ReturnType<typeof normalizeComponent>;
    try {
      normalized = normalizeComponent(component, rawProps);
    } catch {
      surface.errors.push(`Component "${id}" could not be validated.`);
      continue;
    }
    for (const warning of normalized.warnings) surface.warnings.push(warning);
    const node: WidgetComponentNode = {
      id,
      component,
      props: normalized.props,
      children: normalized.children,
      error: normalized.error,
      unsupported: normalized.unsupported
    };
    if (!Object.prototype.hasOwnProperty.call(surface.components, id)) {
      surface.componentOrder.push(id);
    }
    surface.components[id] = node;
  }
}

function graphError(surface: MutableSurface): string | null {
  const root = surface.components.root ? 'root' : surface.componentOrder[0];
  if (!root) return 'This surface has no components.';
  surface.root = root;

  const visiting = new Set<string>();
  const seen = new Set<string>();

  const visit = (id: string, depth: number): string | null => {
    const node = surface.components[id];
    if (!node) return null;
    if (depth > A2UI_LIMITS.depth) return `The widget tree is deeper than ${A2UI_LIMITS.depth} levels.`;
    if (visiting.has(id)) return 'The widget tree contains a cycle.';
    if (seen.has(id)) return null;
    visiting.add(id);
    seen.add(id);
    for (const child of node.children) {
      const result = visit(child, depth + 1);
      if (result) return result;
    }
    visiting.delete(id);
    return null;
  };

  return visit(root, 1);
}

/**
 * Parse one `ui` fence containing A2UI v1.0 JSONL. Never throws on model input.
 */
export function parseA2UI(raw: string): A2UIResult {
  const errors: string[] = [];
  if (byteSize(raw) > A2UI_LIMITS.messageBytes) {
    return {
      ok: false,
      surfaces: [],
      errors: [`Widget messages are limited to ${A2UI_LIMITS.messageBytes / 1024} KiB.`]
    };
  }

  const surfaces = new Map<string, MutableSurface>();
  const deleted = new Set<string>();
  const order: string[] = [];

  try {
    const lines = raw.replace(/\r\n?/g, '\n').split('\n');
    for (let index = 0; index < lines.length; index += 1) {
      const line = lines[index].trim();
      if (!line) continue;
      const lineNumber = index + 1;
      if (byteSize(line) > A2UI_LIMITS.lineBytes) {
        errors.push(`Widget line ${lineNumber} exceeds 16 KiB and was ignored.`);
        continue;
      }

      let parsed: JsonValue;
      try {
        parsed = JSON.parse(line) as JsonValue;
      } catch {
        errors.push(`Widget line ${lineNumber} is not valid JSON.`);
        continue;
      }
      if (!isJsonObject(parsed)) {
        errors.push(`Widget line ${lineNumber} must be a JSON object.`);
        continue;
      }
      if (parsed.version !== A2UI_VERSION) {
        errors.push(`Widget line ${lineNumber} must use version "${A2UI_VERSION}".`);
        continue;
      }
      if ('sendDataModel' in parsed) {
        errors.push(`Widget line ${lineNumber} uses sendDataModel, which is not supported.`);
        continue;
      }
      if ('callRendererFunction' in parsed || 'agentFunctionResponse' in parsed) {
        errors.push(`Widget line ${lineNumber} uses a renderer function, which is not supported.`);
        continue;
      }

      const envelopes = ['createSurface', 'updateComponents', 'updateDataModel', 'deleteSurface']
        .filter(key => parsed[key] !== undefined);
      if (envelopes.length !== 1) {
        errors.push(`Widget line ${lineNumber} must contain one supported envelope.`);
        continue;
      }
      const envelope = envelopes[0];
      const payload = parsed[envelope];
      if (!isJsonObject(payload)) {
        errors.push(`Widget line ${lineNumber} has an invalid ${envelope}.`);
        continue;
      }
      if ('sendDataModel' in payload) {
        errors.push(`Widget line ${lineNumber} uses sendDataModel, which is not supported.`);
        continue;
      }
      const surfaceId = typeof payload.surfaceId === 'string' ? payload.surfaceId.trim() : '';
      if (!surfaceId || surfaceId.length > 200) {
        errors.push(`Widget line ${lineNumber} needs a surfaceId.`);
        continue;
      }

      if (envelope === 'createSurface') {
        if (surfaces.has(surfaceId)) {
          errors.push(`Widget line ${lineNumber} creates surface "${surfaceId}" more than once.`);
          continue;
        }
        if (!surfaces.has(surfaceId) && surfaces.size >= A2UI_LIMITS.surfaces) {
          errors.push(`A message is limited to ${A2UI_LIMITS.surfaces} widgets.`);
          continue;
        }
        if (payload.catalogId !== undefined && typeof payload.catalogId !== 'string') {
          errors.push(`Widget line ${lineNumber} has an invalid catalogId.`);
          continue;
        }
        const catalogId = typeof payload.catalogId === 'string' ? payload.catalogId.trim() : A2UI_CATALOG;
        const initialModel = payload.dataModel === undefined ? {} : cloneJson(payload.dataModel);
        if (byteSize(JSON.stringify(initialModel)) > A2UI_LIMITS.dataModelBytes) {
          errors.push(`Surface "${surfaceId}" has a data model over 64 KiB.`);
          continue;
        }
        const surface = newSurface(surfaceId, catalogId, initialModel);
        if (payload.components !== undefined) applyComponents(surface, payload.components, errors);
        if (surfaceBytes(surface) > A2UI_LIMITS.surfaceBytes) {
          surface.fatal = 'The widget surface is limited to 64 KiB.';
        }
        surfaces.set(surfaceId, surface);
        order.push(surfaceId);
        deleted.delete(surfaceId);
        continue;
      }

      const surface = surfaces.get(surfaceId);
      if (!surface) {
        errors.push(
          deleted.has(surfaceId)
            ? `Widget line ${lineNumber} updates a deleted surface "${surfaceId}".`
            : `Widget line ${lineNumber} updates surface "${surfaceId}" before it is created.`
        );
        continue;
      }

      if (envelope === 'updateComponents') {
        if (surface.fatal) continue;
        if (payload.components === undefined) {
          surface.errors.push('updateComponents needs components.');
          continue;
        }
        applyComponents(surface, payload.components, errors);
        if (!surface.fatal && surfaceBytes(surface) > A2UI_LIMITS.surfaceBytes) {
          surface.fatal = 'The widget surface is limited to 64 KiB.';
        }
        continue;
      }

      if (envelope === 'updateDataModel') {
        if (surface.fatal) continue;
        if (typeof payload.path !== 'string') {
          surface.errors.push('updateDataModel needs a path.');
          continue;
        }
        const value: JsonValue = payload.value === undefined ? null : payload.value;
        const update = applyDataModelUpdate(surface.dataModel, payload.path, value);
        if (update.error) {
          surface.errors.push(update.error);
          continue;
        }
        if (byteSize(JSON.stringify(update.model)) > A2UI_LIMITS.dataModelBytes) {
          surface.fatal = 'The widget data model is limited to 64 KiB.';
          continue;
        }
        surface.dataModel = update.model;
        if (surfaceBytes(surface) > A2UI_LIMITS.surfaceBytes) {
          surface.fatal = 'The widget surface is limited to 64 KiB.';
        }
        continue;
      }

      if (envelope === 'deleteSurface') {
        surfaces.delete(surfaceId);
        deleted.add(surfaceId);
        const position = order.indexOf(surfaceId);
        if (position >= 0) order.splice(position, 1);
      }
    }

    const rendered: WidgetSurfaceData[] = [];
    for (const id of order) {
      const surface = surfaces.get(id);
      if (!surface) continue;
      if (!surface.unsupportedCatalog) {
        const graph = graphError(surface);
        if (graph) surface.fatal = graph;
      } else {
        surface.root = surface.components.root ? 'root' : surface.componentOrder[0] ?? null;
      }
      if (byteSize(JSON.stringify(surface.dataModel)) > A2UI_LIMITS.dataModelBytes) {
        surface.fatal = 'The widget data model is limited to 64 KiB.';
      }
      rendered.push(surface);
    }

    const ok = rendered.length > 0;
    return { ok, surfaces: rendered, errors };
  } catch {
    return { ok: false, surfaces: [], errors: [...errors, 'The widget message could not be parsed.'] };
  }
}
