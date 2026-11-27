// Splits a message body into what was written now, its trailing signature and the quoted history.
// String-based like the rest of the body pipeline; a guess, so the reader can always see the original.

export interface BodyParts { main: string; signature: string; quoted: string }

const QUOTE_MARKERS: RegExp[] = [
  // A quoting blockquote says so (type="cite" or a quote class); a bare one is an indent the writer typed.
  /<blockquote\b[^>]*\b(?:type\s*=\s*["']?cite\b|class\s*=\s*["'][^"']*quote)/i,
  /<div\b[^>]*\bclass\s*=\s*["'][^"']*\bgmail_quote\b/i,
  /<(?:hr\b[^>]*>\s*)?<div\b[^>]*\bid\s*=\s*["']?divRplyFwdMsg\b/i,
  /<(?:div|p)\b[^>]*>(?:\s|<[^>]+>)*On\b[^<>]{1,300}?\bwrote:/i,
  /<(?:div|p)\b[^>]*>(?:\s|<[^>]+>|&nbsp;)*(?:From|Fra)\s*:(?:(?!<\/?(?:div|p)\b)[\s\S]){0,400}?\b(?:Sent|Sendt|Date|Dato|To|Til)\s*:/i,
  /(?:^|\n)On\b[^\n<>]{1,300}?\bwrote:\s*\n/,
  /(?:^|\n)&gt;/,
];

const SIGNATURE_MARKERS: RegExp[] = [
  /<div\b[^>]*\b(?:class|data-smartmail)\s*=\s*["'][^"']*\bgmail_signature\b/i,
  /<div\b[^>]*\bclass\s*=\s*["'][^"']*\bmoz-signature\b/i,
  /<div\b[^>]*\bid\s*=\s*["']?(?:Signature|ms-outlook-mobile-signature)\b/i,
];
// The "-- " line, as text or as its own element.
const SIGNATURE_DELIMITER = /(?:^|\n|<br\s*\/?>|<(?:div|p)\b[^>]*>)--(?: |&nbsp;)?(?=\s*(?:\n|<br\s*\/?>|<\/(?:div|p)>))/gi;

function earliest(html: string, patterns: RegExp[]): number {
  let at = -1;
  for (const p of patterns) {
    const m = p.exec(html);
    if (m && (at < 0 || m.index < at)) at = m.index;
  }
  return at;
}

// Head, style and comment text is no writing, or a forward with nothing above its quote would show empty.
const hasText = (html: string) => /[\p{L}\p{N}]/u.test(
  html
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/<(head|style|title|script)\b[^>]*>[\s\S]*?<\/\1\s*>/gi, '')
    .replace(/<[^>]*>/g, '')
    .replace(/&[a-z#0-9]+;/gi, ''),
);

export function splitBody(html: string): BodyParts {
  let main = html, quoted = '', signature = '';
  const q = earliest(main, QUOTE_MARKERS);
  if (q >= 0 && hasText(main.slice(0, q))) { quoted = main.slice(q); main = main.slice(0, q); }

  let s = earliest(main, SIGNATURE_MARKERS);
  if (s < 0) {
    for (const m of main.matchAll(SIGNATURE_DELIMITER)) s = m.index;
  }
  if (s >= 0 && hasText(main.slice(0, s))) { signature = main.slice(s); main = main.slice(0, s); }
  return { main, signature, quoted };
}

export interface ShowParts { full: boolean; signature: boolean; quoted: boolean }

/** The body to render: the original as received when `full`, otherwise the shown parts. */
export function visibleBody(html: string, show: ShowParts): string {
  if (show.full) return html;
  const parts = splitBody(html);
  return parts.main + (show.signature ? parts.signature : '') + (show.quoted ? parts.quoted : '');
}
