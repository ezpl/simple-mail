<script lang="ts">
  import { untrack } from 'svelte';
  import type { Folder } from '$lib/types';
  import { t } from '$lib/i18n/index.svelte';
  import { flattenFolders } from '$lib/folderTree';
  import { folderDisplayName } from '$lib/folderName';
  import { FOLDER_COLOURS, type FolderColour } from '$lib/folderColours.svelte';
  import { folderDrag, setFolderDropTarget, clearFolderDropTarget, beginFolderDrag, type FolderDragKind } from '$lib/folderDrag.svelte';
  import { loadSetting } from '$lib/data/dataService';
  import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

  interface Props {
    folders: Folder[];
    activeFolder: string;
    onSelectFolder: (id: string) => void;
    unreadCounts: Record<string, number>;
    /** Create a server folder named `name` under `parent` ("" for the top level). */
    onCreateFolder?: (parent: string, name: string) => void;
    onSetFolderColour?: (id: string, colour: FolderColour | null) => void;
    onToggleFolderFavorite?: (id: string) => void;
    onEmptyFolder?: (id: string) => void;
    folderEmailCounts?: Record<string, number>;
    active?: boolean;
    /** Rename a server folder. */
    onRenameFolder?: (id: string, name: string) => void;
    /** Move a server folder under `parent` ("" for the top level); `dragged` when dropped rather than chosen. */
    onMoveFolder?: (id: string, parent: string, dragged: boolean) => void;
    onDeleteFolder?: (id: string) => void;
    /** Messages dragged from the list were dropped on a folder. */
    onDropMessages?: (folderId: string) => void;
    /** Mark every message in the folder read. */
    onMarkFolderRead?: (id: string) => void;
    /** Starred messages whose reminder is due, shown beside Starred. */
    dueCount?: number;
    /** The account whose expanded folders are remembered on this PC. */
    accountKey?: string;
    /** The account on screen owns these folders; only its pane starts folder drags. Every pane takes dropped messages. */
    current?: boolean;
  }

  let {
    folders,
    activeFolder: selectedFolder,
    onSelectFolder,
    unreadCounts,
    onCreateFolder,
    onSetFolderColour,
    onToggleFolderFavorite,
    onEmptyFolder,
    folderEmailCounts = {},
    active = false,
    onRenameFolder,
    onMoveFolder,
    onDeleteFolder,
    onDropMessages,
    onMarkFolderRead,
    dueCount = 0,
    accountKey = '',
    current = true,
  }: Props = $props();

  // ── Inline name field: a new folder under `parent`, or a new name for `id` ──
  let editing = $state<{ mode: 'create'; parent: string } | { mode: 'rename'; id: string } | null>(null);
  let editValue = $state('');

  /** Start a new folder under `parent` ("" for the top level). */
  export function startCreate(parent: string) {
    if (parent && !canHoldFolders(parent)) return;
    menu = null;
    if (parent && !expanded.has(parent)) expanded = new Set([...expanded, parent]);
    editValue = '';
    editing = { mode: 'create', parent };
  }

  function startRename(id: string) {
    menu = null;
    editValue = folderDisplayName(folders.find((f) => f.id === id)!);
    editing = { mode: 'rename', id };
  }

  function commitEdit() {
    const e = editing;
    const name = editValue.trim();
    editing = null;
    if (!e || !name) return;
    if (e.mode === 'create') onCreateFolder?.(e.parent, name);
    else onRenameFolder?.(e.id, name);
  }

  function editKey(ev: KeyboardEvent) {
    ev.stopPropagation();
    if (ev.key === 'Enter') { ev.preventDefault(); commitEdit(); }
    else if (ev.key === 'Escape') { ev.preventDefault(); editing = null; }
  }

  function focusInput(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  /** The local-only Outbox holds no server folders. */
  const canHoldFolders = (id: string) => id !== 'outbox';

  /** The folder and every folder below it. */
  function subtree(id: string): Set<string> {
    const out = new Set([id]);
    let grew = true;
    while (grew) {
      grew = false;
      for (const f of folders) {
        if (f.parentId && out.has(f.parentId) && !out.has(f.id)) { out.add(f.id); grew = true; }
      }
    }
    return out;
  }

  function canMoveInto(id: string, parent: string): boolean {
    const f = folders.find((x) => x.id === id);
    if (!f || !isOwn(id) || (f.parentId ?? '') === parent) return false;
    return parent === '' || (canHoldFolders(parent) && !subtree(id).has(parent));
  }

  // ── Drag and drop (pointer events, see folderDrag) ──
  let dropTarget = $derived(folderDrag.account === accountKey ? folderDrag.over : null);
  let paneEl = $state<HTMLElement>();

  $effect(() => {
    const account = accountKey;
    const target = {
      accepts(kind: FolderDragKind, source: string, target: string) {
        if (kind === 'folder') return canMoveInto(source, target);
        const f = folders.find((x) => x.id === target);
        return !!f && f.selectable !== false && target !== 'outbox' && target !== 'drafts';
      },
      drop(kind: FolderDragKind, source: string, target: string) {
        if (kind === 'folder') onMoveFolder?.(source, target, true);
        else onDropMessages?.(target);
      },
    };
    setFolderDropTarget(account, target);
    return () => clearFolderDropTarget(account, target);
  });

  function pressRow(ev: PointerEvent, folder: Folder) {
    if (current && isOwn(folder.id) && !editing) beginFolderDrag(ev, 'folder', folder.id, () => folderDisplayName(folder), accountKey);
  }

  // A collapsed folder opens after the pointer rests on it.
  const EXPAND_AFTER_MS = 700;
  $effect(() => {
    const id = folderDrag.hover;
    if (folderDrag.account !== accountKey || !folderDrag.kind || !id || expanded.has(id) || !sortedFolders.find((r) => r.folder.id === id)?.hasChildren) return;
    const timer = setTimeout(() => (expanded = new Set([...expanded, id])), EXPAND_AFTER_MS);
    return () => clearTimeout(timer);
  });

  // The pane scrolls while the pointer is near its top or bottom edge.
  const SCROLL_EDGE_PX = 32;
  $effect(() => {
    if (!current || !folderDrag.kind || !paneEl) return;
    // The sidebar around the panes is what scrolls.
    const pane = paneEl.parentElement ?? paneEl;
    const timer = setInterval(() => {
      const r = pane.getBoundingClientRect();
      const { x, y } = folderDrag;
      if (x < r.left || x > r.right || y < r.top || y > r.bottom) return;
      if (y < r.top + SCROLL_EDGE_PX) pane.scrollTop -= 8;
      else if (y > r.bottom - SCROLL_EDGE_PX) pane.scrollTop += 8;
    }, 16);
    return () => clearInterval(timer);
  });

  function doMove(id: string, parent: string) {
    closeMenu();
    onMoveFolder?.(id, parent, false);
  }

  function doDelete(id: string) {
    closeMenu();
    onDeleteFolder?.(id);
  }

  let sortedFolders = $derived(flattenFolders(folders, folderDisplayName));

  // Collapsed by default; kept per account on this PC.
  let expanded = $state(new Set<string>());
  let expandedLoadedFor = $state('');
  const expandedKey = (account: string) => `folderTree.expanded:${account}`;

  $effect(() => {
    const account = accountKey;
    if (!account) return;
    loadSetting(expandedKey(account)).catch(() => null).then((v) => {
      if (account !== accountKey) return;
      let ids: string[] = [];
      try { ids = JSON.parse(v ?? '[]'); } catch { ids = []; }
      const parentOf = new Map(untrack(() => sortedFolders).map((r) => [r.folder.id, r.parent]));
      for (let p = parentOf.get(untrack(() => selectedFolder)) ?? ''; p; p = parentOf.get(p) ?? '') ids.push(p);
      expanded = new Set(ids);
      expandedLoadedFor = account;
    });
  });

  // Only folders that exist are written; an empty tree (not yet loaded) writes nothing.
  $effect(() => {
    const ids = [...expanded].filter((id) => folders.some((f) => f.id === id));
    if (folders.length === 0 || !accountKey || expandedLoadedFor !== accountKey) return;
    fireSetSetting(expandedKey(accountKey), JSON.stringify(ids));
  });

  /** A renamed or moved folder keeps its own and its subfolders' expanded state under the new id. */
  export function folderRenamed(oldId: string, newId: string) {
    if (!newId || oldId === newId) return;
    expanded = new Set([...expanded].map((id) =>
      id === oldId ? newId : id.startsWith(oldId) && /[^\p{L}\p{N}]/u.test(id.charAt(oldId.length)) ? newId + id.slice(oldId.length) : id));
  }

  let visibleRows = $derived.by(() => {
    const parentOf = new Map(sortedFolders.map((r) => [r.folder.id, r.parent]));
    return sortedFolders.filter((r) => {
      for (let p = r.parent; p; p = parentOf.get(p) ?? '') {
        if (!expanded.has(p)) return false;
      }
      return true;
    });
  });

  // Keep the open folder visible by expanding its ancestors; runs only when the open folder
  // changes, so collapsing an ancestor afterwards sticks.
  $effect(() => {
    const open = selectedFolder;
    untrack(() => {
      const parentOf = new Map(sortedFolders.map((r) => [r.folder.id, r.parent]));
      const missing: string[] = [];
      for (let p = parentOf.get(open) ?? ''; p; p = parentOf.get(p) ?? '') {
        if (!expanded.has(p)) missing.push(p);
      }
      if (missing.length) expanded = new Set([...expanded, ...missing]);
    });
  });

  /** The folder above or below the open one among the rows shown, skipping containers that hold no mail. */
  export function neighbour(down: boolean): string | null {
    const ids = visibleRows.filter((r) => r.folder.selectable !== false).map((r) => r.folder.id);
    if (ids.length === 0) return null;
    const i = ids.indexOf(selectedFolder);
    if (i < 0) return ids[0];
    return ids[Math.max(0, Math.min(ids.length - 1, i + (down ? 1 : -1)))];
  }

  function toggleExpanded(ev: Event, id: string) {
    ev.stopPropagation();
    const next = new Set(expanded);
    if (!next.delete(id)) next.add(id);
    expanded = next;
  }

  type MenuState =
    | { kind: 'root-folders'; x: number; y: number }
    | { kind: 'folder'; folderId: string; x: number; y: number }
    | { kind: 'move'; folderId: string; x: number; y: number }
    | null;

  let menu = $state<MenuState>(null);
  let menuFolderId = $derived(menu && menu.kind !== 'root-folders' ? menu.folderId : null);
  let moveTargets = $derived.by(() => {
    const m = menu;
    return m?.kind === 'move' ? sortedFolders.filter((r) => canMoveInto(m.folderId, r.folder.id)) : [];
  });
  let menuFolder = $derived(menuFolderId ? folders.find((f) => f.id === menuFolderId) ?? null : null);

  function openRootMenu(ev: MouseEvent) {
    ev.stopPropagation();
    const rect = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { kind: 'root-folders', x: rect.left, y: rect.bottom + 4 };
  }

  function contextMenu(ev: MouseEvent, folderId: string | null) {
    ev.preventDefault();
    ev.stopPropagation();
    menu = folderId ? { kind: 'folder', folderId, x: ev.clientX, y: ev.clientY } : { kind: 'root-folders', x: ev.clientX, y: ev.clientY };
  }

  const isOwn = (id: string) => id.startsWith('imap:');

  function doSetColour(folderId: string, colour: FolderColour | null) {
    onSetFolderColour?.(folderId, colour);
    closeMenu();
  }

  function openFolderMenu(ev: MouseEvent | KeyboardEvent, folderId: string) {
    ev.stopPropagation();
    const rect = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { kind: 'folder', folderId, x: rect.left, y: rect.bottom + 4 };
  }

  function closeMenu() {
    menu = null;
  }

  function doMarkRead(folderId: string) {
    closeMenu();
    onMarkFolderRead?.(folderId);
  }

  function openMoveMenu(folderId: string) {
    const row = document.querySelector<HTMLElement>(`[data-folder-id="${CSS.escape(folderId)}"]`);
    const rect = row?.getBoundingClientRect();
    menu = { kind: 'move', folderId, x: rect ? rect.left + 24 : 24, y: rect ? rect.bottom + 4 : 80 };
  }

  /** Keys for the folder in focus in this pane: F2, Ctrl+Shift+M, Delete, Ctrl+Shift+P, and the tree's
   *  Left/Right as in Windows Explorer. Letters match the physical key, so every layout works.
   *  True when the key was used here; false leaves it to the page. */
  export function handleKey(ev: KeyboardEvent, id: string): boolean {
    if (editing || menu?.kind === 'move') return false;
    const mod = ev.ctrlKey || ev.metaKey;
    const plain = !mod && !ev.shiftKey && !ev.altKey;
    if (ev.key === 'F2' && plain) { if (isOwn(id)) startRename(id); return true; }
    if (ev.key === 'Delete' && plain) { if (isOwn(id)) doDelete(id); return true; }
    if (mod && ev.shiftKey && !ev.altKey && ev.code === 'KeyM') { if (isOwn(id)) openMoveMenu(id); return true; }
    if (mod && ev.shiftKey && !ev.altKey && ev.code === 'KeyP') { onToggleFolderFavorite?.(id); return true; }
    if (!plain || (ev.key !== 'ArrowRight' && ev.key !== 'ArrowLeft')) return false;
    const row = sortedFolders.find((r) => r.folder.id === id);
    if (!row) return false;
    const open = expanded.has(id);
    if (ev.key === 'ArrowRight') {
      if (!row.hasChildren || open) return false;
      expanded = new Set([...expanded, id]);
      return true;
    }
    if (row.hasChildren && open) {
      const next = new Set(expanded);
      next.delete(id);
      expanded = next;
      return true;
    }
    if (!row.parent) return false;
    // Up to the nearest parent that holds mail; a container alone cannot be opened.
    const parentOf = new Map(sortedFolders.map((r) => [r.folder.id, r.parent]));
    for (let p = row.parent; p; p = parentOf.get(p) ?? '') {
      if (folders.find((x) => x.id === p)?.selectable !== false) { onSelectFolder(p); break; }
    }
    return true;
  }

  function doCreateFolder(parent: string) {
    startCreate(parent);
  }

  function doEmptyFolder(folderId: string) {
    onEmptyFolder?.(folderId);
    closeMenu();
  }

  function doToggleFavorite(folderId: string) {
    onToggleFolderFavorite?.(folderId);
    closeMenu();
  }

  $effect(() => {
    if (!menu) return;
    const onWindowClick = () => closeMenu();
    const onEsc = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') closeMenu();
    };
    window.addEventListener('click', onWindowClick);
    window.addEventListener('keydown', onEsc);
    return () => {
      window.removeEventListener('click', onWindowClick);
      window.removeEventListener('keydown', onEsc);
    };
  });
