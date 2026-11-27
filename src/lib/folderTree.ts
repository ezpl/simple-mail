import type { Folder } from './types';

export interface FolderRow { folder: Folder; depth: number }

const OWN_PREFIX = 'imap:';

/** Display order: pinned, then standard folders, then server folders by name, each followed by its subfolders. */
export function flattenFolders(folders: Folder[], nameOf: (f: Folder) => string): FolderRow[] {
  const ids = new Set(folders.map((f) => f.id));
  const children = new Map<string, Folder[]>();
  for (const f of folders) {
    const parent = f.parentId && ids.has(f.parentId) ? f.parentId : '';
    children.set(parent, [...(children.get(parent) ?? []), f]);
  }
  const byName = (a: Folder, b: Folder) => nameOf(a).localeCompare(nameOf(b));
  const top = children.get('') ?? [];
  const ordered = [
    ...top.filter((f) => f.isFavorite),
    ...top.filter((f) => !f.isFavorite && !f.id.startsWith(OWN_PREFIX)),
    ...top.filter((f) => !f.isFavorite && f.id.startsWith(OWN_PREFIX)).sort(byName),
  ];
  const rows: FolderRow[] = [];
  const walk = (list: Folder[], depth: number) => {
    for (const f of list) {
      rows.push({ folder: f, depth });
      walk([...(children.get(f.id) ?? [])].sort(byName), depth + 1);
    }
  };
  walk(ordered, 0);
  return rows;
}
