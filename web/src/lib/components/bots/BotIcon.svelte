<script lang="ts">
  import { Bot, Brain, Compass, Sparkles, Star } from '@lucide/svelte';
  import type { Component } from 'svelte';
  import { projectColorKey } from '../../project-catalog';
  import EggbotIcon from './EggbotIcon.svelte';

  let {
    icon = null,
    color = null,
    size = 16
  }: { icon?: string | null; color?: string | null; size?: number } = $props();

  // The server validates only the key shape (like projects), so an unknown or
  // future-but-well-formed key falls back to the default Eggbot mark.
  const icons: Record<string, Component> = {
    egg: EggbotIcon,
    sparkles: Sparkles,
    bot: Bot,
    brain: Brain,
    compass: Compass,
    star: Star
  };

  const Icon = $derived(icons[icon ?? ''] ?? EggbotIcon);
  const colorKey = $derived(projectColorKey(color));
</script>

<span class="bot-icon" data-color={colorKey} aria-hidden="true">
  <Icon size={size} />
</span>
