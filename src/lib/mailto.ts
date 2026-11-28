// A mailto: link (RFC 6068) as the fields of a new message.

import type { ComposeDraft } from './types';

export function parseMailto(url: string): ComposeDraft {
  const rest = url.replace(/^mailto:/i, '');
  const q = rest.indexOf('?');
  const decode = (s: string) => { try { return decodeURIComponent(s); } catch { return s; } };
  const to = (q < 0 ? rest : rest.slice(0, q)).split(',').map(decode).map((s) => s.trim()).filter(Boolean);
  const cc: string[] = [];
  const bcc: string[] = [];
  let subject = '';
  let body = '';
  for (const pair of q < 0 ? [] : rest.slice(q + 1).split('&')) {
    const eq = pair.indexOf('=');
    const name = decode(eq < 0 ? pair : pair.slice(0, eq)).toLowerCase();
    const value = eq < 0 ? '' : decode(pair.slice(eq + 1));
    if (name === 'to') to.push(...value.split(',').map((s) => s.trim()).filter(Boolean));
    else if (name === 'cc') cc.push(...value.split(',').map((s) => s.trim()).filter(Boolean));
    else if (name === 'bcc') bcc.push(...value.split(',').map((s) => s.trim()).filter(Boolean));
    else if (name === 'subject') subject = value;
    else if (name === 'body') body = value;
  }
  return {
    to: to.join('; '),
    cc: cc.join('; '),
    bcc: bcc.join('; '),
    subject,
    body: body.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/\r?\n/g, '<br>'),
    showCc: cc.length > 0,
    showBcc: bcc.length > 0,
    attachments: [],
  };
}
