/** One recipient taken from pasted To or Cc text; `address` is not validated here. */
export interface PastedRecipient {
  name: string;
  address: string;
}

/** Splits at commas and semicolons outside quotes and angle brackets, and at every newline. */
function splitEntries(text: string): string[] {
  const entries: string[] = [];
  let current = '';
  let quoted = false;
  let angled = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '\n' || c === '\r' || (!quoted && !angled && (c === ',' || c === ';'))) {
      entries.push(current);
      current = '';
      quoted = angled = false;
      continue;
    }
    if (quoted && c === '\\') {
      current += c + (text[++i] ?? '');
      continue;
    }
    if (c === '"' && !angled) quoted = !quoted;
    else if (c === '<' && !quoted) angled = true;
    else if (c === '>' && !quoted) angled = false;
    current += c;
  }
  entries.push(current);
  return entries.map((e) => e.trim()).filter(Boolean);
}

/** Reads `Name <address>`, `"Last, First" <address>` or a bare address. */
export function parseRecipients(text: string): PastedRecipient[] {
  return splitEntries(text).map((entry) => {
    const angled = /^(.*)<([^<>]*)>$/.exec(entry);
    if (!angled) return { name: '', address: entry };
    const address = angled[2].trim().replace(/^mailto:/i, '');
    const name = angled[1].trim().replace(/^(["'])(.*)\1$/, '$2').replace(/\\(.)/g, '$1').trim();
    return { name: name.toLowerCase() === address.toLowerCase() ? '' : name, address };
  });
}
