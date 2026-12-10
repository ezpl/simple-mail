<script lang="ts">
  import type { AccountGroup } from '$lib/types';

  let { group }: { group: AccountGroup } = $props();
</script>

<div class="account-head" title={group.email}>
  <span class="account-avatar" style:background={group.color}>
    {#if group.avatarUrl}<img src={group.avatarUrl} alt="" />{:else}{group.initials}{/if}
  </span>
  <span class="account-head-name">{group.label}</span>
</div>

<style>
  .account-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px 4px 16px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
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

  .account-head-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
