<script lang="ts">
  import { untrack } from 'svelte';
  import { applyDataModelUpdate, cloneJson, resolveJsonPointer, type JsonValue, type WidgetSurfaceData } from '../../widgets/a2ui';
  import type { ChartAttachment } from '../../chart-spec';
  import type { WidgetAction } from '../../widgets/catalog';
  import WidgetNode from './WidgetNode.svelte';

  let {
    surface,
    messageId = '',
    attachments = [],
    onAction
  }: {
    surface: WidgetSurfaceData;
    messageId?: string;
    attachments?: ChartAttachment[];
    onAction: (action: WidgetAction | null, model: JsonValue, event: MouseEvent) => string | null;
  } = $props();

  let model = $state<JsonValue>(untrack(() => cloneJson(surface.dataModel)));
  let actionNote = $state('');
  let conflict = $state(false);
  let editedPaths = new Set<string>();
  let lastSurfaceModel = untrack(() => surface.dataModel);

  $effect(() => {
    const next = surface.dataModel;
    if (next === lastSurfaceModel) return;
    const nextModel = cloneJson(next);
    const editedValueChanged = [...editedPaths].some(path => {
      const before = resolveJsonPointer(model, path);
      const after = resolveJsonPointer(nextModel, path);
      return before.found !== after.found || JSON.stringify(before.value) !== JSON.stringify(after.value);
    });
    if (editedValueChanged) conflict = true;
    lastSurfaceModel = next;
    model = nextModel;
  });

  function handleInput(path: string, value: JsonValue) {
    const next = applyDataModelUpdate(model, path, value);
    if (!next.error) {
      model = next.model;
      editedPaths.add(path);
    }
  }

  function handleAction(action: WidgetAction | null, event: MouseEvent) {
    actionNote = onAction(action, model, event) ?? '';
  }
</script>

{#snippet renderNode(id: string, depth: number)}
  <WidgetNode
    nodeId={id}
    {surface}
    {messageId}
    {attachments}
    {model}
    onInput={handleInput}
    onAction={handleAction}
    renderChild={renderNode}
    {depth}
  />
{/snippet}

<div class="widget-surface" role="group" aria-label="Interactive widget">
  {#if surface.root}
    {@render renderNode(surface.root, 1)}
  {:else}
    <p class="widget-note">This widget has no root component.</p>
  {/if}
  {#if surface.warnings.length}
    <p class="widget-note">Some widget properties were ignored.</p>
  {/if}
  {#if surface.errors.length}
    <p class="widget-note">Some widget updates were ignored.</p>
  {/if}
  {#if conflict}
    <p class="widget-conflict" role="status">Updated by the answer.</p>
  {/if}
  {#if actionNote}
    <p class="widget-action-note" role="status">{actionNote}</p>
  {/if}
</div>
