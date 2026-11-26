// Conversations join on In-Reply-To/References; a reply without References
// joins on the reply-stripped subject plus a shared participant within 14 days.

import type { Email } from './types';

export type ThreadMessage = Pick<Email, 'id' | 'messageId' | 'inReplyTo' | 'references' | 'subject' | 'from' | 'to' | 'cc' | 'date'>;

const SUBJECT_WINDOW_MS = 14 * 24 * 60 * 60 * 1000;

/** Only reply prefixes are stripped; "Fwd:" and "Vs:" start a new conversation. */
const REPLY_PREFIX = /^\s*(re|sv)\s*(\[\d+\])?\s*:\s*/i;

export function normaliseSubject(subject: string): string {
  let s = subject;
  while (REPLY_PREFIX.test(s)) s = s.replace(REPLY_PREFIX, '');
  return s.replace(/\s+/g, ' ').trim().toLowerCase();
}

function ids(header: string | undefined): string[] {
  return (header ?? '').match(/<[^<>\s]+>/g)?.map((id) => id.toLowerCase()) ?? [];
}

/** Participants other than the user; everyone when the user is the only one. */
function participants(m: ThreadMessage, own: Set<string>): Set<string> {
  const all = [m.from, ...m.to, ...(m.cc ?? [])].map((c) => c.email.toLowerCase()).filter(Boolean);
  const others = all.filter((a) => !own.has(a));
  return new Set(others.length > 0 ? others : all);
}

/** Message id → id of its conversation's earliest message. The user is on every message, so `ownAddresses` never count as overlap. */
export function groupThreads(messages: ThreadMessage[], ownAddresses: string[] = []): Map<string, string> {
  const parent = new Map<string, string>();
  const find = (id: string): string => {
    let root = id;
    while (parent.get(root) !== root) root = parent.get(root)!;
    let cur = id;
    while (cur !== root) { const next = parent.get(cur)!; parent.set(cur, root); cur = next; }
    return root;
  };
  const union = (a: string, b: string) => { const ra = find(a), rb = find(b); if (ra !== rb) parent.set(rb, ra); };
  for (const m of messages) parent.set(m.id, m.id);

  // A header id joins its mentioners even when the message it names is not stored.
  const byHeaderId = new Map<string, string>();
  const link = (headerId: string, emailId: string) => {
    const known = byHeaderId.get(headerId);
    if (known) union(known, emailId); else byHeaderId.set(headerId, emailId);
  };
  for (const m of messages) {
    for (const id of ids(m.messageId)) link(id, m.id);
    for (const id of [...ids(m.references), ...ids(m.inReplyTo)]) link(id, m.id);
  }

  const own = new Set(ownAddresses.map((a) => a.toLowerCase()));
  const people = new Map<string, Set<string>>();
  const peopleOf = (m: ThreadMessage) => people.get(m.id) ?? people.set(m.id, participants(m, own)).get(m.id)!;
  const bySubject = new Map<string, ThreadMessage[]>();
  for (const m of [...messages].sort((a, b) => time(a) - time(b))) {
    const key = normaliseSubject(m.subject);
    if (!key) continue;
    const earlier = bySubject.get(key) ?? [];
    // Only a reply falls back: same-subject newsletters must not merge.
    if (ids(m.references).length === 0 && REPLY_PREFIX.test(m.subject)) {
      const mine = peopleOf(m);
      for (let i = earlier.length - 1; i >= 0 && time(m) - time(earlier[i]) <= SUBJECT_WINDOW_MS; i--) {
        for (const p of peopleOf(earlier[i])) if (mine.has(p)) { union(earlier[i].id, m.id); break; }
      }
    }
    earlier.push(m);
    bySubject.set(key, earlier);
  }

  // Earliest message as key: stable whatever order messages arrived in.
  const earliest = new Map<string, ThreadMessage>();
  for (const m of messages) {
    const root = find(m.id);
    const cur = earliest.get(root);
    if (!cur || time(m) < time(cur) || (time(m) === time(cur) && m.id < cur.id)) earliest.set(root, m);
  }
  const keys = new Map<string, string>();
  for (const m of messages) keys.set(m.id, earliest.get(find(m.id))!.id);
  return keys;
}

function time(m: ThreadMessage): number {
  return m.date instanceof Date ? m.date.getTime() : new Date(m.date).getTime();
}
