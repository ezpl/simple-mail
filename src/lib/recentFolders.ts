// The folders mail was last moved to, newest first, listed at the top of the Move to menu.

export const RECENT_FOLDER_LIMIT = 5;

export function rememberFolder(recent: string[], folderId: string): string[] {
  return [folderId, ...recent.filter((id) => id !== folderId)].slice(0, RECENT_FOLDER_LIMIT);
}

export function parseRecentFolders(stored: string | null): string[] {
  try {
    const list = JSON.parse(stored ?? '[]');
    return Array.isArray(list) ? list.filter((id): id is string => typeof id === 'string').slice(0, RECENT_FOLDER_LIMIT) : [];
  } catch {
    return [];
  }
}