</script>

{#snippet folderIcon(icon: string)}
  {#if icon === 'inbox'}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M6.25 3h11.5a3.25 3.25 0 0 1 3.245 3.066L21 6.25v11.5a3.25 3.25 0 0 1-3.066 3.245L17.75 21H6.25a3.25 3.25 0 0 1-3.245-3.066L3 17.75V6.25a3.25 3.25 0 0 1 3.066-3.245zh11.5zM4.5 14.5v3.25a1.75 1.75 0 0 0 1.606 1.744l.144.006h11.5a1.75 1.75 0 0 0 1.744-1.607l.006-.143V14.5h-3.825a3.75 3.75 0 0 1-3.475 2.995l-.2.005a3.75 3.75 0 0 1-3.632-2.812l-.043-.188zv3.25zm13.25-10H6.25a1.75 1.75 0 0 0-1.744 1.606L4.5 6.25V13H9a.75.75 0 0 1 .743.648l.007.102a2.25 2.25 0 0 0 4.495.154l.005-.154a.75.75 0 0 1 .648-.743L15 13h4.5V6.25a1.75 1.75 0 0 0-1.607-1.744z"/>
    </svg>
  {:else if icon === 'sent'}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M5.694 12L2.299 3.272a.75.75 0 0 1 .942-.982l.093.039l18 9a.75.75 0 0 1 .097 1.284l-.097.058l-18 9c-.583.291-1.217-.245-1.065-.848l.03-.095zL2.299 3.272zM4.402 4.54l2.61 6.71h6.627a.75.75 0 0 1 .743.648l.007.102a.75.75 0 0 1-.649.743l-.101.007H7.01l-2.609 6.71L19.322 12z"/>
    </svg>
  {:else if icon === 'drafts'}
    <svg width="24" height="24" viewBox="0 0 24 24">
        <g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5">
            <path d="M5.076 17C4.089 4.545 12.912 1.012 19.973 2.224c.286 4.128-1.734 5.673-5.58 6.387c.742.776 2.055 1.753 1.913 2.974c-.1.868-.69 1.295-1.87 2.147C11.85 15.6 8.854 16.78 5.076 17"/>
            <path d="M4 22c0-6.5 3.848-9.818 6.5-12"/>
        </g>
    </svg>
  {:else if icon === 'outbox'}
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
      <path d="M3.75 13.5v4.25a2.5 2.5 0 0 0 2.5 2.5h11.5a2.5 2.5 0 0 0 2.5-2.5V13.5h-4.5a3.75 3.75 0 0 1-7.5 0zM12 3.75v8.5M8.5 7.25L12 3.75l3.5 3.5"/>
    </svg>
  {:else if icon === 'deleted'}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M10 5h4a2 2 0 1 0-4 0M8.5 5a3.5 3.5 0 1 1 7 0h5.75a.75.75 0 0 1 0 1.5h-1.32l-1.17 12.111A3.75 3.75 0 0 1 15.026 22H8.974a3.75 3.75 0 0 1-3.733-3.389L4.07 6.5H2.75a.75.75 0 0 1 0-1.5zm2 4.75a.75.75 0 0 0-1.5 0v7.5a.75.75 0 0 0 1.5 0zM14.25 9a.75.75 0 0 1 .75.75v7.5a.75.75 0 0 1-1.5 0v-7.5a.75.75 0 0 1 .75-.75m-7.516 9.467a2.25 2.25 0 0 0 2.24 2.033h6.052a2.25 2.25 0 0 0 2.24-2.033L18.424 6.5H5.576z"/>
    </svg>
  {:else if icon === 'junk'}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M3.5 6.25V8h4.629a.75.75 0 0 0 .53-.22l1.53-1.53l-1.53-1.53a.75.75 0 0 0-.53-.22H5.25A1.75 1.75 0 0 0 3.5 6.25m-1.5 0A3.25 3.25 0 0 1 5.25 3h2.879a2.25 2.25 0 0 1 1.59.659L11.562 5.5h7.189A3.25 3.25 0 0 1 22 8.75v4.06a6.5 6.5 0 0 0-1.5-1.078V8.75A1.75 1.75 0 0 0 18.75 7h-7.19L9.72 8.841a2.25 2.25 0 0 1-1.591.659H3.5v8.25c0 .966.784 1.75 1.75 1.75h6.063c.173.534.412 1.037.709 1.5H5.25A3.25 3.25 0 0 1 2 17.75zM23 17.5a5.5 5.5 0 1 1-11 0a5.5 5.5 0 0 1 11 0m-9.5 0c0 .834.255 1.608.691 2.248l5.557-5.557A4 4 0 0 0 13.5 17.5m4 4a4 4 0 0 0 3.309-6.248l-5.557 5.557a4 4 0 0 0 2.248.691"/>
    </svg>
  {:else if icon === 'archive'}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M10.25 11a.75.75 0 0 0 0 1.5h3.5a.75.75 0 0 0 0-1.5zM3 5.25A2.25 2.25 0 0 1 5.25 3h13.5A2.25 2.25 0 0 1 21 5.25v1.5c0 .78-.397 1.467-1 1.871v8.629A3.75 3.75 0 0 1 16.25 21h-8.5A3.75 3.75 0 0 1 4 17.25V8.621A2.25 2.25 0 0 1 3 6.75zM5.5 9v8.25a2.25 2.25 0 0 0 2.25 2.25h8.5a2.25 2.25 0 0 0 2.25-2.25V9zm-.25-4.5a.75.75 0 0 0-.75.75v1.5c0 .414.336.75.75.75h13.5a.75.75 0 0 0 .75-.75v-1.5a.75.75 0 0 0-.75-.75z"/>
    </svg>
  {:else}
    <svg width="24" height="24" viewBox="0 0 24 24">
      <path fill="currentColor" d="M3.5 6.25V8h4.629a.75.75 0 0 0 .53-.22l1.53-1.53l-1.53-1.53a.75.75 0 0 0-.53-.22H5.25A1.75 1.75 0 0 0 3.5 6.25m-1.5 0A3.25 3.25 0 0 1 5.25 3h2.879a2.25 2.25 0 0 1 1.59.659L11.562 5.5h7.189A3.25 3.25 0 0 1 22 8.75v9A3.25 3.25 0 0 1 18.75 21H5.25A3.25 3.25 0 0 1 2 17.75zM3.5 9.5v8.25c0 .966.784 1.75 1.75 1.75h13.5a1.75 1.75 0 0 0 1.75-1.75v-9A1.75 1.75 0 0 0 18.75 7h-7.19L9.72 8.841a2.25 2.25 0 0 1-1.591.659z"/>
    </svg>
  {/if}
{/snippet}

{#snippet nameField(depth: number, label: string)}
  <div class="folder-item folder-edit" style:padding-left="{16 + depth * 22}px">
    <input
      class="folder-name-input"
      type="text"
      aria-label={label}
      placeholder={t('folders.folderName')}
      bind:value={editValue}
      use:focusInput
      onkeydown={editKey}
      onblur={() => (editing = null)}
    />
  </div>
{/snippet}

{#snippet folderRow(folder: Folder, depth: number, hasChildren: boolean)}
  {#if editing?.mode === 'rename' && editing.id === folder.id}
    {@render nameField(depth, t('folders.rename'))}
  {:else}
  <button
    class="folder-item"
    class:selected={selectedFolder === folder.id}
    class:folder-node={folder.selectable === false}
    class:drop-target={dropTarget === folder.id}
    style:padding-left="{16 + depth * 22}px"
    data-folder-id={folder.id}
    onpointerdown={(ev) => pressRow(ev, folder)}
    onclick={() => { if (folder.selectable !== false) onSelectFolder(folder.id); }}
    oncontextmenu={(ev) => contextMenu(ev, folder.id)}
  >
    {#if hasChildren}
      <span
        class="folder-chevron"
        class:expanded={expanded.has(folder.id)}
        role="button"
        tabindex="-1"
        aria-label={expanded.has(folder.id) ? t('folders.collapse') : t('folders.expand')}
        aria-expanded={expanded.has(folder.id)}
        onclick={(ev) => toggleExpanded(ev, folder.id)}
        onkeydown={(ev) => {
          if (ev.key === 'Enter' || ev.key === ' ') {
            ev.preventDefault();
            toggleExpanded(ev, folder.id);
          }
        }}
      >
        <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6l6 6l-6 6"/></svg>
      </span>
    {:else}
      <!-- Every row keeps the arrow column, so icons and names line up at each level. -->
      <span class="folder-chevron-space"></span>
    {/if}
    <span class="folder-icon" style:color={folder.colour}>
      {@render folderIcon(folder.icon)}
    </span>
    <span class="folder-name">{folderDisplayName(folder)}</span>
    {#if (unreadCounts[folder.id] ?? 0) > 0}
      <span class="unread-badge">{unreadCounts[folder.id]}</span>
    {/if}
    <span class="folder-pin" class:folder-pin-hidden={!folder.isFavorite} aria-hidden={!folder.isFavorite} aria-label={t('folders.pinned')}>
      <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
        <path d="m16.243 2.932l4.825 4.826a2.75 2.75 0 0 1-.715 4.404l-4.87 2.435a.75.75 0 0 0-.374.426l-1.44 4.166a1.25 1.25 0 0 1-2.065.476L8.5 16.561L4.06 21H3v-1.062L7.44 15.5l-3.105-3.104a1.25 1.25 0 0 1 .476-2.066l4.166-1.439a.75.75 0 0 0 .426-.374l2.435-4.87a2.75 2.75 0 0 1 4.405-.715m3.765 5.886l-4.826-4.825a1.25 1.25 0 0 0-2.002.324l-2.435 4.871a2.25 2.25 0 0 1-1.278 1.12l-3.789 1.31l6.705 6.704l1.308-3.788a2.25 2.25 0 0 1 1.12-1.278l4.872-2.436a1.25 1.25 0 0 0 .325-2.002"/>
      </svg>
    </span>
    <span
      class="folder-actions-btn"
      role="button"
      tabindex="-1"
      aria-label={t('folders.folderActions')}
      onclick={(ev) => openFolderMenu(ev, folder.id)}
      onkeydown={(ev) => {
        if (ev.key === 'Enter' || ev.key === ' ') {
          ev.preventDefault();
          openFolderMenu(ev, folder.id);
        }
      }}
    >
      <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
        <circle cx="5" cy="12" r="1.8" />
        <circle cx="12" cy="12" r="1.8" />
        <circle cx="19" cy="12" r="1.8" />
      </svg>
    </span>
  </button>
  {/if}
{/snippet}

<div class="folder-pane" class:active bind:this={paneEl} data-folder-account={accountKey}>
  <!-- Folders -->
  <div class="folder-section">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="section-header section-header-with-actions" oncontextmenu={(ev) => contextMenu(ev, null)}>
      <div class="section-title">
        <span>{t('folders.folders')}</span>
      </div>
      <button
        class="folder-actions-btn root-actions-btn"
        tabindex="-1"
        aria-label={t('folders.folderActions')}
        onclick={openRootMenu}
      >
        <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor">
          <circle cx="5" cy="12" r="1.8" />
          <circle cx="12" cy="12" r="1.8" />
          <circle cx="19" cy="12" r="1.8" />
        </svg>
      </button>
    </div>
    <!-- Starred messages of every folder of the account, due reminders first. -->
    <button class="folder-item" class:selected={selectedFolder === 'starred'} onclick={() => onSelectFolder('starred')}>
      <span class="folder-chevron-space"></span>
      <span class="folder-icon">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
          <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
        </svg>
      </span>
      <span class="folder-name">{t('folders.starred')}</span>
      {#if dueCount > 0}<span class="unread-badge">{dueCount}</span>{/if}
    </button>
    {#if editing?.mode === 'create' && editing.parent === ''}
      {@render nameField(0, t('folders.newFolder'))}
    {/if}
    {#each visibleRows as row (row.folder.id)}
      {@render folderRow(row.folder, row.depth, row.hasChildren)}
      {#if editing?.mode === 'create' && editing.parent === row.folder.id}
        {@render nameField(row.depth + 1, t('folders.newFolder'))}
      {/if}
    {/each}
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="folder-pane-rest"
    class:drop-target={dropTarget === ''}
    data-folder-drop-root
    oncontextmenu={(ev) => contextMenu(ev, null)}
  ></div>

  {#if menu}
    <div
      class="context-menu"
      style="left: {menu.x}px; top: {menu.y}px;"
    >
      {#if menu.kind === 'root-folders'}
        <button class="menu-item" onclick={() => doCreateFolder('')}>{t('folders.newFolder')}</button>
      {:else if menu.kind === 'move' && menuFolder}
        {@const moving = menuFolder.id}
        <div class="menu-heading">{t('folders.moveTo')}</div>
        <div class="move-list">
          {#if canMoveInto(moving, '')}
            <button class="menu-item" onclick={() => doMove(moving, '')}>{t('folders.topLevel')}</button>
          {/if}
          {#each moveTargets as row (row.folder.id)}
            <button class="menu-item" style:padding-left="{10 + row.depth * 12}px" onclick={() => doMove(moving, row.folder.id)}>{folderDisplayName(row.folder)}</button>
          {/each}
        </div>
      {:else if menuFolder}
        {@const folderId = menuFolder.id}
        {#if canHoldFolders(folderId)}
          <button class="menu-item menu-item-shortcut" onclick={() => doCreateFolder(folderId)}>
            <span>{t('folders.newFolder')}</span><span class="menu-shortcut">Ctrl+Shift+N</span>
          </button>
        {/if}
        {#if folderId !== 'outbox'}
          <button class="menu-item" disabled={(unreadCounts[folderId] ?? 0) === 0} onclick={() => doMarkRead(folderId)}>{t('readingPane.markAllRead')}</button>
        {/if}
        {#if isOwn(folderId)}
          <button class="menu-item menu-item-shortcut" onclick={() => startRename(folderId)}>
            <span>{t('folders.rename')}</span><span class="menu-shortcut">F2</span>
          </button>
          <button class="menu-item menu-item-shortcut" onclick={(ev) => { ev.stopPropagation(); menu = { kind: 'move', folderId, x: menu!.x, y: menu!.y }; }}>
            <span>{t('folders.moveTo')}…</span><span class="menu-shortcut">Ctrl+Shift+M</span>
          </button>
          <button class="menu-item menu-item-shortcut" onclick={() => doDelete(folderId)}>
            <span>{t('common.delete')}</span><span class="menu-shortcut">Delete</span>
          </button>
        {/if}
        {#if (menuFolder.id === 'deleted' || menuFolder.id === 'junk') && (folderEmailCounts[menuFolder.id] ?? 0) > 0}
          <button class="menu-item" onclick={() => doEmptyFolder(menuFolder.id)}>{t('folders.emptyFolder')}</button>
        {/if}
        <button class="menu-item menu-item-shortcut" onclick={() => doToggleFavorite(menuFolder.id)}>
          <span>{menuFolder.isFavorite ? t('folders.unpin') : t('folders.pin')}</span><span class="menu-shortcut">Ctrl+Shift+P</span>
        </button>
        <div class="menu-heading">{t('folders.colour')}</div>
        <div class="colour-row">
          {#each Object.entries(FOLDER_COLOURS) as [name, value] (name)}
            <button
              class="colour-swatch"
              class:chosen={menuFolder.colour === value}
              style:background={value}
              aria-label={t(`folders.colour${name[0].toUpperCase()}${name.slice(1)}`)}
              title={t(`folders.colour${name[0].toUpperCase()}${name.slice(1)}`)}
              onclick={() => doSetColour(menuFolder.id, name as FolderColour)}
            ></button>
          {/each}
        </div>
        <button class="menu-item" onclick={() => doSetColour(menuFolder.id, null)}>{t('folders.noColour')}</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .folder-pane {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    user-select: none;
  }

  .folder-pane:last-child {
    flex-grow: 1;
  }

  .menu-heading {
    padding: 6px 12px 2px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .colour-row {
    display: grid;
    grid-template-columns: repeat(4, 20px);
    gap: 6px;
    padding: 4px 12px 6px;
  }

  .colour-swatch {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 2px solid transparent;
  }

  .colour-swatch.chosen,
  .colour-swatch:hover {
    border-color: var(--text-primary);
  }

  /* ── Sections ── */
  .section-header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px 8px 20px;
    font-size: 13px;
    font-weight: 600;
    border-bottom: 1px solid var(--border-light);
    color: var(--text-primary);
    letter-spacing: 0.03em;
  }

  .section-header-with-actions {
    justify-content: space-between;
    gap: 0;
  }

  .section-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  /* ── Folder Items ── */
  .folder-item {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 6px 8px 6px 16px;
    font-size: 13px;
    color: var(--text-primary);
    border-left: 4px solid transparent;
    border-radius: 0;
    transition: background 0.1s ease;
    text-align: left;
    position: relative;
  }

  .folder-item:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-hover);
  }

  .folder-item.selected {
    background: var(--bg-selected);
    font-weight: 600;
  }

  .folder-node {
    color: var(--text-secondary);
    cursor: default;
  }

  .folder-item.selected:hover {
    border-left-color: var(--accent-text);
    color: var(--text-secondary); 
  }

  .folder-pane.active .folder-item.selected {
    border-left-color: var(--accent-text-active);
  }

  .folder-item:focus {
    outline: none;
  }

  .folder-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex-shrink: 0;
    opacity: 0.75;
  }

  .folder-item.selected .folder-icon {
    opacity: 1;
  }

  .folder-chevron,
  .folder-chevron-space {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    margin-right: -4px;
    flex-shrink: 0;
  }

  .folder-chevron {
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .folder-chevron:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .folder-chevron.expanded svg {
    transform: rotate(90deg);
  }

  .folder-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unread-badge {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text-active);
    min-width: 16px;
    text-align: right;
    flex-shrink: 0;
  }

  .folder-pin {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--accent-text-active);
    flex-shrink: 0;
  }

  .folder-item.selected .folder-pin {
    opacity: 1;
  }

  .folder-pin-hidden {
    visibility: hidden;
  }

  .folder-actions-btn {
    display: inline-flex;
    visibility: hidden;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    color: var(--text-secondary);
    border-radius: 4px;
    flex-shrink: 0;
  }

  .folder-item > .folder-actions-btn {
    position: absolute;
    right: 16px;
    top: 50%;
    transform: translateY(-50%);
  }

  .folder-actions-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .root-actions-btn {
    margin-right: 2px;
    visibility: visible;
  }

  .folder-item:hover .folder-actions-btn {
    visibility: visible;
  }

  .folder-item:hover .unread-badge,
  .folder-item:hover .folder-pin {
    visibility: hidden;
  }

  .context-menu {
    position: fixed;
    min-width: 180px;
    background: var(--bg-primary);
    border: 2px solid var(--border-primary);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
    z-index: 1000;
  }

  .menu-item {
    width: 100%;
    text-align: left;
    border-radius: 4px;
    padding: 6px 10px;
    font-size: 12px;
    color: var(--text-primary);
  }

  .menu-item:hover {
    background: var(--bg-hover);
  }

  .menu-item:disabled {
    opacity: 0.45;
    cursor: default;
    background: none;
  }

  .menu-item-shortcut {
    display: flex;
    justify-content: space-between;
    gap: 16px;
  }

  .menu-shortcut {
    color: var(--text-secondary);
  }

  .move-list {
    max-height: 320px;
    overflow-y: auto;
  }

  .folder-pane-rest {
    flex: 1;
    min-height: 24px;
  }

  .folder-item.drop-target,
  .folder-pane-rest.drop-target {
    background: var(--bg-selected);
    outline: 2px dashed var(--accent-text-active);
    outline-offset: -2px;
  }

  .folder-edit {
    padding-top: 3px;
    padding-bottom: 3px;
  }

  .folder-name-input {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    padding: 2px 6px;
    border: 1px solid var(--accent-text-active);
    border-radius: 3px;
    background: var(--bg-primary);
    color: var(--text-primary);
  }


</style>
