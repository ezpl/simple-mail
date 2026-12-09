/**
 * dataService.ts — Bridge between the frontend and the SQLite database via Tauri IPC.
 * Falls back to in-memory mockData when running outside Tauri (e.g. `npm run dev` in browser).
 */

import type { Account, Email, Folder, Theme } from '$lib/types';
import { mockAccounts } from '$lib/data/mockData';
import { incNetwork, decNetwork, type Activity } from '$lib/networkActivity.svelte';
import { buildSearchText } from '$lib/searchQuery';
import { DEFAULT_ACCENT_ID } from '$lib/theme';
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
    })),
  } as unknown as Account;
}

async function hydratePersistedAccountSettings(account: Account): Promise<Account> {
  const [serverSettings, calDavSettings, cardDavSettings] = await Promise.all([
    loadMailSettings(account.id),
    loadCalDavSettings(account.id),
    loadCardDavSettings(account.id),
  ]);

  return {
    ...account,
    serverSettings: serverSettings ?? undefined,
    calDavSettings: calDavSettings ?? undefined,
    cardDavSettings: cardDavSettings ?? undefined,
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

/** Persist theme preference. */
export async function saveTheme(theme: Theme): Promise<void> {
  await saveSetting('theme', theme);
}

/** Load persisted theme preference. */
export async function loadTheme(): Promise<Theme> {
  const val = await loadSetting('theme');
  if (val === 'dark') return 'dark';
  if (val === 'light') return 'light';
  return 'system';
}

/** Persist accent color preference. */
export async function saveAccentColor(colorId: string): Promise<void> {
  await saveSetting('accentColor', colorId);
}

/** Load persisted accent color preference. */
export async function loadAccentColor(): Promise<string> {
  const val = await loadSetting('accentColor');
  return val || DEFAULT_ACCENT_ID;
}

/** Persist language/locale preference. */
export async function saveLocale(code: string): Promise<void> {
  await saveSetting('locale', code);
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

/** Set the app-wide storage quota in bytes. Pass 0 to clear (also disables all per-account offline toggles). */
export async function setStorageQuota(bytes: number): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_storage_quota', { bytes });
}

export async function getAccountOfflineDownload(accountId: string): Promise<boolean> {
  if (!isTauri()) return false;
  const inv = await getInvoke();
  if (!inv) return false;
  return (await inv('get_account_offline_download', { accountId })) as boolean;
}

export async function setAccountOfflineDownload(accountId: string, enabled: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_account_offline_download', { accountId, enabled });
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

/** Update an existing account (metadata only — name, email, initials, color, avatarUrl). */
export async function updateAccount(account: Account): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_account', {
    id: account.id,
    name: account.name,
    email: account.email,
    initials: account.initials,
    color: account.color,
    avatarUrl: account.avatarUrl || null,
    alias: account.alias || null,
  });
}

/** Add a new account. */
export async function addAccount(data: {
  id: string;
  name: string;
  email: string;
  initials: string;
  color: string;
  avatarUrl?: string;
  alias?: string;
}): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('add_account', { ...data, avatarUrl: data.avatarUrl || null, alias: data.alias || null });
}

/** Delete an account by id. */
export async function deleteAccount(id: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('delete_account', { id });
}

/** Persist a new account display order. `orderedIds` lists account ids in the desired order. */
export async function setAccountPositions(orderedIds: string[]): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('set_account_positions', { orderedIds });
}

/** Mark an email as read/unread. */
export async function markEmailRead(accountId: string, emailId: string, isRead: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_email_read', { accountId, emailId, isRead });
}

/** Toggle the starred flag on an email. */
export async function updateEmailStarred(accountId: string, emailId: string, isStarred: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_email_starred', { accountId, emailId, isStarred });
}

/** Set the replied flag on an email (\Answered IMAP flag). */
export async function updateEmailReplied(accountId: string, emailId: string, isReplied: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_email_replied', { accountId, emailId, isReplied });
}

/** Toggle the pinned flag on an email. */
export async function updateEmailPinned(emailId: string, isPinned: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_email_pinned', { emailId, isPinned });
}

export async function updateEmailFocused(emailId: string, isFocused: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('update_email_focused', { emailId, isFocused });
}

/** Delete an email (moves to Deleted Items, or permanently deletes if already there). */
export async function deleteEmail(accountId: string, emailId: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('delete_email', { accountId, emailId });
}

/** Permanently delete all emails in a folder (e.g. Deleted, Junk). */
export async function emptyFolder(accountId: string, folder: string): Promise<number> {
  if (!isTauri()) return 0;
  const inv = await getInvoke();
  if (!inv) return 0;
  return (await inv('empty_folder', { accountId, folder })) as number;
}

