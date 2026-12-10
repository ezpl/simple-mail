<script lang="ts">
  import type { Folder } from '$lib/types';
  import { t } from '$lib/i18n/index.svelte';
  import { flattenFolders } from '$lib/folderTree';
  import { folderDisplayName } from '$lib/folderName';

  interface Props {
    folders: Folder[];
    currentFolder: string;
    recent: string[];
    /** The account on screen; `others` are offered after its folders. */
    onMove: (folderId: string, accountId?: string) => void;
    others?: { id: string; name: string; folders: Folder[] }[];
    /** A filter field, focused, with arrows, Enter and Esc. */
    filterable?: boolean;
    onCancel?: () => void;
  }

  let { folders, currentFolder, recent, onMove, filterable = false, onCancel, others = [] }: Props = $props();

  let rows = $derived(flattenFolders(folders, folderDisplayName));
  const canTake = (f: Folder) => f.selectable !== false && f.id !== currentFolder && f.id !== 'outbox' && f.id !== 'drafts';
  let recentFolders = $derived(
    recent
      .map((id) => folders.find((f) => f.id === id))
      .filter((f): f is Folder => !!f && canTake(f))
  );

  let query = $state('');
  let active = $state(0);
  let listEl = $state<HTMLElement>();
  let otherRows = $derived(others.map((a) => ({ ...a, rows: flattenFolders(a.folders, folderDisplayName) })));
  const canTakeOther = (f: Folder) => f.selectable !== false && f.id !== 'outbox' && f.id !== 'drafts';
  const fits = (f: Folder, q: string) => folderDisplayName(f).toLocaleLowerCase().includes(q);
  let matches = $derived.by(() => {
    const q = query.trim().toLocaleLowerCase();
    return q ? rows.map((r) => r.folder).filter((f) => canTake(f) && fits(f, q)) : [];
  });
  let otherMatches = $derived.by(() => {
    const q = query.trim().toLocaleLowerCase();
    return q ? otherRows.flatMap((a) => a.rows.map((r) => r.folder).filter((f) => canTakeOther(f) && fits(f, q)).map((folder) => ({ account: a, folder }))) : [];
  });
  /** The options the arrows step through, in the order shown, each with the account it belongs to. */
  let nav = $derived<[string, string, string?][]>(
    query.trim()
      ? [...matches.map((f): [string, string] => [`f:${f.id}`, f.id]), ...otherMatches.map((m): [string, string, string] => [`o:${m.account.id}\n${m.folder.id}`, m.folder.id, m.account.id])]
      : [
          ...recentFolders.map((f): [string, string] => [`r:${f.id}`, f.id]),
          ...rows.filter((r) => canTake(r.folder)).map((r): [string, string] => [`t:${r.folder.id}`, r.folder.id]),
          ...otherRows.flatMap((a) => a.rows.filter((r) => canTakeOther(r.folder)).map((r): [string, string, string] => [`o:${a.id}\n${r.folder.id}`, r.folder.id, a.id])),
        ]
  );
  let activeItem = $derived(filterable ? nav[Math.min(active, nav.length - 1)] : undefined);
  let activeKey = $derived(activeItem?.[0]);

  $effect(() => {
    if (activeKey) listEl?.querySelector(`[data-nav="${CSS.escape(activeKey)}"]`)?.scrollIntoView({ block: 'nearest' });
  });

  function focusField(node: HTMLInputElement) {
    node.focus();
  }

  function filterKey(ev: KeyboardEvent) {
    ev.stopPropagation();
    if (ev.key === 'ArrowDown') { ev.preventDefault(); active = Math.min(active + 1, nav.length - 1); }
    else if (ev.key === 'ArrowUp') { ev.preventDefault(); active = Math.max(active - 1, 0); }
    else if (ev.key === 'Enter') { ev.preventDefault(); if (activeItem) onMove(activeItem[1], activeItem[2]); }
    else if (ev.key === 'Escape') { ev.preventDefault(); onCancel?.(); }
  }
</script>

