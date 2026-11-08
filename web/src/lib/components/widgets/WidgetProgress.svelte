<script lang="ts">
  import { resolveWidgetValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node, model }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const rawValue = $derived(resolveWidgetValue(node.props.value, model));
  const rawMax = $derived(resolveWidgetValue(node.props.max, model));
  const max = $derived(typeof rawMax === 'number' && rawMax > 0 ? rawMax : 100);
  const value = $derived(typeof rawValue === 'number' && Number.isFinite(rawValue) ? Math.min(max, Math.max(0, rawValue)) : 0);
  const percent = $derived(max > 0 ? Math.round((value / max) * 100) : 0);
</script>

<div class="widget-progress">
  {#if label}<span class="widget-progress-label">{label}</span>{/if}
  <progress class="widget-progress-bar" value={value} max={max} aria-label={label || 'Progress'}>{percent}%</progress>
  <span class="widget-progress-value">{percent}%</span>
</div>