/** Create a server folder under `parent` ("" for the top level); returns the folders and the new id. */
export async function createFolder(accountId: string, parent: string, name: string): Promise<[Folder[], string]> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) throw new Error('Folders can be created only in the desktop app');
  return (await inv('create_folder', { accountId, parent, name })) as [Folder[], string];
}

/** Move an email to a different folder (Archive, Junk, Inbox, etc.). */
export async function moveEmail(accountId: string, emailId: string, targetFolder: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('move_email', { accountId, emailId, targetFolder });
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
}

export interface DavSettings {
  url: string;
  username: string;
  password: string;
}

export async function saveMailSettings(accountId: string, settings: MailServerSettings): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('save_mail_settings', { accountId, settings });
}

export async function loadMailSettings(accountId: string): Promise<MailServerSettings | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('load_mail_settings', { accountId })) as MailServerSettings | null;
}

export async function saveCalDavSettings(accountId: string, settings: DavSettings): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('save_caldav_settings', { accountId, settings });
}

export async function loadCalDavSettings(accountId: string): Promise<DavSettings | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('load_caldav_settings', { accountId })) as DavSettings | null;
}

export async function saveCardDavSettings(accountId: string, settings: DavSettings): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('save_carddav_settings', { accountId, settings });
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

/** Keep an IMAP IDLE watch on the account's Inbox; a change arrives as `mail:inbox-changed`. */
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

// ── CalDAV CRUD ─────────────────────────────────────────

/** Create or update a calendar event on the CalDAV server + local DB. Returns the local event id. */
export async function saveCalendarEvent(
  accountId: string,
  eventId: string,
  title: string,
  start: string,
  end: string,
  location: string | undefined,
  description: string | undefined,
  isAllDay: boolean,
  calendarId: string,
  attendees: { name: string; email: string; initials: string; color: string; role: string }[],
  recurrence: { freq: string; interval: number; endDate?: string; byDay?: string; exdates?: string[] } | undefined,
  isOnlineMeeting: boolean,
  meetingUrl: string | undefined,
  alertMinutes: number | undefined,
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('save_calendar_event', {
    accountId, eventId, title, start, end,
    location: location || null,
    description: description || null,
    isAllDay, calendarId,
    attendees,
    recurrence: recurrence || null,
    isOnlineMeeting,
    meetingUrl: meetingUrl || null,
    alertMinutes: alertMinutes ?? null,
  })) as string;
}

/** Delete a calendar event from the CalDAV server + local DB. */
export async function deleteCalendarEvent(accountId: string, eventId: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('delete_calendar_event', { accountId, eventId });
}

// ── CardDAV CRUD ────────────────────────────────────────

/** Create or update a contact on the CardDAV server + local DB. Returns the local contact id. */
export async function saveContactEntry(
  accountId: string,
  contact: {
    id: string;
    name: string;
    firstName?: string;
    lastName?: string;
    middleName?: string;
    prefix?: string;
    suffix?: string;
    emails: import('$lib/types').ContactEmailEntry[];
    phones: import('$lib/types').ContactPhoneEntry[];
    addresses: import('$lib/types').ContactAddressEntry[];
    jobTitle?: string;
    department?: string;
    organization?: string;
    birthday?: string;
    notes?: string;
    isFavorite: boolean;
    photoUrl?: string;
  },
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('save_contact_entry', {
    accountId,
    contactId: contact.id,
    name: contact.name,
    firstName: contact.firstName || null,
    lastName: contact.lastName || null,
    middleName: contact.middleName || null,
    prefix: contact.prefix || null,
    suffix: contact.suffix || null,
    emails: contact.emails,
    phones: contact.phones,
    addresses: contact.addresses,
    jobTitle: contact.jobTitle || null,
    department: contact.department || null,
    organization: contact.organization || null,
    birthday: contact.birthday || null,
    notes: contact.notes || null,
    isFavorite: contact.isFavorite,
    photoUrl: contact.photoUrl || null,
  })) as string;
}

/** Delete a contact from the CardDAV server + local DB. */
export async function deleteContactEntry(accountId: string, contactId: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('delete_contact_entry', { accountId, contactId });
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

/** Send an email via SMTP. Falls back to outbox queue on failure. */
export async function sendEmail(accountId: string, email: OutboundEmail): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('send_email', { accountId, email });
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

/** Fill previews for messages near an anchor (one IMAP round trip). */
export interface PreviewUpdate {
  id: string;
  body: string;
  preview: string;
  authResults?: string;
  hasAttachment?: boolean;
  attachments?: import('$lib/types').Attachment[];
}

export async function fetchPreviewsAround(
  accountId: string,
  emailId: string,
  ahead: number = 20,
  behind: number = 10,
): Promise<PreviewUpdate[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  const res = (await inv('fetch_previews_around', { accountId, emailId, ahead, behind })) as { updates: PreviewUpdate[] };
  return res?.updates ?? [];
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
 *  importing is a separate saveCalendarEvent call the user confirms. */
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
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('respond_to_calendar_invite', { accountId, emailId, attachmentIndex, response })) as string;
}

