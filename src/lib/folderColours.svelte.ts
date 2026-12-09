// Folder colours, kept locally in the settings table under account + server folder name.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

/** Mid-tone shades whose outline reads on light and dark backgrounds; the key names the colour. */
export const FOLDER_COLOURS = {
  red: '#d9413e',
  orange: '#d9731c',
  gold: '#b8902a',
  green: '#3a9a3a',
  teal: '#119c98',
  blue: '#2f7fd8',
  purple: '#8b62d6',
  pink: '#d0458f',
} as const;
export type FolderColour = keyof typeof FOLDER_COLOURS;

const SETTING = 'folderColours';
export const folderColours = $state<{ byKey: Record<string, FolderColour> }>({ byKey: {} });

const key = (accountId: string, folderId: string) => `${accountId}\u0000${folderId}`;

export async function loadFolderColours(): Promise<void> {
  try {
    const raw = await loadSetting(SETTING);
    if (raw) folderColours.byKey = JSON.parse(raw);
  } catch { /* an unreadable value leaves folders uncoloured */ }
}

export function folderColour(accountId: string, folderId: string): string | undefined {
  const name = folderColours.byKey[key(accountId, folderId)];
  return name ? FOLDER_COLOURS[name] : undefined;
}

export function setFolderColour(accountId: string, folderId: string, colour: FolderColour | null): void {
  const next = { ...folderColours.byKey };
  if (colour) next[key(accountId, folderId)] = colour; else delete next[key(accountId, folderId)];
  folderColours.byKey = next;
  fireSetSetting(SETTING, JSON.stringify(next));
}

/** After a rename or move, the colours of `ids` (the folder at `oldId` and its subfolders) follow them to `newId`. */
export function moveFolderColours(accountId: string, ids: string[], oldId: string, newId: string): void {
  const next = { ...folderColours.byKey };
  let changed = false;
  for (const id of ids) {
    const colour = next[key(accountId, id)];
    if (!colour) continue;
    delete next[key(accountId, id)];
    next[key(accountId, newId + id.slice(oldId.length))] = colour;
    changed = true;
  }
  if (!changed) return;
  folderColours.byKey = next;
  fireSetSetting(SETTING, JSON.stringify(next));
}
