// The current time as reactive state: what is shown relative to today reads it here, never a value
// cached at start. It ticks every minute, at local midnight, and whenever the window is shown or
// focused again, so a machine waking from sleep is right at once.
import { nextLocalMidnight } from '$lib/calendarTime';

let now = $state(new Date());
let minuteTimer: ReturnType<typeof setTimeout> | undefined;
let midnightTimer: ReturnType<typeof setTimeout> | undefined;
let started = false;

function schedule(from: Date) {
  clearTimeout(minuteTimer);
  clearTimeout(midnightTimer);
  minuteTimer = setTimeout(tick, 60_000 - (from.getSeconds() * 1000 + from.getMilliseconds()));
  midnightTimer = setTimeout(tick, nextLocalMidnight(from).getTime() - from.getTime());
}

function tick() {
  now = new Date();
  schedule(now);
}

function start() {
  if (started || typeof window === 'undefined') return;
  started = true;
  schedule(new Date());
  document.addEventListener('visibilitychange', () => { if (!document.hidden) tick(); });
  window.addEventListener('focus', tick);
}

/** The current time, updated at least every minute. */
export function clockNow(): Date {
  start();
  return now;
}

/** Today's date at local midnight. */
export function clockToday(): Date {
  const n = clockNow();
  return new Date(n.getFullYear(), n.getMonth(), n.getDate());
}
