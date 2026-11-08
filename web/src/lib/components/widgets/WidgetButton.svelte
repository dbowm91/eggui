<script lang="ts">
  import { getWidgetAction } from '../../widgets/catalog';
  import type { WidgetNodeProps } from './types';

  let { node, onAction }: WidgetNodeProps = $props();

  const label = $derived(typeof node.props.label === 'string' ? node.props.label : '');
  const variant = $derived(typeof node.props.variant === 'string' ? node.props.variant : 'secondary');
  const disabled = $derived(node.props.disabled === true);
  const action = $derived(getWidgetAction(node));
</script>

<button
  class="btn btn--{variant} widget-button"
  type="button"
  disabled={disabled}
  onclick={(event) => onAction(action, event)}
>
  {label}
</button>
