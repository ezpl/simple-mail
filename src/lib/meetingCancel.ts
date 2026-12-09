// Pure, so scripts/check-meeting-cancel.mjs can run it in Node.
import type { CalendarEvent, CalendarInvite } from '$lib/types';

const addr = (s: string | undefined) => (s ?? '').trim().toLowerCase();

/** Only someone else's meeting, cancelled by its organiser from that address, for its start when it does not repeat;
 *  removing the user's own meeting would mail its attendees. */
export function cancellationApplies(
  invite: Pick<CalendarInvite, 'organizer' | 'recurrenceId'>,
  existing: Pick<CalendarEvent, 'organizer' | 'recurrence' | 'start'>,
  fromEmail: string,
  ownAddresses: string[],
): boolean {
  const organizer = addr(existing.organizer?.email);
  if (!organizer || ownAddresses.includes(organizer)) return false;
  if (addr(invite.organizer?.email) !== organizer || addr(fromEmail) !== organizer) return false;
  const rid = invite.recurrenceId;
  if (!rid || existing.recurrence) return true;
  return new Date(rid).getTime() === existing.start.getTime();
}
