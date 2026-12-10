<script lang="ts">
  import type { FlagState } from '$lib/flag';

  let { flag, size = 14 }: { flag: FlagState; size?: number } = $props();
</script>

<!-- A swallow-tailed pennant: outline when none, solid red when flagged; a green check disc when completed. -->
{#if flag === 'completed'}
  <svg class="flag-icon completed" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
    <circle cx="12" cy="12" r="10" fill="currentColor" />
    <path d="m7.5 12.5l3 3l6-6.5" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
{:else}
  <svg class="flag-icon" class:flagged={flag === 'flagged'} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"
    fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
    <path d="M5 22V3" />
    <path d="M5 4h14l-3.5 5l3.5 5H5z" fill={flag === 'flagged' ? 'currentColor' : 'none'} />
  </svg>
{/if}

<style>
  .flag-icon { flex-shrink: 0; }
  .flag-icon.flagged { color: #e5484d; }
  .flag-icon.completed { color: #2f9e62; }
</style>
