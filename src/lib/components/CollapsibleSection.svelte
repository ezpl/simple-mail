<script lang="ts">
  // A settings section whose content folds away: the heading as on every other section, and under it
  // a row with an arrow and a muted summary that opens the content. Collapsed each time it is shown,
  // unless `initialOpen`; opens by itself when `forceOpen` turns true.
  import { untrack, type Snippet } from 'svelte';

  interface Props {
    title: string;
    summary?: string;
    initialOpen?: boolean;
    forceOpen?: boolean;
    /** Small controls at the right of the header, such as a restore button. */
    actions?: Snippet;
    children: Snippet;
  }

  let { title, summary = '', initialOpen = false, forceOpen = false, actions, children }: Props = $props();

  let open = $state(untrack(() => initialOpen));
  $effect(() => { if (forceOpen) open = true; });

  function toggle() {
    open = !open;
  }
</script>

<section class="settings-section collapsible">
  <h4 class="section-title">{title}</h4>
  <div class="collapsible-head">
    <button type="button" class="collapsible-toggle" aria-expanded={open} aria-label={title} onclick={toggle}>
      <svg class="collapsible-arrow" class:open width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6l6 6l-6 6"/></svg>
      <span class="collapsible-summary">{summary}</span>
    </button>
    {#if actions}<div class="collapsible-actions">{@render actions()}</div>{/if}
  </div>
  {#if open}
    <div class="collapsible-body">{@render children()}</div>
  {/if}
</section>

<style>
  /* Spacing and divider as SettingsView's own sections, which this sits among. */
  .collapsible {
    padding: 20px 0;
  }

  :global(.settings-section) + .collapsible {
    border-top: 1px solid var(--border-light);
  }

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

  /* The same heading as the page's other sections (SettingsView .section-title). */
  .section-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    margin-bottom: 12px;
  }

  .collapsible-summary {
    font-size: 12px;
    color: var(--text-tertiary);
  }

  .collapsible-body {
    margin-top: 10px;
  }
</style>
