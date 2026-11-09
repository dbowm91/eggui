<script lang="ts">
  import type { JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node }: WidgetNodeProps = $props();

  const INLINE_ROW_LIMIT = 200;
  const NUMERIC_SAMPLE_ROWS = 50;
  const NUMBER_FORMAT_OPTIONS: Intl.NumberFormatOptions = { maximumFractionDigits: 2 };

  function tableLocale(): string {
    try {
      if (typeof navigator !== 'undefined' && typeof navigator.language === 'string' && navigator.language) {
        return navigator.language;
      }
    } catch {
      // Fall through to the fixed fallback.
    }
    return 'en';
  }

  function createNumberFormat(locale: string): Intl.NumberFormat {
    try {
      return new Intl.NumberFormat(locale, NUMBER_FORMAT_OPTIONS);
    } catch {
      return new Intl.NumberFormat('en', NUMBER_FORMAT_OPTIONS);
    }
  }

  const locale = tableLocale();
  const numberFormat = createNumberFormat(locale);

  const columns = $derived(Array.isArray(node.props.columns)
    ? node.props.columns.filter((column): column is string => typeof column === 'string')
    : []);
  const rows = $derived(Array.isArray(node.props.rows) ? node.props.rows : []);
  const caption = $derived(typeof node.props.caption === 'string' ? node.props.caption : '');
  const inlineRows = $derived(rows.slice(0, INLINE_ROW_LIMIT));
  const rowLabel = $derived(rows.length.toLocaleString(locale));
  const numericColumns = $derived.by(() => columns.map((_column, index) => isNumericColumn(index)));

  let fullOpen = $state(false);
  let fullMounted = $state(false);

  /**
   * A column is numeric only when every non-null cell in the first 50 rows is
   * a JSON number. Strings such as "007" stay text, and an all-null column is
   * not numeric.
   */
  function isNumericColumn(columnIndex: number): boolean {
    let sawNumber = false;
    for (const row of rows.slice(0, NUMERIC_SAMPLE_ROWS)) {
      const value = Array.isArray(row) ? (columnIndex < row.length ? row[columnIndex] : null) : null;
      if (value === null || value === undefined) continue;
      if (typeof value !== 'number' || !Number.isFinite(value)) return false;
      sawNumber = true;
    }
    return sawNumber;
  }

  function cellText(value: JsonValue | undefined, numeric: boolean): string {
    if (value === null || value === undefined) return '';
    if (typeof value === 'string') return value;
    if (typeof value === 'number') return numeric ? numberFormat.format(value) : String(value);
    if (typeof value === 'boolean') return String(value);
    return '';
  }

  function handleToggle(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement | null;
    if (!details) return;
    fullOpen = details.open;
    if (details.open) fullMounted = true;
  }
</script>

<div class="widget-table-block">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="widget-table-scroll" role="region" aria-label={caption || 'Table'} tabindex="0">
    <table class="widget-table">
      {#if caption}<caption>{caption}</caption>{/if}
      <thead>
        <tr>
          {#each columns as column, index (index)}
            <th scope="col" class:widget-table-numeric={numericColumns[index]}>{column}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each inlineRows as row, index (index)}
          <tr>
            {#each columns as _column, columnIndex (columnIndex)}
              <td class:widget-table-numeric={numericColumns[columnIndex]}>
                {cellText(Array.isArray(row) ? row[columnIndex] ?? null : null, numericColumns[columnIndex])}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if rows.length > INLINE_ROW_LIMIT}
    <details class="widget-table-full" bind:open={fullOpen} ontoggle={handleToggle}>
      <summary>Show all {rowLabel} rows</summary>
      {#if fullMounted}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="widget-table-scroll" role="region" aria-label="Full table" tabindex="0">
          <table class="widget-table">
            <thead>
              <tr>
                {#each columns as column, index (index)}
                  <th scope="col" class:widget-table-numeric={numericColumns[index]}>{column}</th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each rows as row, index (index)}
                <tr>
                  {#each columns as _column, columnIndex (columnIndex)}
                    <td class:widget-table-numeric={numericColumns[columnIndex]}>
                      {cellText(Array.isArray(row) ? row[columnIndex] ?? null : null, numericColumns[columnIndex])}
                    </td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </details>
  {/if}
</div>
