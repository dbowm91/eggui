<script lang="ts">
  /**
   * Legend swatch that mirrors the plot's series encoding. Bar and pie series
   * use the same 6px hatch, angle, background and line colors as the plot;
   * area keeps the hatch and adds the line the plot also draws; line and
   * scatter keep their existing line and dot swatches.
   */
  let {
    index,
    uid,
    kind = 'pattern'
  }: {
    index: number;
    uid: string;
    kind?: 'pattern' | 'line' | 'area' | 'dot';
  } = $props();

  const patternId = $derived(`${uid}-swatch-${index}`);
  const angle = $derived((index * 21 + 30) % 180);
</script>

{#if kind === 'line'}
  <span class="chart-swatch chart-swatch--line chart-color-{index + 1}" aria-hidden="true"></span>
{:else if kind === 'dot'}
  <span class="chart-swatch chart-swatch--dot chart-color-{index + 1}" aria-hidden="true"></span>
{:else}
  <svg
    class="chart-swatch-svg"
    viewBox="0 0 14 10"
    width="14"
    height="10"
    aria-hidden="true"
    focusable="false"
  >
    <defs>
      <pattern
        id={patternId}
        patternUnits="userSpaceOnUse"
        width="6"
        height="6"
        patternTransform="rotate({angle})"
      >
        <rect class="chart-pattern-bg chart-color-{index + 1}" width="6" height="6"></rect>
        <line class="chart-pattern-line" x1="0" y1="0" x2="0" y2="6"></line>
      </pattern>
    </defs>
    <rect width="14" height="10" rx="2" fill="url(#{patternId})"></rect>
    {#if kind === 'area'}
      <line
        class="chart-swatch-line chart-color-{index + 1}"
        x1="0"
        y1="5"
        x2="14"
        y2="5"
      ></line>
    {/if}
  </svg>
{/if}
