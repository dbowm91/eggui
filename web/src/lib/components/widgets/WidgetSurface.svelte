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
  const repairErrors = $derived(parsed.errors.map(truncateWidgetError));

  const MAX_DISPLAYED_ERRORS = 3;
  const MAX_ERROR_CHARACTERS = 240;
  const MAX_ERROR_MESSAGE_BYTES = 1024;

  function truncateWidgetError(error: string): string {
    return Array.from(error).slice(0, MAX_ERROR_CHARACTERS).join('');
  }

  /** UTF-8 byte cap that never splits a code point. */
  function truncateUtf8(value: string, limit: number): string {
    if (typeof TextEncoder === 'undefined') return value.slice(0, limit);
    const encoder = new TextEncoder();
    if (encoder.encode(value).byteLength <= limit) return value;
    let result = '';
    let bytes = 0;
    for (const character of Array.from(value)) {
      const size = encoder.encode(character).byteLength;
      if (bytes + size > limit) break;
      result += character;
      bytes += size;
    }
    return result;
  }

  function errorMessage(errors: string[]): string {
    const leading = errors.slice(0, MAX_DISPLAYED_ERRORS).map(truncateWidgetError).join(' ');
    return truncateUtf8(leading, MAX_ERROR_MESSAGE_BYTES);
  }

  function failureTitle(componentCount: number, errors: string[]): string {
    if (errors.length) return 'Widget could not be parsed';
    return componentCount === 0 ? 'Empty widget surface' : 'Widget unavailable';
  }

  function failureMessage(surfaceFatal: string | null, componentCount: number, errors: string[]): string {
    const cause = errorMessage(errors);
    if (cause) return cause;
    if (componentCount === 0) return 'This surface declared no components.';
    return surfaceFatal || 'This widget could not be read.';
  }

  function secondaryFailureMessage(surfaceFatal: string | null, errors: string[]): string {
    if (!surfaceFatal || !errors.length) return '';
    return errors.some(error => error.includes(surfaceFatal)) ? '' : surfaceFatal;
  }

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
    title={failureTitle(0, parsed.errors)}
    message={errorMessage(parsed.errors) || 'This widget could not be read.'}
    errors={repairErrors}
    {raw}
  />
{:else}
  {#each parsed.surfaces as surface (surface.surfaceId)}
    {#if surface.unsupportedCatalog && surface.componentOrder.length > 0}
      <div class="widget-unsupported" role="group" aria-label="Unsupported catalog">
        <span class="widget-kicker">Interactive widget</span>
        <p>Unsupported catalog <code>{surface.catalogId}</code>.</p>
      </div>
    {:else if surface.fatal || surface.componentOrder.length === 0}
      <WidgetErrorCard
        title={failureTitle(surface.componentOrder.length, parsed.errors)}
        message={failureMessage(surface.fatal, surface.componentOrder.length, parsed.errors)}
        secondaryMessage={secondaryFailureMessage(surface.fatal, parsed.errors)}
        errors={repairErrors}
        {raw}
      />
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
