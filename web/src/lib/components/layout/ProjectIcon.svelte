<script lang="ts">
  import { projectColorKey, projectIconFor } from '../../project-catalog';

  let {
    icon = null,
    color = null,
    size = 16
  }: { icon?: string | null; color?: string | null; size?: number } = $props();

  const definition = $derived(projectIconFor(icon));
  const Icon = $derived(definition.component);
  const colorKey = $derived(projectColorKey(color));
</script>

<span class="project-icon" data-color={colorKey} aria-hidden="true">
  <Icon size={size} />
</span>
