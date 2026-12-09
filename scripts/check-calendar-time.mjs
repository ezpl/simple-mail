/**
 * check-calendar-time.mjs — assert the calendar's time arithmetic, where a slip saves an appointment at the wrong time.
 *
 *   node scripts/check-calendar-time.mjs
 *
 * Exits non-zero on any failure.
 */

import { draggedStartMinutes, endAfterStartChange, parseTypedTime, parseTypedDate, minutesAtY, oneHourFrom, nextLocalMidnight } from '../src/lib/calendarTime.ts';

let failed = 0;
function check(name, actual, expected) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    failed++;
    console.error(`FAIL ${name}: got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
  }
}

// Dragging an event: 48 px per hour, 15-minute snap, end kept inside the day.
check('drag down one hour', draggedStartMinutes(540, 48, 48, 60), 600);
check('drag up half an hour', draggedStartMinutes(540, -24, 48, 60), 510);
check('drag snaps to 15 minutes', draggedStartMinutes(540, 10, 48, 60), 555);
check('drag above midnight stops at 00:00', draggedStartMinutes(60, -200, 48, 60), 0);
check('drag past midnight keeps the end at 24:00', draggedStartMinutes(1320, 200, 48, 90), 1350);
check('sideways drag of a 22:00–06:00 event keeps its start', draggedStartMinutes(1320, 0, 48, 480), 1320);
check('drop on the spot keeps a start off the grid', draggedStartMinutes(550, 3, 48, 60), 550);
check('an event past midnight is not pulled earlier on a drag down', draggedStartMinutes(1380, 48, 48, 120), 1380);

// Changing the start keeps the duration; the end may pass midnight into the next day.
check('start later keeps an hour', endAfterStartChange(540, 600, 630), 690);
check('start earlier keeps an hour', endAfterStartChange(540, 600, 480), 540);
check('end passes midnight', endAfterStartChange(1320, 1410, 1410), 1500);
check('multi-day span kept', endAfterStartChange(600, 600 + 1440, 660), 660 + 1440);

// Typed times: the table from the issue; null means rejected.
const times = [
  ['9', 540], ['09', 540], ['930', 570], ['0930', 570], ['9:30', 570], ['9.30', 570], ['9,30', 570],
  ['21', 1260], ['2130', 1290], ['9p', 1260], ['9pm', 1260], ['9:30 pm', 1290], ['9a', 540],
  ['12am', 0], ['12pm', 720], ['0:00', 0], ['23:59', 1439],
  ['25:00', null], ['9:75', null], ['13pm', null], ['24', null], ['', null], ['nine', null], ['9:3', null],
];
for (const [text, expected] of times) check(`time "${text}"`, parseTypedTime(text), expected);

// Typed dates in the regional field order.
const dmy = ['d', 'M', 'y'];
check('date 25.11.2026', parseTypedDate('25.11.2026', dmy, 2026), [2026, 11, 25]);
check('date 25/11/26', parseTypedDate('25/11/26', dmy, 2026), [2026, 11, 25]);
check('date 25.11 takes this year', parseTypedDate('25.11', dmy, 2026), [2026, 11, 25]);
check('date month first', parseTypedDate('11/25/2026', ['M', 'd', 'y'], 2026), [2026, 11, 25]);
check('date 31.02 rejected', parseTypedDate('31.02.2026', dmy, 2026), null);
check('date text rejected', parseTypedDate('tomorrow', dmy, 2026), null);

// A point in a day column snaps down to 15 minutes; a new appointment lasts an hour and ends at midnight at the latest.
check('position 9:14 snaps down to 9:00', minutesAtY(9 * 48 + 11, 48), 540);
check('position 9:15 is 9:15', minutesAtY(9 * 48 + 12, 48), 555);
check('position below the grid stays in the day', minutesAtY(30 * 48, 48), 1425);
check('one hour from 9:00', oneHourFrom(540), { from: 540, to: 600 });
check('one hour from 23:00 ends at midnight', oneHourFrom(1380), { from: 1380, to: 1440 });
check('one hour from 23:30 is cut at midnight', oneHourFrom(1410), { from: 1410, to: 1440 });

// The day rolls over at local midnight, also on the 23- and 25-hour days of the Oslo clock change.
process.env.TZ = 'Europe/Oslo';
check('midnight after an ordinary evening', nextLocalMidnight(new Date('2026-11-26T23:59:50+01:00')).toISOString(), '2026-11-26T23:00:00.000Z');
check('spring change: 29 March has 23 hours', nextLocalMidnight(new Date('2026-03-29T00:00:00+01:00')).toISOString(), '2026-03-29T22:00:00.000Z');
check('autumn change: 25 October has 25 hours', nextLocalMidnight(new Date('2026-10-25T00:00:00+02:00')).toISOString(), '2026-10-25T23:00:00.000Z');
check('just before midnight on the spring change eve', nextLocalMidnight(new Date('2026-03-28T23:59:59+01:00')).toISOString(), '2026-03-28T23:00:00.000Z');

if (failed) { console.error(`${failed} failed`); process.exit(1); }
console.log('calendar time: all checks pass');
