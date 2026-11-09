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
    fenceIndex,
    allowSnapshot = false,
    onAction
  }: {
    surface: WidgetSurfaceData;
    messageId?: string;
    attachments?: ChartAttachment[];
    fenceIndex?: number;
    allowSnapshot?: boolean;
    onAction: (action: WidgetAction | null, model: JsonValue, event: MouseEvent) => string | null;
  } = $props();

  /** The answer's value for an edited path; `found: false` means it removed it. */
  type PendingValue = { found: boolean; value: JsonValue | null };

  let model = $state<JsonValue>(untrack(() => cloneJson(surface.dataModel)));
  let actionNote = $state('');
  let pending = $state.raw<Map<string, PendingValue>>(new Map());
  const editedPaths = new Set<string>();
  let lastSurfaceModel = untrack(() => surface.dataModel);

  function readPath(source: JsonValue, path: string): { found: boolean; value: JsonValue | null } {
    const resolved = resolveJsonPointer(source, path);
    return { found: resolved.found, value: resolved.found ? resolved.value ?? null : null };
  }

  function sameValue(left: { found: boolean; value: JsonValue | null }, right: { found: boolean; value: JsonValue | null }): boolean {
    return left.found === right.found && JSON.stringify(left.value) === JSON.stringify(right.value);
  }

  /**
   * Merge an answer update without discarding what the owner typed. Non-edited
   * paths and edited paths the answer agrees with are applied; a differing
   * edited path keeps the local value and is offered to the owner as a choice.
   */
  $effect(() => {
    const next = surface.dataModel;
    if (next === lastSurfaceModel) return;
    lastSurfaceModel = next;

    const incoming = cloneJson(next);
    const conflicts = new Map<string, PendingValue>();
    for (const path of editedPaths) {
      const local = readPath(model, path);
      const fromAnswer = readPath(incoming, path);
      if (sameValue(local, fromAnswer)) continue;
      conflicts.set(path, fromAnswer);
    }

    let merged = incoming;
    for (const path of conflicts.keys()) {
      const local = readPath(model, path);
      merged = applyDataModelUpdate(merged, path, local.found ? cloneJson(local.value) : null).model;
    }

    model = merged;
    pending = conflicts;
  });

  function handleInput(path: string, value: JsonValue) {
    const next = applyDataModelUpdate(model, path, value);
    if (!next.error) {
      model = next.model;
      editedPaths.add(path);
    }
  }

  function keepMine() {
    pending = new Map();
  }

  function useAnswer() {
    let next = model;
    for (const [path, entry] of pending) {
      next = applyDataModelUpdate(next, path, entry.found ? cloneJson(entry.value) : null).model;
      editedPaths.delete(path);
    }
    model = next;
    pending = new Map();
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
    {fenceIndex}
    {allowSnapshot}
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
  {#if pending.size > 0}
    <div class="widget-conflict">
      <p class="widget-conflict-text" role="status">
        The answer updated {pending.size} field{pending.size === 1 ? '' : 's'} you edited.
      </p>
      <div class="widget-conflict-actions">
        <button class="btn btn--ghost btn--sm" type="button" onclick={keepMine}>Keep mine</button>
        <button class="btn btn--ghost btn--sm" type="button" onclick={useAnswer}>Use the answer</button>
      </div>
    </div>
  {/if}
  {#if actionNote}
    <p class="widget-action-note" role="status">{actionNote}</p>
  {/if}
</div>
