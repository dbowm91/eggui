<script lang="ts">
  import { parseInlineText } from '../../widgets/inline-text';
  import type { WidgetNodeProps } from './types';

  let { node }: WidgetNodeProps = $props();

  const text = $derived(typeof node.props.text === 'string' ? node.props.text : '');
  const variant = $derived(typeof node.props.variant === 'string' ? node.props.variant : 'body');
  const tokens = $derived(variant === 'code' ? [] : parseInlineText(text));
</script>

{#if variant === 'code'}
  <pre class="widget-code"><code>{text}</code></pre>
{:else}
  <p class="widget-text widget-text--{variant}">
    {#each tokens as token, index (index)}
      {#if token.kind === 'strong'}
        <strong>{token.text}</strong>
      {:else if token.kind === 'em'}
        <em>{token.text}</em>
      {:else if token.kind === 'code'}
        <code>{token.text}</code>
      {:else if token.kind === 'link'}
        <a href={token.href} target="_blank" rel="noopener noreferrer">{token.text}</a>
      {:else}
        {token.text}
      {/if}
    {/each}
  </p>
{/if}
