<script lang="ts">
  import ChartView from '../chat/ChartView.svelte';
  import { chartComponentIdentity } from '../../data/snapshot';
  import { chartSpecFromProps } from '../../widgets/catalog';
  import type { WidgetNodeProps } from './types';

  let {
    node,
    surfaceId,
    messageId = '',
    attachments = [],
    fenceIndex,
    allowSnapshot = false
  }: WidgetNodeProps = $props();
  const raw = $derived(chartSpecFromProps(node.props));
  const identity = $derived(
    raw && typeof fenceIndex === 'number' && fenceIndex >= 0
      ? chartComponentIdentity(fenceIndex, surfaceId, node.id, raw)
      : null
  );
</script>

{#if raw}
  <div class="widget-chart">
    <ChartView {raw} {messageId} {attachments} fenceIndex={fenceIndex} {identity} {allowSnapshot} />
  </div>
{:else}
  <div class="widget-node-error" role="status">Chart is missing or over 64 KiB.</div>
{/if}
