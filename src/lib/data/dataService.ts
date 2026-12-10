/**
 * dataService.ts — Bridge between the frontend and the SQLite database via Tauri IPC.
 * Falls back to in-memory mockData when running outside Tauri (e.g. `npm run dev` in browser).
 */

import type { Account, Email, Folder, Theme } from '$lib/types';
import { mockAccounts } from '$lib/data/mockData';
import { incNetwork, decNetwork, type Activity } from '$lib/networkActivity.svelte';
import { buildSearchText } from '$lib/searchQuery';
import { DEFAULT_ACCENT } from '$lib/theme';
import { invoke as rawInvoke } from '@tauri-apps/api/core';

// ── Tauri detection ─────────────────────────────────────

let invoke: ((cmd: string, args?: Record<string, unknown>) => Promise<unknown>) | null = null;

async function getInvoke() {
  if (invoke) return invoke;
  invoke = ((cmd: string, args?: Record<string, unknown>) => {
    const token = incNetwork(activityFor(cmd, args));
    return (rawInvoke(cmd, args) as Promise<unknown>).finally(() => decNetwork(token));
  }) as typeof rawInvoke;
  return invoke;
}

/** What an awaited command does on the wire, for the activity toast. Anything
 *  not named here is local database work. */
function activityFor(cmd: string, args?: Record<string, unknown>): Activity {
  const accountId = typeof args?.accountId === 'string' ? args.accountId : undefined;
  if (cmd === 'sync_mail' || cmd === 'fetch_email_body' || cmd === 'fetch_previews_around') return { kind: 'imap-fetch', accountId };
  if (cmd === 'sync_calendars') return { kind: 'caldav', accountId };
  if (cmd === 'sync_contacts') return { kind: 'carddav', accountId };
  if (cmd === 'send_email' || cmd.startsWith('respond_to_calendar_')) return { kind: 'smtp', accountId };
  if (cmd.startsWith('ai_')) return { kind: 'ai', accountId };
  return { kind: 'local', accountId };
}

function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// ── Date parsing helper ─────────────────────────────────

/** Convert ISO date strings in account data back to Date objects */
function ensureFocusedFlag(email: Email): Email {
  if (typeof email.isFocused === 'boolean') return email;
  return {
    ...email,
    // Until backend classification lands, default inbox to Focused and non-inbox as Focused.
    isFocused: true,
  };
}

function hydrateAccountDates(account: Account): Account {
  return {
    ...account,
    emails: account.emails.map((e) => ({
      ...ensureFocusedFlag(e),
      date: new Date(e.date),
      // The backend sends the search text ready-made and leaves `body` empty;
      // bodies load on open. The fallback covers the web-only mock data, which
      // carries bodies and nothing else.
      searchText: e.searchText ?? (e.body ? buildSearchText(e.body) : undefined),
    })),
    calendarEvents: account.calendarEvents.map((ev) => ({
      ...ev,
      start: new Date(ev.start),
      end: new Date(ev.end),
      changed: ev.changed?.map((c) => ({ ...c, start: new Date(c.start), end: new Date(c.end) })),
    })),
  } as unknown as Account;
}

async function hydratePersistedAccountSettings(account: Account): Promise<Account> {
  const [serverSettings, calDavSettings, cardDavSettings, signature] = await Promise.all([
    loadMailSettings(account.id),
    loadCalDavSettings(account.id),
    loadCardDavSettings(account.id),
    loadSetting(`signature:${account.id}`),
  ]);

  return {
    ...account,
    serverSettings: serverSettings ?? undefined,
    calDavSettings: calDavSettings ?? undefined,
    cardDavSettings: cardDavSettings ?? undefined,
    signature: signature ?? account.signature,
  };
}

// ── Public API ──────────────────────────────────────────

/** Load all accounts with their full nested data. */
export async function loadAccounts(): Promise<Account[]> {
  if (!isTauri()) {
    // Web-only fallback — use mock data
    return mockAccounts.map(hydrateAccountDates);
  }
  const inv = await getInvoke();
  if (!inv) return mockAccounts.map(hydrateAccountDates);

  const raw = (await inv('get_all_accounts')) as Account[];
  const hydrated = await applyHiddenCalendars(raw.map(hydrateAccountDates));
  return Promise.all(hydrated.map(hydratePersistedAccountSettings));
}

