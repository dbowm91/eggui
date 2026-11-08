<script lang="ts">
  import type { ChartSpec } from '../../chart-spec';
  import CartesianChart from './CartesianChart.svelte';

  let { spec, locale }: { spec: ChartSpec; locale?: string } = $props();
</script>

<CartesianChart {spec} {locale} kind="scatter" />
