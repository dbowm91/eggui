<script lang="ts">
  import { Tabs } from 'bits-ui';
  import type { JsonValue } from '../../widgets/a2ui';
  import type { WidgetNodeProps } from './types';

  let { node, renderChild, depth }: WidgetNodeProps = $props();

  function asTab(value: JsonValue): { id: string; title: string; child: string } | null {
    if (value === null || typeof value !== 'object' || Array.isArray(value)) return null;
    return {
      id: String(value.id ?? ''),
      title: String(value.title ?? ''),
      child: String(value.child ?? '')
    };
  }

  const tabs = $derived(
    Array.isArray(node.props.tabs)
      ? node.props.tabs.map(asTab).filter((tab): tab is { id: string; title: string; child: string } => tab !== null)
      : []
  );
  let selected = $state('');
  const active = $derived(selected || tabs[0]?.id || '');
</script>

{#if tabs.length}
  <Tabs.Root
    class="widget-tabs"
    value={active}
    activationMode="manual"
    onValueChange={(value) => { selected = value; }}
  >
    <Tabs.List class="widget-tabs-list" aria-label="Widget tabs">
      {#each tabs as tab, index (tab.id + index)}
        <Tabs.Trigger class="widget-tab" value={tab.id}>{tab.title}</Tabs.Trigger>
      {/each}
    </Tabs.List>
    {#each tabs as tab, index (tab.id + index)}
      <Tabs.Content class="widget-tab-content" value={tab.id}>
        {@render renderChild(tab.child, depth + 1)}
      </Tabs.Content>
    {/each}
  </Tabs.Root>
{/if}