/** Load a setting by key. Returns null if not found. */
export async function loadSetting(key: string): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('get_setting', { key })) as string | null;
}

/** Persist a setting key/value pair. */
export async function saveSetting(key: string, value: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_setting', { key, value });
}

/** Load persisted theme preference. */
export async function loadTheme(): Promise<Theme> {
  const val = await loadSetting('theme');
  if (val === 'dark') return 'dark';
  if (val === 'light') return 'light';
  return 'system';
}

/** Load persisted accent color preference. */
export async function loadAccentColor(): Promise<string> {
  const val = await loadSetting('accentColor');
  return val || DEFAULT_ACCENT;
}

/** Load persisted locale, or null to auto-detect. */
export async function loadLocale(): Promise<string | null> {
  return loadSetting('locale');
}

// ── Storage quota ──────────────────────────────────────

export interface StorageInfo {
  /** Bytes free on the volume where the DB lives. */
  freeBytes: number;
  /** Body bytes stored across all emails (with a small overhead pad). */
  usedBytes: number;
  /** Configured app-wide quota; null when no limit is set. */
  quotaBytes: number | null;
  /** Floor on any quota value: 100 MB. */
  minQuotaBytes: number;
  /** Ceiling on any quota value: 50% of freeBytes (re-read at call time). */
  maxQuotaBytes: number;
  /** True iff maxQuotaBytes >= minQuotaBytes (i.e. at least 200 MB free). */
  canEnable: boolean;
}

const WEB_FALLBACK_STORAGE: StorageInfo = {
  freeBytes: 0,
  usedBytes: 0,
  quotaBytes: null,
  minQuotaBytes: 100 * 1024 * 1024,
  maxQuotaBytes: 0,
  canEnable: false,
};

export async function getStorageInfo(): Promise<StorageInfo> {
  if (!isTauri()) return WEB_FALLBACK_STORAGE;
  const inv = await getInvoke();
  if (!inv) return WEB_FALLBACK_STORAGE;
  return (await inv('get_storage_info')) as StorageInfo;
}

export async function getAccountOfflineDownload(accountId: string): Promise<boolean> {
  if (!isTauri()) return false;
  const inv = await getInvoke();
  if (!inv) return false;
  return (await inv('get_account_offline_download', { accountId })) as boolean;
}

/** Copies a saved event, whole, into any account's calendar; `move` then removes the original. Resolves the copy's id. */
export async function copyCalendarEvent(accountId: string, eventId: string, targetAccountId: string, targetCalendarId: string, move: boolean): Promise<string> {
  const inv = await getInvoke();
  if (!inv) throw new Error('Not available');
  return (await inv('copy_calendar_event', { accountId, eventId, targetAccountId, targetCalendarId, removeSource: move })) as string;
}

/** Sends an emoji reaction to a stored message; rejects with the reason it was not sent. */
export async function sendReaction(accountId: string, emailId: string, emoji: string): Promise<void> {
  const inv = await getInvoke();
  if (!inv) return;
  await inv('send_reaction', { accountId, emailId, emoji });
}

export interface OfflineDownloadStatus {
  enabled: boolean;
  totalCount: number;
  pendingCount: number;
}

export async function getOfflineDownloadStatus(accountId: string): Promise<OfflineDownloadStatus> {
  if (!isTauri()) return { enabled: false, totalCount: 0, pendingCount: 0 };
  const inv = await getInvoke();
  if (!inv) return { enabled: false, totalCount: 0, pendingCount: 0 };
  return (await inv('get_offline_download_status', { accountId })) as OfflineDownloadStatus;
}

/** Create a server folder under `parent` ("" for the top level); returns the folders and the new id. */
export async function createFolder(accountId: string, parent: string, name: string): Promise<[Folder[], string]> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) throw new Error('Folders can be created only in the desktop app');
  return (await inv('create_folder', { accountId, parent, name })) as [Folder[], string];
}

// ── Server settings ─────────────────────────────────────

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

export interface DavSettings {
  url: string;
  username: string;
  password: string;
}

