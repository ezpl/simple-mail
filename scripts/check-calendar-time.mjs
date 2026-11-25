/**
 * check-calendar-time.mjs — assert the calendar's time arithmetic, where a slip saves an appointment at the wrong time.
 *
 *   node scripts/check-calendar-time.mjs
 *
 * Exits non-zero on any failure.
 */

import { draggedStartMinutes, endAfterStartChange } from '../src/lib/calendarTime.ts';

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

// Changing the start keeps the duration; the end may pass midnight into the next day.
check('start later keeps an hour', endAfterStartChange(540, 600, 630), 690);
check('start earlier keeps an hour', endAfterStartChange(540, 600, 480), 540);
check('end passes midnight', endAfterStartChange(1320, 1410, 1410), 1500);
check('multi-day span kept', endAfterStartChange(600, 600 + 1440, 660), 660 + 1440);

if (failed) { console.error(`${failed} failed`); process.exit(1); }
console.log('calendar time: all checks pass');
