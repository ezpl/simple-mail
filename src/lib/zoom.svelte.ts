// Two zoom levels, both remembered and applied in every window:
// Ctrl with + / - / wheel sizes the message text (a synced setting), Ctrl+Shift the whole window
// (per PC, since it depends on the screen). Ctrl+0 and Ctrl+Shift+0 go back to 100 %.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

const MIN = 0.5, MAX = 3, STEP = 0.1;
const TEXT_KEY = 'messageTextZoom';
const WINDOW_KEY = 'windowZoom';
const EVENT = 'zoom-changed';

export const zoom = $state({
  /** Message text scale, 1 = 100 %. */
  text: 1,
  /** Whole-window scale. */
  window: 1,
  /** The level just changed to, shown briefly; null when nothing is shown. */
  flash: null as string | null,
});

const inTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const clamp = (v: number) => Math.min(MAX, Math.max(MIN, Math.round(v * 10) / 10));
const parse = (s: string | null) => { const n = Number(s); return s !== null && Number.isFinite(n) && n > 0 ? clamp(n) : 1; };

let flashTimer: ReturnType<typeof setTimeout> | null = null;
function flash(level: number) {
  zoom.flash = `${Math.round(level * 100)} %`;
  if (flashTimer) clearTimeout(flashTimer);
  flashTimer = setTimeout(() => { zoom.flash = null; }, 1200);
}

async function applyWindowZoom(level: number) {
  if (!inTauri()) return;
  try {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview');
    await getCurrentWebview().setZoom(level);
  } catch (e) {
    console.warn('Window zoom not applied:', e);
  }
}

async function announce() {
  if (!inTauri()) return;
  try {
    const { emit } = await import('@tauri-apps/api/event');
    await emit(EVENT, { text: zoom.text, window: zoom.window });
  } catch { /* other windows pick the level up when they open */ }
}

function change(kind: 'text' | 'window', level: number) {
  const next = clamp(level);
  if (next === zoom[kind]) { flash(next); return; }
  zoom[kind] = next;
  flash(next);
  if (kind === 'text') fireSetSetting(TEXT_KEY, String(next));
  else { fireSetSetting(WINDOW_KEY, String(next)); void applyWindowZoom(next); }
  void announce();
}

// The character a key gives without Shift: Shift changes "+" into "?" on a Norwegian keyboard and
// "0" into "=", so the key is read through the layout where the webview offers it.
let layout: Map<string, string> | null = null;
async function loadLayout() {
  try {
    const kb = (navigator as unknown as { keyboard?: { getLayoutMap(): Promise<Map<string, string>> } }).keyboard;
    if (kb) layout = await kb.getLayoutMap();
  } catch { /* fall back to the key as typed */ }
}

// The keypad has its own codes; on the main row "+" is "=" unshifted on some layouts.
function direction(e: KeyboardEvent): 1 | -1 | 0 | null {
  if (e.code === 'NumpadAdd') return 1;
  if (e.code === 'NumpadSubtract') return -1;
  if (e.code === 'Numpad0' || e.code === 'Digit0') return 0;
  const base = layout?.get(e.code) ?? (e.shiftKey ? null : e.key);
  if (base === '+' || base === '=') return 1;
  if (base === '-') return -1;
  if (base !== null && base !== undefined) return null;
  if (e.code === 'Equal') return 1;
  if (e.code === 'Minus') return -1;
  return null;
}

/** Handles a zoom key; true when it was one. */
export function handleZoomKey(e: KeyboardEvent): boolean {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
  const d = direction(e);
  if (d === null) return false;
  e.preventDefault();
  e.stopPropagation();
  const kind = e.shiftKey ? 'window' : 'text';
  change(kind, d === 0 ? 1 : zoom[kind] + d * STEP);
  return true;
}

/** Handles Ctrl+wheel and Ctrl+Shift+wheel; true when it was one. */
export function handleZoomWheel(e: WheelEvent): boolean {
  if (!(e.ctrlKey || e.metaKey) || e.deltaY === 0) return false;
  e.preventDefault();
  e.stopPropagation();
  const kind = e.shiftKey ? 'window' : 'text';
  change(kind, zoom[kind] + (e.deltaY < 0 ? STEP : -STEP));
  return true;
}

/** Loads both levels, applies the window level and listens for keys, wheel and other windows. */
export function installZoom(): () => void {
  let unlisten: (() => void) | null = null;
  let gone = false;
  void loadLayout();
  void (async () => {
    const [text, win] = await Promise.all([loadSetting(TEXT_KEY), loadSetting(WINDOW_KEY)]).catch(() => [null, null]);
    zoom.text = parse(text);
    zoom.window = parse(win);
    if (zoom.window !== 1) void applyWindowZoom(zoom.window);
    if (!inTauri()) return;
    const { listen } = await import('@tauri-apps/api/event');
    const u = await listen<{ text: number; window: number }>(EVENT, (ev) => {
      zoom.text = clamp(ev.payload.text);
      if (clamp(ev.payload.window) !== zoom.window) {
        zoom.window = clamp(ev.payload.window);
        void applyWindowZoom(zoom.window);
      }
    });
    if (gone) u(); else unlisten = u;
  })();
  const onKey = (e: KeyboardEvent) => { handleZoomKey(e); };
  const onWheel = (e: WheelEvent) => { handleZoomWheel(e); };
  window.addEventListener('keydown', onKey, true);
  window.addEventListener('wheel', onWheel, { capture: true, passive: false });
  return () => {
    gone = true;
    unlisten?.();
    window.removeEventListener('keydown', onKey, true);
    window.removeEventListener('wheel', onWheel, true);
  };
}