export async function loadMailSettings(accountId: string): Promise<MailServerSettings | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('load_mail_settings', { accountId })) as MailServerSettings | null;
}

export async function loadCalDavSettings(accountId: string): Promise<DavSettings | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('load_caldav_settings', { accountId })) as DavSettings | null;
}

export async function loadCardDavSettings(accountId: string): Promise<DavSettings | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('load_carddav_settings', { accountId })) as DavSettings | null;
}

// ── Auto-discovery ──────────────────────────────────────

export interface ServerConfig {
  protocol: string;
  hostname: string;
  port: number;
  socketType: string;
  auth: string;
  usernameTemplate: string;
}

export interface DiscoveredConfig {
  displayName: string;
  incoming: ServerConfig[];
  outgoing: ServerConfig[];
  source: string;
}

/** Auto-discover mail server settings for an email address.
 *  Queries Mozilla ISPDB, domain autoconfig, MS Autodiscover, DNS SRV, and port probing. */
export async function discoverMailSettings(email: string): Promise<DiscoveredConfig | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('discover_mail_settings', { email })) as DiscoveredConfig;
}

// ── Sync operations ─────────────────────────────────────

export interface MailSyncResult {
  newCount: number;
  deletedCount: number;
  flagUpdates: number;
  errors: string[];
}

export interface CalSyncResult {
  newCount: number;
  updatedCount: number;
  deletedCount: number;
}

export interface ContactSyncResult {
  newCount: number;
  updatedCount: number;
  deletedCount: number;
}

/** Sync mail (IMAP) for a given account: one local folder when given, else every folder. */
export async function syncMail(accountId: string, folder?: string): Promise<MailSyncResult | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('sync_mail', { accountId, folder: folder ?? null })) as MailSyncResult;
}

/** Start or stop the IMAP IDLE watch on the account's Inbox by its inbox push setting; a change arrives as `mail:inbox-changed`. */
export async function watchInbox(accountId: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('watch_inbox', { accountId });
}

/** Sync calendars (CalDAV) for a given account. */
export async function syncCalendars(accountId: string): Promise<CalSyncResult | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('sync_calendars', { accountId })) as CalSyncResult;
}

/** Sync contacts (CardDAV) for a given account. */
export async function syncContacts(accountId: string): Promise<ContactSyncResult | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('sync_contacts', { accountId })) as ContactSyncResult;
}

// ── Send email ──────────────────────────────────────────

export interface OutboundEmail {
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  bodyHtml: string;
  attachments: { name: string; path: string }[];
  replyToEmailId?: string | null;
}

/** Flush the outbox queue (retry pending sends). */
export async function flushOutbox(accountId: string): Promise<number> {
  if (!isTauri()) return 0;
  const inv = await getInvoke();
  if (!inv) return 0;
  return (await inv('flush_outbox', { accountId })) as number;
}

/** A message in the local Outbox, not yet accepted by the server. */
export interface OutboxEntry {
  id: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  bodyHtml: string;
  attachments: { name: string; path: string }[];
  status: 'pending' | 'sending' | 'failed';
  error: string | null;
  createdAt: string;
  replyToEmailId: string | null;
}

export async function listOutbox(accountId: string): Promise<OutboxEntry[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_outbox', { accountId })) as OutboxEntry[];
}

export async function retryOutboxMessage(id: string): Promise<void> {
  const inv = await getInvoke();
  if (inv) await inv('retry_outbox_message', { id });
}

/** Queue a message to be sent after `delaySecs`; returns its Outbox id. */
export async function queueDelayedEmail(accountId: string, email: OutboundEmail, delaySecs: number): Promise<string> {
  const inv = await getInvoke();
  if (!inv) throw new Error('No backend');
  return (await inv('queue_delayed_email', { accountId, email, delaySecs })) as string;
}

/** Make a delayed message due `delaySecs` from now; 0 lets the next flush send it. */
export async function rescheduleOutboxMessage(id: string, delaySecs: number): Promise<void> {
  const inv = await getInvoke();
  if (inv) await inv('reschedule_outbox_message', { id, delaySecs });
}

