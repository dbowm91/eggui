<script lang="ts">
  import type { WidgetNodeProps } from './types';

  let { node }: WidgetNodeProps = $props();
  const orientation = $derived(typeof node.props.orientation === 'string' ? node.props.orientation : 'horizontal');
</script>

{#if orientation === 'vertical'}
  <div class="widget-divider widget-divider--vertical" role="separator" aria-orientation="vertical"></div>
{:else}
  <hr class="widget-divider" />
{/if}
