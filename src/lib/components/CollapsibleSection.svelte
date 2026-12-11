<script lang="ts">
  // A settings section whose content folds away: one heading row with an arrow, the title and a muted summary,
  // which opens the content. Collapsed each time it is shown, unless `initialOpen`; opens by itself when
  // `forceOpen` turns true.
  import { untrack, type Snippet } from 'svelte';

  interface Props {
    title: string;
    summary?: string;
    initialOpen?: boolean;
    forceOpen?: boolean;
    /** Small controls at the right of the heading row, such as a restore button. */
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
  <div class="collapsible-head">
    <h4 class="collapsible-heading">
      <button type="button" class="collapsible-toggle" aria-expanded={open} onclick={toggle}>
        <svg class="collapsible-arrow" class:open width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6l6 6l-6 6"/></svg>
        <span class="collapsible-title">{title}</span>
        {#if summary}<span class="collapsible-summary">{summary}</span>{/if}
      </button>
    </h4>
    {#if actions}<div class="collapsible-actions">{@render actions()}</div>{/if}
  </div>
  {#if open}
    <div class="collapsible-body">{@render children()}</div>
  {/if}
</section>

<style>
  /* Spacing and divider as SettingsView's own sections, which this sits among. */
  .collapsible {
    padding: 14px 0;
  }

  :global(.settings-section) + .collapsible {
    border-top: 1px solid var(--border-light);
  }

  .collapsible-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .collapsible-heading {
    flex: 1;
    min-width: 0;
    margin: 0;
  }

  .collapsible-toggle {
    width: 100%;
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 2px 0;
    border: none;
    background: none;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    font: inherit;
  }

  .collapsible-arrow {
    flex-shrink: 0;
    align-self: center;
    color: var(--text-secondary);
    transition: transform 0.15s;
  }

  .collapsible-arrow.open {
    transform: rotate(90deg);
  }

  /* The same heading as the page's other sections (SettingsView .section-title). */
  .collapsible-title {
    flex-shrink: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .collapsible-summary {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    font-weight: 400;
    color: var(--text-tertiary);
  }

  .collapsible-body {
    margin-top: 10px;
  }
</style>