{#snippet icon(folder: Folder)}
  <svg class="move-icon" width="16" height="16" viewBox="0 0 24 24" aria-hidden="true" style:color={folder.colour}>
    <path fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" d="M3.75 6.75A1.75 1.75 0 0 1 5.5 5h4l2 2h7a1.75 1.75 0 0 1 1.75 1.75v8.5A1.75 1.75 0 0 1 18.5 19h-13a1.75 1.75 0 0 1-1.75-1.75z"/>
  </svg>
{/snippet}

{#if filterable}
  <input
    class="move-filter"
    type="text"
    placeholder={t('messageList.filter')}
    aria-label={t('messageList.filter')}
    bind:value={query}
    use:focusField
    oninput={() => (active = 0)}
    onkeydown={filterKey}
  />
{/if}
<div bind:this={listEl}>
{#if query.trim()}
  {#each matches as folder (folder.id)}
    <button class="move-option" class:highlight={activeKey === `f:${folder.id}`} data-nav="f:{folder.id}" tabindex="-1" onclick={() => onMove(folder.id)}>{@render icon(folder)}{folderDisplayName(folder)}</button>
  {/each}
  {#each otherMatches as m (`${m.account.id}\n${m.folder.id}`)}
    {@const key = `o:${m.account.id}\n${m.folder.id}`}
    <button class="move-option" class:highlight={activeKey === key} data-nav={key} tabindex="-1" onclick={() => onMove(m.folder.id, m.account.id)}>{@render icon(m.folder)}{folderDisplayName(m.folder)} · {m.account.name}</button>
  {/each}
{:else}
{#if recentFolders.length > 0}
  <div class="move-heading">{t('folders.recentFolders')}</div>
  {#each recentFolders as folder (folder.id)}
    <button class="move-option" class:highlight={activeKey === `r:${folder.id}`} data-nav="r:{folder.id}" tabindex="-1" onclick={() => onMove(folder.id)}>{@render icon(folder)}{folderDisplayName(folder)}</button>
  {/each}
  <div class="move-separator"></div>
{/if}
{#each rows as row (row.folder.id)}
  <button
    class="move-option"
    class:highlight={activeKey === `t:${row.folder.id}`}
    data-nav="t:{row.folder.id}"
    tabindex="-1"
    style:padding-left="{10 + row.depth * 14}px"
    disabled={!canTake(row.folder)}
    onclick={() => onMove(row.folder.id)}
  >{@render icon(row.folder)}{folderDisplayName(row.folder)}</button>
{/each}
{#each otherRows as a (a.id)}
  <div class="move-separator"></div>
  <div class="move-heading">{a.name}</div>
  {#each a.rows as row (row.folder.id)}
    {@const key = `o:${a.id}\n${row.folder.id}`}
    <button
      class="move-option"
      class:highlight={activeKey === key}
      data-nav={key}
      tabindex="-1"
      style:padding-left="{10 + row.depth * 14}px"
      disabled={!canTakeOther(row.folder)}
      onclick={() => onMove(row.folder.id, a.id)}
    >{@render icon(row.folder)}{folderDisplayName(row.folder)}</button>
  {/each}
{/each}
{/if}
</div>

<style>
  .move-heading {
    padding: 7px 10px 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .move-separator {
    height: 1px;
    margin: 4px 0;
    background: var(--border-light);
  }

  .move-option {
    display: flex;
    align-items: center;
    width: 100%;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--text-primary);
    border-radius: 4px;
    text-align: left;
    white-space: nowrap;
    transition: background 0.1s;
  }

  .move-icon {
    flex: none;
    margin-right: 8px;
    color: var(--text-secondary);
  }

  .move-filter {
    width: 100%;
    margin-bottom: 4px;
    padding: 5px 8px;
    font-size: 12.5px;
    border: 1px solid var(--border-light);
    border-radius: 4px;
    background: var(--bg-primary);
    color: var(--text-primary);
  }

  .move-option.highlight,
  .move-option:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .move-option:disabled {
    color: color-mix(in srgb, var(--text-primary) 40%, transparent);
    cursor: default;
  }
</style>