/** `keepFiles` keeps the attachment copies for a composer reopening the message. */
export async function deleteOutboxMessage(id: string, keepFiles: boolean): Promise<void> {
  const inv = await getInvoke();
  if (inv) await inv('delete_outbox_message', { id, keepFiles });
}

// ── Fetch email body on demand ──────────────────────────

/** Fetch the full HTML body of an email (lazy-loaded from IMAP). */
export async function fetchEmailBody(accountId: string, emailId: string): Promise<{ body: string; preview: string; authResults?: string; hasAttachment?: boolean; attachments?: import('$lib/types').Attachment[] } | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('fetch_email_body', { accountId, emailId })) as { body: string; preview: string; authResults?: string; hasAttachment?: boolean; attachments?: import('$lib/types').Attachment[] };
}

/** Open an attachment using the system default application. */
export async function openAttachment(accountId: string, emailId: string, attachmentIndex: number): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('open_attachment', { accountId, emailId, attachmentIndex });
}

/** Put an attachment on the clipboard as a file, to paste into Explorer or another program. */
export async function copyAttachment(accountId: string, emailId: string, attachmentIndex: number): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('copy_attachment', { accountId, emailId, attachmentIndex });
}

/** Open a draft's attachment (a local file recorded in its draftData) using
 * the system default application. */
export async function openDraftAttachment(accountId: string, emailId: string, attachmentIndex: number): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('open_draft_attachment', { accountId, emailId, attachmentIndex });
}

/** Save an attachment to a user-specified file path. */
export async function saveAttachment(accountId: string, emailId: string, attachmentIndex: number, savePath: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('save_attachment', { accountId, emailId, attachmentIndex, savePath });
}

/** An attachment's bytes for the in-app preview; refused for types that can run code. */
export async function attachmentContent(accountId: string, emailId: string, attachmentIndex: number): Promise<ArrayBuffer> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) throw new Error('Attachments can be shown only in the desktop app');
  return (await inv('attachment_content', { accountId, emailId, attachmentIndex })) as ArrayBuffer;
}

/** Save every attachment of a message into `dir`; returns how many were saved. */
export async function saveAllAttachments(accountId: string, emailId: string, dir: string): Promise<number> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return 0;
  return (await inv('save_all_attachments', { accountId, emailId, dir })) as number;
}

/** Parse an .ics attachment for review. Nothing is written to the calendar —
 *  importing is a separate save the user confirms. */
export async function previewCalendarAttachment(
  accountId: string,
  emailId: string,
  attachmentIndex: number,
): Promise<import('$lib/types').CalendarInvite | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('preview_calendar_attachment', { accountId, emailId, attachmentIndex })) as import('$lib/types').CalendarInvite;
}

/** Inbox messages of a login already looked at for a meeting request to file. */
export async function filedMeetingRequests(accountId: string): Promise<string[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('filed_meeting_requests', { accountId })) as string[];
}

/** Record messages as looked at, so a meeting removed or declined later is not filed again. */
export async function markMeetingRequestsFiled(accountId: string, emailIds: string[]): Promise<void> {
  if (!isTauri() || emailIds.length === 0) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('mark_meeting_requests_filed', { accountId, emailIds });
}

/** A sender's newest stored bodies to learn their signature from, or the tail already learned from them. */
export async function senderSignatureInputs(address: string): Promise<{ basis: string; cached: string | null; bodies: string[] } | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('sender_signature_inputs', { address })) as { basis: string; cached: string | null; bodies: string[] };
}

/** Keep the tail learned for a sender from the messages named by `basis`. */
export async function storeSenderSignature(address: string, basis: string, tail: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('store_sender_signature', { address, basis, tail });
}

/** RSVP to a meeting invitation. Sends an iTIP reply to the organiser the
 *  moment it is called; returns the address it went to. */
export async function respondToCalendarInvite(
  accountId: string,
  emailId: string,
  attachmentIndex: number,
  response: 'accepted' | 'declined' | 'tentative',
  comment = '',
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('respond_to_calendar_invite', { accountId, emailId, attachmentIndex, response, comment })) as string;
}

/** Show a followed meeting as free on its calendar server. */
export async function markEventFree(accountId: string, uid: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  await inv?.('mark_event_free', { accountId, uid });
}

