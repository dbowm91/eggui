<script lang="ts">
  import type { WidgetPart } from '../../api';
  import { app } from '../../app-state.svelte';
  import { pluginLabel } from '../../plugins';

  /**
   * M006: a `widget_ready` part seen while the run is still streaming. The
   * interactive iframe mounts only once the widget is in its final container,
   * so this card must stay cheap: no sandbox session and no controls.
   */
  let { widget }: { widget: WidgetPart } = $props();

  const plugin = $derived(app.findPlugin(widget.plugin_id));
  const pluginName = $derived(pluginLabel(plugin, widget.plugin_id));
</script>

<div class="widget-ready-card">
  <p class="widget-ready-name">Widget by {pluginName}</p>
  {#if widget.content_text}
    <p class="widget-ready-text" dir="auto">{widget.content_text}</p>
  {/if}
  <p class="widget-ready-note">Interactive widget will appear when the answer finishes.</p>
</div>
