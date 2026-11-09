import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { tick } from 'svelte';
import WidgetTable from './WidgetTable.svelte';
import type { WidgetRenderChild } from './types';
import type { JsonValue, WidgetComponentNode } from '../../widgets/a2ui';

afterEach(() => cleanup());

function renderTable(columns: string[], rows: JsonValue[][], caption = '') {
  const node: WidgetComponentNode = {
    id: 'table',
    component: 'Table',
    props: { columns, rows, ...(caption ? { caption } : {}) },
    children: [],
    error: null,
    unsupported: false
  };
  return render(WidgetTable, {
    props: {
      node,
      surfaceId: 's1',
      messageId: '',
      attachments: [],
      model: {},
      onInput: () => {},
      onAction: () => {},
      renderChild: (() => {}) as unknown as WidgetRenderChild,
      depth: 1
    }
  });
}

async function openFullTable(container: HTMLElement) {
  const details = container.querySelector('details') as HTMLDetailsElement;
  details.open = true;
  await fireEvent(details, new Event('toggle'));
  await tick();
  return details;
}

describe('Widget table formatting', () => {
  it('formats, right-aligns and applies tabular nums to numeric columns only', () => {
    const { container } = renderTable(['Item', 'Amount'], [
      ['A', 72000],
      ['B', 1200.5],
      ['C', null]
    ]);
    const rows = container.querySelectorAll('tbody tr');
    const amountHeader = container.querySelectorAll('thead th')[1];
    const amountCells = [...rows].map(row => row.querySelectorAll('td')[1]);

    expect(amountHeader.classList.contains('widget-table-numeric')).toBe(true);
    expect(amountCells[0].textContent?.trim()).toBe('72,000');
    expect(amountCells[1].textContent?.trim()).toBe('1,200.5');
    expect(amountCells[2].textContent?.trim()).toBe('');
    for (const cell of amountCells) {
      expect(cell.classList.contains('widget-table-numeric')).toBe(true);
    }

    // An identifier column stays text, unchanged and without the numeric class.
    const itemHeader = container.querySelectorAll('thead th')[0];
    const firstItem = rows[0].querySelectorAll('td')[0];
    expect(itemHeader.classList.contains('widget-table-numeric')).toBe(false);
    expect(firstItem.textContent?.trim()).toBe('A');
    expect(firstItem.classList.contains('widget-table-numeric')).toBe(false);
  });

  it('does not coerce quoted numbers and leaves an all-null column as text', () => {
    const { container } = renderTable(['Code', 'Count', 'Empty'], [
      ['007', 3, null],
      ['008', 4, null]
    ]);
    const codeHeader = container.querySelectorAll('thead th')[0];
    const countHeader = container.querySelectorAll('thead th')[1];
    const emptyHeader = container.querySelectorAll('thead th')[2];
    const firstRow = container.querySelectorAll('tbody tr')[0].querySelectorAll('td');

    expect(codeHeader.classList.contains('widget-table-numeric')).toBe(false);
    expect(firstRow[0].textContent?.trim()).toBe('007');
    expect(countHeader.classList.contains('widget-table-numeric')).toBe(true);
    expect(emptyHeader.classList.contains('widget-table-numeric')).toBe(false);
    expect(firstRow[2].textContent?.trim()).toBe('');
  });

  it('treats a column as text when a cell in the first 50 rows is not a number', () => {
    const rows: JsonValue[][] = Array.from({ length: 60 }, (_, index) => [index, index < 40 ? index : 'forty']);
    const { container } = renderTable(['Index', 'Mixed'], rows);
    const header = container.querySelectorAll('thead th')[1];
    expect(header.classList.contains('widget-table-numeric')).toBe(false);
    expect(container.querySelectorAll('tbody tr')[0].querySelectorAll('td')[1].textContent?.trim()).toBe('0');
  });

  it('formats and aligns both the inline table and the mounted full table', async () => {
    const rows: JsonValue[][] = Array.from({ length: 250 }, (_, index) => [`Row ${index}`, 72000 + index]);
    const { container } = renderTable(['Item', 'Amount'], rows);

    const inlineAmount = container.querySelectorAll('tbody tr')[0].querySelectorAll('td')[1];
    expect(inlineAmount.textContent?.trim()).toBe('72,000');
    expect(inlineAmount.classList.contains('widget-table-numeric')).toBe(true);

    await openFullTable(container);

    const tables = container.querySelectorAll('table.widget-table');
    expect(tables).toHaveLength(2);
    const fullAmount = tables[1].querySelectorAll('tbody tr')[0].querySelectorAll('td')[1];
    expect(fullAmount.textContent?.trim()).toBe('72,000');
    expect(fullAmount.classList.contains('widget-table-numeric')).toBe(true);
    expect(tables[1].querySelectorAll('thead th')[1].classList.contains('widget-table-numeric')).toBe(true);
  });
});

describe('Widget table lazy full view', () => {
  it('renders one table while closed and all 2,000 rows after opening', async () => {
    const rows: JsonValue[][] = Array.from({ length: 2_000 }, (_, index) => [`Row ${index}`, index]);
    const { container } = renderTable(['Name', 'Index'], rows);

    expect(container.querySelectorAll('table.widget-table')).toHaveLength(1);
    expect(container.querySelectorAll('table.widget-table tbody tr')).toHaveLength(200);
    expect(container.querySelector('.widget-table-full summary')?.textContent).toContain('2,000');

    const details = container.querySelector('details') as HTMLDetailsElement;
    expect(details.open).toBe(false);
    await openFullTable(container);

    const tables = container.querySelectorAll('table.widget-table');
    expect(tables).toHaveLength(2);
    const fullRows = tables[1].querySelectorAll('tbody tr');
    expect(fullRows).toHaveLength(2_000);
    expect(fullRows[1_999].querySelectorAll('td')[0].textContent?.trim()).toBe('Row 1999');
    expect(fullRows[1_999].querySelectorAll('td')[1].textContent?.trim()).toBe('1,999');
  });

  it('keeps the full table mounted after the disclosure closes', async () => {
    const rows: JsonValue[][] = Array.from({ length: 201 }, (_, index) => [`Row ${index}`, index]);
    const { container } = renderTable(['Name', 'Index'], rows);
    expect(container.querySelectorAll('table.widget-table')).toHaveLength(1);

    const details = await openFullTable(container);
    expect(container.querySelectorAll('table.widget-table')).toHaveLength(2);

    details.open = false;
    await fireEvent(details, new Event('toggle'));
    await tick();
    expect(details.open).toBe(false);
    expect(container.querySelectorAll('table.widget-table')).toHaveLength(2);
  });

  it('keeps the region, caption and focusable scroll container', () => {
    const { container } = renderTable(['Name', 'Index'], [['A', 1]], 'Fixture table');
    const region = container.querySelector('[role="region"]');
    expect(region?.getAttribute('aria-label')).toBe('Fixture table');
    expect(region?.getAttribute('tabindex')).toBe('0');
    expect(container.querySelector('.widget-table caption')?.textContent).toBe('Fixture table');
  });
});