/** Change the answer to a meeting already in the calendar: mails the
 *  organiser an iTIP reply when called; returns the address it went to. */
export async function respondToCalendarEvent(
  accountId: string,
  eventId: string,
  response: 'accepted' | 'declined' | 'tentative',
  comment = '',
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('respond_to_calendar_event', { accountId, eventId, response, comment })) as string;
}

type Invites = import('$lib/types').CalendarInvite[];

/** Every event in an iCalendar file on disk, for the import list. Throws a plain-language message for an unreadable file. */
export async function readCalendarFile(path: string): Promise<Invites> {
  const inv = await getInvoke();
  return (await inv('read_calendar_file', { path })) as Invites;
}

/** Every event in an .ics attachment, for the import list. */
export async function readCalendarAttachment(accountId: string, emailId: string, attachmentIndex: number): Promise<Invites> {
  const inv = await getInvoke();
  return (await inv('read_calendar_attachment', { accountId, emailId, attachmentIndex })) as Invites;
}

/** The .ics file the app was started with (file association), if any. */
export async function launchCalendarFile(): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  return (await inv('launch_calendar_file')) as string | null;
}

// Hidden calendar ids per account: a calendar not listed is visible, so new ones show.

const HIDDEN_CALENDARS_KEY = 'calendar.hiddenCalendars';
let hiddenCalendars: Record<string, string[]> = {};

async function applyHiddenCalendars(accounts: Account[]): Promise<Account[]> {
  try {
    hiddenCalendars = JSON.parse((await loadSetting(HIDDEN_CALENDARS_KEY)) || '{}');
  } catch {
    hiddenCalendars = {};
  }
  return accounts.map(withHiddenCalendars);
}

function withHiddenCalendars(a: Account): Account {
  const hidden = new Set(hiddenCalendars[a.id] ?? []);
  return { ...a, calendarCategories: a.calendarCategories.map((c) => ({ ...c, visible: !hidden.has(c.id) })) };
}

/** An account row as the backend echoes it, given real dates and the stored hidden calendars. */
export function hydrateEchoedAccount(account: Account): Account {
  return withHiddenCalendars(hydrateAccountDates(account));
}

/** Store which of an account's calendars are hidden. */
export async function saveHiddenCalendars(accountId: string, categories: { id: string; visible: boolean }[]): Promise<void> {
  hiddenCalendars = { ...hiddenCalendars, [accountId]: categories.filter((c) => !c.visible).map((c) => c.id) };
  await saveSetting(HIDDEN_CALENDARS_KEY, JSON.stringify(hiddenCalendars));
}

/** The calendar an import was last saved to, by calendar id. */
export async function loadLastImportCalendar(): Promise<string | null> {
  return loadSetting('calendar.lastImportCalendar');
}

export async function saveLastImportCalendar(calendarId: string): Promise<void> {
  await saveSetting('calendar.lastImportCalendar', calendarId);
}

// ── Connection tests ────────────────────────────────────

export async function testImapConnection(settings: MailServerSettings): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('test_imap_connection', { settings });
}

/** The Windows user's display name, or an empty string when there is none. */
export async function userDisplayName(): Promise<string> {
  if (!isTauri()) return '';
  const inv = await getInvoke();
  if (!inv) return '';
  return ((await inv('user_display_name')) as string) ?? '';
}

export async function testSmtpConnection(settings: MailServerSettings): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('test_smtp_connection', { settings });
}

/** Marks a password field that holds a Google sign-in instead of a password. */
export const GOOGLE_TOKEN_PREFIX = 'google-oauth:';

// ── Sender rules and the AI overview ──

/** What a recorded sender choice changed, enough to undo it. */
export type SenderChoiceUndo = { sender: string; previous: { priority: string; junk: string } | null; correctionId: string }[];

/** Remember Move to Priority/Regular, Junk or Not junk as a rule for each sender. */
export async function recordSenderChoice(accountId: string, senders: string[], choice: 'priority' | 'regular' | 'junk' | 'not_junk'): Promise<SenderChoiceUndo> {
  if (!isTauri() || senders.length === 0) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('record_sender_choice', { accountId, senders, choice })) as SenderChoiceUndo;
}

