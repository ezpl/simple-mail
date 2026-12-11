import { invoke } from '@tauri-apps/api/core';

export interface SyncProfile {
  id: string;
  name: string;
  /** '' when the profile travels by file only. */
  carrierAccountId: string;
  /** The folder carrying the profile's file; '' when none. */
  folder: string;
  accountIds: string[];
  lastSync: string | null;
  lastError: string | null;
  /** When the profile's settings last changed, on any PC, and that PC's computer name ('' when not known). */
  lastChange: string | null;
  lastChangePc: string | null;
}

function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function listSyncProfiles(): Promise<SyncProfile[]> {
  if (!inTauri()) return [];
  return invoke<SyncProfile[]>('settings_sync_profiles');
}

export function createSyncProfile(name: string, passphrase: string, accountIds: string[], carrierAccountId: string): Promise<string> {
  return invoke<string>('settings_sync_create_profile', { name, passphrase, accountIds, carrierAccountId });
}

/** The passphrase this PC keeps for a profile; '' when not kept. */
export function syncPassphrase(profileId: string): Promise<string> {
  return invoke<string>('settings_sync_passphrase', { profileId });
}

export function addAccountToSyncProfile(profileId: string, accountId: string): Promise<void> {
  return invoke('settings_sync_add_account', { profileId, accountId });
}

export function setSyncCarrier(profileId: string, accountId: string): Promise<void> {
  return invoke('settings_sync_set_carrier', { profileId, accountId });
}

export function setSyncFolder(profileId: string, folder: string): Promise<void> {
  return invoke('settings_sync_set_folder', { profileId, folder });
}

export function forgetSyncProfile(profileId: string): Promise<void> {
  return invoke('settings_sync_forget', { profileId });
}

export function exportSyncProfile(profileId: string, path: string): Promise<void> {
  return invoke('settings_sync_export', { profileId, path });
}

/** Resolves to the profile's name. */
export function importSyncFile(path: string, passphrase: string): Promise<string> {
  return invoke<string>('settings_sync_import', { path, passphrase });
}

/** Resolves to the names of the profiles the passphrase opened. */
export function discoverSyncProfiles(accountId: string, passphrase: string): Promise<string[]> {
  return invoke<string[]>('settings_sync_discover', { accountId, passphrase });
}

export interface StoredSyncProfile {
  profileId: string;
  /** True when this PC already follows the profile. */
  followed: boolean;
  /** The machine that last wrote it; null when unknown. */
  pc: string | null;
  /** When it was last written, RFC 3339 in UTC; null when unknown. */
  updated: string | null;
}

/** The profiles stored in an account's settings folder, read without a passphrase. */
export function storedSyncProfiles(accountId: string): Promise<StoredSyncProfile[]> {
  return invoke<StoredSyncProfile[]>('settings_sync_stored', { accountId });
}

/** Resolves to true when another PC's changes were applied here. */
export async function runSettingsSync(): Promise<boolean> {
  if (!inTauri()) return false;
  try {
    return await invoke<boolean>('settings_sync_run');
  } catch (err) {
    console.error('settings_sync_run rejected:', err);
    return false;
  }
}

/** Largest account picture shown is 56 CSS px; three device pixels per CSS pixel keeps it sharp on high-DPI screens. */
const AVATAR_MAX_PX = 168;

/** Scale a picked picture down to the largest size the app shows; smaller pictures pass through unchanged. */
export function shrinkAvatar(dataUrl: string): Promise<string> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      const scale = AVATAR_MAX_PX / Math.min(img.naturalWidth, img.naturalHeight);
      if (scale >= 1) return resolve(dataUrl);
      const canvas = document.createElement('canvas');
      canvas.width = Math.round(img.naturalWidth * scale);
      canvas.height = Math.round(img.naturalHeight * scale);
      const ctx = canvas.getContext('2d');
      if (!ctx) return resolve(dataUrl);
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
      // PNG keeps transparency; a photo stays JPEG.
      resolve(dataUrl.startsWith('data:image/jpeg') ? canvas.toDataURL('image/jpeg', 0.9) : canvas.toDataURL('image/png'));
    };
    img.onerror = () => resolve(dataUrl);
    img.src = dataUrl;
  });
}
