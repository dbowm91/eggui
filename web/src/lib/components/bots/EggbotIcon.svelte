<script lang="ts">
  // The default bot mark: a small round egg-shaped robot with cartoon eyes and
  // an antenna. It is deliberately simple so it reads at 16 px in the sidebar.
  let { size = 16 }: { size?: number } = $props();
</script>

<svg
  class="eggbot-icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.6"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d="M12 5.7V3.6" />
  <circle cx="12" cy="2.4" r="1.15" fill="currentColor" stroke="none" />
  <path d="M12 5.7c-3.9 0-6.8 3.2-6.8 7.4 0 4.4 2.9 7.2 6.8 7.2s6.8-2.8 6.8-7.2c0-4.2-2.9-7.4-6.8-7.4Z" />
  <circle cx="9.7" cy="12.5" r="1.3" fill="currentColor" stroke="none" />
  <circle cx="14.3" cy="12.5" r="1.3" fill="currentColor" stroke="none" />
  <path d="M10.2 15.7c.55.5 1.15.75 1.8.75s1.25-.25 1.8-.75" />
</svg>
