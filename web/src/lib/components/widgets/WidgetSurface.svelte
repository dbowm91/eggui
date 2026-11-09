<script lang="ts">
  import { app } from '../../app-state.svelte';
  import type { ChartAttachment } from '../../chart-spec';
  import { actionContextText, parseA2UI, type JsonValue } from '../../widgets/a2ui';
  import type { WidgetAction } from '../../widgets/catalog';
  import WidgetErrorCard from './WidgetErrorCard.svelte';
  import WidgetSurfaceView from './WidgetSurfaceView.svelte';

  let {
    raw,
    messageId = '',
    attachments = [],
    fenceIndex,
    allowSnapshot = false
  }: {
    raw: string;
    messageId?: string;
    attachments?: ChartAttachment[];
    fenceIndex?: number;
    allowSnapshot?: boolean;
  } = $props();

  const parsed = $derived(parseA2UI(raw));

  function dispatch(action: WidgetAction | null, model: JsonValue, event: MouseEvent): string | null {
    if (!action) return 'This button has no action.';
    const name = action.event.name;
    if (name !== 'insert_text' && name !== 'send_message') {
      return `Unsupported action "${name}".`;
    }
    const text = actionContextText(action.event.context, model);
    if (!text.trim()) return `The "${name}" action has no text.`;

    if (name === 'insert_text') {
      app.insertWidgetText(text);
      return null;
    }
    const target = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    void app.sendWidgetText(text, target);
    return null;
  }
</script>

{#if parsed.surfaces.length === 0}
  <WidgetErrorCard
    title="Widget unavailable"
    message={parsed.errors.join(' ') || 'This widget could not be read.'}
    {raw}
  />
{:else}
  {#each parsed.surfaces as surface (surface.surfaceId)}
    {#if surface.unsupportedCatalog}
      <div class="widget-unsupported" role="group" aria-label="Unsupported catalog">
        <span class="widget-kicker">Interactive widget</span>
        <p>Unsupported catalog <code>{surface.catalogId}</code>.</p>
      </div>
    {:else if surface.fatal}
      <WidgetErrorCard title="Widget unavailable" message={surface.fatal} {raw} />
    {:else}
      <svelte:boundary>
        <WidgetSurfaceView
          {surface}
          {messageId}
          {attachments}
          {fenceIndex}
          {allowSnapshot}
          onAction={(action, model, event) => dispatch(action, model, event)}
        />
        {#snippet failed(error)}
          <WidgetErrorCard
            title="Widget failed to render"
            message={error instanceof Error ? error.message : 'The widget could not be drawn.'}
            {raw}
          />
        {/snippet}
      </svelte:boundary>
    {/if}
  {/each}
  {#if parsed.errors.length}
    <p class="widget-note" role="status">Some widget messages were ignored.</p>
  {/if}
{/if}
