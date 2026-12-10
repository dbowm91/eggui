import { pageLineDiff, type PageDiffLine } from '../../space-api';

/**
 * Space M007: the receipt.
 *
 * A receipt is the review moment. It names the author, the revision and the
 * bounded line diff of the write a run made, and it carries the undo.
 */
export type PageReceipt = {
  runId: string;
  /** False when the run answered without writing to the page. */
  changed: boolean;
  revision: number;
  previousRevision: number;
  author: string;
  lines: PageDiffLine[];
  outputCapped: boolean;
  beforeCut: boolean;
  afterCut: boolean;
  undone: boolean;
};

/**
 * Build the receipt of one run against the head the run started from.
 *
 * The diff is the bounded line diff the proposal inbox uses, so a receipt
 * and a proposal read the same way and cost the same to render.
 */
export function buildReceipt(input: {
  runId: string;
  previousRevision: number;
  previousBody: string;
  revision: number;
  body: string;
  author: string;
}): PageReceipt {
  const diff = pageLineDiff(input.previousBody, input.body);
  return {
    runId: input.runId,
    changed: input.revision !== input.previousRevision,
    revision: input.revision,
    previousRevision: input.previousRevision,
    author: input.author,
    lines: diff.lines,
    outputCapped: diff.outputCapped,
    beforeCut: diff.beforeCut,
    afterCut: diff.afterCut,
    undone: false
  };
}
