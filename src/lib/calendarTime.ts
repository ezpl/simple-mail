// Calendar time arithmetic with no Svelte or regional dependencies, so scripts/check-calendar-time.mjs can load it.

/** End, in minutes after the start day's midnight, once the start moves from `oldStart` to `newStart`: the duration standing at that moment is kept. */
export function endAfterStartChange(oldStart: number, oldEnd: number, newStart: number): number {
  return newStart + Math.max(0, oldEnd - oldStart);
}

/** Start, in minutes after midnight, of an event dragged `deltaPx` down the time grid: snapped to `snap` minutes, end kept inside the day. */
export function draggedStartMinutes(startMinutes: number, deltaPx: number, hourHeight: number, durationMinutes: number, snap = 15): number {
  const snapped = Math.round((startMinutes + (deltaPx / hourHeight) * 60) / snap) * snap;
  return Math.max(0, Math.min(snapped, 24 * 60 - Math.max(durationMinutes, snap)));
}
