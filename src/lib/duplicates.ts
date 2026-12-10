// One message delivered to two accounts is shown once in the combined inbox. A wrong match would
// delete an unrelated message with it, so every part of the key has to agree.
import type { Email } from './types';

export interface Held { email: Email; account: string }

/** Copies match only within one place: deleted and junk stand apart, sent mail and drafts never match. */
const placeOf = (folder: string) =>
  folder === 'deleted' || folder === 'junk' ? folder : ['sent', 'drafts', 'outbox'].includes(folder) ? null : 'mail';

/** Same Message-ID, sender and date, one per account; every other message stands alone. */
export function groupCopies(held: Held[]): Held[][] {
  const groups: Held[][] = [];
  const byKey = new Map<string, Held[][]>();
  for (const h of held) {
    const { email } = h;
    const place = placeOf(email.folder);
    const id = email.messageId?.trim();
    const key = id && place ? JSON.stringify([place, id, email.from.email.toLowerCase(), email.date.getTime()]) : null;
    const match = key ? byKey.get(key)?.find((g) => !g.some((x) => x.account === h.account)) : undefined;
    if (match) { match.push(h); continue; }
    const group = [h];
    groups.push(group);
    if (key) byKey.set(key, [...(byKey.get(key) ?? []), group]);
  }
  return groups;
}

/** The copy that stands for the group goes first: one in the Inbox, then of an account named in To,
 *  then in Cc, so that a reply goes out from the address written to. */
export function primaryFirst(group: Held[], addressesOf: (account: string) => string[]): Held[] {
  const rank = ({ email, account }: Held) => {
    const own = addressesOf(account);
    const named = (list: Email['to'] = []) => list.some((c) => own.includes(c.email.toLowerCase()));
    return (email.folder === 'inbox' ? 0 : 3) + (named(email.to) ? 0 : named(email.cc) ? 1 : 2);
  };
  return [...group].sort((a, b) => rank(a) - rank(b));
}

/** The message as listed: unread while any copy is, flagged or completed when any copy is. */
export function asOne(copies: Email[]): Email {
  const isStarred = copies.some((e) => e.isStarred);
  return {
    ...copies[0],
    isRead: copies.every((e) => e.isRead),
    isStarred,
    isCompleted: !isStarred && copies.some((e) => e.isCompleted),
  };
}
