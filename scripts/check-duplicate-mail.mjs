/**
 * check-duplicate-mail.mjs — assert which messages count as one message delivered twice.
 *
 *   node scripts/check-duplicate-mail.mjs
 */

import { groupCopies } from '../src/lib/duplicates.ts';

const mail = (account, over = {}) => ({
  account,
  email: { folder: 'inbox', messageId: '<1@x>', from: { email: 'a@x' }, date: new Date(0), ...over },
});
let failed = 0;
function check(name, held, groups) {
  const actual = groupCopies(held).length;
  if (actual !== groups) { failed++; console.error(`FAIL ${name}: ${actual} groups, expected ${groups}`); }
}

check('copies in two accounts', [mail('a'), mail('b')], 1);
check('sender case and folder in the same place', [mail('a'), mail('b', { folder: 'archive', from: { email: 'A@x' } })], 1);
check('no Message-ID', [mail('a', { messageId: '' }), mail('b', { messageId: '' })], 2);
check('other Message-ID', [mail('a'), mail('b', { messageId: '<2@x>' })], 2);
check('other sender', [mail('a'), mail('b', { from: { email: 'c@x' } })], 2);
check('other date', [mail('a'), mail('b', { date: new Date(1000) })], 2);
check('same account twice', [mail('a'), mail('a')], 2);
check('sent copy', [mail('a', { folder: 'sent' }), mail('b')], 2);
check('deleted copy', [mail('a', { folder: 'deleted' }), mail('b')], 2);

if (failed) { console.error(`${failed} failed`); process.exit(1); }
console.log('duplicate mail checks passed');
