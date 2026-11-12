import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import CodingResultCard from './CodingResultCard.svelte';
import type { CodingResultPart } from '../../api';
import { app } from '../../app-state.svelte';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function result(overrides: Partial<CodingResultPart> = {}): CodingResultPart {
  return {
    type: 'coding_result',
    workspace_id: 'ws_1',
    workspace_title: 'Pizza game',
    summary: 'Built a single-page pizza game.',
    summary_truncated: false,
    changed_files: ['index.html', 'src/game.js'],
    changed_files_total: 2,
    changed_files_truncated: false,
    artifacts: ['pizza-game.zip'],
    artifacts_truncated: false,
    elapsed_seconds: 42,
    warnings: [],
    warnings_truncated: false,
    ...overrides
  };
}

describe('CodingResultCard', () => {
  it('renders the summary, changed files, artifacts and elapsed time', () => {
    const { getByRole, getByText } = render(CodingResultCard, { props: { result: result() } });
    expect(getByRole('region', { name: 'Coding result' })).toBeTruthy();
    expect(getByText('Pizza game')).toBeTruthy();
    expect(getByText('Built a single-page pizza game.')).toBeTruthy();
    expect(getByText('index.html')).toBeTruthy();
    expect(getByText('src/game.js')).toBeTruthy();
    expect(getByText('pizza-game.zip')).toBeTruthy();
    expect(getByText('Finished in 42s')).toBeTruthy();
  });

  it('renders a neutral empty state without inventing values', () => {
    const { getByText, queryByText, queryByRole } = render(CodingResultCard, {
      props: {
        result: result({
          workspace_title: '',
          summary: '',
          changed_files: [],
          changed_files_total: null,
          artifacts: [],
          elapsed_seconds: null
        })
      }
    });
    expect(getByText('The coding turn finished without a summary.')).toBeTruthy();
    expect(getByText('No changed files were reported.')).toBeTruthy();
    expect(queryByText(/Finished in/)).toBeNull();
    expect(queryByRole('region', { name: 'Artifacts' })).toBeNull();
  });

  it('reports a truncated changed-file list with the total', () => {
    const files = Array.from({ length: 50 }, (_, index) => `src/file-${index}.ts`);
    const { getByText } = render(CodingResultCard, {
      props: { result: result({ changed_files: files, changed_files_total: 73, changed_files_truncated: true }) }
    });
    expect(getByText('Showing the first 50 of 73 changed files.')).toBeTruthy();
  });

  it('does not invent a total when only the truncation flag is known', () => {
    const files = Array.from({ length: 50 }, (_, index) => `src/file-${index}.ts`);
    const { getByText } = render(CodingResultCard, {
      props: {
        result: result({
          changed_files: files,
          changed_files_total: null,
          changed_files_truncated: true
        })
      }
    });
    expect(getByText('Showing the first 50 changed files; more were omitted.')).toBeTruthy();
  });

  it('reports summary and artifact truncation', () => {
    const { getByText } = render(CodingResultCard, {
      props: {
        result: result({
          summary_truncated: true,
          artifacts: ['one.zip'],
          artifacts_truncated: true
        })
      }
    });
    expect(getByText('The summary is truncated for display.')).toBeTruthy();
    expect(getByText('More artifact names are omitted.')).toBeTruthy();
  });

  it('lists warnings', () => {
    const { getByRole, getByText } = render(CodingResultCard, {
      props: { result: result({ warnings: ['The event stream had a gap.'] }) }
    });
    expect(getByRole('region', { name: 'Coding warnings' })).toBeTruthy();
    expect(getByText('The event stream had a gap.')).toBeTruthy();
  });

  it('treats summary text as untrusted plain text, never HTML', () => {
    const payload = '<img src=x onerror="globalThis.__codingXss=1"> <script>bad()</script>';
    const { container, getByText } = render(CodingResultCard, {
      props: { result: result({ summary: payload }) }
    });
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
    expect(getByText(payload)).toBeTruthy();
  });

  it('opens the workspace manager focused on the result workspace', async () => {
    const open = vi.spyOn(app, 'openCodingWorkspace').mockImplementation(() => undefined);
    const { getByRole } = render(CodingResultCard, { props: { result: result() } });
    await fireEvent.click(getByRole('button', { name: 'Open workspace' }));
    expect(open).toHaveBeenCalledTimes(1);
    expect(open.mock.calls[0][0]).toBe('ws_1');
  });
});
