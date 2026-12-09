// A contact's colour, from the address alone so it is the same on every PC and never changes.
// Muted OKLCH shades: the hue comes from the sender's organisation domain, so colleagues share a tone,
// and each address gets its own lightness, chroma and small hue step within it. At a large public
// mail provider the domain says nothing about the sender, so the hue comes from the whole address.
// Every shade is dark enough for white initials at a contrast of at least 4.5:1.

/** 32-bit FNV-1a over UTF-16 code units. */
export function fnv1a32(text: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash;
}

// Suffixes under which an organisation registers its name one level down (example.co.uk, oslo.kommune.no).
const TWO_LEVEL_SUFFIXES = new Set([
  'co.uk', 'org.uk', 'ac.uk', 'gov.uk', 'me.uk', 'com.au', 'net.au', 'org.au', 'edu.au', 'gov.au', 'co.nz', 'org.nz',
  'co.jp', 'ne.jp', 'or.jp', 'ac.jp', 'co.kr', 'or.kr', 'com.cn', 'net.cn', 'org.cn', 'com.tw', 'org.tw', 'com.hk',
  'com.br', 'com.mx', 'com.ar', 'co.za', 'co.in', 'co.at', 'gv.at', 'com.tr', 'com.sg', 'com.my', 'co.il',
  'kommune.no', 'fylkeskommune.no', 'priv.no', 'vgs.no', 'folkebibl.no', 'stat.no', 'mil.no', 'idrett.no',
]);

// Public mail providers: the address's whole text picks the hue.
export const MAIL_PROVIDERS = new Set([
  'gmail.com', 'googlemail.com', 'outlook.com', 'hotmail.com', 'live.com', 'msn.com', 'icloud.com', 'me.com', 'mac.com',
  'yahoo.com', 'ymail.com', 'rocketmail.com', 'proton.me', 'protonmail.com', 'pm.me', 'aol.com', 'mail.com', 'zoho.com',
  'fastmail.com', 'fastmail.fm', 'tutanota.com', 'tuta.io', 'hey.com', 'online.no', 'runbox.com', 'runbox.no', 'start.no',
  'frisurf.no', 'c2i.net', 'broadpark.no', 'getmail.no', 'altibox.no', 'lyse.net', 'chello.no', 'tele2.no',
  'nextgentel.com', 'bluecom.no', 'epost.no', 'sol.no',
]);
// Providers present under many country domains (yahoo.no, hotmail.co.uk, gmx.de, yandex.ru).
const PROVIDER_NAMES = ['gmx', 'yandex', 'yahoo', 'hotmail', 'live', 'outlook', 'web'];

/** The organisation's domain: subdomains stripped, two-level suffixes kept whole. */
export function registrableDomain(host: string): string {
  const parts = host.toLowerCase().replace(/\.$/, '').split('.');
  if (parts.length <= 2) return parts.join('.');
  return parts.slice(TWO_LEVEL_SUFFIXES.has(parts.slice(-2).join('.')) ? -3 : -2).join('.');
}

export function isMailProvider(domain: string): boolean {
  return MAIL_PROVIDERS.has(domain) || PROVIDER_NAMES.includes(domain.split('.')[0]);
}

// Each address's step within its domain's tone; hue steps of 6° keep shades in one domain apart.
const HUE_STEPS = [-12, -6, 0, 6, 12];
const LIGHTNESS = [0.42, 0.48, 0.54, 0.38];
const CHROMA = [0.07, 0.09, 0.11];
// A little above 4.5:1, so rounding to #rrggbb never takes it below.
const MIN_CONTRAST = 4.6;

/** OKLCH to linear sRGB (Björn Ottosson's matrices). */
function oklchToLinear(l: number, c: number, hDeg: number): [number, number, number] {
  const h = (hDeg * Math.PI) / 180;
  const a = c * Math.cos(h), b = c * Math.sin(h);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
}

const inGamut = (rgb: number[]) => rgb.every((v) => v >= 0 && v <= 1);
const luminance = ([r, g, b]: number[]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;
/** Contrast of white text on a colour given in linear sRGB. */
export const whiteContrast = (rgb: number[]) => 1.05 / (luminance(rgb) + 0.05);
const toHex = (rgb: number[]) => '#' + rgb.map((v) => {
  const s = v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055;
  return Math.round(Math.min(1, Math.max(0, s)) * 255).toString(16).padStart(2, '0');
}).join('');

/** The colour's lightness, chroma and hue: domain tone plus the address's step, or the whole address at a provider. */
export function contactShade(address: string): { l: number; c: number; h: number } {
  const normal = address.trim().toLowerCase();
  const at = normal.lastIndexOf('@');
  const local = at >= 0 ? normal.slice(0, at) : normal;
  const domain = at >= 0 ? registrableDomain(normal.slice(at + 1)) : '';
  // Separate hashes for hue, lightness and chroma, so the three vary independently.
  const pick = <T>(list: readonly T[], key: string, text: string) => list[fnv1a32(`${key}:${text}`) % list.length];
  if (!domain || isMailProvider(domain)) {
    return { l: pick(LIGHTNESS, 'l', normal), c: pick(CHROMA, 'c', normal), h: fnv1a32(normal) % 360 };
  }
  return {
    l: pick(LIGHTNESS, 'l', local),
    c: pick(CHROMA, 'c', local),
    h: (fnv1a32(domain) % 360 + pick(HUE_STEPS, 'h', local) + 360) % 360,
  };
}

/** The contact's colour as #rrggbb, inside sRGB and dark enough for white initials. */
export function contactColour(address: string): string {
  let { l, c, h } = contactShade(address);
  let rgb = oklchToLinear(l, c, h);
  while (!inGamut(rgb) && c > 0) { c = Math.max(0, c - 0.005); rgb = oklchToLinear(l, c, h); }
  while (whiteContrast(rgb) < MIN_CONTRAST && l > 0.2) { l -= 0.01; rgb = oklchToLinear(l, c, h); }
  return toHex(rgb.map((v) => Math.min(1, Math.max(0, v))));
}
