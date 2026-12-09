// Pure helpers behind the shared message editor (RichEditor): what a paste may bring in,
// whether a piece of HTML carries formatting, and the plain text of a body.
import { sanitizeComposeHtml } from '$lib/sanitizeHtml';

/** Strip environment styling (colours, fonts) from pasted HTML so content
 * adapts to the composer and reading themes instead of carrying its source
 * app's theme — e.g. a dark-theme editor's near-white text colour renders
 * white-on-white in the reading pane and for light-theme recipients.
 * Semantic formatting (bold, links, lists, headings) is kept. Remote images
 * stay inert while composing (see sanitizeComposeHtml). */
export function sanitizePastedHtml(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  doc.querySelectorAll('style, script, meta, link, title').forEach((n) => n.remove());
  for (const el of Array.from(doc.body.querySelectorAll<HTMLElement>('*'))) {
    el.removeAttribute('class');
    el.removeAttribute('id');
    // Legacy <font>/<td> presentation attributes
    el.removeAttribute('color');
    el.removeAttribute('face');
    el.removeAttribute('bgcolor');
    if (el.getAttribute('style')) {
      for (const prop of ['color', 'background', 'background-color', 'font-family', 'font-size', '-webkit-text-fill-color', 'caret-color']) {
        el.style.removeProperty(prop);
      }
      if (!el.getAttribute('style')?.trim()) el.removeAttribute('style');
    }
  }
  return sanitizeComposeHtml(doc.body.innerHTML);
}

const FORMATTING = 'b,strong,i,em,u,s,strike,del,ul,ol,a[href],img,blockquote,code,pre,h1,h2,h3,h4,h5,h6,table,font,mark,'
  + 'span[style*="font-weight"],span[style*="font-style"],span[style*="text-decoration"],span[style*="color"],span[style*="font-size"],span[style*="background"]';

/** Does this HTML carry anything plain text would lose: emphasis, lists, links, images, colour? */
export function hasFormatting(html: string): boolean {
  if (!html) return false;
  return !!new DOMParser().parseFromString(html, 'text/html').body.querySelector(FORMATTING);
}

const BLOCKS = new Set(['DIV', 'P', 'LI', 'BLOCKQUOTE', 'PRE', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'TR', 'UL', 'OL', 'TABLE']);

/** The text of an editor body, one line per line or block. */
export function htmlToPlainText(html: string): string {
  const body = new DOMParser().parseFromString(html, 'text/html').body;
  let out = '';
  const walk = (node: Node) => {
    for (const child of Array.from(node.childNodes)) {
      if (child.nodeType === Node.TEXT_NODE) out += child.textContent ?? '';
      else if (child.nodeName === 'BR') out += '\n';
      else if (child instanceof Element) {
        const block = BLOCKS.has(child.nodeName);
        if (block && out && !out.endsWith('\n')) out += '\n';
        if (child.nodeName === 'LI') out += '- ';
        walk(child);
        if (block && !out.endsWith('\n')) out += '\n';
      }
    }
  };
  walk(body);
  return out.replace(/ /g, ' ').replace(/\n$/, '');
}
