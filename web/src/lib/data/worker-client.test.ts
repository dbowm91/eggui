import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { parseDataQuery } from './transform';
import {
  computeData,
  setDataWorkerFactoryForTests,
  type DataWorkerLike
} from './worker-client';

class FakeWorker implements DataWorkerLike {
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  posts: Array<{ message: unknown; transfer: Transferable[] }> = [];
  terminated = false;

  postMessage(message: unknown, transfer: Transferable[]): void {
    this.posts.push({ message, transfer });
  }

  terminate(): void {
    this.terminated = true;
  }

  respond(response: unknown): void {
    this.onmessage?.({ data: response } as MessageEvent);
  }

  crash(): void {
    this.onerror?.({ error: new Error('worker exploded'), message: 'worker exploded' } as ErrorEvent);
  }
}

const query = parseDataQuery({
  version: 1,
  source: { attachment_id: 'attachment_1' },
  group_by: ['region'],
  aggregate: [{ column: 'revenue', op: 'sum', as: 'revenue' }]
});

function buffer(): ArrayBuffer {
  return new TextEncoder().encode('region,revenue\nEast,10').buffer as ArrayBuffer;
}

function postId(worker: FakeWorker, index = 0): number {
  return (worker.posts[index].message as { id: number }).id;
}

function computed(id = 1) {
  return {
    id,
    ok: true as const,
    columns: ['region', 'revenue'],
    rows: [{ region: 'East', revenue: 10 }],
    row_count: 1,
    truncated: false,
    warnings: []
  };
}

let workers: FakeWorker[] = [];

beforeEach(() => {
  workers = [];
  setDataWorkerFactoryForTests(() => {
    const worker = new FakeWorker();
    workers.push(worker);
    return worker;
  });
});

afterEach(() => {
  setDataWorkerFactoryForTests(null);
  vi.useRealTimers();
});

describe('data worker client', () => {
  it('computes a result and transfers the bytes', async () => {
    const input = buffer();
    const promise = computeData(input, query, 'csv');
    await Promise.resolve();
    expect(workers).toHaveLength(1);
    expect(workers[0].posts[0].transfer).toEqual([input]);
    workers[0].respond(computed(postId(workers[0])));
    await expect(promise).resolves.toMatchObject({ row_count: 1, columns: ['region', 'revenue'] });
  });

  it('runs requests sequentially on one worker', async () => {
    const other = parseDataQuery({
      version: 1,
      source: { attachment_id: 'attachment_1' },
      group_by: ['region'],
      aggregate: [{ column: 'revenue', op: 'count', as: 'rows' }]
    });
    const first = computeData(buffer(), query, 'csv');
    const second = computeData(buffer(), other, 'csv');
    await Promise.resolve();
    expect(workers).toHaveLength(1);
    expect(workers[0].posts).toHaveLength(1);
    workers[0].respond(computed(postId(workers[0], 0)));
    await first;
    await Promise.resolve();
    expect(workers[0].posts).toHaveLength(2);
    workers[0].respond(computed(postId(workers[0], 1)));
    await second;
  });

  it('shares one worker request for identical in-flight queries', async () => {
    const first = computeData(buffer(), query, 'csv');
    const second = computeData(buffer(), query, 'csv');
    expect(second).toBe(first);
    await Promise.resolve();
    expect(workers[0].posts).toHaveLength(1);

    workers[0].respond(computed(postId(workers[0])));
    await expect(first).resolves.toMatchObject({ row_count: 1 });
    await expect(second).resolves.toMatchObject({ columns: ['region', 'revenue'] });

    // The dedupe entry is cleared on settle, so a later call posts again.
    const third = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    expect(workers[0].posts).toHaveLength(2);
    workers[0].respond(computed(postId(workers[0], 1)));
    await third;
  });

  it('keeps different queries on the same attachment separate', async () => {
    const other = parseDataQuery({
      version: 1,
      source: { attachment_id: 'attachment_1' },
      group_by: ['region'],
      aggregate: [{ column: 'revenue', op: 'count', as: 'rows' }]
    });
    const first = computeData(buffer(), query, 'csv');
    const second = computeData(buffer(), other, 'csv');
    await Promise.resolve();
    expect(workers[0].posts).toHaveLength(1);
    workers[0].respond(computed(postId(workers[0], 0)));
    await first;
    await Promise.resolve();
    expect(workers[0].posts).toHaveLength(2);
    workers[0].respond(computed(postId(workers[0], 1)));
    await second;
  });

  it('terminates and recreates the worker after a timeout', async () => {
    vi.useFakeTimers();
    const promise = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    expect(workers).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(10_000);
    await expect(promise).rejects.toThrow(/timed out/);
    expect(workers[0].terminated).toBe(true);

    const next = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    expect(workers).toHaveLength(2);
    workers[1].respond(computed(postId(workers[1])));
    await next;
  });

  it('rejects the current request and recreates after a crash', async () => {
    const promise = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    workers[0].crash();
    await expect(promise).rejects.toThrow(/worker exploded/);
    expect(workers[0].terminated).toBe(true);

    const next = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    expect(workers).toHaveLength(2);
    workers[1].respond(computed(postId(workers[1])));
    await next;
  });

  it('does not use fetch', async () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal('fetch', fetchSpy);
    const promise = computeData(buffer(), query, 'csv');
    await Promise.resolve();
    workers[0].respond(computed(postId(workers[0])));
    await promise;
    expect(fetchSpy).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});
