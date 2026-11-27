<script lang="ts">
  import type { Folder } from '$lib/types';
  import { t } from '$lib/i18n/index.svelte';
  import { flattenFolders } from '$lib/folderTree';
  import { folderDisplayName } from '$lib/folderName';

  interface Props {
    folders: Folder[];
    currentFolder: string;
    recent: string[];
    onMove: (folderId: string) => void;
  }

  let { folders, currentFolder, recent, onMove }: Props = $props();

  let rows = $derived(flattenFolders(folders, folderDisplayName));
  let recentFolders = $derived(
    recent
      .map((id) => folders.find((f) => f.id === id))
      .filter((f): f is Folder => !!f && f.selectable !== false && f.id !== currentFolder)
  );
</script>

{#snippet icon(folder: Folder)}
  <svg class="move-icon" width="16" height="16" viewBox="0 0 24 24" aria-hidden="true" style:color={folder.colour}>
    <path fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" d="M3.75 6.75A1.75 1.75 0 0 1 5.5 5h4l2 2h7a1.75 1.75 0 0 1 1.75 1.75v8.5A1.75 1.75 0 0 1 18.5 19h-13a1.75 1.75 0 0 1-1.75-1.75z"/>
  </svg>
{/snippet}

{#if recentFolders.length > 0}
  <div class="move-heading">{t('folders.recentFolders')}</div>
  {#each recentFolders as folder (folder.id)}
    <button class="move-option" tabindex="-1" onclick={() => onMove(folder.id)}>{@render icon(folder)}{folderDisplayName(folder)}</button>
  {/each}
  <div class="move-separator"></div>
{/if}
{#each rows as row (row.folder.id)}
  <button
    class="move-option"
    tabindex="-1"
    style:padding-left="{10 + row.depth * 14}px"
    disabled={row.folder.selectable === false || row.folder.id === currentFolder}
    onclick={() => onMove(row.folder.id)}
  >{@render icon(row.folder)}{folderDisplayName(row.folder)}</button>
{/each}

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

  .move-option:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .move-option:disabled {
    color: color-mix(in srgb, var(--text-primary) 40%, transparent);
    cursor: default;
  }
</style>
