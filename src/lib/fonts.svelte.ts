// The typeface choice, kept in the settings table. The fonts are bundled; nothing is fetched at run time,
// and characters they lack (CJK among them) fall back to the system fonts at the end of each stack.

import geist from '@fontsource-variable/geist/index.css?inline';
import geistMono from '@fontsource-variable/geist-mono/index.css?inline';
import syne from '@fontsource-variable/syne/index.css?inline';
import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export type FontChoice = 'system' | 'geist' | 'syne';

const SYSTEM = '"Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif';
const GEIST = `"Geist Variable", ${SYSTEM}`;
const MONO = 'Consolas, Menlo, monospace';

/** Text, headings and sender names, and code, per choice. */
const STACKS: Record<FontChoice, { text: string; heading: string; mono: string }> = {
  system: { text: SYSTEM, heading: SYSTEM, mono: MONO },
  geist: { text: GEIST, heading: GEIST, mono: `"Geist Mono Variable", ${MONO}` },
  syne: { text: GEIST, heading: `"Syne Variable", ${GEIST}`, mono: `"Geist Mono Variable", ${MONO}` },
};

export const fonts = $state({ choice: 'system' as FontChoice });

/** The stacks in use now. */
export const fontStacks = () => STACKS[fonts.choice];

/** The @font-face rules of the bundled fonts, for documents of their own such as a message body. */
export const fontFaces = () => (fonts.choice === 'system' ? '' : geist + geistMono + (fonts.choice === 'syne' ? syne : ''));

function apply() {
  const root = document.documentElement.style;
  const s = fontStacks();
  root.setProperty('--font-text', s.text);
  root.setProperty('--font-heading', s.heading);
  root.setProperty('--font-mono', s.mono);
  let style = document.getElementById('app-fonts');
  if (!style) {
    style = document.createElement('style');
    style.id = 'app-fonts';
    document.head.appendChild(style);
  }
  style.textContent = fontFaces();
}

export async function loadFonts(): Promise<void> {
  const v = await loadSetting('fontChoice').catch(() => null);
  if (v === 'geist' || v === 'syne') fonts.choice = v;
  apply();
}

export function setFont(choice: FontChoice): void {
  fonts.choice = choice;
  apply();
  fireSetSetting('fontChoice', choice);
}
