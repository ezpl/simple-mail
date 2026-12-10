export interface Contact {
  name: string;
  email: string;
  initials: string;
  color: string;
  photoUrl?: string;
}

export type ContactEmailLabel = 'home' | 'work' | 'other';
export type ContactPhoneLabel = 'home' | 'work' | 'cell' | 'other';
export type ContactAddressLabel = 'home' | 'work' | 'other';
export type ContactPhoneSubtype = 'voice' | 'text' | 'fax' | 'video' | 'pager';

export interface ContactEmailEntry {
  email: string;
  label: ContactEmailLabel | string;
  isDefault: boolean;
}

export interface ContactPhoneEntry {
  number: string;
  label: ContactPhoneLabel | string;
  subtypes: (ContactPhoneSubtype | string)[];
  isDefault: boolean;
}

export interface ContactAddressEntry {
  street: string;
  city: string;
  region: string;
  postalCode: string;
  country: string;
  label: ContactAddressLabel | string;
  isDefault: boolean;
}

export interface FullContact extends Contact {
  id: string;
  firstName?: string;
  lastName?: string;
  middleName?: string;
  prefix?: string;
  suffix?: string;
  organization?: string;
  emails: ContactEmailEntry[];
  phones: ContactPhoneEntry[];
  addresses: ContactAddressEntry[];
  jobTitle?: string;
  department?: string;
  birthday?: string;
  notes?: string;
  isFavorite: boolean;
  photoUrl?: string;
  /** ISO-ish timestamp from vCard REV (e.g. 20140301T221110Z). */
  rev?: string;
  isReadOnly?: boolean;
  /** The address book holding the contact; '' for one kept only on this computer. */
  book?: string;
}

export interface Attachment {
  index: number;
  filename: string;
  mimeType: string;
  size: number;
}

export interface AiVerdict {
  /** 'junk' | 'priority' | 'regular' | 'none' | '' */
  action: string;
  isJunk: boolean;
  isPriority: boolean;
  pSpam?: number | null;
  pPhishing?: number | null;
  pPriority?: number | null;
  model: string;
}

export interface Email {
  id: string;
  from: Contact;
  to: Contact[];
  cc?: Contact[];
  subject: string;
  preview: string;
  body: string;
  /** Lowercased, HTML-stripped body text cached for free-text search. Populated when body is fetched; absent until then. */
  searchText?: string;
  date: Date;
  isRead: boolean;
  isStarred: boolean;
  /** The flag is marked complete; `isStarred` is the flag itself. */
  isCompleted?: boolean;
  isPinned: boolean;
  hasAttachment: boolean;
  attachments?: Attachment[];
  folder: string;
  /** User folders (Gmail labels) holding a copy besides `folder`; the message is listed there too. */
  labelFolders?: string[];
  /** Inbox priority bucket (true = Priority, false = Regular). */
  isFocused?: boolean;
  replyTo?: string;
  /** A reply cannot reach anyone (no-reply address, or a very confident model
   * verdict). Reply / Reply All are disabled; Forward stays available. */
  noReply?: boolean;
  messageId?: string;
  /** `<id>` of the message this one answers. */
  inReplyTo?: string;
  /** Reactions received on this message; the reaction mails are not listed. */
  reactions?: { emoji: string; name: string; email: string }[];
  /** References header: space-separated `<id>` tokens, oldest first. */
  references?: string;
  /** Microsoft Thread-Index header (base64); its first 22 bytes name the conversation. */
  threadIndex?: string;
  /** The message names a List-Unsubscribe target. */
  canUnsubscribe?: boolean;
  /** SPF/DKIM/DMARC authentication results, e.g. "spf=pass dkim=pass dmarc=pass" */
  authResults?: string;
  /** Whether the email has been replied to (\Answered IMAP flag). */
  isReplied?: boolean;
  /** ISO timestamp of when the reply was sent (only set for replies sent from this app). */
  repliedAt?: string;
  /** Compose state stored for draft emails so they can be reopened in ComposePane */
  draftData?: ComposeDraft;
  /** What decided the Priority value: 'manual', 'sender_priority', 'ai_regular', 'contact', … */
  focusSource?: string;
  /** The stored AI verdict, when the message was judged. */
  aiVerdict?: AiVerdict;
  /** The sender's rule, when one exists: priority 'priority' | 'regular' | '', junk 'junk' | 'not_junk' | ''. */
  senderRule?: { priority: string; junk: string };
  /** Moved here automatically: 'rule', 'ai_rule' (a rule in plain words) or 'ai_code' (an expired one-time code). */
  autoMoved?: string;
  /** True while the email is being sent in the background (hidden from the drafts list). */
  isSending?: boolean;
  /** User-visible labels (currently Gmail X-GM-LABELS sans internal markers). */
  labels?: string[];
  /** Lowercased addresses of the Outlook @-mentions in the body; known once the body has been fetched. */
  mentions?: string[];
}

