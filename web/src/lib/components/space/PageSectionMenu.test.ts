import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import PageSectionMenu from './PageSectionMenu.svelte';

afterEach(cleanup);

function renderMenu(overrides: Record<string, unknown> = {}) {
  const props = {
    headingKey: '2|first|1',
    headingText: 'First',
    open: true,
    onOpenChange: vi.fn(),
    onInsert: vi.fn(),
    onMove: vi.fn(),
    onDuplicate: vi.fn(),
    onCopyLink: vi.fn(),
    onDelete: vi.fn(),
    ...overrides
  };
  return { ...render(PageSectionMenu, { props }), props };
}

describe('PageSectionMenu', () => {
  it('portals the complete action menu and dispatches the chosen section operation', async () => {
    const { container, props } = renderMenu();
    const menu = await screen.findByRole('menu');
    expect(menu.closest('.space-editor-preview')).toBeNull();
    expect(screen.getByRole('menuitem', { name: 'Insert below' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Move up' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Move down' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Duplicate' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Copy link' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }));
    expect(props.onDuplicate).toHaveBeenCalledWith('2|first|1');
    expect(container.querySelector('[data-section-handle]')).toBeTruthy();
  });

  it('opens and submits the one-line insert form', async () => {
    const { props } = renderMenu();
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Insert below' }));
    const input = await screen.findByRole('textbox', { name: 'New heading' }) as HTMLInputElement;
    await waitFor(() => expect(document.activeElement).toBe(input));
    await fireEvent.input(input, { target: { value: 'Inserted title' } });
    await fireEvent.submit(input.closest('form')!);
    expect(props.onInsert).toHaveBeenCalledWith('2|first|1', 'Inserted title');
    expect(props.onOpenChange).toHaveBeenCalledWith(false);
  });

  it('honors read-only and sibling-boundary states', () => {
    renderMenu({ disabled: true, canMoveUp: false, canMoveDown: false });
    expect((screen.getByRole('button', { name: 'Actions for section First' }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByRole('menuitem', { name: 'Move up' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Move down' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Duplicate' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Delete' }).getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('menuitem', { name: 'Copy link' }).getAttribute('aria-disabled')).not.toBe('true');
  });
});
