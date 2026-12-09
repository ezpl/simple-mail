import type { Folder } from './types';
import { t } from '$lib/i18n/index.svelte';

/** Inbox is translated; every other folder, standard ones included, shows the server's own name. */
export function folderDisplayName(folder: Folder): string {
  return folder.id === 'inbox' ? t('folders.inbox') : folder.name;
}
