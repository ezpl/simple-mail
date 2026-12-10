// What a reply starts from: its recipient, the signature and the quoted original.
// Shared by the composer and the reading pane's quick reply so both send the same message.
import type { Email } from '$lib/types';
import { formatFullDate } from '$lib/utils';
import { escapeHtml, sanitizeComposeHtml } from '$lib/sanitizeHtml';
import { t } from '$lib/i18n/index.svelte';
import { stripReplyPrefixes } from '$lib/threading';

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
  return `Re: ${stripReplyPrefixes(email.subject.replace(/^Fwd: /i, ''))}`;
}

export function signatureBlock(signature: string): string {
  if (!signature) return '';
  return `<div class="signature-block" style="margin-top:16px; color:#666;">${signature}</div>`;
}

/** The original below a reply or forward, as Outlook writes it: a solid line across the width, a header
 *  block with bold labels in the app language, a blank line, then the original body, not indented.
 *  Inline styles only, so other programs show it the same. The plain-text part turns the line into underscores. */
export function buildQuotedBody(email: Email): string {
  const person = (c: { name: string; email: string }) => escapeHtml(c.name ? `${c.name} <${c.email}>` : c.email);
  const line = (label: string, value: string) => `<b>${escapeHtml(t(label))}:</b> ${value}<br>`;
  const cc = email.cc ?? [];
  const header =
    line('compose.quoteFrom', person(email.from)) +
    line('compose.quoteSent', escapeHtml(formatFullDate(email.date))) +
    line('compose.quoteTo', email.to.map(person).join('; ')) +
    (cc.length ? line('compose.quoteCc', cc.map(person).join('; ')) : '') +
    `<b>${escapeHtml(t('compose.quoteSubject'))}:</b> ${escapeHtml(email.subject)}`;
  return `<br><br><div class="quote-block">` +
    `<div style="border:none; border-top:1px solid #e1e1e1; padding:3pt 0 0 0;">${header}</div>` +
    `<br><div>${sanitizeComposeHtml(email.body)}</div></div>`;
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
  /** The countdown's full length in seconds. */
  total?: number;
}

/** What the reply box sends besides its text: to whom, from which account, with which files. */
export interface QuickReplyOptions {
  all: boolean;
  accountId: string;
  attachments: { name: string; path: string; size: number }[];
  /** The body as HTML when the reply box is in formatted mode; absent in plain mode. */
  html?: string;
}
