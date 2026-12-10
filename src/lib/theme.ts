/**
 * theme.ts — one colour palette, for the app's accent and for the account colours.
 *
 * The accent is stored as one of these colours. Every shade the UI reaches for — hover and pressed
 * steps, the legible-on-page variant, the muted surface, the selection wash, the foreground on an
 * accent fill — is derived by the accent block at the top of `app.css` from the colour's OKLCH
 * lightness, chroma and hue, so the light and dark themes cannot drift apart.
 */

/** Six rows of six, in the order the pickers show them. */
export const PALETTE: readonly string[] = [
  '#e74c3c', '#e91e63', '#9b59b6', '#673ab7', '#3f51b5', '#0078d4',
  '#2196f3', '#03a9f4', '#00bcd4', '#009688', '#4caf50', '#8bc34a',
  '#cddc39', '#ffeb3b', '#ffc107', '#ff9800', '#ff5722', '#795548',
  '#f06292', '#ba68c8', '#7986cb', '#64b5f6', '#4dd0e1', '#4db6ac',
  '#81c784', '#aed581', '#dce775', '#fff176', '#ffd54f', '#ffb74d',
  '#a1887f', '#90a4ae', '#78909c', '#607d8b', '#455a64', '#263238',
];

export const DEFAULT_ACCENT = '#0078d4';
export const ACCOUNT_COLOURS = PALETTE;
export const DEFAULT_ACCOUNT_COLOUR = DEFAULT_ACCENT;

/** A stored accent, or the default where it is not a colour (a value from before the palette). */
export function accentColour(stored: string | null | undefined): string {
  return stored && /^#[0-9a-f]{6}$/i.test(stored) ? stored.toLowerCase() : DEFAULT_ACCENT;
}

/** OKLCH lightness (0–1), chroma and hue (degrees) of a #rrggbb colour. */
export function oklch(hex: string): { l: number; c: number; h: number } {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const v = parseInt(hex.slice(i, i + 2), 16) / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return { l: L, c: Math.hypot(A, B), h: ((Math.atan2(B, A) * 180) / Math.PI + 360) % 360 };
}

/** Point the whole app's accent at a stored colour. The derivation lives in app.css. */
export function applyAccent(stored: string): void {
  const { l, c, h } = oklch(accentColour(stored));
  const style = document.documentElement.style;
  style.setProperty('--accent-h', h.toFixed(1));
  style.setProperty('--accent-base-l', l.toFixed(3));
  style.setProperty('--accent-c', c.toFixed(3));
}
