<script lang="ts">
  import type { WidgetNodeProps } from './types';

  let { node, renderChild, depth }: WidgetNodeProps = $props();
  const gap = $derived(typeof node.props.gap === 'string' ? node.props.gap : 'md');
  const align = $derived(typeof node.props.align === 'string' ? node.props.align : 'stretch');
  const justify = $derived(typeof node.props.justify === 'string' ? node.props.justify : 'start');
</script>

<div class="widget-column widget-gap-{gap} widget-align-{align} widget-justify-{justify}">
  {#each node.children as child, index (child + index)}
    {@render renderChild(child, depth + 1)}
  {/each}
</div>
