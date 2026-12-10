/** Lowercased addresses of the Outlook @-mentions in `html`: mailto links whose text starts with "@"
 *  (Outlook on the web gives them an id starting "OWAAM"). Mirrors `src-tauri/src/mentions.rs`. */
export function mentionedAddresses(html: string): string[] {
  const out: string[] = [];
  for (const [, attrs, inner] of html.matchAll(/<a\s([^>]*)>([\s\S]*?)<\/a>/gi)) {
    const addr = /mailto:([^"'?>\s]+)/i.exec(attrs)?.[1];
    const text = inner.replace(/<[^>]*>/g, '').replace(/&nbsp;|&#160;/gi, ' ').trim();
    if (addr?.includes('@') && /^(@|&#64;)/.test(text)) out.push(addr.toLowerCase());
  }
  return out;
}
