<script lang="ts">
  import type { FlagState } from '$lib/flag';

  let { flag, size = 14 }: { flag: FlagState; size?: number } = $props();
  const maskId = $props.id();
</script>

<!-- A slanted pennant: outline when none, red and filled when flagged; when completed it is faded behind a green tick. -->
<svg class="flag-icon" class:flagged={flag === 'flagged'} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"
  fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
  {#if flag === 'completed'}
    <!-- The gap around the tick is cut out of the flag, so any row background shows through. -->
    <mask id={maskId} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24">
      <rect width="24" height="24" fill="#fff" stroke="none" />
      <path d="M6 14l5 5L22 6" stroke="#000" stroke-width="6.5" />
    </mask>
  {/if}
  <g mask={flag === 'completed' ? `url(#${maskId})` : undefined} opacity={flag === 'completed' ? 0.45 : undefined}>
    <path d="M6 3v18" stroke-width="2" />
    <path d="M9.5 4.5h11l-4 4.2 1 4.8h-11z" stroke-width="1.7" fill={flag === 'flagged' ? 'currentColor' : 'none'} />
  </g>
  {#if flag === 'completed'}
    <path class="tick" d="M6 14l5 5L22 6" stroke-width="3.4" />
  {/if}
</svg>

<style>
  .flag-icon { flex-shrink: 0; color: var(--text-secondary); }
  .flag-icon.flagged { color: #e5484d; }
  .tick { stroke: #2f9e62; }
</style>
