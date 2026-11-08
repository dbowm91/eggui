<script lang="ts">
  import type { JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node }: WidgetNodeProps = $props();

  const columns = $derived(Array.isArray(node.props.columns)
    ? node.props.columns.filter((column): column is string => typeof column === 'string')
    : []);
  const rows = $derived(Array.isArray(node.props.rows) ? node.props.rows : []);
  const caption = $derived(typeof node.props.caption === 'string' ? node.props.caption : '');
  const inlineRows = $derived(rows.slice(0, 200));


  function cellText(value: JsonValue): string {
    if (value === null) return '';
    if (typeof value === 'string') return value;
    if (typeof value === 'number' || typeof value === 'boolean') return String(value);
    return '';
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
            <th scope="col">{column}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each inlineRows as row, index (index)}
          <tr>
            {#each columns as _column, columnIndex (columnIndex)}
              <td>{cellText(Array.isArray(row) ? row[columnIndex] ?? null : null)}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if rows.length > 200}
    <details class="widget-table-full">
      <summary>Show all {rows.length.toLocaleString()} rows</summary>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="widget-table-scroll" role="region" aria-label="Full table" tabindex="0">
        <table class="widget-table">
          <thead>
            <tr>
              {#each columns as column, index (index)}
                <th scope="col">{column}</th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each rows as row, index (index)}
              <tr>
                {#each columns as _column, columnIndex (columnIndex)}
                  <td>{cellText(Array.isArray(row) ? row[columnIndex] ?? null : null)}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  {/if}
</div>
