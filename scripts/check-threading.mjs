/**
 * check-threading.mjs — conversation grouping: header chains and the subject fallback.
 *
 *   node scripts/check-threading.mjs
 */

import { groupThreads } from '../src/lib/threading.ts';

let failures = 0;
const ME = 'me@example.org';
const person = (email) => ({ name: '', email, initials: '', color: '' });

function msg(id, { subject = 'Plan', from = 'bob@example.org', to = [ME], day = 1, messageId, inReplyTo, references } = {}) {
  return {
    id, subject, from: person(from), to: to.map(person), cc: [],
    date: new Date(Date.UTC(2026, 0, day)),
    messageId: messageId ?? `<${id}@example.org>`, inReplyTo, references,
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

check('subject fallback strips Re: and Sv: only', [
  msg('a', { subject: 'Plan', day: 1 }),
  msg('b', { subject: 'Re: Plan', from: ME, to: ['bob@example.org'], day: 3 }),
  msg('c', { subject: 'SV: RE: plan', day: 5 }),
  msg('d', { subject: 'Fwd: Plan', day: 6 }),
  msg('e', { subject: 'Vs: Plan', day: 6 }),
], [['a', 'b', 'c'], ['d'], ['e']]);

check('subject fallback needs a shared participant and 14 days, not a reply prefix', [
  msg('a', { subject: 'Weekly report', from: 'bob@example.org', day: 1 }),
  msg('b', { subject: 'Re: Weekly report', from: 'eve@example.org', day: 2 }),
  msg('c', { subject: 'Re: Weekly report', from: 'bob@example.org', day: 20 }),
  msg('d', { subject: 'Weekly report', from: 'bob@example.org', day: 3 }),
], [['a', 'd'], ['b'], ['c']]);

check('a message with References does not use the subject', [
  msg('a', { subject: 'Plan', day: 1 }),
  msg('b', { subject: 'Re: Plan', day: 2, references: '<elsewhere@example.org>' }),
], [['a'], ['b']]);

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nall threading checks passed');
