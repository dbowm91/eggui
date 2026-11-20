import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';

vi.mock('../../api', async importOriginal => {
  const actual = await importOriginal<typeof import('../../api')>();
  return { ...actual, agentMessages: vi.fn() };
});
import { agentMessages } from '../../api';
import AgentMessages from './AgentMessages.svelte';

beforeEach(() => {
  const unavailable = Object.assign(new Error('Not found'), { status: 404 });
  vi.mocked(agentMessages).mockReset().mockRejectedValue(unavailable);
});
afterEach(() => cleanup());

describe('AgentMessages', () => {
  it('renders a non-blocking unavailable state when the message route is absent', async () => {
    render(AgentMessages, { props: { agentId: 'agent-1', viewerAgentId: 'root-1' } });
    const unavailable = await screen.findByText('Agent messages are not available yet.');
    expect(unavailable.getAttribute('role')).toBe('status');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('button')).toBeNull();
  });
});
