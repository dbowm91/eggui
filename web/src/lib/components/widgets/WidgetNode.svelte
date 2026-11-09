<script lang="ts">
  import type { ChartAttachment } from '../../chart-spec';
  import type { JsonValue, WidgetSurfaceData } from '../../widgets/a2ui';
  import { widgetRegistry } from '../../widgets/registry';
  import type { WidgetRenderChild } from './types';
  import WidgetMissing from './WidgetMissing.svelte';
  import WidgetUnsupported from './WidgetUnsupported.svelte';

  let {
    nodeId,
    surface,
    messageId = '',
    attachments = [],
    fenceIndex,
    allowSnapshot = false,
    model,
    onInput,
    onAction,
    renderChild,
    depth
  }: {
    nodeId: string;
    surface: WidgetSurfaceData;
    messageId?: string;
    attachments?: ChartAttachment[];
    fenceIndex?: number;
    allowSnapshot?: boolean;
    model: JsonValue;
    onInput: (path: string, value: JsonValue) => void;
    onAction: (action: import('../../widgets/catalog').WidgetAction | null, event: MouseEvent) => void;
    renderChild: WidgetRenderChild;
    depth: number;
  } = $props();

  const node = $derived(surface.components[nodeId]);
  const Component = $derived(
    node && !node.unsupported && !node.error && Object.prototype.hasOwnProperty.call(widgetRegistry, node.component)
      ? widgetRegistry[node.component]
      : null
  );
</script>

{#if !node}
  <WidgetMissing />
{:else if node.unsupported || node.error}
  <WidgetUnsupported {node} />
{:else if Component}
  <Component {node} surfaceId={surface.surfaceId} {messageId} {attachments} {fenceIndex} {allowSnapshot} {model} {onInput} {onAction} {renderChild} {depth} />
{:else}
  <WidgetUnsupported {node} />
{/if}
