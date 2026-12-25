import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import WorkspaceManagerDialog from './WorkspaceManagerDialog.svelte';
import { app } from '../../app-state.svelte';
import type { CodingWorkspace, CodingWorkspaceFiles } from '../../api';

function workspace(overrides: Partial<CodingWorkspace> = {}): CodingWorkspace {
  return {
    id: 'ws_1',
    title: 'Payments prototype',
    state: 'stopped',
    conversation_id: null,
    runtime_version: null,
    bytes: 2048,
    bytes_measured_at_ms: null,
    created_at_ms: 1,
    last_used_at_ms: Date.now() - 5 * 60_000,
    deleted_at_ms: null,
    last_error: null,
    active: false,
    ...overrides
  };
}

function listing(path: string, entries: CodingWorkspaceFiles['entries']): CodingWorkspaceFiles {
  return { path, entries, truncated: false };
}

function row(title: string): HTMLElement {
  const heading = screen.getByText(title);
  const item = heading.closest('li');
  if (!item) throw new Error(`No row for ${title}`);
  return item as HTMLElement;
}

beforeEach(() => {
  app.codingWorkspaceManagerOpen = true;
  app.codingWorkspaces = [];
  app.codingWorkspacesIncludeDeleted = false;
  app.codingWorkspacesLoading = false;
  app.codingWorkspacesLoaded = true;
  app.codingWorkspacesError = '';
  app.codingWorkspaceStorage = { live: 0, running: 0, deleted: 0, bytes: 0 };
  app.codingWorkspaceBusy = '';
  app.codingWorkspaceFiles = null;
  app.codingWorkspaceFilesPath = '';
  app.codingWorkspaceFilesBusy = false;
  app.codingWorkspaceFilesError = '';
  app.codingRuntime = null;
  vi.spyOn(app, 'loadCodingWorkspaces').mockImplementation(async (includeDeleted = false) => {
    app.codingWorkspacesIncludeDeleted = includeDeleted;
  });
  vi.spyOn(app, 'loadCodingWorkspaceFiles').mockResolvedValue(listing('', []));
});

afterEach(() => {
  cleanup();
  app.codingWorkspaceManagerOpen = false;
  app.codingWorkspaces = [];
  app.codingWorkspacesLoaded = false;
  app.codingWorkspacesError = '';
  app.codingWorkspaceStorage = null;
  app.codingWorkspaceBusy = '';
  vi.restoreAllMocks();
});

