import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import ForcePasswordChange from './ForcePasswordChange.svelte';

afterEach(() => cleanup());

describe('ForcePasswordChange confirmation feedback', () => {
  it('shows an inline mismatch message and clears it when the fields match', async () => {
    const { container, getByRole } = render(ForcePasswordChange, { props: { onSubmit: vi.fn() } });
    const next = container.querySelector('input[name="new-password"]') as HTMLInputElement;
    const confirm = container.querySelector('input[name="confirm-password"]') as HTMLInputElement;
    const submit = getByRole('button', { name: 'Change password' }) as HTMLButtonElement;

    await fireEvent.input(next, { target: { value: 'correct horse battery' } });
    await fireEvent.input(confirm, { target: { value: 'different horse' } });

    expect(getByRole('alert').textContent).toContain('Passwords do not match.');
    expect(confirm.getAttribute('aria-invalid')).toBe('true');
    expect(confirm.getAttribute('aria-describedby')).toBe('password-confirm-error');
    expect(submit.disabled).toBe(true);

    await fireEvent.input(confirm, { target: { value: 'correct horse battery' } });
    expect(container.querySelector('#password-confirm-error')).toBeNull();
    expect(confirm.hasAttribute('aria-invalid')).toBe(false);
    expect(confirm.hasAttribute('aria-describedby')).toBe(false);
    expect(submit.disabled).toBe(false);
  });
});
