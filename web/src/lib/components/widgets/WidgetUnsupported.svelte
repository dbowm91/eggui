<script lang="ts">
  import type { WidgetComponentNode } from '../../widgets/a2ui';

  let { node }: { node: WidgetComponentNode } = $props();
</script>

<div class="widget-node-error" role="status">
  <strong>{node.unsupported ? 'Unsupported widget' : 'Widget unavailable'}</strong>
  {#if node.unsupported}<span class="widget-node-error-name">{node.component}</span>{/if}
  {#if node.error && !node.unsupported}<span>{node.error}</span>{/if}
</div>
