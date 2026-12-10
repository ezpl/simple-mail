// Dragging messages or a folder onto a folder, with pointer events: while Tauri takes file drops from
// Explorer, WebView2 delivers no HTML5 dragover or drop inside the page.

export type FolderDragKind = 'messages' | 'folder';

export interface FolderDropTarget {
  accepts(kind: FolderDragKind, source: string, target: string): boolean;
  drop(kind: FolderDragKind, source: string, target: string): void;
}

/** The drag in progress: `hover` is the folder under the pointer and `account` the account holding it,
 *  `over` the folder that takes the drop ("" is the empty space below an account's folders). */
export const folderDrag = $state({
  kind: null as FolderDragKind | null,
  x: 0,
  y: 0,
  hover: null as string | null,
  over: null as string | null,
  account: '',
});

/** One drop target per account's folder pane. */
const dropTargets = new Map<string, FolderDropTarget>();

export function setFolderDropTarget(account: string, target: FolderDropTarget) {
  dropTargets.set(account, target);
}

/** Only the target still registered is cleared, so a pane handing over to another leaves the newcomer. */
export function clearFolderDropTarget(account: string, target: FolderDropTarget) {
  if (dropTargets.get(account) === target) dropTargets.delete(account);
}

const THRESHOLD_PX = 5;

/** The account and folder under the point. */
function folderAt(x: number, y: number): [string, string] | null {
  const el = document.elementFromPoint(x, y);
  const account = el?.closest<HTMLElement>('[data-folder-account]')?.dataset.folderAccount ?? '';
  const row = el?.closest<HTMLElement>('[data-folder-id]');
  if (row) return [account, row.dataset.folderId ?? ''];
  return el?.closest('[data-folder-drop-root]') ? [account, ''] : null;
}

function swallow(ev: Event) {
  ev.preventDefault();
  ev.stopPropagation();
}

/** Start watching a press; it becomes a drag once the pointer moves a few pixels. `label` gives the
 *  badge text and is asked once, when the drag starts. Esc cancels. A drag with `sourceAccount` drops
 *  only into that account's folders; messages drop into any account's. */
export function beginFolderDrag(ev: PointerEvent, kind: FolderDragKind, source: string, label: () => string, sourceAccount = '') {
  if (ev.button !== 0 || ev.pointerType === 'touch' || folderDrag.kind) return;
  const x0 = ev.clientX;
  const y0 = ev.clientY;
  let badge: HTMLElement | null = null;
  let started = false;

  const stopDragging = () => {
    badge?.remove();
    badge = null;
    document.body.classList.remove('folder-dragging');
    folderDrag.kind = null;
    folderDrag.hover = null;
    folderDrag.over = null;
    folderDrag.account = '';
  };
  const move = (e: PointerEvent) => {
    if (!started) {
      if (Math.hypot(e.clientX - x0, e.clientY - y0) < THRESHOLD_PX) return;
      started = true;
      badge = document.createElement('div');
      badge.className = 'folder-drag-badge';
      badge.textContent = label();
      document.body.appendChild(badge);
      document.body.classList.add('folder-dragging');
      window.getSelection()?.removeAllRanges();
      folderDrag.kind = kind;
    }
    if (!badge) return;
    folderDrag.x = e.clientX;
    folderDrag.y = e.clientY;
    badge.style.transform = `translate(${e.clientX + 14}px, ${e.clientY + 14}px)`;
    const at = folderAt(e.clientX, e.clientY);
    const target = at && (!sourceAccount || at[0] === sourceAccount) ? dropTargets.get(at[0]) : undefined;
    folderDrag.hover = at?.[1] ?? null;
    folderDrag.account = at?.[0] ?? '';
    folderDrag.over = at && target?.accepts(kind, source, at[1]) ? at[1] : null;
  };
  const key = (e: KeyboardEvent) => {
    if (e.key !== 'Escape' || !badge) return;
    swallow(e);
    stopDragging();
  };
  const up = () => {
    const over = badge ? folderDrag.over : null;
    const account = folderDrag.account;
    finish();
    if (!started) return;
    // The click that follows the release would otherwise select whatever is under the pointer.
    window.addEventListener('click', swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener('click', swallow, true), 0);
    if (over !== null) dropTargets.get(account)?.drop(kind, source, over);
  };
  const finish = () => {
    window.removeEventListener('pointermove', move, true);
    window.removeEventListener('pointerup', up, true);
    window.removeEventListener('pointercancel', finish, true);
    window.removeEventListener('keydown', key, true);
    window.removeEventListener('dragstart', swallow, true);
    window.removeEventListener('blur', finish);
    stopDragging();
  };
  window.addEventListener('pointermove', move, true);
  window.addEventListener('pointerup', up, true);
  window.addEventListener('pointercancel', finish, true);
  window.addEventListener('keydown', key, true);
  // A native drag of an image or selected text would end the pointer stream.
  window.addEventListener('dragstart', swallow, true);
  window.addEventListener('blur', finish);
}
