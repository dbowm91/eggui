<script lang="ts">
  import type { WidgetNodeProps } from './types';

  let { node, renderChild, depth }: WidgetNodeProps = $props();
  const ordered = $derived(node.props.ordered === true);
</script>

{#if ordered}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <ol class="widget-list" tabindex="0">
    {#each node.children as child, index (child + index)}
      <li>{@render renderChild(child, depth + 1)}</li>
    {/each}
  </ol>
{:else}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <ul class="widget-list" tabindex="0">
    {#each node.children as child, index (child + index)}
      <li>{@render renderChild(child, depth + 1)}</li>
    {/each}
  </ul>
{/if}
