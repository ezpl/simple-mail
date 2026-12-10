// Automatic update from the latest GitHub release. The updater plugin refuses any package whose
// signature does not match the public key in tauri.conf.json.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';
import { t } from '$lib/i18n/index.svelte';

const CHECK_KEY = 'updates.check';
const AUTO_KEY = 'updates.installAutomatically';
const FIRST_CHECK_MS = 30_000;
const INTERVAL_MS = 24 * 60 * 60 * 1000;

export const updates = $state({ check: true, auto: false });

/** Versions already offered in this run. */
const offered = new Set<string>();

const inTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const firstLine = (e: unknown) => String(e).split('\n')[0];

type Update = NonNullable<Awaited<ReturnType<typeof import('@tauri-apps/plugin-updater').check>>>;

export async function loadUpdateSettings(): Promise<void> {
  const [check, auto] = await Promise.all([loadSetting(CHECK_KEY), loadSetting(AUTO_KEY)]);
  updates.check = check !== 'false';
  updates.auto = auto === 'true';
}

export function setCheckForUpdates(on: boolean): void {
  updates.check = on;
  fireSetSetting(CHECK_KEY, String(on));
}

export function setInstallAutomatically(on: boolean): void {
  updates.auto = on;
  fireSetSetting(AUTO_KEY, String(on));
}

async function findUpdate(): Promise<Update | null> {
  const { check } = await import('@tauri-apps/plugin-updater');
  return check();
}

async function installAndRestart(update: Update): Promise<void> {
  await update.downloadAndInstall();
  const { relaunch } = await import('@tauri-apps/plugin-process');
  await relaunch();
}

async function offer(update: Update): Promise<void> {
  offered.add(update.version);
  const { ask, message } = await import('@tauri-apps/plugin-dialog');
  const install = await ask(
    t('updates.offer', { latest: update.version, current: update.currentVersion, notes: update.body ?? '' }),
    { title: t('updates.offerTitle'), kind: 'info', okLabel: t('updates.install'), cancelLabel: t('updates.later') },
  );
  if (!install) return;
  try {
    await installAndRestart(update);
  } catch (e) {
    await message(t('updates.installFailed', { error: firstLine(e) }), { kind: 'error' });
  }
}

/** A version found by the start check is always asked about, never installed unasked. */
async function backgroundCheck(atStart: boolean): Promise<void> {
  try {
    const update = await findUpdate();
    if (!update) return;
    if (offered.has(update.version)) return;
    if (updates.auto && !atStart) { await installAndRestart(update); return; }
    await offer(update);
  } catch (e) {
    console.warn('Update check failed:', e);
  }
}

/** Checks 30 s after start and then once a day while checking is on. */
export function installUpdateChecks(): () => void {
  if (!inTauri()) return () => {};
  // A separate instance (SIMPLE_MAIL_DATA_DIR) never updates the program.
  const separate = import('@tauri-apps/api/core').then(({ invoke }) => invoke<boolean>('is_separate_instance')).catch(() => false);
  let atStart = true;
  let timer = setTimeout(async function tick() {
    const first = atStart;
    atStart = false;
    timer = setTimeout(tick, INTERVAL_MS);
    if (updates.check && !(await separate)) void backgroundCheck(first);
  }, FIRST_CHECK_MS);
  return () => clearTimeout(timer);
}

/** Checks at once and returns the outcome as one line; a newer version is also offered. */
export async function checkForUpdateNow(): Promise<string> {
  try {
    const update = await findUpdate();
    if (!update) {
      const { getVersion } = await import('@tauri-apps/api/app');
      return t('updates.upToDate', { version: await getVersion() });
    }
    void offer(update);
    return t('updates.available', { version: update.version });
  } catch (e) {
    return t('updates.failed', { error: firstLine(e) });
  }
}
