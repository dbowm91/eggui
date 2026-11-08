<script lang="ts">
  let {
    label = 'Chart is being generated',
    caption = 'Rendering chart…'
  }: { label?: string; caption?: string } = $props();
</script>

<div class="chart-skeleton" role="status" aria-label={label}>
  <div class="chart-skeleton-block chart-skeleton-title" aria-hidden="true"></div>
  <div class="chart-skeleton-block" aria-hidden="true"></div>
  <div class="chart-skeleton-block chart-skeleton-block--short" aria-hidden="true"></div>
  <p class="chart-skeleton-caption">{caption}</p>
</div>
