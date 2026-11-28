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
