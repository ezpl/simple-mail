// What a reply starts from: its recipient, the signature and the quoted original.
// Shared by the composer and the reading pane's quick reply so both send the same message.
import type { Email } from '$lib/types';
import { formatFullDate } from '$lib/utils';
import { escapeHtml, sanitizeComposeHtml } from '$lib/sanitizeHtml';

export interface ReplyRecipient {
  name: string;
  email: string;
  display: string; // "Name <email>" or just "email"
}

/** Who a reply goes to: the Reply-To address when the message set one
 *  (RFC 5322 §3.6.2), else the sender. Reply-To arrives as a bare address or
 *  `Name <addr>`; when it is the sender's own address the sender's name is
 *  kept. */
export function replyRecipient(email: Email): ReplyRecipient {
  const raw = email.replyTo?.trim() ?? '';
  const m = raw.match(/^(.*?)\s*<([^>]+)>\s*$/);
  const addr = (m ? m[2] : raw).trim();
  if (!addr || addr.toLowerCase() === email.from.email.toLowerCase()) {
    return { name: email.from.name, email: email.from.email, display: `${email.from.name} <${email.from.email}>` };
  }
  const name = m?.[1].replace(/^"|"$/g, '').trim() ?? '';
  return { name: name || addr, email: addr, display: name ? `${name} <${addr}>` : addr };
}

export function replySubject(email: Email): string {
  return `Re: ${email.subject.replace(/^(Re|Fwd): /i, '')}`;
}

export function signatureBlock(signature: string): string {
  if (!signature) return '';
  return `<div class="signature-block" style="margin-top:16px; color:#666;">${signature}</div>`;
}

export function buildQuotedBody(email: Email): string {
  const header = `<b>From:</b> ${escapeHtml(email.from.name)} &lt;${escapeHtml(email.from.email)}&gt;<br>` +
    `<b>Sent:</b> ${escapeHtml(formatFullDate(email.date))}<br>` +
    `<b>To:</b> ${escapeHtml(email.to.map((t) => t.name).join(', '))}<br>` +
    `<b>Subject:</b> ${escapeHtml(email.subject)}`;
  return `<br><br><div class="quote-block" style="border-left:3px solid var(--accent, #0078d4); padding-left:16px; margin-top:4px; color:#666;">` +
    `<div style="font-size:12px; margin-bottom:8px;">${header}</div>` +
    `<div>${sanitizeComposeHtml(email.body)}</div></div>`;
}

/** Plain typed text as reply HTML, one line per line. */
export function textToHtml(text: string): string {
  return text.split('\n').map((line) => escapeHtml(line) || '<br>').map((line) => `<div>${line}</div>`).join('');
}

/** Who a reply to all goes to: the sender (or, for the user's own message, its recipients) in To,
 *  everyone else in Cc, the user's own addresses (lowercased in `own`) left out, each once. */
export function replyAllRecipients(email: Email, own: string[]): { to: ReplyRecipient[]; cc: ReplyRecipient[] } {
  const isOwn = (address: string) => own.includes(address.toLowerCase());
  const chip = (c: { name: string; email: string }): ReplyRecipient => ({ name: c.name, email: c.email, display: c.name ? `${c.name} <${c.email}>` : c.email });
  const sender = replyRecipient(email);
  const to = isOwn(sender.email) ? email.to.filter((c) => !isOwn(c.email)).map(chip) : [sender];
  const seen = new Set(to.map((c) => c.email.toLowerCase()));
  const cc = [...(isOwn(sender.email) ? [] : email.to), ...(email.cc ?? [])]
    .filter((c) => !isOwn(c.email) && !seen.has(c.email.toLowerCase()) && !!seen.add(c.email.toLowerCase()))
    .map(chip);
  return { to, cc };
}

/** Who a reply goes to: everyone (`all`), or the sender alone — for the user's own message, its
 *  recipients. The user's own addresses are never among them. */
export function replyRecipients(email: Email, own: string[], all: boolean): { to: ReplyRecipient[]; cc: ReplyRecipient[] } {
  if (all) return replyAllRecipients(email, own);
  const { to } = replyAllRecipients(email, own);
  return { to, cc: [] };
}

/** A reply from the reply box shown in its conversation before the sent copy arrives. `remaining` is
 *  the delayed-send countdown while it can still be undone; `sent` once it has gone out. */
export interface PendingReply {
  id: string;
  replyToId: string;
  text: string;
  /** The formatted body, for a reply sent in formatted mode. */
  html?: string;
  from: string;
  createdAt: number;
  sent: boolean;
  remaining: number | null;
}

/** What the reply box sends besides its text: to whom, from which account, with which files. */
export interface QuickReplyOptions {
  all: boolean;
  accountId: string;
  attachments: { name: string; path: string; size: number }[];
  /** The body as HTML when the reply box is in formatted mode; absent in plain mode. */
  html?: string;
}
