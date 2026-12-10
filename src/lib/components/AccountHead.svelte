<script lang="ts">
  import type { AccountGroup, AccountHeadActions } from '$lib/types';
  import { t } from '$lib/i18n/index.svelte';

  interface Props {
    group: AccountGroup;
    /** Whether the account's content is hidden; with `onToggle`, the header shows a chevron. */
    collapsed?: boolean;
    onToggle?: () => void;
    onManage?: () => void;
    /** Collapse and Manage account from a sidebar's shared actions, in place of the three above. */
    actions?: AccountHeadActions;
    /** Unread count shown while collapsed. */
    unread?: number;
  }

  let { group, collapsed: collapsedProp = false, onToggle: toggleProp, onManage: manageProp, actions, unread = 0 }: Props = $props();
  let collapsed = $derived(actions ? actions.collapsed(group.id) : collapsedProp);
  let onToggle = $derived(actions ? () => actions.onToggle(group.id) : toggleProp);
  let onManage = $derived(actions ? () => actions.onManage(group.id) : manageProp);

  // One line when the account has no name of its own.
  let name = $derived(group.name && group.name !== group.email ? group.name : '');
</script>

{#snippet identity()}
  <span class="account-avatar" style:background={group.color}>
    {#if group.avatarUrl}<img src={group.avatarUrl} alt="" />{:else}{group.initials}{/if}
  </span>
  <span class="account-head-text">
    <span class="account-head-name">{name || group.email}</span>
    {#if name}<span class="account-head-email">{group.email}</span>{/if}
  </span>
{/snippet}

<div class="account-head" title={group.email}>
  {#if onToggle}
    <button type="button" class="account-head-main" aria-expanded={!collapsed} onclick={onToggle}>
      <svg class="account-chevron" class:expanded={!collapsed} width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 6l6 6l-6 6"/></svg>
      {@render identity()}
      {#if collapsed && unread > 0}<span class="account-head-unread">{unread}</span>{/if}
    </button>
  {:else}
    <div class="account-head-main">{@render identity()}</div>
  {/if}
  {#if onManage}
    <button type="button" class="account-manage" title={t('folders.manageAccount')} aria-label={t('folders.manageAccount')} onclick={onManage}>
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .34 1.87l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.7 1.7 0 0 0-1.87-.34 1.7 1.7 0 0 0-1 1.55V21a2 2 0 1 1-4 0v-.09a1.7 1.7 0 0 0-1.11-1.55 1.7 1.7 0 0 0-1.87.34l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.7 1.7 0 0 0 .34-1.87 1.7 1.7 0 0 0-1.55-1H3a2 2 0 1 1 0-4h.09a1.7 1.7 0 0 0 1.55-1.11 1.7 1.7 0 0 0-.34-1.87l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.7 1.7 0 0 0 1.87.34H9a1.7 1.7 0 0 0 1-1.55V3a2 2 0 1 1 4 0v.09a1.7 1.7 0 0 0 1 1.55 1.7 1.7 0 0 0 1.87-.34l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.7 1.7 0 0 0-.34 1.87V9a1.7 1.7 0 0 0 1.55 1H21a2 2 0 1 1 0 4h-.09a1.7 1.7 0 0 0-1.51 1z"/></svg>
    </button>
  {/if}
</div>

<style>
  .account-head {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    gap: 4px;
    padding: 12px 12px 4px 16px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .account-head-main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    text-align: left;
    font: inherit;
    color: inherit;
  }

  .account-chevron {
    flex-shrink: 0;
    margin-right: -2px;
    color: var(--text-secondary);
  }

  .account-chevron.expanded {
    transform: rotate(90deg);
  }

  .account-avatar {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    overflow: hidden;
    font-size: 10px;
    color: white;
  }

  .account-avatar img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .account-head-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .account-head-name,
  .account-head-email {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .account-head-email {
    font-size: 11px;
    font-weight: 400;
    color: var(--text-secondary);
  }

  .account-head-unread {
    flex-shrink: 0;
    font-size: 11px;
    color: var(--accent-text-active);
  }

  .account-manage {
    display: inline-flex;
    flex-shrink: 0;
    padding: 3px;
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .account-manage:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
