<script lang="ts">
  // A settings section that folds away: a header row with an arrow, the title and a muted summary,
  // collapsed by default. Open or closed is remembered on this PC only.
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    summary?: string;
    /** Key the open state is remembered under on this PC. */
    storageKey: string;
    /** Small controls at the right of the header, such as a restore button. */
    actions?: Snippet;
    children: Snippet;
  }

  let { title, summary = '', storageKey, actions, children }: Props = $props();

  const key = () => `collapsible:${storageKey}`;
  let open = $state(localStorage.getItem(key()) === 'open');

  function toggle() {
    open = !open;
    localStorage.setItem(key(), open ? 'open' : 'closed');
  }
</script>

<section class="settings-section collapsible">
  <div class="collapsible-head">
    <button type="button" class="collapsible-toggle" aria-expanded={open} onclick={toggle}>
      <svg class="collapsible-arrow" class:open width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6l6 6l-6 6"/></svg>
      <span class="collapsible-title">{title}</span>
      {#if summary}<span class="collapsible-summary">{summary}</span>{/if}
    </button>
    {#if actions}<div class="collapsible-actions">{@render actions()}</div>{/if}
  </div>
  {#if open}
    <div class="collapsible-body">{@render children()}</div>
  {/if}
</section>

<style>
  .collapsible-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .collapsible-toggle {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 0;
    border: none;
    background: none;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    font: inherit;
  }

  .collapsible-arrow {
    flex-shrink: 0;
    color: var(--text-secondary);
    transition: transform 0.15s;
  }

  .collapsible-arrow.open {
    transform: rotate(90deg);
  }

  .collapsible-title {
    font-size: 13px;
    font-weight: 600;
  }

  .collapsible-summary {
    font-size: 12px;
    color: var(--text-tertiary);
  }

  .collapsible-body {
    margin-top: 10px;
  }
</style>