export async function undoSenderChoice(accountId: string, undo: SenderChoiceUndo): Promise<void> {
  if (!isTauri() || undo.length === 0) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('undo_sender_choice', { accountId, undo });
}

export interface SenderRule { id: string; accountEmail: string; sender: string; priority: string; junk: string }

export async function listSenderRules(): Promise<SenderRule[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_sender_rules')) as SenderRule[];
}

export async function removeSenderRule(id: string): Promise<void> {
  const inv = await getInvoke();
  if (!inv) return;
  await inv('remove_sender_rule', { id });
}

export interface AiOverview {
  status: { ranAt: string; accountEmail: string; judged: number; failed: number; lastError: string; lastErrorAt: string } | null;
  recent: { classifiedAt: string; sender: string; subject: string; action: string; source: string; folder: string; model: string }[];
}

export async function getAiOverview(): Promise<AiOverview> {
  if (!isTauri()) return { status: null, recent: [] };
  const inv = await getInvoke();
  if (!inv) return { status: null, recent: [] };
  return (await inv('ai_overview')) as AiOverview;
}

/** True when a Google client is configured on this computer. */
export async function googleSignInAvailable(): Promise<boolean> {
  if (!isTauri()) return false;
  const inv = await getInvoke();
  if (!inv) return false;
  return (await inv('google_sign_in_available')) as boolean;
}

/** Open Google's sign-in in the browser; resolves to the value for the password fields and Gmail's display name. */
export async function googleSignIn(loginHint: string): Promise<{ token: string; name: string }> {
  const inv = await getInvoke();
  const [token, name] = (await inv('google_sign_in', { loginHint })) as [string, string];
  return { token, name };
}

export interface ServerCalendar {
  url: string;
  displayName: string;
  color: string;
}

/** The calendars on a CalDAV server, fetched without storing anything. */
export async function listCalDavCalendars(url: string, username: string, password: string): Promise<ServerCalendar[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_caldav_calendars', { url, username, password })) as ServerCalendar[];
}

/** What the search found for one service on a calendar and contacts server. */
export interface DavFound {
  status: 'found' | 'notFound' | 'signInFailed';
  url: string;
}

/** Find a server's calendar and contacts addresses from its address and one login; only that host is contacted. */
export async function discoverDavServices(server: string, username: string, password: string): Promise<{ calendar: DavFound; contacts: DavFound }> {
  const inv = isTauri() ? await getInvoke() : null;
  if (!inv) return { calendar: { status: 'notFound', url: '' }, contacts: { status: 'notFound', url: '' } };
  return (await inv('discover_dav_services', { server, username, password })) as { calendar: DavFound; contacts: DavFound };
}

/** Store which server calendars are shown; unpicked ones stay hidden after sync. */
export async function setCalDavCalendarChoice(accountId: string, calendars: (ServerCalendar & { visible: boolean })[]): Promise<void> {
  // The calendar view shows what the hidden list leaves out, so the choice is written there.
  try {
    hiddenCalendars = JSON.parse((await loadSetting(HIDDEN_CALENDARS_KEY)) || '{}');
  } catch {
    /* keep the list loaded with the accounts */
  }
  const chosen = new Set(calendars.map((c) => c.url));
  const kept = (hiddenCalendars[accountId] ?? []).filter((id) => !chosen.has(id));
  hiddenCalendars = { ...hiddenCalendars, [accountId]: [...kept, ...calendars.filter((c) => !c.visible).map((c) => c.url)] };
  await saveSetting(HIDDEN_CALENDARS_KEY, JSON.stringify(hiddenCalendars));
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_caldav_calendar_choice', { accountId, calendars });
}

// ── DAV server ──────────────────────────────────────────

/** Get the address the DAV server is listening on, or null if not running. */
export async function getDavServerStatus(): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('get_dav_server_status')) as string | null;
}

/** List all DAV server users as [email, accountId] tuples. */
export async function listDavUsers(): Promise<[string, string][]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_dav_users')) as [string, string][];
}

// ── Contact Lists ──────────────────────────────────────

import type { ContactList } from '$lib/types';