export interface Folder {
  id: string;
  name: string;
  icon: string;
  isFavorite: boolean;
  /** Parent folder id for a server subfolder. */
  parentId?: string;
  /** False for a tree node that holds no mail (IMAP \Noselect). */
  selectable?: boolean;
  /** Outline colour of the folder's icon, chosen by the user. */
  colour?: string;
}

export interface EventAttendee {
  name: string;
  email: string;
  initials: string;
  color: string;
  role: 'required' | 'optional';
  /** The attendee's answer as an iCalendar PARTSTAT: 'ACCEPTED', 'TENTATIVE', 'DECLINED', 'NEEDS-ACTION' or 'DELEGATED'. */
  status?: string;
}

export interface EventRecurrence {
  freq: 'daily' | 'weekly' | 'monthly' | 'yearly';
  interval: number;
  endDate?: string;  // ISO date string e.g. "2026-12-31"
  byDay?: string;    // monthly-by-weekday: e.g. "3TU" (3rd Tuesday), "-1MO" (last Monday)
  exdates?: string[]; // exception dates (deleted occurrences), e.g. ["2026-04-15"]
}

export interface CalendarEvent {
  id: string;
  title: string;
  start: Date;
  end: Date;
  color: string;
  location?: string;
  description?: string;
  isAllDay: boolean;
  calendarId: string;
  calendarName: string;
  attendees?: EventAttendee[];
  recurrence?: EventRecurrence;
  isOnlineMeeting?: boolean;
  meetingUrl?: string;
  alertMinutes?: number;     // minutes before event to alert; 0 = at time; undefined = no alert
  /** Who organised the meeting, when it came with one. */
  organizer?: EventAttendee;
  /** iCalendar UID, when known and different from `id`. */
  uid?: string;
  /** The organiser's IANA time zone, which the times of a recurring meeting follow. */
  sourceTzid?: string;
  /** Occurrences of the series changed on the server: shown at their changed time, not on `date`. Never saved. */
  changed?: { date: string; start: Date; end: Date; title: string; location?: string }[];
}

/**
 * A calendar invitation parsed out of an `.ics` attachment, shown for review
 * before the user decides whether to import it into the calendar.
 */
export interface CalendarInvite {
  /** iCalendar UID, carried into the imported event. */
  uid: string;
  /** iTIP METHOD: 'REQUEST' | 'CANCEL' | 'REPLY' | 'PUBLISH' | '' when absent. */
  method: string;
  title: string;
  /** Local-time or UTC ISO string, as written in the invitation. */
  start: string;
  end: string;
  isAllDay: boolean;
  location?: string;
  description?: string;
  organizer?: EventAttendee;
  attendees: EventAttendee[];
  recurrence?: EventRecurrence;
  alertMinutes?: number;
  /** The zone the organiser wrote the times in, when the file names one.
   *  `start`/`end` are already converted to UTC; this only labels them. */
  sourceTzid?: string;
  /** Attachment filename, so the preview can offer Save As… under it. */
  filename: string;
  /** Why this event cannot be imported, or null. */
  problem?: string | null;
  /** The file also changes single occurrences of this series; those changes are not imported. */
  hasChangedOccurrences?: boolean;
  /** The occurrence this invitation changes or cancels, when it is about one occurrence of a series. */
  recurrenceId?: string | null;
  /** The invitation's SEQUENCE. */
  sequence?: number;
  /** The invitation's DTSTAMP, which orders two copies of one SEQUENCE. */
  dtstamp?: string | null;
}

export interface CalendarCategory {
  id: string;
  name: string;
  color: string;
  visible: boolean;
  group: 'my' | 'other';
  /** The server's default calendar, where meeting requests are filed at sync. */
  isDefault?: boolean;
  /** The server refuses new or changed events. */
  readOnly?: boolean;
  /** The account that owns the calendar, set where several accounts are shown together. */
  accountId?: string;
}

/** An account's address books in the Contacts view, under its header where there are several accounts. */
export interface BookGroup {
  group: AccountGroup | null;
  accountId: string;
  /** `url` is '' for contacts kept only on this computer. */
  books: { url: string; name: string; visible: boolean }[];
}

/** An account's header above its lists where several accounts are shown together. */
export interface AccountGroup {
  id: string;
  label: string;
  /** The name alone, without the address. */
  name: string;
  email: string;
  color: string;
  initials: string;
  avatarUrl?: string;
}