/** Change the answer to a meeting already in the calendar: mails the
 *  organiser an iTIP reply when called; returns the address it went to. */
export async function respondToCalendarEvent(
  accountId: string,
  eventId: string,
  response: 'accepted' | 'declined' | 'tentative',
): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('respond_to_calendar_event', { accountId, eventId, response })) as string;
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
  return accounts.map((a) => {
    const hidden = new Set(hiddenCalendars[a.id] ?? []);
    return { ...a, calendarCategories: a.calendarCategories.map((c) => ({ ...c, visible: !hidden.has(c.id) })) };
  });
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

/** True when a Google client is configured on this computer. */
export async function googleSignInAvailable(): Promise<boolean> {
  if (!isTauri()) return false;
  const inv = await getInvoke();
  if (!inv) return false;
  return (await inv('google_sign_in_available')) as boolean;
}

/** Open Google's sign-in in the browser; resolves to the value for the password fields. */
export async function googleSignIn(loginHint: string): Promise<string> {
  const inv = await getInvoke();
  return (await inv('google_sign_in', { loginHint })) as string;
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

export async function testCalDavConnection(url: string, username: string, password: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('test_caldav_connection', { url, username, password });
}

export async function testCardDavConnection(url: string, username: string, password: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('test_carddav_connection', { url, username, password });
}

// ── DAV server ──────────────────────────────────────────

/** Start the embedded DAV server on the given bind address (e.g. "0.0.0.0:5232"). */
export async function startDavServer(bindAddr: string): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('start_dav_server', { bindAddr })) as string;
}

/** Stop the embedded DAV server. */
export async function stopDavServer(): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('stop_dav_server');
}

/** Get the address the DAV server is listening on, or null if not running. */
export async function getDavServerStatus(): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('get_dav_server_status')) as string | null;
}

/** Add a user to the DAV server (email + password → account mapping). */
export async function addDavUser(email: string, password: string, accountId: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('add_dav_user', { email, password, accountId });
}

/** Remove a DAV server user. */
export async function removeDavUser(email: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('remove_dav_user', { email });
}

/** List all DAV server users as [email, accountId] tuples. */
export async function listDavUsers(): Promise<[string, string][]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('list_dav_users')) as [string, string][];
}

// ── Contact Lists ──────────────────────────────────────

import type { ContactList, ContactListMember } from '$lib/types';

/** Get all contact lists with members for an account. */
export async function getContactLists(accountId: string): Promise<ContactList[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('get_contact_lists', { accountId })) as ContactList[];
}

/** Create or update a contact list. */
export async function saveContactList(accountId: string, id: string, name: string, members: ContactListMember[]): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('save_contact_list', { accountId, id, name, members })) as string;
}

/** Delete a contact list. */
export async function deleteContactList(id: string): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('delete_contact_list', { id });
}

// ── Toggle Contact Favorite (local-only) ──────────────────

/** Toggle a contact's favorite status without a full CardDAV save. */
export async function toggleContactFavorite(contactId: string, isFavorite: boolean): Promise<void> {
  if (!isTauri()) return;
  const inv = await getInvoke();
  if (!inv) return;
  await inv('toggle_contact_favorite', { contactId, isFavorite });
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

export interface SenderBlockEntry {
  email: string;
  accountId: string;
  listType: string;
  createdAt: string;
}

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

/** Get all blocklist entries for an account. */
export async function getSenderBlocklist(accountId: string): Promise<SenderBlockEntry[]> {
  if (!isTauri()) return [];
  const inv = await getInvoke();
  if (!inv) return [];
  return (await inv('get_sender_blocklist', { accountId })) as SenderBlockEntry[];
}

/** Leave the list a message came from. Resolves to a web address to open when the list offers only that. */
export async function unsubscribe(accountId: string, emailId: string): Promise<string | null> {
  if (!isTauri()) return null;
  const inv = await getInvoke();
  if (!inv) return null;
  return (await inv('unsubscribe', { accountId, emailId })) as string | null;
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

/** Delete many messages; mail already in Deleted, or `permanent`, goes for good and needs `confirmed`. */
export async function deleteEmails(accountId: string, emailIds: string[], permanent: boolean, confirmed: boolean): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('delete_emails', { accountId, emailIds, permanent, confirmed });
}

/** Mark many messages read or unread with one server command per folder. */
/** Every message in one folder marked read, on the server with one command. Rejects when the server refuses. */
export async function markFolderRead(accountId: string, folder: string): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('mark_folder_read', { accountId, folder });
}

export async function setReadMany(accountId: string, emailIds: string[], read: boolean): Promise<void> {
  const inv = await getInvoke();
  if (!isTauri() || !inv) return;
  await inv('set_read_many', { accountId, emailIds, read });
}