/** Get all contact lists with members for an account. */
export interface AddressBook {
  url: string;
  name: string;
  readOnly: boolean;
}

/** The address books an account shows. */
export async function listAddressBooks(accountId: string): Promise<AddressBook[]> {
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_address_books', { accountId })) as AddressBook[];
}

export async function getContactLists(accountId: string): Promise<ContactList[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('get_contact_lists', { accountId })) as ContactList[];
}

// ── Ignored (Muted) Addresses ─────────────────────────────

/** Add an email address to the ignored/muted list. */
export async function addIgnoredAddress(email: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('add_ignored_address', { email });
}

/** Remove an email address from the ignored/muted list. */
export async function removeIgnoredAddress(email: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('remove_ignored_address', { email });
}

/** Get all ignored/muted email addresses. */
export async function getIgnoredAddresses(): Promise<string[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('get_ignored_addresses')) as string[];
}

// ── Sender Blocklist ──────────────────────────────────────

/** Add a sender to the blocklist (block or allow). */
export async function addToSenderBlocklist(accountId: string, email: string, listType: string = 'block'): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('add_to_sender_blocklist', { accountId, email, listType });
}

/** Remove a sender from the blocklist. */
export async function removeFromSenderBlocklist(accountId: string, email: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('remove_from_sender_blocklist', { accountId, email });
}

/** Leave the list a message came from. Resolves to a web address to open when the list offers only that. */
export async function unsubscribe(accountId: string, emailId: string): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('unsubscribe', { accountId, emailId })) as string | null;
}

/** An event the AI service finds in an opened message (calendar_suggest.rs). */
export interface CalendarSuggestion {
  kind: string;
  /** With the references in brackets. */
  title: string;
  /** Local "YYYY-MM-DDTHH:MM", or "YYYY-MM-DD" for a whole day. */
  start: string;
  end: string;
  allDay: boolean;
  place: string;
  references: string[];
  /** The target calendar, "account|calendar". */
  calendarKey: string;
  matchKind: 'none' | 'sure' | 'uncertain';
  eventId: string;
  /** The message's further events, such as a return journey. */
  more: CalendarSuggestion[];
}

export interface LinkedMail {
  emailId: string;
  accountId: string;
  subject: string;
  from: string;
  date: string;
  attachments: { index: number; filename: string }[];
}

export async function calendarSuggestion(accountId: string, emailId: string): Promise<CalendarSuggestion | null> {
  const inv = isTauri() ? await getInvoke() : null;
  if (!inv) return null;
  return (await inv('calendar_suggestion', { accountId, emailId })) as CalendarSuggestion | null;
}

/** One event from the selected messages and their PDF text, by the AI service. Rejects with why not. */
export async function calendarFromMessages(messages: { accountId: string; emailId: string }[]): Promise<CalendarSuggestion> {
  const inv = isTauri() ? await getInvoke() : null;
  if (!inv) throw new Error('Not available');
  return (await inv('calendar_from_messages', { messages })) as CalendarSuggestion;
}

/** Link a mail and its tickets to an event; resolves to the title with the mail's references appended. */
export async function linkMailToEvent(eventId: string, accountId: string, emailId: string, title: string): Promise<string> {
  const inv = isTauri() ? await getInvoke() : null;
  if (!inv) return title;
  return (await inv('link_mail_to_event', { eventId, accountId, emailId, title })) as string;
}

export async function eventLinkedMail(eventId: string): Promise<LinkedMail[]> {
  const inv = isTauri() ? await getInvoke() : null;
  if (!inv) return [];
  return (await inv('event_linked_mail', { eventId })) as LinkedMail[];
}

/** Who an unsubscribe for the message reaches: a web host or a mail address. */
export async function unsubscribeTarget(emailId: string): Promise<string> {
  if (!isTauri()) return '';
  const inv = await getInvoke();
  if (!inv) return '';
  return (await inv('unsubscribe_target', { emailId })) as string;
}

/** The server mailboxes an account's standard folders can be chosen from, as [server name, label]; the role to
 * the chosen server name; and the role to what automatic detection gives. */
export interface StandardFolderChoices {
  mailboxes: [string, string][];
  chosen: Record<string, string>;
  automatic: Record<string, string>;
}

