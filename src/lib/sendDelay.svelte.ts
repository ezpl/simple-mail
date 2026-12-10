// How long a sent message waits in the Outbox before it goes, kept in the settings table.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export const SEND_DELAY_CHOICES = [0, 5, 10, 20, 30];

/** `seconds` is null until the first send has asked. */
export const sendDelay = $state({ seconds: null as number | null });

export async function loadSendDelay(): Promise<void> {
  const raw = await loadSetting('sendDelaySeconds');
  sendDelay.seconds = raw !== null && SEND_DELAY_CHOICES.includes(Number(raw)) ? Number(raw) : null;
}

export function setSendDelay(seconds: number): void {
  sendDelay.seconds = seconds;
  fireSetSetting('sendDelaySeconds', String(seconds));
}

/** Menus, pickers and dialogs that close on Esc themselves. */
const ESC_OWNERS = ['[role="menu"]', '[role="listbox"]', '[role="dialog"]', '[role="alertdialog"]', '.context-menu', '.attach-context-menu',
  '.filter-menu', '.more-menu', '.move-menu', '.row-menu', '.rich-menu', '.quick-reply-menu', '.remote-images-menu', '.link-popover',
  '.dp-popup', '.tp-popup', '.sel-popup', '.color-picker-popup', '.suggestions-dropdown', '.ev-att-dropdown', '.emoji-picker',
  '.event-detail-overlay', '.discard-overlay', '.modal-overlay', '.send-delay-overlay'].join(',');

/** Whether Esc is free to cancel a pending send: nothing open claims it. */
export function escCancelsSend(e: KeyboardEvent): boolean {
  return e.key === 'Escape' && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && !e.isComposing && !document.querySelector(ESC_OWNERS);
}
