// Output is rebuilt from allowlisted tags and attributes only, so the browser can
// never see a handler, script or frame whatever the input parses to. Pure string
// code so scripts/check-body-unwrap.mjs can run it in Node.

export interface SanitizeOptions {
  /** Keep http(s) image sources and CSS `url()`; off blocks tracking pixels. */
  allowRemote?: boolean;
  /** With allowRemote off: keep blocked remote sources in `data-remote-*`
   *  attributes, which load nothing, so restoreRemoteImages can put them back. */
  inertRemote?: boolean;
}

const INERT_PREFIX = 'data-remote-';

// Elements whose whole content is dropped, not just the tags. Not head (its end tag is optional)
// nor embed (void): either would swallow the rest of the mail.
const RE_DROP_BLOCK_G = /<(script|style|title|iframe|object|noscript|template|textarea|select|xmp|noembed|noframes|svg|math)(?=[\s/>])[\s\S]*?(?:<\/\1\s*>|$)/gi;
// `<` is excluded inside tags and bogus comments, so an unclosed one fails at once instead of rescanning.
const RE_COMMENT_G = /<!--[\s\S]*?(?:-->|$)|<![^<>]*>|<\?[^<>]*>/g;
const RE_TAG_G = /<(\/?)([a-zA-Z][a-zA-Z0-9-]*)((?:[^>"'<]|"[^"]*"|'[^']*')*)>/g;
const RE_ATTR_G = /([^\s"'>/=]+)(?:\s*=\s*("[^"]*"|'[^']*'|[^\s"'=<>`]+))?/g;

const ALLOWED_TAGS = new Set((
  'a abbr address article aside b bdi bdo big blockquote br caption center cite code col colgroup ' +
  'dd del dfn div dl dt em figcaption figure font footer h1 h2 h3 h4 h5 h6 header hr i img ins kbd ' +
  'li main mark nav ol p pre q s samp section small span strike strong sub sup table tbody td tfoot ' +
  'th thead time tr tt u ul wbr'
).split(' '));

const ALLOWED_ATTRS = new Set((
  'align alt bgcolor border cellpadding cellspacing class color colspan dir face height href hspace ' +
  'lang rowspan size span src start style title type valign vspace width'
).split(' '));

const NAMED_ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", colon: ':', tab: '\t', newline: '\n', nbsp: ' ' };

function decodeEntities(value: string): string {
  return value.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);?/gi, (m, ent: string) => {
    if (ent[0] === '#') {
      const code = ent[1] === 'x' || ent[1] === 'X' ? parseInt(ent.slice(2), 16) : parseInt(ent.slice(1), 10);
      return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
    }
    return NAMED_ENTITIES[ent.toLowerCase()] ?? m;
  });
}

function escapeAttr(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** Escape plain text (sender names, subjects) for insertion into HTML. */
export function escapeHtml(text: string): string {
  return escapeAttr(text).replace(/'/g, '&#39;');
}

function safeUrl(name: string, raw: string, allowRemote: boolean): string | null {
  // Browsers ignore whitespace and control characters inside a scheme.
  const probe = raw.replace(/[\u0000- \u007f-\u009f]/g, '').toLowerCase();
  if (name === 'href') {
    if (/^(https?:|mailto:|#)/.test(probe)) return raw.trim();
    return /^[^:/?#]*(?:[/?#]|$)/.test(probe) ? raw.trim() : null;
  }
  if (/^(cid:|data:image\/(?:png|gif|jpe?g|webp|bmp);)/.test(probe)) return raw.trim();
  if (allowRemote && /^https?:/.test(probe)) return raw.trim();
  return null;
}

function safeStyle(value: string, allowRemote: boolean): string | null {
  if (/\\|expression\s*\(|javascript:|behavior\s*:|-moz-binding|@import/i.test(value)) return null;
  // image-set() also takes a bare quoted URL, without url().
  if (!allowRemote && (/url\s*\(\s*['"]?\s*(?!data:|cid:)/i.test(value) || /image-set\s*\(/i.test(value))) return null;
  return value;
}

function sanitizeAttrs(attrs: string, allowRemote: boolean, inertRemote: boolean): string {
  let out = '';
  for (const [, rawName, rawValue] of attrs.matchAll(RE_ATTR_G)) {
    let name = rawName.toLowerCase();
    const inert = inertRemote && !allowRemote && name.startsWith(INERT_PREFIX);
    if (inert) name = name.slice(INERT_PREFIX.length);
    if (inert ? name !== 'src' && name !== 'style' : !ALLOWED_ATTRS.has(name)) continue;
    let value = decodeEntities((rawValue ?? '').replace(/^(["'])([\s\S]*)\1$/, '$2'));
    let prefix = inert ? INERT_PREFIX : '';
    if (name === 'href' || name === 'src') {
      let url = inert ? null : safeUrl(name, value, allowRemote);
      if (url === null && name === 'src' && inertRemote && !allowRemote) { url = safeUrl(name, value, true); prefix = INERT_PREFIX; }
      if (url === null) continue;
      value = url;
    } else if (name === 'style') {
      let style = inert ? null : safeStyle(value, allowRemote);
      if (style === null && inertRemote && !allowRemote) { style = safeStyle(value, true); prefix = INERT_PREFIX; }
      if (style === null) continue;
      value = style;
    }
    out += ` ${prefix}${name}="${escapeAttr(value)}"`;
  }
  return out;
}

/** Reduce mail HTML to inert, allowlisted markup safe for the app's own DOM. */
export function sanitizeMailHtml(html: string, opts: SanitizeOptions = {}): string {
  const allowRemote = opts.allowRemote ?? false;
  const inertRemote = opts.inertRemote ?? false;
  const stripped = html.replace(RE_COMMENT_G, '').replace(RE_DROP_BLOCK_G, '');
  let out = '';
  let last = 0;
  for (const m of stripped.matchAll(RE_TAG_G)) {
    out += stripped.slice(last, m.index).replace(/</g, '&lt;').replace(/>/g, '&gt;');
    last = m.index! + m[0].length;
    const [, slash, rawTag, attrs] = m;
    const tag = rawTag.toLowerCase();
    if (!ALLOWED_TAGS.has(tag)) continue;
    out += slash ? `</${tag}>` : `<${tag}${sanitizeAttrs(attrs, allowRemote, inertRemote)}>`;
  }
  return out + stripped.slice(last).replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** Quoted mail and drafts put into the composer: remote images are kept inert, so
 *  replying or forwarding never tells the sender the mail was read. */
export function sanitizeComposeHtml(html: string): string {
  return sanitizeMailHtml(html, { allowRemote: false, inertRemote: true });
}

/** The composed mail as sent: inert remote images get their sources back. */
export function restoreRemoteImages(html: string): string {
  return html.replace(RE_TAG_G, (tag, slash: string, name: string, attrs: string) =>
    attrs.toLowerCase().includes(INERT_PREFIX)
      ? `<${slash}${name}${attrs.replace(RE_ATTR_G, (a: string, n: string) => (/^data-remote-(src|style)$/i.test(n) ? a.slice(INERT_PREFIX.length) : a))}>`
      : tag);
}
