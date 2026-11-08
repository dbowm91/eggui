<script lang="ts">
  import { untrack } from 'svelte';
  import { bindingPath, resolveWidgetValue, type JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node, surfaceId, model, onInput }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const min = $derived(typeof node.props.min === 'number' ? node.props.min : 0);
  const max = $derived(typeof node.props.max === 'number' && node.props.max > min ? node.props.max : min + 100);
  const step = $derived(typeof node.props.step === 'number' && node.props.step > 0 ? node.props.step : 1);
  const path = $derived(bindingPath(node.props.value));
  let value = $state(untrack(() => {
    const next = resolveWidgetValue(node.props.value, model);
    return typeof next === 'number' && Number.isFinite(next) ? next : min;
  }));

  $effect(() => {
    const next = resolveWidgetValue(node.props.value, model);
    if (typeof next === 'number' && Number.isFinite(next) && next !== value) value = next;
  });

  const id = $derived(`widget-slider-${surfaceId.replace(/[^A-Za-z0-9_-]/g, '-')}-${node.id.replace(/[^A-Za-z0-9_-]/g, '-')}`);

  function update(next: number) {
    value = next;
    if (path) onInput(path, next as JsonValue);
  }
</script>

<div class="widget-slider">
  <label class="widget-label" for={id}>{label}</label>
  <div class="widget-slider-row">
    <input
      id={id}
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      oninput={(event) => update(Number((event.currentTarget as HTMLInputElement).value))}
    />
    <output for={id} class="widget-slider-value">{value}</output>
  </div>
</div>
