// File types that are saved, never opened or previewed; a synced setting whose default is the built-in list.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';
import { DEFAULT_BLOCKED_EXTENSIONS } from '$lib/utils/attachments';

const KEY = 'blockedFileTypes';

/** The extensions in force, lowercased and without the dot. */
export const blockedTypes = $state({ list: [...DEFAULT_BLOCKED_EXTENSIONS] });

function normalise(list: string[]): string[] {
  return [...new Set(list.map((e) => e.trim().replace(/^\.+/, '').toLowerCase()).filter(Boolean))];
}

export async function loadBlockedTypes(): Promise<void> {
  let stored: string[] = [];
  try { stored = normalise(JSON.parse((await loadSetting(KEY)) ?? '[]')); } catch { stored = []; }
  blockedTypes.list = stored.length > 0 ? stored : [...DEFAULT_BLOCKED_EXTENSIONS];
}

/** Store a new list; an empty one means the default again. */
export function setBlockedTypes(list: string[]): void {
  const clean = normalise(list);
  blockedTypes.list = clean.length > 0 ? clean : [...DEFAULT_BLOCKED_EXTENSIONS];
  fireSetSetting(KEY, JSON.stringify(clean));
}

export function restoreBlockedTypes(): void {
  setBlockedTypes([]);
}