export async function standardFolderChoices(accountId: string): Promise<StandardFolderChoices | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('standard_folder_choices', { accountId })) as StandardFolderChoices;
}

/** Choose the server mailbox for a standard folder role, or null for automatic. */
export async function setStandardFolder(accountId: string, role: string, mailbox: string | null): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_standard_folder', { accountId, role, mailbox });
}

/** Move a folder under `parent` ("" for the top level) and/or rename it; returns the folders and its new id. */
export async function relocateFolder(accountId: string, folderId: string, parent: string, name: string): Promise<[Folder[], string]> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) throw new Error('Folders can be changed only in the desktop app');
  return (await inv('relocate_folder', { accountId, folderId, parent, name })) as [Folder[], string];
}

/** Delete a folder, its subfolders and their messages on the server; returns the folders. */
export async function deleteFolder(accountId: string, folderId: string): Promise<Folder[]> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) throw new Error('Folders can be deleted only in the desktop app');
  return (await inv('delete_folder', { accountId, folderId })) as Folder[];
}

/** Move many messages in batched server commands; rejects when the server refuses. */
export async function moveEmails(accountId: string, emailIds: string[], targetFolder: string): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('move_emails', { accountId, emailIds, targetFolder });
}

/** Move messages to a folder of another account; rejects when either server refuses. */
export async function moveEmailsToAccount(accountId: string, emailIds: string[], targetAccountId: string, targetFolder: string): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('move_emails_to_account', { accountId, emailIds, targetAccountId, targetFolder });
}

/** Delete many messages; mail already in Deleted, or `permanent`, goes for good and needs `confirmed`. */
export async function deleteEmails(accountId: string, emailIds: string[], permanent: boolean, confirmed: boolean): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('delete_emails', { accountId, emailIds, permanent, confirmed });
}

/** Every message in one folder marked read, on the server with one command. Rejects when the server refuses. */
export async function markFolderRead(accountId: string, folder: string): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('mark_folder_read', { accountId, folder });
}

/** Mark many messages read or unread with one server command per folder. */
export async function setReadMany(accountId: string, emailIds: string[], read: boolean): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('set_read_many', { accountId, emailIds, read });
}

// ── Mail rules ──────────────────────────────────────────

export interface MailRule {
  id: string;
  position: number;
  enabled: boolean;
  /** An account id; '' for every account. */
  accountId: string;
  name: string;
  fromContains: string;
  toContains: string;
  subjectContains: string;
  /** A criterion in plain words, judged by the AI service; '' for none. */
  aiCriterion: string;
  action: 'move' | 'delete' | 'junk';
  targetFolder: string;
  markRead: boolean;
}

export interface MailRuleSuggestion { accountId: string; sender: string; folder: string }

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const inv = await getInvoke();
  return (await inv(cmd, args)) as T;
}

export async function listMailRules(): Promise<{ rules: MailRule[]; aiAvailable: boolean }> {
  if (!isTauri()) return { rules: [], aiAvailable: false };
  return call('list_mail_rules');
}
export const saveMailRule = (rule: MailRule) => call<string>('save_mail_rule', { rule });
export const removeMailRule = (id: string) => call<void>('remove_mail_rule', { id });
export const reorderMailRules = (ids: string[]) => call<void>('reorder_mail_rules', { ids });
export const setMailRuleEnabled = (id: string, enabled: boolean) => call<void>('set_mail_rule_enabled', { id, enabled });
/** How many Inbox messages the rule would move now; nothing moves. */
/** The ids of the Inbox messages a rule would move now; a plain-words rule asks the AI service. */
export const previewMailRule = (id: string) => call<string[]>('preview_mail_rule', { id });
export const runMailRule = (id: string, emailIds: string[]) => call<number>('run_mail_rule', { id, emailIds });
export async function mailRuleSuggestion(accountId: string): Promise<MailRuleSuggestion | null> {
  if (!isTauri()) return null;
  return call('mail_rule_suggestion', { accountId });
}
export const dismissMailRuleSuggestion = (s: MailRuleSuggestion) => call<void>('dismiss_mail_rule_suggestion', { ...s });
