/**
 * darkMail.ts — dark theme for a mail document, by rewriting its colours.
 *
 * Only text, background, border and gradient colours change. No filter is used, so pictures keep
 * their own colours: img, CSS background pictures, inline SVG, video, canvas, and emoji (a colour
 * glyph ignores the text colour). Text over a background picture keeps the colours it was designed
 * with. A larger image or SVG gets the light background it was authored against, so that a dark logo
 * with a transparent background stays legible.
 */

type Rgba = [number, number, number, number];

function parse(value: string): Rgba | null {
  const m = value.match(/^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)(?:[\s,/]+([\d.]+))?\s*\)$/);
  return m ? [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]] : null;
}

/** A colour as the dark theme shows it: lightness turned round (white to near black), hue kept. */
function dark(value: string): string | null {
  const c = parse(value);
  if (!c || c[3] === 0) return null;
  // The arithmetic of CSS invert(0.9) followed by hue-rotate(170deg).
  const [r, g, b] = c.slice(0, 3).map((v) => 0.9 - 0.8 * (v / 255));
  const cos = Math.cos((170 * Math.PI) / 180);
  const sin = Math.sin((170 * Math.PI) / 180);
  const out = [
    (0.213 + cos * 0.787 - sin * 0.213) * r + (0.715 - cos * 0.715 - sin * 0.715) * g + (0.072 - cos * 0.072 + sin * 0.928) * b,
    (0.213 - cos * 0.213 + sin * 0.143) * r + (0.715 + cos * 0.285 + sin * 0.14) * g + (0.072 - cos * 0.072 - sin * 0.283) * b,
    (0.213 - cos * 0.213 - sin * 0.787) * r + (0.715 - cos * 0.715 + sin * 0.715) * g + (0.072 + cos * 0.928 + sin * 0.072) * b,
  ].map((v) => Math.round(Math.min(1, Math.max(0, v)) * 255));
  return `rgba(${out[0]}, ${out[1]}, ${out[2]}, ${c[3]})`;
}

const isLight = (value: string) => {
  const c = parse(value);
  return !!c && 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] > 160;
};

const BORDERS = ['border-top-color', 'border-right-color', 'border-bottom-color', 'border-left-color'] as const;

const logoSized = (el: Element) => {
  const box = el.getBoundingClientRect();
  return box.width >= 48 && box.height >= 16 && (box.width >= 64 || box.height >= 48);
};

/** Light backing for an image or SVG large enough to be a logo; smaller ones are emoji and spacers.
 *  `sized` is measured before any write of the pass, so a pass forces one layout, not one per image. */
function back(el: Element & ElementCSSInlineStyle, authored: string, sized: boolean) {
  const apply = () => el.style.setProperty('background-color', authored, 'important');
  if (sized) apply();
  else if (el.tagName === 'IMG' && !(el as unknown as HTMLImageElement).complete) {
    el.addEventListener('load', () => { if (logoSized(el)) apply(); }, { once: true });
  }
}

/** Rewrite the colours of every element not yet seen; safe to run again as the document grows. */
export function darkenDocument(doc: Document): void {
  const view = doc.defaultView;
  if (!view || !doc.documentElement) return;
  const writes: (() => void)[] = [];
  // Elements of this pass, which are read before anything is written. Parents come first.
  const seen = new Map<Element, { background: string; keep: boolean }>();
  const all = [doc.documentElement, ...Array.from(doc.documentElement.querySelectorAll('*'))];
  for (const el of all as (Element & ElementCSSInlineStyle & { dataset: DOMStringMap })[]) {
    if (!el.dataset || el.dataset.smBg !== undefined || el.closest('head') || el.parentElement?.closest('svg')) continue;
    const parent = el.parentElement as HTMLElement | null;
    const above = parent
      ? seen.get(parent) ?? { background: parent.dataset.smBg ?? 'rgb(255, 255, 255)', keep: parent.dataset.smKeep === '1' }
      : { background: 'rgb(255, 255, 255)', keep: false };
    const style = view.getComputedStyle(el);
    const own = parse(style.backgroundColor);
    const background = own && own[3] > 0 ? style.backgroundColor : above.background;
    const keep = above.keep || /url\(/i.test(style.backgroundImage);
    seen.set(el, { background, keep });

    const set: [string, string][] = [];
    const picture = /^(img|video|canvas|svg|picture)$/i.test(el.tagName);
    // A background picture inside darkened surroundings keeps the text colour it was designed with.
    if (keep && !above.keep) set.push(['color', style.color]);
    if (!keep && !picture) {
      // A colour the parent has already had rewritten is inherited as it is.
      const inherited = !!parent && parent.dataset.smBg !== undefined && style.color === view.getComputedStyle(parent).color;
      const colour = inherited ? null : dark(style.color);
      if (colour) set.push(['color', colour]);
      const fill = dark(style.backgroundColor);
      if (fill) set.push(['background-color', fill]);
      for (const side of BORDERS) {
        const edge = style.getPropertyValue(side.replace('color', 'width')) !== '0px' && dark(style.getPropertyValue(side));
        if (edge) set.push([side, edge]);
      }
      if (style.backgroundImage.includes('gradient(')) {
        set.push(['background-image', style.backgroundImage.replace(/rgba?\([^)]*\)/g, (c) => dark(c) ?? c)]);
      }
    }
    // Inside a kept area the backdrop is as authored already.
    const backed = !keep && /^(img|svg)$/i.test(el.tagName) && !(own && own[3] > 0) && isLight(above.background);
    const sized = backed && logoSized(el);
    writes.push(() => {
      el.dataset.smBg = background;
      if (keep) el.dataset.smKeep = '1';
      for (const [property, value] of set) el.style.setProperty(property, value, 'important');
      if (backed) back(el, above.background, sized);
    });
  }
  writes.forEach((write) => write());
}
