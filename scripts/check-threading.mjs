/**
 * check-threading.mjs — conversation grouping: header chains and the subject fallback.
 *
 *   node scripts/check-threading.mjs
 */

import { groupThreads } from '../src/lib/threading.ts';

let failures = 0;
const ME = 'me@example.org';
const person = (email) => ({ name: '', email, initials: '', color: '' });

function msg(id, { subject = 'Plan', from = 'bob@example.org', to = [ME], day = 1, messageId, inReplyTo, references, threadIndex } = {}) {
  return {
    id, subject, from: person(from), to: to.map(person), cc: [],
    date: new Date(Date.UTC(2026, 0, day)),
    messageId: messageId ?? `<${id}@example.org>`, inReplyTo, references, threadIndex,
  };
}

function check(name, messages, sameGroups) {
  const keys = groupThreads(messages, [ME]);
  const groupOf = (id) => keys.get(id);
  const problems = [];
  for (const group of sameGroups) {
    for (const id of group) if (groupOf(id) !== groupOf(group[0])) problems.push(`${id} not with ${group[0]}`);
  }
  for (let i = 0; i < sameGroups.length; i++) {
    for (let j = i + 1; j < sameGroups.length; j++) {
      if (groupOf(sameGroups[i][0]) === groupOf(sameGroups[j][0])) problems.push(`${sameGroups[i][0]} joined ${sameGroups[j][0]}`);
    }
  }
  if (problems.length === 0) console.log(`  ok    ${name}`);
  else { failures += 1; console.error(`  FAIL  ${name}\n        ${problems.join('; ')}`); }
}

check('header chain joins, unrelated mail stays apart', [
  msg('a', { subject: 'Budget' }),
  msg('b', { subject: 'Changed subject', inReplyTo: '<a@example.org>' }),
  msg('c', { subject: 'Budget', references: '<a@example.org> <b@example.org>', day: 2 }),
  msg('d', { subject: 'Holiday', from: 'eve@example.org' }),
], [['a', 'b', 'c'], ['d']]);

check('replies to a message that is not stored still join', [
  msg('b', { references: '<gone@example.org>' }),
  msg('c', { subject: 'Other', from: 'carol@example.org', references: '<gone@example.org>' }),
], [['b', 'c']]);

check('subject fallback strips reply prefixes, not forward prefixes', [
  msg('a', { subject: 'Plan', day: 1 }),
  msg('b', { subject: 'Re: Plan', from: ME, to: ['bob@example.org'], day: 3 }),
  msg('c', { subject: 'SV: RE: plan', day: 5 }),
  msg('f', { subject: 'AW: Antw: R: Plan', day: 7 }),
  msg('g', { subject: 'VS: 回复：答复: 返信: 회신: Plan', day: 8 }),
  msg('d', { subject: 'Fwd: Plan', day: 6 }),
  msg('e', { subject: 'Vs: Plan', day: 6 }),
  msg('h', { subject: 'WG: Plan', day: 6 }),
], [['a', 'b', 'c', 'f', 'g'], ['d'], ['e'], ['h']]);

// A header-less message joins every earlier one it shares a participant with, even ones not joined to each other.
check('a header-less message joins two separate earlier conversations', [
  msg('a', { subject: 'Plan', from: 'bob@example.org', day: 1 }),
  msg('b', { subject: 'Re: Plan', from: 'bob@example.org', day: 2, references: '<x@example.org>' }),
  msg('c', { subject: 'Re: Plan', from: 'bob@example.org', day: 3 }),
  msg('d', { subject: 'Re: Plan', from: 'bob@example.org', day: 4 }),
  msg('e', { subject: 'Re: Plan', from: 'eve@example.org', day: 5, references: '<y@example.org>' }),
], [['a', 'b', 'c', 'd'], ['e']]);

check('subject fallback needs a shared participant, at any age', [
  msg('a', { subject: 'Weekly report', from: 'bob@example.org', day: 1 }),
  msg('b', { subject: 'Re: Weekly report', from: 'eve@example.org', day: 2 }),
  msg('c', { subject: 'Re: Weekly report', from: 'bob@example.org', day: 120 }),
  msg('d', { subject: 'Weekly report', from: 'bob@example.org', day: 3 }),
], [['a', 'c', 'd'], ['b']]);

check('a message with References does not use the subject', [
  msg('a', { subject: 'Plan', day: 1 }),
  msg('b', { subject: 'Re: Plan', day: 2, references: '<elsewhere@example.org>' }),
], [['a'], ['b']]);

// The user's reply carries no reply headers and comes weeks after the message it answers;
// the correspondent's answer names only that reply.
check("the user's header-less reply joins an original weeks older", [
  msg('orig', { subject: 'Plan', day: 1 }),
  msg('mine', { subject: 'Re: Plan', from: ME, to: ['bob@example.org'], day: 60 }),
  msg('answer', { subject: 'SV: Plan', day: 61, inReplyTo: '<mine@example.org>', references: '<mine@example.org>' }),
], [['orig', 'mine', 'answer']]);

// Thread-Index: 22 bytes name the conversation; each reply appends 5 more.
const conv = Buffer.alloc(22, 7);
const index = (head, tail) => Buffer.concat([head, Buffer.alloc(tail, 9)]).toString('base64');
check('a shared Thread-Index conversation joins without References', [
  msg('a', { subject: 'Quarterly figures', threadIndex: index(conv, 0) }),
  msg('b', { subject: 'Changed subject', from: 'carol@example.org', threadIndex: index(conv, 5) }),
  msg('c', { subject: 'Other topic', from: 'carol@example.org', threadIndex: index(Buffer.alloc(22, 8), 5) }),
], [['a', 'b'], ['c']]);

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nall threading checks passed');
