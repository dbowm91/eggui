<script lang="ts">
  import { untrack } from 'svelte';
  import { bindingPath, resolveWidgetValue, type JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  type Choice = { value: string; label: string };

  let { node, surfaceId, model, onInput }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const options = $derived(
    Array.isArray(node.props.options)
      ? node.props.options
          .filter((option): option is Record<string, JsonValue> => option !== null && typeof option === 'object' && !Array.isArray(option))
          .map(option => ({ value: String(option.value ?? ''), label: String(option.label ?? '') }))
          .filter(option => option.value)
      : []
  );
  const multiple = $derived(node.props.multiple === true);
  const path = $derived(bindingPath(node.props.value));
  let values = $state<string[]>(untrack(() => {
    const next = resolveWidgetValue(node.props.value, model);
    return Array.isArray(next) ? next.filter((value): value is string => typeof value === 'string') : [];
  }));
  let single = $state(untrack(() => {
    const next = resolveWidgetValue(node.props.value, model);
    return typeof next === 'string' ? next : '';
  }));

  $effect(() => {
    const next = resolveWidgetValue(node.props.value, model);
    if (Array.isArray(next)) values = next.filter((value): value is string => typeof value === 'string');
    else if (typeof next === 'string') single = next;
  });

  function updateSingle(next: string) {
    single = next;
    if (path) onInput(path, next as JsonValue);
  }

  function toggle(next: string, checked: boolean) {
    const set = new Set(values);
    if (checked) set.add(next);
    else set.delete(next);
    values = [...set];
    if (path) onInput(path, values as JsonValue);
  }

  const useSelect = $derived(!multiple && options.length > 8);
  const name = $derived(`widget-choice-${surfaceId.replace(/[^A-Za-z0-9_-]/g, '-')}-${node.id.replace(/[^A-Za-z0-9_-]/g, '-')}`);
</script>

<fieldset class="widget-choice">
  <legend class="widget-label">{label}</legend>
  {#if useSelect}
    <select
      class="select widget-choice-select"
      aria-label={label}
      value={single}
      onchange={(event) => updateSingle((event.currentTarget as HTMLSelectElement).value)}
    >
      <option value="">Select an option</option>
      {#each options as option, index (option.value + index)}
        <option value={option.value}>{option.label}</option>
      {/each}
    </select>
  {:else}
    <div class="widget-choice-options">
      {#each options as option, index (option.value + index)}
        <label class="widget-choice-option">
          <input
            type={multiple ? 'checkbox' : 'radio'}
            name={name}
            value={option.value}
            checked={multiple ? values.includes(option.value) : single === option.value}
            onchange={(event) => {
              const checked = (event.currentTarget as HTMLInputElement).checked;
              if (multiple) toggle(option.value, checked);
              else updateSingle(option.value);
            }}
          />
          <span>{option.label}</span>
        </label>
      {/each}
    </div>
  {/if}
</fieldset>
