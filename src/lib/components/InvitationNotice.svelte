<script lang="ts">
  // What a save, delete or retry sent to a meeting's attendees, or why it could not.
  // A failure takes focus on its dismiss button; Escape dismisses and gives focus back.
  import { onMount } from 'svelte';
  import { t } from '$lib/i18n/index.svelte';

  interface Props {
    text: string;
    failed: boolean;
    stacked?: boolean;
    onDismiss: () => void;
  }
  let { text, failed, stacked = false, onDismiss }: Props = $props();

  let dismissEl = $state<HTMLButtonElement | null>(null);
  const returnFocus = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;

  function close(action: () => void) {
    action();
    returnFocus?.focus?.();
  }

  onMount(() => {
    if (failed) dismissEl?.focus();
    if (failed) return;
    const timer = setTimeout(onDismiss, 6000);
    return () => clearTimeout(timer);
  });
</script>

<div
  class="invitation-notice"
  class:failed
  class:stacked
  role={failed ? 'alert' : 'status'}
  onkeydown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); close(onDismiss); } }}
>
  <span>{text}</span>
  <button bind:this={dismissEl} class="notice-btn" onclick={() => close(onDismiss)}>{t('invitation.dismiss')}</button>
</div>

<style>
  .invitation-notice {
    position: fixed;
    bottom: calc(24px + var(--toast-lift, 0px));
    left: 50%;
    transform: translateX(-50%);
    max-width: min(640px, calc(100vw - 32px));
    background: var(--bg-tertiary, #333);
    color: var(--text-primary);
    padding: 10px 16px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    gap: 12px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.2);
    z-index: 9999;
    font-size: 13px;
  }
  .invitation-notice.failed { border-left: 4px solid var(--danger, #c42b1c); }
  .invitation-notice.stacked { bottom: calc(76px + var(--toast-lift, 0px)); }
  .notice-btn {
    flex: none;
    color: var(--accent-text);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    padding: 2px 8px;
    border-radius: 4px;
  }
  .notice-btn:hover { background: var(--bg-hover); }
  .notice-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
