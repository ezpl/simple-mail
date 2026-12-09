// App-wide conversation view preferences, kept in the settings table.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export type ThreadPreview = 'latest' | 'latestReceived' | 'firstUnread';
export type ConversationOrder = 'newestFirst' | 'newestLast';
/** How a conversation the user has written in reads: as a chat, or one message at a time. */
export type ConversationView = 'chat' | 'classic';

export const mailView = $state({
  threaded: true,
  preview: 'latest' as ThreadPreview,
  order: 'newestFirst' as ConversationOrder,
  view: 'chat' as ConversationView,
});

/** Folders always listed one message per row. */
export const FLAT_FOLDERS = new Set(['deleted', 'archive', 'drafts', 'starred']);

export async function loadMailView(): Promise<void> {
  const [threaded, preview, order, view] = await Promise.all([
    loadSetting('threadView'), loadSetting('threadPreview'), loadSetting('conversationOrder'), loadSetting('conversationView'),
  ]);
  if (threaded !== null) mailView.threaded = threaded === 'true';
  if (preview === 'latest' || preview === 'latestReceived' || preview === 'firstUnread') mailView.preview = preview;
  if (order === 'newestFirst' || order === 'newestLast') mailView.order = order;
  if (view === 'chat' || view === 'classic') mailView.view = view;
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

export function setConversationView(view: ConversationView): void {
  mailView.view = view;
  fireSetSetting('conversationView', view);
}
