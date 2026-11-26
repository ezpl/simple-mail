// App-wide conversation view preferences, kept in the settings table.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export type ThreadPreview = 'latest' | 'latestReceived' | 'firstUnread';
export type ConversationOrder = 'newestFirst' | 'newestLast';

export const mailView = $state({
  threaded: true,
  preview: 'latest' as ThreadPreview,
  order: 'newestFirst' as ConversationOrder,
});

/** Folders always listed one message per row. */
export const FLAT_FOLDERS = new Set(['deleted', 'archive', 'drafts']);

export async function loadMailView(): Promise<void> {
  const [threaded, preview, order] = await Promise.all([
    loadSetting('threadView'), loadSetting('threadPreview'), loadSetting('conversationOrder'),
  ]);
  if (threaded !== null) mailView.threaded = threaded === 'true';
  if (preview === 'latest' || preview === 'latestReceived' || preview === 'firstUnread') mailView.preview = preview;
  if (order === 'newestFirst' || order === 'newestLast') mailView.order = order;
}

export function setThreaded(on: boolean): void {
  mailView.threaded = on;
  fireSetSetting('threadView', String(on));
}

export function setThreadPreview(preview: ThreadPreview): void {
  mailView.preview = preview;
  fireSetSetting('threadPreview', preview);
}

export function setConversationOrder(order: ConversationOrder): void {
  mailView.order = order;
  fireSetSetting('conversationOrder', order);
}
