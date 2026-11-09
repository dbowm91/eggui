import type { Snippet } from 'svelte';
import type { ChartAttachment } from '../../chart-spec';
import type { JsonValue, WidgetComponentNode } from '../../widgets/a2ui';
import type { WidgetAction } from '../../widgets/catalog';

export type WidgetRenderChild = Snippet<[string, number]>;

export type WidgetNodeProps = {
  node: WidgetComponentNode;
  surfaceId: string;
  messageId?: string;
  attachments?: ChartAttachment[];
  fenceIndex?: number;
  allowSnapshot?: boolean;
  model: JsonValue;
  onInput: (path: string, value: JsonValue) => void;
  onAction: (action: WidgetAction | null, event: MouseEvent) => void;
  renderChild: WidgetRenderChild;
  depth: number;
};
