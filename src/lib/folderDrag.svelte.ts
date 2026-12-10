// Dragging messages or a folder onto a folder, with pointer events: while Tauri takes file drops from
// Explorer, WebView2 delivers no HTML5 dragover or drop inside the page.

export type FolderDragKind = 'messages' | 'folder';

export interface FolderDropTarget {
  accepts(kind: FolderDragKind, source: string, target: string): boolean;
  drop(kind: FolderDragKind, source: string, target: string): void;
}

/** The drag in progress: `hover` is the folder under the pointer, `over` the one that takes the drop
 *  ("" is the empty space below the folders). */
export const folderDrag = $state({
  kind: null as FolderDragKind | null,
  x: 0,
  y: 0,
  hover: null as string | null,
  over: null as string | null,
});

let dropTarget: FolderDropTarget | null = null;

export function setFolderDropTarget(target: FolderDropTarget) {
  dropTarget = target;
}

/** Only the target still registered is cleared, so a pane handing over to another leaves the newcomer. */
export function clearFolderDropTarget(target: FolderDropTarget) {
  if (dropTarget === target) dropTarget = null;
}

const THRESHOLD_PX = 5;

function folderAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y);
  const row = el?.closest<HTMLElement>('[data-folder-id]');
  if (row) return row.dataset.folderId ?? null;
  return el?.closest('[data-folder-drop-root]') ? '' : null;
}

function swallow(ev: Event) {
  ev.preventDefault();
  ev.stopPropagation();
}

/** Start watching a press; it becomes a drag once the pointer moves a few pixels. `label` gives the
 *  badge text and is asked once, when the drag starts. Esc cancels. */
export function beginFolderDrag(ev: PointerEvent, kind: FolderDragKind, source: string, label: () => string) {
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
    const hover = folderAt(e.clientX, e.clientY);
    folderDrag.hover = hover;
    folderDrag.over = hover !== null && dropTarget?.accepts(kind, source, hover) ? hover : null;
  };
  const key = (e: KeyboardEvent) => {
    if (e.key !== 'Escape' || !badge) return;
    swallow(e);
    stopDragging();
  };
  const up = () => {
    const over = badge ? folderDrag.over : null;
    finish();
    if (!started) return;
    // The click that follows the release would otherwise select whatever is under the pointer.
    window.addEventListener('click', swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener('click', swallow, true), 0);
    if (over !== null) dropTarget?.drop(kind, source, over);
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
