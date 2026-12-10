// The flag of a message, as in Outlook: none, flagged (IMAP \Flagged, the Gmail star) or completed.

import type { Email } from '$lib/types';

export type FlagState = 'none' | 'flagged' | 'completed';

export const flagOf = (e: Pick<Email, 'isStarred' | 'isCompleted'>): FlagState =>
  e.isStarred ? 'flagged' : e.isCompleted ? 'completed' : 'none';

/** A click on the flag: none, flagged, completed, none again. */
export const NEXT_FLAG: Record<FlagState, FlagState> = { none: 'flagged', flagged: 'completed', completed: 'none' };

/** The string key naming what a click on the flag does next. */
export const flagActionKey = (e: Pick<Email, 'isStarred' | 'isCompleted'>) =>
  ({ none: 'messageList.star', flagged: 'messageList.complete', completed: 'messageList.unstar' })[flagOf(e)];
