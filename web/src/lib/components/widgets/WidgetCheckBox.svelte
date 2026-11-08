<script lang="ts">
  import { untrack } from 'svelte';
  import { bindingPath, resolveWidgetValue, type JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node, model, onInput }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const path = $derived(bindingPath(node.props.value));
  let checked = $state(untrack(() => resolveWidgetValue(node.props.value, model) === true));

  $effect(() => {
    const next = resolveWidgetValue(node.props.value, model);
    if (typeof next === 'boolean' && next !== checked) checked = next;
  });

  function update(next: boolean) {
    checked = next;
    if (path) onInput(path, next as JsonValue);
  }
</script>

<label class="widget-check">
  <input type="checkbox" checked={checked} onchange={(event) => update((event.currentTarget as HTMLInputElement).checked)} />
  <span>{label}</span>
</label>