describe('WorkspaceManagerDialog', () => {
  it('shows the empty state with Create workspace and no path field', async () => {
    render(WorkspaceManagerDialog);
    expect(await screen.findByText('No coding workspaces yet')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Create workspace/ })).toBeTruthy();
    expect(screen.getByText(/you never choose a path/i)).toBeTruthy();
    expect(screen.queryByLabelText(/path/i)).toBeNull();
  });

  it('shows a loading state before the first list load settles', async () => {
    app.codingWorkspacesLoaded = false;
    app.codingWorkspacesLoading = true;
    render(WorkspaceManagerDialog);
    expect(await screen.findByText('Loading workspaces…')).toBeTruthy();
  });

  it('renders a running workspace with size, activity, chat link and actions', async () => {
    app.codingWorkspaces = [workspace({ state: 'running', conversation_id: 'conv_1', bytes: 4096 })];
    app.codingWorkspaceStorage = { live: 1, running: 1, deleted: 0, bytes: 4096 };
    render(WorkspaceManagerDialog);
    await screen.findByText('Payments prototype');
    expect(screen.getByText('Running')).toBeTruthy();
    expect(within(row('Payments prototype')).getByText('4 KiB')).toBeTruthy();
    expect(screen.getByText('1 running')).toBeTruthy();
    expect(screen.getByText('1 live')).toBeTruthy();
    expect(screen.getByRole('button', { name: /Open chat/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Stop/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Clean artifacts/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Delete/ })).toBeTruthy();
    expect(screen.queryByRole('button', { name: /^Start/ })).toBeNull();
  });

  it('disables delete and explains why while the workspace is active', async () => {
    app.codingWorkspaces = [workspace({ state: 'running', active: true })];
    render(WorkspaceManagerDialog);
    const item = row('Payments prototype');
    expect(within(item).getByRole('button', { name: /Delete/ }).hasAttribute('disabled')).toBe(true);
    expect(within(item).getByText(/Busy: an operation is in progress/)).toBeTruthy();
    expect(within(item).getByText('Busy')).toBeTruthy();
  });

  it('renders an error state with its last error and a retry start', async () => {
    app.codingWorkspaces = [workspace({ state: 'error', last_error: 'the helper exited before the workspace became ready' })];
    app.codingWorkspacesError = 'The coding runtime failed.';
    render(WorkspaceManagerDialog);
    const item = row('Payments prototype');
    expect(within(item).getByText('Error')).toBeTruthy();
    expect(within(item).getByText('the helper exited before the workspace became ready')).toBeTruthy();
    expect(within(item).getByRole('button', { name: /Retry start/ })).toBeTruthy();
    expect(screen.getByRole('alert').textContent).toContain('The coding runtime failed.');
  });

  it('hides tombstones until Show deleted is on', async () => {
    app.codingWorkspaces = [
      workspace(),
      workspace({ id: 'ws_2', title: 'Old prototype', state: 'deleted', deleted_at_ms: Date.now() })
    ];
    render(WorkspaceManagerDialog);
    await screen.findByText('Payments prototype');
    expect(screen.queryByText('Old prototype')).toBeNull();
    await fireEvent.click(screen.getByLabelText('Show deleted'));
    await waitFor(() => expect(screen.getByText('Old prototype')).toBeTruthy());
    expect(app.loadCodingWorkspaces).toHaveBeenCalledWith(true);
    expect(screen.getByText('Deleted')).toBeTruthy();
  });

  it('confirms a delete with the title and size before removing', async () => {
    app.codingWorkspaces = [workspace({ bytes: 2048 })];
    vi.spyOn(app, 'deleteCodingWorkspace').mockResolvedValue(true);
    render(WorkspaceManagerDialog);
    const item = row('Payments prototype');
    await fireEvent.click(within(item).getByRole('button', { name: /Delete/ }));
    expect(screen.getByText(/Delete “Payments prototype”\?/)).toBeTruthy();
    const confirm = screen.getByRole('group', { name: /Confirm delete/ });
    expect(within(confirm).getByText(/2 KiB/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Delete workspace' }));
    expect(app.deleteCodingWorkspace).toHaveBeenCalledWith('ws_1');
    await waitFor(() => expect(screen.queryByText(/Delete “Payments prototype”\?/)).toBeNull());
  });

  it('cleans build artifacts with checkboxes and per-file delete', async () => {
    app.codingWorkspaces = [workspace()];
    vi.spyOn(app, 'loadCodingWorkspaceFiles').mockImplementation(async (_id: string, path = '') => {
      if (path === '') {
        return listing('', [
          { name: 'node_modules', kind: 'dir', bytes: 0, modified_at_ms: null },
          { name: 'notes.txt', kind: 'file', bytes: 12, modified_at_ms: null }
        ]);
      }
      return listing(path, []);
    });
    const deleteFiles = vi.spyOn(app, 'deleteCodingWorkspaceFiles').mockResolvedValue({
      deleted: ['node_modules'],
      failed: []
    });
    render(WorkspaceManagerDialog);
    const item = row('Payments prototype');
    await fireEvent.click(within(item).getByRole('button', { name: /Clean artifacts/ }));
    const checkbox = await screen.findByLabelText('node_modules');
    await fireEvent.click(checkbox);
    await fireEvent.click(screen.getByRole('button', { name: /Delete selected \(1\)/ }));
    expect(deleteFiles).toHaveBeenCalledWith('ws_1', ['node_modules']);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Delete notes.txt' })).toBeTruthy());
    await waitFor(() => expect(
      (screen.getByRole('button', { name: 'Delete notes.txt' }) as HTMLButtonElement).disabled
    ).toBe(false));
    await fireEvent.click(screen.getByRole('button', { name: 'Delete notes.txt' }));
    await waitFor(() => expect(deleteFiles).toHaveBeenCalledWith('ws_1', ['notes.txt']));
  });

  it('ignores a stale artifact scan after switching to another workspace', async () => {
    app.codingWorkspaces = [workspace(), workspace({ id: 'ws_2', title: 'Docs prototype' })];
    let resolveFirst: ((value: CodingWorkspaceFiles) => void) | null = null;
    const firstScan = new Promise<CodingWorkspaceFiles>(resolve => {
      resolveFirst = resolve;
    });
    vi.spyOn(app, 'loadCodingWorkspaceFiles').mockImplementation((id: string) => {
      if (id === 'ws_1') return firstScan;
      return Promise.resolve(listing('', [{ name: 'dist', kind: 'dir', bytes: 0, modified_at_ms: null }]));
    });
    const deleteFiles = vi.spyOn(app, 'deleteCodingWorkspaceFiles').mockResolvedValue({
      deleted: ['dist'],
      failed: []
    });
    render(WorkspaceManagerDialog);
    await fireEvent.click(within(row('Payments prototype')).getByRole('button', { name: /Clean artifacts/ }));
    expect(screen.getByText('Looking for artifacts…')).toBeTruthy();
    await fireEvent.click(within(row('Docs prototype')).getByRole('button', { name: /Clean artifacts/ }));
    const distBox = await screen.findByLabelText('dist');
    await fireEvent.click(distBox);
    // The first workspace's scan resolves late and must not replace the second workspace's tree.
    resolveFirst!(listing('', [{ name: 'node_modules', kind: 'dir', bytes: 0, modified_at_ms: null }]));
    await waitFor(() => expect(screen.queryByText('Looking for artifacts…')).toBeNull());
    expect(screen.getByLabelText('dist')).toBeTruthy();
    expect(screen.queryByLabelText('node_modules')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: /Delete selected \(1\)/ }));
    expect(deleteFiles).toHaveBeenCalledWith('ws_2', ['dist']);
  });

  it('keeps a rejected path selected and shows the failure code', async () => {
    app.codingWorkspaces = [workspace()];
    vi.spyOn(app, 'loadCodingWorkspaceFiles').mockResolvedValue(
      listing('', [{ name: 'node_modules', kind: 'dir', bytes: 0, modified_at_ms: null }])
    );
    vi.spyOn(app, 'deleteCodingWorkspaceFiles').mockResolvedValue({
      deleted: [],
      failed: [{ path: 'node_modules', code: 'invalid_workspace_path' }]
    });
    render(WorkspaceManagerDialog);
    const item = row('Payments prototype');
    await fireEvent.click(within(item).getByRole('button', { name: /Clean artifacts/ }));
    const checkbox = await screen.findByLabelText('node_modules');
    await fireEvent.click(checkbox);
    await fireEvent.click(screen.getByRole('button', { name: /Delete selected \(1\)/ }));
    await waitFor(() => expect(screen.getByText('node_modules — invalid_workspace_path')).toBeTruthy());
    expect((screen.getByLabelText('node_modules') as HTMLInputElement).checked).toBe(true);
  });

  it('says the runtime is not ready instead of pretending a VM can start', async () => {
    app.codingRuntime = {
      supported: true,
      setup_state: 'not_installed',
      helper_version: null,
      containerization_commit: null,
      kernel_version: null,
      initfs_version: null,
      image_store_ok: false,
      active_helpers: 0,
      bytes: 0,
      current: null,
      versions: [],
      issues: [],
      last_error: null,
      os_version: '26.6.2'
    };
    render(WorkspaceManagerDialog);
    expect(await screen.findByText(/The coding runtime is not ready/)).toBeTruthy();
    expect(screen.getByRole('button', { name: /Open Settings → Coding/ })).toBeTruthy();
  });
});
