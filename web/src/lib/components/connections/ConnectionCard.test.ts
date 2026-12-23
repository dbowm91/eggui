import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import type { Connection } from '../../api';
import ConnectionCard from './ConnectionCard.svelte';

afterEach(() => cleanup());

function connection(authentication_configured: boolean): Connection {
  return {
    id: 'conn-1',
    name: 'Local models',
    base_url: 'http://127.0.0.1:11434/v1',
    models_url: null,
    authentication_configured,
    send_opencode_session: false
  };
}

describe('ConnectionCard authentication badge', () => {
  it('uses a neutral Keyless badge when authentication is not configured', () => {
    const { getByText } = render(ConnectionCard, { props: { connection: connection(false) } });
    const badge = getByText('Keyless');

    expect(badge.classList.contains('badge')).toBe(true);
    expect(badge.classList.contains('badge--danger')).toBe(false);
    expect(badge.textContent).not.toContain('No key');
  });

  it('keeps the success badge when a key is configured', () => {
    const { getByText } = render(ConnectionCard, { props: { connection: connection(true) } });
    const badge = getByText('Key set');

    expect(badge.classList.contains('badge--success')).toBe(true);
  });
});
