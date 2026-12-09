// Senders and domains whose remote images always load, kept in the settings table so settings sync carries them.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export const SENDERS_KEY = 'remoteImageSenders';
export const DOMAINS_KEY = 'remoteImageDomains';

export const remoteImages = $state({ senders: [] as string[], domains: [] as string[] });

function parseList(value: string | null): string[] {
  try {
    const list = JSON.parse(value ?? '[]');
    return Array.isArray(list) ? list.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

/** Takes a stored value for either key; other keys are ignored. */
export function applyRemoteImagesSetting(key: string, value: string | null): void {
  if (key === SENDERS_KEY) remoteImages.senders = parseList(value);
  else if (key === DOMAINS_KEY) remoteImages.domains = parseList(value);
}

export async function loadRemoteImages(): Promise<void> {
  const [senders, domains] = await Promise.all([loadSetting(SENDERS_KEY), loadSetting(DOMAINS_KEY)]);
  applyRemoteImagesSetting(SENDERS_KEY, senders);
  applyRemoteImagesSetting(DOMAINS_KEY, domains);
}

export function domainOf(address: string): string {
  return address.slice(address.lastIndexOf('@') + 1).toLowerCase();
}

export function remoteImagesAlwaysAllowed(address: string): boolean {
  const a = address.toLowerCase();
  return remoteImages.senders.includes(a) || remoteImages.domains.includes(domainOf(a));
}

function save(key: string, list: string[]): void {
  applyRemoteImagesSetting(key, JSON.stringify(list));
  fireSetSetting(key, JSON.stringify(list));
}

export function allowSender(address: string): void {
  const a = address.toLowerCase();
  if (!remoteImages.senders.includes(a)) save(SENDERS_KEY, [...remoteImages.senders, a].sort());
}

export function allowDomain(address: string): void {
  const d = domainOf(address);
  if (!remoteImages.domains.includes(d)) save(DOMAINS_KEY, [...remoteImages.domains, d].sort());
}

export function forgetSender(address: string): void {
  save(SENDERS_KEY, remoteImages.senders.filter((x) => x !== address));
}

export function forgetDomain(domain: string): void {
  save(DOMAINS_KEY, remoteImages.domains.filter((x) => x !== domain));
}
