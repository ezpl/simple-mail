<script lang="ts">
  import { t } from '$lib/i18n/index.svelte';
  import { suggestions, formatReminder } from '$lib/starReminders.svelte';

  interface Props {
    x: number;
    y: number;
    starred: boolean;
    hasReminder: boolean;
    onPick: (at: Date) => void;
    onRemoveReminder: () => void;
    onRemoveStar: () => void;
    onClose: () => void;
  }

  let { x, y, starred, hasReminder, onPick, onRemoveReminder, onRemoveStar, onClose }: Props = $props();

  const now = new Date();
  const options = suggestions(now);
  let picking = $state(false);
  let custom = $state('');

  function pad(n: number) {
    return String(n).padStart(2, '0');
  }
  function startPicking() {
    const d = options.find((o) => o.id === 'tomorrow')!.at;
    custom = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
    picking = true;
  }
  function pickCustom() {
    const d = new Date(custom);
    if (!Number.isNaN(d.getTime())) onPick(d);
  }
  function focusField(node: HTMLInputElement) {
    node.focus();
  }

  $effect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose(); } };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="star-menu-backdrop" onclick={onClose} oncontextmenu={(e) => { e.preventDefault(); onClose(); }}></div>
<div class="star-menu" role="menu" tabindex="-1" style="left: {Math.min(x, window.innerWidth - 260)}px; top: {Math.min(y, window.innerHeight - 330)}px;">
  <div class="star-menu-heading">{t('star.remindMe')}</div>
  {#each options as o (o.id)}
    <button class="star-menu-item" role="menuitem" onclick={() => onPick(o.at)}>
      <span>{t(`star.${o.id}`)}</span><span class="star-menu-time">{formatReminder(o.at, now)}</span>
    </button>
  {/each}
  {#if picking}
    <div class="star-menu-custom">
      <input type="datetime-local" bind:value={custom} use:focusField onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); pickCustom(); } }} />
      <button class="star-menu-set" onclick={pickCustom}>{t('star.set')}</button>
    </div>
  {:else}
    <button class="star-menu-item" role="menuitem" onclick={startPicking}>{t('star.pick')}</button>
  {/if}
  {#if hasReminder || starred}<div class="star-menu-separator"></div>{/if}
  {#if hasReminder}
    <button class="star-menu-item" role="menuitem" onclick={onRemoveReminder}>{t('star.noReminder')}</button>
  {/if}
  {#if starred}
    <button class="star-menu-item" role="menuitem" onclick={onRemoveStar}>{t('star.removeStar')}</button>
  {/if}
</div>

<style>
  .star-menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1099;
  }

  .star-menu {
    position: fixed;
    z-index: 1100;
    width: 250px;
    padding: 4px;
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
  }

  .star-menu-heading {
    padding: 6px 10px 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .star-menu-item {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--text-primary);
    border-radius: 4px;
    text-align: left;
  }

  .star-menu-item:hover {
    background: var(--bg-hover);
  }

  .star-menu-time {
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .star-menu-separator {
    height: 1px;
    margin: 4px 0;
    background: var(--border-light);
  }

  .star-menu-custom {
    display: flex;
    gap: 6px;
    padding: 4px 6px;
  }

  .star-menu-custom input {
    flex: 1;
    min-width: 0;
    padding: 3px 6px;
    font-size: 12.5px;
    border: 1px solid var(--border-light);
    border-radius: 4px;
    background: var(--bg-primary);
    color: var(--text-primary);
  }

  .star-menu-set {
    padding: 3px 10px;
    font-size: 12.5px;
    border-radius: 4px;
    background: var(--accent-text-active);
    color: #fff;
  }
</style>
