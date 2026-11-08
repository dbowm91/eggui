<script lang="ts">
  import type { WidgetNodeProps } from './types';

  let { node }: WidgetNodeProps = $props();
  const text = $derived(typeof node.props.text === 'string' ? node.props.text : '');
  const tone = $derived(typeof node.props.tone === 'string' ? node.props.tone : 'info');
</script>

<div class="widget-callout widget-callout--{tone}" role={tone === 'danger' ? 'alert' : undefined}>
  {text}
</div>
