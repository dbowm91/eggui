import { computeDataQuery, type ComputedData, type DataFormat, type DataQuery } from '../lib/data/transform';

export type DataWorkerRequest = {
  id: number;
  bytes: ArrayBuffer;
  spec: DataQuery;
  format: DataFormat;
};

export type DataWorkerResponse =
  | ({ id: number; ok: true } & ComputedData)
  | { id: number; ok: false; error: string };

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<DataWorkerRequest>) => void) | null;
  postMessage: (message: DataWorkerResponse) => void;
};

function bounded(error: unknown): string {
  const message = error instanceof Error ? error.message : 'The attachment could not be processed.';
  return message.slice(0, 300);
}

scope.onmessage = event => {
  const { id, bytes, spec, format } = event.data;
  try {
    const result = computeDataQuery(bytes, spec, format);
    scope.postMessage({ id, ok: true, ...result });
  } catch (error) {
    scope.postMessage({ id, ok: false, error: bounded(error) });
  }
};