/** What a sidebar's account headers do: collapse the account's lists, and open Settings on it. */
export interface AccountHeadActions {
  collapsed(id: string): boolean;
  onToggle(id: string): void;
  onManage(id: string): void;
}

export interface MailServerSettings {
  protocol: 'imap' | 'pop3';
  incomingServer: string;
  incomingPort: number;
  incomingUsername: string;
  incomingPassword: string;
  incomingSecurity: 'ssl' | 'tls' | 'none';
  smtpServer: string;
  smtpPort: number;
  smtpUsername: string;
  smtpPassword: string;
  smtpSecurity: 'ssl' | 'tls' | 'none';
  syncIntervalMinutes: number;
  inboxPush: boolean;
  /** The server advertised IDLE at the last sync; set by the backend alone. */
  idleSupported?: boolean;
}

export interface CalDavSettings {
  url: string;
  username: string;
  password: string;
}

export interface CardDavSettings {
  url: string;
  username: string;
  password: string;
}

/** Global LLM config as returned by get_ai_config — never includes the key. */
export interface AiConfigView {
  enabled: boolean;
  baseUrl: string;
  hasKey: boolean;
  classifyModel: string;
  draftModel: string;
  maxTokens: number;
  temperature: number;
  decisionBaseUrl: string;
  hasDecisionKey: boolean;
  decisionModel: string;
}

/** Global LLM config sent to set_ai_config / test_ai_config. An empty apiKey
 * preserves the stored key (the UI never receives the real key). */
export interface AiConfigInput {
  enabled: boolean;
  baseUrl: string;
  apiKey: string;
  classifyModel: string;
  draftModel: string;
  maxTokens: number;
  temperature: number;
  /** Decision model (TypeSafe Jev protocol). Empty base URL = unset. */
  decisionBaseUrl: string;
  /** Same keep-on-empty contract as apiKey. */
  decisionApiKey: string;
  decisionModel: string;
}

/** Per-account AI feature toggles (all default off). */
export interface AccountAiFeatures {
  junkFilter: boolean;
  priorityDetect: boolean;
  externalAccess: boolean;
  replyDetect: boolean;
}

export interface Account {
  id: string;
  name: string;
  alias?: string;
  email: string;
  initials: string;
  color: string;
  avatarUrl?: string;
  /**
   * The login (credential set) this account is a view onto. Several accounts
   * share one when several addresses are delivered to the same server account;
   * their mail is fetched and stored once, under this id. Sync loops must
   * iterate unique logins rather than accounts.
   */
  loginId?: string;
  /**
   * Show only mail addressed to `email`, rather than everything on the login.
   * A pure read-time filter — toggling it needs no re-sync.
   */
  isMailbox?: boolean;
  folders: Folder[];
  emails: Email[];
  calendarEvents: CalendarEvent[];
  calendarCategories: CalendarCategory[];
  contacts: FullContact[];
  serverSettings?: MailServerSettings;
  calDavSettings?: CalDavSettings;
  cardDavSettings?: CardDavSettings;
  signature?: string;
}

export interface RecipientSuggestion {
  name: string;
  email: string;
  initials: string;
  color: string;
  photoUrl?: string;
  isFavorite: boolean;
  source: 'contact' | 'sender' | 'list';
  listId?: string;
}

export interface ContactListMember {
  name: string;
  email: string;
}

export interface ContactList {
  id: string;
  name: string;
  members: ContactListMember[];
  /** The owning account, where several accounts are shown together. */
  accountId?: string;
}

/** Which window controls this environment expects the app to draw — see
 *  `src-tauri/src/chrome.rs`. A tiling compositor implements neither minimize
 *  nor maximize, so drawing those buttons there would draw buttons that do
 *  nothing. */
export interface WindowChrome {
  controls: boolean;
  minimize: boolean;
  maximize: boolean;
  /** Leave the left of the bar clear for the platform's own controls. */
  trafficLightInset: boolean;
}

export type NavItem = 'mail' | 'calendar' | 'contacts' | 'tasks';

/** The sections in the order the navigation rail shows them; Ctrl+1 opens the first. */
export const NAV_ITEMS: NavItem[] = ['mail', 'calendar', 'contacts', 'tasks'];
export type CalendarViewMode = 'day' | 'week' | 'month';
export type ComposeMode = 'new' | 'reply' | 'replyAll' | 'forward';
export type Theme = 'light' | 'dark' | 'system';

export interface ComposeDraft {
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  body: string;
  showCc: boolean;
  showBcc: boolean;
  attachments: { name: string; path: string; size: number }[];
}
