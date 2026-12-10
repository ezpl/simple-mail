<script lang="ts">
  /** The time left before a delayed message is sent, as a 1 px line along the bottom of its (positioned) parent. */
  import { untrack } from 'svelte';

  let { total, remaining }: { total: number; remaining: number } = $props();

  // A line shown part way through the countdown starts where the countdown is.
  const elapsed = untrack(() => total - remaining);
</script>

<span class="countdown-line" style:animation-duration="{total}s" style:animation-delay="-{elapsed}s" aria-hidden="true"></span>

<style>
  .countdown-line {
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 0;
    height: 1px;
    background: var(--accent);
    transform-origin: left;
    animation-name: countdown-shrink;
    animation-timing-function: linear;
    animation-fill-mode: forwards;
  }

  @keyframes countdown-shrink {
    from { transform: scaleX(1); }
    to { transform: scaleX(0); }
  }
</style>
