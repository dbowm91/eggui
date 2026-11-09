import { createParseCache } from '../lib/data/parse-cache';
import { runDataQuery, type ComputedData, type DataFormat, type DataQuery } from '../lib/data/transform';

export type DataWorkerRequest = {
  id: number;
  bytes: ArrayBuffer;
  spec: DataQuery;
  format: DataFormat;
};

export type DataWorkerResponse =
  /**
   * `parse_hit` is a debug signal: it is true when the parsed table came from
   * the worker cache instead of being parsed again. The main thread ignores it.
   */
  | ({ id: number; ok: true; parse_hit?: boolean } & ComputedData)
  | { id: number; ok: false; error: string };

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<DataWorkerRequest>) => void) | null;
  postMessage: (message: DataWorkerResponse) => void;
};

const cache = createParseCache();

function bounded(error: unknown): string {
  const message = error instanceof Error ? error.message : 'The attachment could not be processed.';
  return message.slice(0, 300);
}

async function compute({ id, bytes, spec, format }: DataWorkerRequest): Promise<void> {
  try {
    const { table, hit } = await cache.load(bytes, format);
    const result = runDataQuery(table, spec);
    scope.postMessage({ id, ok: true, ...result, parse_hit: hit });
  } catch (error) {
    scope.postMessage({ id, ok: false, error: bounded(error) });
  }
}

scope.onmessage = event => {
  void compute(event.data);
};
