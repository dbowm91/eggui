<script lang="ts">
  import type { Snippet } from 'svelte';

  type Props = {
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
    size?: 'sm' | 'md' | 'icon';
    type?: 'button' | 'submit' | 'reset';
    disabled?: boolean;
    label?: string;
    title?: string;
    form?: string;
    class?: string;
    onclick?: (event: MouseEvent) => void;
    children: Snippet;
  };

  let {
    variant = 'secondary',
    size = 'md',
    type = 'button',
    disabled = false,
    label,
    title,
    form,
    class: className = '',
    onclick,
    children
  }: Props = $props();

  const sizeClass = $derived(size === 'sm' ? 'btn--sm' : size === 'icon' ? 'btn--icon' : '');
</script>

<button
  {type}
  {disabled}
  {title}
  {form}
  aria-label={label}
  class="btn btn--{variant} {sizeClass} {className}"
  {onclick}
>
  {@render children()}
</button>
