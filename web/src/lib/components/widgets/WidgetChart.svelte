<script lang="ts">
  import ChartView from '../chat/ChartView.svelte';
  import { chartSpecFromProps } from '../../widgets/catalog';
  import type { WidgetNodeProps } from './types';

  let { node, messageId = '', attachments = [] }: WidgetNodeProps = $props();
  const raw = $derived(chartSpecFromProps(node.props));
</script>

{#if raw}
  <div class="widget-chart">
    <ChartView {raw} {messageId} {attachments} allowSnapshot={false} />
  </div>
{:else}
  <div class="widget-node-error" role="status">Chart is missing or over 64 KiB.</div>
{/if}
