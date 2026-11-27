import type { Folder } from './types';
import { t } from '$lib/i18n/index.svelte';

const SYSTEM_FOLDER_KEYS: Record<string, string> = {
  inbox: 'folders.inbox',
  sent: 'folders.sent',
  drafts: 'folders.drafts',
  deleted: 'folders.deleted',
  junk: 'folders.junk',
  archive: 'folders.archive',
};

export function folderDisplayName(folder: Folder): string {
  const key = SYSTEM_FOLDER_KEYS[folder.id];
  return key ? t(key) : folder.name;
}
