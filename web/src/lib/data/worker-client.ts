import { sha256Hex } from '../sha256';
import type { ComputedData, DataFormat, DataQuery } from './transform';
import type { DataWorkerResponse } from '../../workers/data-worker';

const REQUEST_TIMEOUT_MS = 10_000;

export type DataWorkerLike = {
  postMessage: (message: unknown, transfer: Transferable[]) => void;
  terminate: () => void;
  onmessage: ((event: MessageEvent<DataWorkerResponse>) => void) | null;
  onerror: ((event: ErrorEvent) => void) | null;
};

type Pending = {
  id: number;
  resolve: (data: ComputedData) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
};

let factory: () => DataWorkerLike = () => new Worker(
  new URL('../../workers/data-worker.ts', import.meta.url),
  { type: 'module' }
) as unknown as DataWorkerLike;
let worker: DataWorkerLike | null = null;
let pending: Pending | null = null;
let sequence = 0;
let queue: Promise<unknown> = Promise.resolve();
/** Identical in-flight queries share one worker request and one result. */
const inFlight = new Map<string, Promise<ComputedData>>();

function requestKey(spec: DataQuery): string {
  return `${spec.source.attachment_id}:${sha256Hex(JSON.stringify(spec))}`;
}

function errorMessage(value: unknown): string {
  if (value instanceof Error) return value.message;
  if (typeof value === 'string') return value;
  return 'The data worker failed.';
}

function detachWorker(): void {
  if (worker) {
    worker.onmessage = null;
    worker.onerror = null;
    worker.terminate();
  }
  worker = null;
}

function rejectPending(message: string): void {
  if (!pending) return;
  const current = pending;
  pending = null;
  clearTimeout(current.timer);
  current.reject(new Error(message));
}

function handleMessage(event: MessageEvent<DataWorkerResponse>): void {
  const message = event.data;
  if (!message || !pending || message.id !== pending.id) return;
  const current = pending;
  pending = null;
  clearTimeout(current.timer);
  if (message.ok) {
    current.resolve({
      columns: message.columns,
      rows: message.rows,
      row_count: message.row_count,
      truncated: message.truncated,
      warnings: message.warnings
    });
  } else {
    current.reject(new Error(message.error));
  }
}

function handleError(event: ErrorEvent): void {
  rejectPending(errorMessage(event.error ?? event.message));
  detachWorker();
}

function ensureWorker(): DataWorkerLike {
  if (worker) return worker;
  worker = factory();
  worker.onmessage = handleMessage;
  worker.onerror = handleError;
  return worker;
}

function execute(bytes: ArrayBuffer, spec: DataQuery, format: DataFormat): Promise<ComputedData> {
  return new Promise<ComputedData>((resolve, reject) => {
    let current: DataWorkerLike;
    try {
      current = ensureWorker();
    } catch (error) {
      reject(new Error(errorMessage(error)));
      return;
    }
    const id = ++sequence;
    const timer = setTimeout(() => {
      if (pending?.id !== id) return;
      pending = null;
      detachWorker();
      reject(new Error('The local data computation timed out after 10 seconds.'));
    }, REQUEST_TIMEOUT_MS);
    pending = { id, resolve, reject, timer };
    try {
      current.postMessage({ id, bytes, spec, format }, [bytes]);
    } catch (error) {
      pending = null;
      clearTimeout(timer);
      detachWorker();
      reject(new Error(errorMessage(error)));
    }
  });
}

/**
 * One worker instance; requests are queued so they never run concurrently.
 * Two charts on the same attachment and query share the first request, so the
 * second buffer is not transferred and only one parsed result is produced.
 */
export function computeData(
  bytes: ArrayBuffer,
  spec: DataQuery,
  format: DataFormat
): Promise<ComputedData> {
  const key = requestKey(spec);
  const existing = inFlight.get(key);
  if (existing) return existing;

  const task = () => execute(bytes, spec, format);
  const result = queue.then(task, task);
  inFlight.set(key, result);
  const settle = () => {
    if (inFlight.get(key) === result) inFlight.delete(key);
  };
  void result.then(settle, settle);
  queue = result.catch(() => undefined);
  return result;
}

/** Test hook: replace the worker constructor and discard the current worker. */
export function setDataWorkerFactoryForTests(next: (() => DataWorkerLike) | null): void {
  detachWorker();
  rejectPending('The data worker was reset.');
  inFlight.clear();
  factory = next ?? (() => new Worker(new URL('../../workers/data-worker.ts', import.meta.url), { type: 'module' }) as unknown as DataWorkerLike);
  queue = Promise.resolve();
}
