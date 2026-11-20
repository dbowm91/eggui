import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { BlackboardEntryRecord } from '../../api';
import BlackboardPanel from './BlackboardPanel.svelte';

const entries: BlackboardEntryRecord[] = [
  { id: 'finding', group_id: 'g', author_agent_id: 'a', kind: 'finding', title: 'Observed', body: 'A read-only finding', tags: '', status: 'open', created_at_ms: 1, updated_at_ms: 1 },
  { id: 'decision', group_id: 'g', author_agent_id: 'a', kind: 'decision', title: 'Accepted', body: 'A recorded decision', tags: '', status: 'resolved', created_at_ms: 2, updated_at_ms: 2 }
];

describe('BlackboardPanel', () => {
  it('filters entries while exposing no edit controls', async () => {
    render(BlackboardPanel, { props: { entries } });
    expect(screen.getByText('A read-only finding')).toBeTruthy();
    expect(screen.getByText('A recorded decision')).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
    await fireEvent.change(screen.getByLabelText('Kind'), { target: { value: 'finding' } });
    expect(screen.getByText('A read-only finding')).toBeTruthy();
    expect(screen.queryByText('A recorded decision')).toBeNull();
  });
});
