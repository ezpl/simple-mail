/**
 * check-meeting-cancel.mjs — assert when a received cancellation may remove a meeting, since removing
 * the user's own meeting mails its attendees.
 *
 *   node scripts/check-meeting-cancel.mjs
 */

import { cancellationApplies } from '../src/lib/meetingCancel.ts';

let failed = 0;
function check(name, actual, expected) {
  if (actual !== expected) { failed++; console.error(`FAIL ${name}: got ${actual}, expected ${expected}`); }
}

const bob = { name: 'Bob', email: 'bob@example.org' };
const own = ['me@example.org'];
const meeting = { organizer: bob, start: new Date('2026-12-01T09:00:00Z') };
const series = { ...meeting, recurrence: { freq: 'weekly', interval: 1 } };

check('the organiser cancels', cancellationApplies({ organizer: bob }, meeting, 'Bob@Example.org', own), true);
check('mailed by someone else', cancellationApplies({ organizer: bob }, meeting, 'mallory@example.org', own), false);
check('names another organiser', cancellationApplies({ organizer: { name: 'M', email: 'mallory@example.org' } }, meeting, 'bob@example.org', own), false);
check('the user\'s own meeting', cancellationApplies({ organizer: { name: 'Me', email: 'me@example.org' } }, { ...meeting, organizer: { name: 'Me', email: 'me@example.org' } }, 'me@example.org', own), false);
check('no stored organiser', cancellationApplies({ organizer: bob }, { start: meeting.start }, 'bob@example.org', own), false);
check('occurrence of a single meeting at its start', cancellationApplies({ organizer: bob, recurrenceId: '2026-12-01T09:00:00Z' }, meeting, 'bob@example.org', own), true);
check('occurrence of a single meeting at another time', cancellationApplies({ organizer: bob, recurrenceId: '2026-12-08T09:00:00Z' }, meeting, 'bob@example.org', own), false);
check('occurrence of a series', cancellationApplies({ organizer: bob, recurrenceId: '2026-12-08T09:00:00Z' }, series, 'bob@example.org', own), true);

if (failed) { console.error(`${failed} failed`); process.exit(1); }
console.log('meeting cancellation checks passed');
