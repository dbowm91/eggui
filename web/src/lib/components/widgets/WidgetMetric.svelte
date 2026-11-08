<script lang="ts">
  import { appLocale, formatChartNumber, type ChartValueFormat } from '../../chart-spec';
  import { resolveWidgetValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node, model }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const raw = $derived(resolveWidgetValue(node.props.value, model));
  const format = $derived(typeof node.props.format === 'string' ? node.props.format : 'number');
  const delta = $derived(typeof node.props.delta === 'string' ? node.props.delta : '');
  const valueText = $derived(
    typeof raw === 'number' && Number.isFinite(raw)
      ? formatChartNumber(raw, format as ChartValueFormat, appLocale())
      : raw === null || raw === undefined
        ? '—'
        : String(raw)
  );
</script>

<div class="widget-metric">
  <span class="widget-metric-label">{label}</span>
  <span class="widget-metric-value">{valueText}</span>
  {#if delta}<span class="widget-metric-delta">{delta}</span>{/if}
</div>
