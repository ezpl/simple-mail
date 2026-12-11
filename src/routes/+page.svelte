<script lang="ts">
  import TitleBar from '$lib/components/TitleBar.svelte';
  import CommandBar from '$lib/components/CommandBar.svelte';
  import NavigationRail from '$lib/components/NavigationRail.svelte';
  import FolderPane from '$lib/components/FolderPane.svelte';
  import Select from '$lib/components/Select.svelte';
  import { folderDisplayName } from '$lib/folderName';
  import MessageList from '$lib/components/MessageList.svelte';
  import ReadingPane from '$lib/components/ReadingPane.svelte';
  import ComposePane from '$lib/components/ComposePane.svelte';
  import CalendarView from '$lib/components/CalendarView.svelte';
  import InvitationNotice from '$lib/components/InvitationNotice.svelte';
  import ContactsView from '$lib/components/ContactsView.svelte';
  import TasksView from '$lib/components/TasksView.svelte';
  import { getTasks, syncTasks, saveTask, deleteTask, setTaskListVisible, loadShowInCalendar, saveShowInCalendar, type TaskData, type Task, type TaskList } from '$lib/tasks';
  import SettingsView from '$lib/components/SettingsView.svelte';
  import FolderModal from '$lib/components/FolderModal.svelte';
  import InvitePreview from '$lib/components/InvitePreview.svelte';
  import MoveMenu from '$lib/components/MoveMenu.svelte';
  import StarMenu from '$lib/components/StarMenu.svelte';
  import { reminderKey, dueOf, isDue, setReminder, forgetReminders, starredOrder, startReminders, type ReminderTarget } from '$lib/starReminders.svelte';
  import { rememberFolder, parseRecentFolders } from '$lib/recentFolders';
  import { clockToday, clockNow } from '$lib/clock.svelte';
  import IcsImportDialog from '$lib/components/IcsImportDialog.svelte';
  import { isCalendarAttachment } from '$lib/utils/attachments';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { isOverCompose, isOverChatReply } from '$lib/composeDrop';
  import {
    loadAccounts,
    loadSetting,
    loadTheme,
    loadAccentColor,
    loadLocale,
    syncMail,
    syncCalendars,
    syncContacts,
    openAttachment,
    copyAttachment,
    attachmentContent,
    saveAllAttachments,
    openDraftAttachment,
    flushOutbox,
    listOutbox,
    retryOutboxMessage,
    deleteOutboxMessage,
    queueDelayedEmail,
    rescheduleOutboxMessage,
    type OutboxEntry,
    getContactLists,
    listAddressBooks,
    hydrateEchoedAccount,
    type AddressBook,
    recordSenderChoice,
    undoSenderChoice,
    type SenderChoiceUndo,
    saveAttachment,
    previewCalendarAttachment,
    filedMeetingRequests,
    markMeetingRequestsFiled,
    respondToCalendarInvite,
    respondToCalendarEvent, markEventFree,
    readCalendarFile,
    readCalendarAttachment,
    launchCalendarFile,
    saveHiddenCalendars,
    loadLastImportCalendar,
    saveLastImportCalendar,
    getOfflineDownloadStatus,
    sendReaction as sendReactionCommand,
    copyCalendarEvent,
    addIgnoredAddress,
    removeIgnoredAddress,
    getIgnoredAddresses,
    calendarSuggestion,
    linkMailToEvent,
    eventLinkedMail,
    type CalendarSuggestion,
    calendarFromMessages,
    type LinkedMail,
    type OutboundEmail,
  } from '$lib/data/dataService';
  import { whenSeen } from '$lib/readDelay';
  import AccountHead from '$lib/components/AccountHead.svelte';
  import { loadLastCalendar, onServer } from '$lib/calendarPicker.svelte';
  import { answerTo, loadAnswers, rememberAnswer } from '$lib/invitationAnswers.svelte';
  import { asOne, groupCopies, primaryFirst, type Held } from '$lib/duplicates';
  import { open as shellOpen } from '@tauri-apps/plugin-shell';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { save as dialogSave, open as dialogOpen } from '@tauri-apps/plugin-dialog';
  import { listen } from '$lib/stores/safeListen';
  import { runSettingsSync, storedSyncProfiles, discoverSyncProfiles } from '$lib/settingsSync';
  import { formatFullDate, formatRegional } from '$lib/utils';
  import { pictureFromBlob } from '$lib/picture';
  import { contactColour } from '$lib/contactColour';
  import { flagOf, NEXT_FLAG, flagActionKey, type FlagState } from '$lib/flag';
  import {
    fireSetFlag,
    fireMarkRead,
    fireTogglePinned,
    fireToggleFocused,
    fireMoveEmail,
    fireEmptyFolder,
    fireSendEmail,
    fireSaveDraft,
    fireDeleteDraft,
    fireFetchEmailBody,
    fetchEmailBodies,
    fireFetchPreviewsAround,
    subscribeFlagEvents,
    subscribeFolderEvents,
    subscribeRemovedEvents,
    subscribeBodyFetched,
    subscribePreviewsFetched,
    subscribeSent,
    subscribeSyncProgress,
    type MailSyncProgressEvent,
    subscribeSendFailed,
    subscribeDraftGenerated,
    fireAiDraftReply,
    type EmailFlagChangedEvent,
    type EmailFolderChangedEvent,
    type EmailRemovedEvent,
    type EmailBodyFetchedEvent,
    type EmailPreviewsFetchedEvent,
    type MailSendFailedEvent,
    type MailDraftGeneratedEvent,
  } from '$lib/stores/mailStore.svelte';
  import {
    fireSaveCalendarEvent,
    fireDeleteCalendarEvent,
    subscribeEventUpserted,
    subscribeInvitationResult,
    type CalendarInvitationResultEvent,
    subscribeEventRemoved,
    type CalendarEventUpsertedEvent,
    type CalendarEventRemovedEvent,
  } from '$lib/stores/calendarStore.svelte';
  import {
    fireSaveContactEntry,
    fireDeleteContactEntry,
    saveContactEntry,
    deleteContactEntry,
    fireSaveContactList,
    fireDeleteContactList,
    subscribeContactUpserted,
    subscribeContactRemoved,
    subscribeContactSaveFailed,
    subscribeContactFavoriteChanged,
    subscribeContactListUpserted,
    subscribeContactListRemoved,
    type ContactUpsertedEvent,
    type ContactRemovedEvent,
    type ContactSaveFailedEvent,
    type ContactFavoriteChangedEvent,
    type ContactListUpsertedEvent,
    type ContactListRemovedEvent,
  } from '$lib/stores/contactsStore.svelte';
  import {
    fireUpdateAccount,
    fireAddAccount,
    fireDeleteAccount,
    fireSetAccountPositions,
    fireSetSetting,
    fireSaveMailSettings,
    fireSaveCalDavSettings,
    fireSaveCardDavSettings,
    subscribeSettingsAccountUpserted,
    subscribeSettingsAccountRemoved,
    subscribeSettingsAccountsReordered,
    subscribeSettingsKvChanged,
    subscribeSettingsStorageQuotaChanged,
    subscribeSettingsOfflineDownloadChanged,
    subscribeSettingsMailServerSaved,
    subscribeSettingsCalDavSaved,
    subscribeSettingsCardDavSaved,
    subscribeSettingsDavServerChanged,
    subscribeSettingsDavUsersChanged,
    subscribeSettingsAiConfigChanged,
    getAiConfig,
    type SettingsAccountUpsertedEvent,
    type SettingsAccountRemovedEvent,
    type SettingsAccountsReorderedEvent,
    type SettingsKvChangedEvent,
    type SettingsStorageQuotaChangedEvent,
    type SettingsOfflineDownloadChangedEvent,
    type SettingsMailServerSavedEvent,
    type SettingsDavSavedEvent,
    type SettingsDavServerChangedEvent,
    type SettingsDavUsersChangedEvent,
  } from '$lib/stores/settingsStore.svelte';
  import { getStorageInfo, getDavServerStatus, listDavUsers, getAccountOfflineDownload, googleSignIn, GOOGLE_TOKEN_PREFIX } from '$lib/data/dataService';
  import type { StorageInfo } from '$lib/data/dataService';
  import { mailRuleSuggestion, dismissMailRuleSuggestion, type MailRule, type MailRuleSuggestion } from '$lib/data/dataService';
  import { onMount, onDestroy, untrack, tick } from 'svelte';
  import { requestNotificationPermission, rebuildAlertQueue, clearAlertQueue } from '$lib/eventAlerts';
  import { networkActivity, installActivityConsole } from '$lib/networkActivity.svelte';
  import type { Email, Folder, Contact, NavItem, CalendarViewMode, ComposeMode, Theme, Account, CalendarEvent, EventAttendee, FullContact, ComposeDraft, ContactList } from '$lib/types';
  import { NAV_ITEMS } from '$lib/types';
  import { parseSearchQuery, emailMatchesQuery, buildSearchText } from '$lib/searchQuery';
  import { mentionedAddresses } from '$lib/mentions';
  import { retainBody, releaseBody } from '$lib/bodyRetention';
  import { groupThreads } from '$lib/threading';
  import { initialsOf } from '$lib/initials';
  import { mailView, loadMailView, setConversationOrder, setConversationView, FLAT_FOLDERS } from '$lib/mailView.svelte';
  import SendCountdownLine from '$lib/components/SendCountdownLine.svelte';
  import { sendDelay, loadSendDelay, setSendDelay, escCancelsSend, SEND_DELAY_CHOICES } from '$lib/sendDelay.svelte';
  import { shownSince, loadShownSince, sinceDate } from '$lib/shownSince.svelte';
  import { loadUpdateSettings, installUpdateChecks } from '$lib/updates.svelte';
  import { loadBlockedTypes } from '$lib/blockedTypes.svelte';
  import { loadRemoteImages, applyRemoteImagesSetting } from '$lib/remoteImages.svelte';
  import { openMailWindow, openMailArg, launchMailArg } from '$lib/mailWindow';
  import { folderColour, loadFolderColours, setFolderColour, moveFolderColours, type FolderColour } from '$lib/folderColours.svelte';
  import { createFolder, relocateFolder, deleteFolder, moveEmails, moveEmailsToAccount, deleteEmails, setReadMany, markFolderRead, watchInbox, unsubscribe as leaveMailingList } from '$lib/data/dataService';
  import type { PendingActivity } from '$lib/networkActivity.svelte';
  import { startBenchIfConfigured, installBenchConsole } from '$lib/bench';
  import { ensureReadableTextColors } from '$lib/readableColors';
  import { sanitizeComposeHtml, restoreRemoteImages } from '$lib/sanitizeHtml';
  import { replyRecipients, replySubject, signatureBlock, buildQuotedBody, textToHtml, type QuickReplyOptions, type PendingReply } from '$lib/replyBody';
  import { cancellationApplies } from '$lib/meetingCancel';
  import { applyAccent, DEFAULT_ACCENT } from '$lib/theme';
  import { setLocale, detectLocale, locale, LANGUAGE_NAMES, t } from '$lib/i18n/index.svelte';

  // ── Undo system ──────────────────────────────────────────
  type MailSingleUndo =
    | { view: 'mail'; action: 'markRead';      emailId: string; prevIsRead: boolean }
    | { view: 'mail'; action: 'markUnread';     emailId: string; prevIsRead: boolean }
    | { view: 'mail'; action: 'delete';         email: Email; prevFolder: string; due: Date | null }
    | { view: 'mail'; action: 'move';           emailId: string; prevFolder: string }
    | { view: 'mail'; action: 'archive';        emailId: string; prevFolder: string }
    | { view: 'mail'; action: 'junk';           emailId: string; prevFolder: string }
    | { view: 'mail'; action: 'flag';           emailId: string; prev: FlagState }
    | { view: 'mail'; action: 'togglePin';      emailId: string; prevIsPinned: boolean }
    | { view: 'mail'; action: 'toggleFocused';  emailId: string; prevIsFocused: boolean }
    | { view: 'mail'; action: 'senderRule';     accountId: string; done: Promise<SenderChoiceUndo> };

  type UndoEntry =
    | MailSingleUndo
    | { view: 'mail'; action: 'batch'; entries: MailSingleUndo[] }
    | { view: 'calendar'; action: 'editEvent';   prevEvent: CalendarEvent }
    | { view: 'calendar'; action: 'deleteEvent'; prevEvent: CalendarEvent }
    | { view: 'calendar'; action: 'createEvent'; eventId: string }
    | { view: 'contacts'; action: 'editContact';   prevContact: FullContact }
    | { view: 'contacts'; action: 'deleteContact'; prevContact: FullContact; accountId: string }
    | { view: 'contacts'; action: 'createContact'; contactId: string };

  let activeNav = $state<NavItem>('mail');
  let taskData = $state<TaskData>({ lists: [], tasks: [] });
  let tasksError = $state('');
  let tasksInCalendar = $state(false);
  let newTaskTrigger = $state(0);
  void loadShowInCalendar().then((on) => { tasksInCalendar = on; }).catch(() => {});

  /** Puts one account's lists and tasks in place of what was shown for it, each marked with the account. */
  function putTasks(accountId: string, data: TaskData) {
    const order = accounts.map((a) => a.id);
    const lists = [...taskData.lists.filter((l) => l.accountId !== accountId), ...data.lists.map((l) => ({ ...l, accountId }))]
      .sort((a, b) => order.indexOf(a.accountId!) - order.indexOf(b.accountId!));
    taskData = { lists, tasks: [...taskData.tasks.filter((x) => x.accountId !== accountId), ...data.tasks.map((x) => ({ ...x, accountId }))] };
  }

  async function refreshTasks(sync: boolean) {
    const failed: string[] = [];
    await Promise.all(accounts.map(async (a) => {
      try {
        putTasks(a.id, sync ? await syncTasks(a.id) : await getTasks(a.id));
      } catch (e) {
        failed.push(e instanceof Error ? e.message : String(e));
      }
    }));
    tasksError = failed.length ? t('tasks.syncFailed', { error: failed.join('; ') }) : '';
  }


  /** The account that owns a task list, the list chosen in the task form included. */
  const taskListOwner = (url: string) => taskData.lists.find((l) => l.url === url)?.accountId ?? activeAccountId;

  async function handleSaveTask(task: Task): Promise<Task> {
    const accountId = taskListOwner(task.listUrl);
    const saved = { ...(await saveTask(accountId, task)), accountId };
    taskData = { ...taskData, tasks: [...taskData.tasks.filter((x) => x.id !== saved.id), saved] };
    return saved;
  }

  async function handleDeleteTask(task: Task) {
    await deleteTask(task.accountId ?? taskListOwner(task.listUrl), task.id);
    taskData = { ...taskData, tasks: taskData.tasks.filter((x) => x.id !== task.id) };
  }

  function handleToggleTaskList(list: TaskList) {
    const visible = !list.visible;
    taskData = { ...taskData, lists: taskData.lists.map((l) => (l.url === list.url && l.accountId === list.accountId ? { ...l, visible } : l)) };
    void setTaskListVisible(list.accountId ?? activeAccountId, list.url, visible).catch(() => {});
  }

  // Open tasks with a due date, as all-day entries the calendar shows but does not edit.
  const taskEvents = $derived.by((): CalendarEvent[] => {
    if (!tasksInCalendar) return [];
    const shown = new Map(taskData.lists.filter((l) => l.visible).map((l) => [l.url, l]));
    return taskData.tasks
      .filter((x) => x.due && x.status !== 'COMPLETED' && shown.has(x.listUrl))
      .map((x) => {
        const [y, m, d] = x.due.split('-').map(Number);
        return { id: `task:${x.id}`, title: x.title, start: new Date(y, m - 1, d), end: new Date(y, m - 1, d + 1), color: shown.get(x.listUrl)!.color, isAllDay: true, calendarId: 'tasks', calendarName: t('tasks.title'), description: x.description || undefined };
      });
  });
  let activeAccountId = $state('');
  let activeFolder = $state('inbox');
  let searchQuery = $state('');
  let folderPaneVisible = $state(true);
  let calendarViewMode = $state<CalendarViewMode>('week');
  let composeMode = $state<ComposeMode | null>(null);
  let composeReplyTo = $state<Email | null>(null);
  let composeDraft = $state<ComposeDraft | null>(null);
  let activeDraftId = $state<string | null>(null);
  let dataReady = $state(false);
  let requireAccountSetup = $state(false);
  let startupError = $state<string | null>(null);
  let startupStatus = $state<'loading' | 'ready' | 'needs-account'>('loading');

  // Settings state
  let showSettings = $state(false);
  let theme = $state<Theme>('system');
  let accentColor = $state(DEFAULT_ACCENT);
  let accounts = $state<Account[]>([]);
  const accountKeys = $derived(accounts.map((a) => a.id).join('\n'));
  $effect(() => {
    if (accountKeys && (activeNav === 'tasks' || (activeNav === 'calendar' && tasksInCalendar))) void refreshTasks(activeNav === 'tasks');
  });

  // Sync state
  let syncing = $state(false);
  let syncErrors = $state<string[]>([]);
  /** The error bar shows the newest message only; it clears itself after 10 s unless it asks for a new Google sign-in. */
  let shownError = $derived(syncErrors.at(-1) ?? '');
  $effect(() => {
    const shown = shownError;
    if (!shown || shown.includes(GOOGLE_EXPIRED_MARKER)) return;
    const timer = setTimeout(() => { if (syncErrors.at(-1) === shown) syncErrors = []; }, 10_000);
    return () => clearTimeout(timer);
  });
  let syncTimerId: ReturnType<typeof setInterval> | null = null;
  let unlistenMailSent: (() => void) | null = null;
  let unlistenLocalChange: (() => void) | null = null;
  let unlistenInboxChanged: (() => void) | null = null;
  let unlistenSyncProgress: (() => void) | null = null;
  // The bottom bar: real progress once the backend has reported a total, a running segment until then.
  let syncProgress = $state<MailSyncProgressEvent | null>(null);
  $effect(() => { if (!syncing) syncProgress = null; });
  let syncFraction = $derived.by(() => {
    const p = syncProgress;
    if (!p || p.foldersTotal === 0) return null;
    return Math.min(1, (p.foldersDone + (p.toFetch > 0 ? Math.min(1, p.fetched / p.toFetch) : 0)) / p.foldersTotal);
  });
  let unlistenOffline: (() => void) | null = null;
  let unlistenFlagEvents: (() => void) | null = null;
  let unlistenFolderEvents: (() => void) | null = null;
  let unlistenRemovedEvents: (() => void) | null = null;
  let unlistenBodyFetched: (() => void) | null = null;
  let unlistenPreviewsFetched: (() => void) | null = null;
  let unlistenSendFailed: (() => void) | null = null;
  let unlistenEventUpserted: (() => void) | null = null;
  let unlistenEventRemoved: (() => void) | null = null;
  let unlistenContactUpserted: (() => void) | null = null;
  let unlistenContactRemoved: (() => void) | null = null;
  let unlistenContactSaveFailed: (() => void) | null = null;
  let unlistenContactFavorite: (() => void) | null = null;
  let unlistenContactListUpserted: (() => void) | null = null;
  let unlistenContactListRemoved: (() => void) | null = null;
  let unlistenSettingsAccountUpserted: (() => void) | null = null;
  let unlistenSettingsAccountRemoved: (() => void) | null = null;
  let unlistenSettingsAccountsReordered: (() => void) | null = null;
  let unlistenSettingsKvChanged: (() => void) | null = null;
  let unlistenSettingsStorageQuota: (() => void) | null = null;
  let unlistenSettingsOfflineDownload: (() => void) | null = null;
  let unlistenSettingsMailServer: (() => void) | null = null;
  let unlistenSettingsCalDav: (() => void) | null = null;
  let unlistenSettingsCardDav: (() => void) | null = null;
  let unlistenSettingsDavServer: (() => void) | null = null;
  let unlistenSettingsDavUsers: (() => void) | null = null;
  let unlistenDraftGenerated: (() => void) | null = null;
  let unlistenSettingsAiConfig: (() => void) | null = null;
  // Whether AI features are globally enabled — gates the "AI draft" button.
  /** AI is on and a language model is set — drafting needs one. A decision
   * model alone still triages mail but cannot write. */
  let aiDraftAvailable = $state(false);
  // True while an AI draft is being generated (button shows a busy state).
  let aiDraftLoading = $state(false);
  /** The email the composer asked an AI reply for; its `mail:draft-generated`
   * is poured into that composer instead of opening a new draft. */
  let aiDraftComposerTarget: string | null = null;
  /** The email the chat view's reply box asked an AI reply for; its draft goes into that box. */
  let aiDraftReplyBoxTarget: string | null = null;

  // Settings state pushed to SettingsView via props. Initial values are
  // loaded once in onMount; subsequent changes arrive over settings:* events.
  let storageInfo = $state<StorageInfo | null>(null);
  let davServerAddr = $state<string | null>(null);
  let davUsers = $state<[string, string][]>([]);
  let offlineDownloadByAccount = $state<Record<string, boolean>>({});

  // Search-coverage indicator for the title bar. Populated per active account;
  // null when the account is fully indexed (or we haven't loaded yet).
  let offlineStatus = $state<{ enabled: boolean; totalCount: number; pendingCount: number } | null>(null);

  // Ignored (muted) senders — global, app-wide. Mail list, reading pane, and
  // Contacts view all filter by this set. Lowercased email strings.
  let mutedAddresses = $state<Set<string>>(new Set());

  async function refreshMutedAddresses() {
    try {
      const list = await getIgnoredAddresses();
      mutedAddresses = new Set(list.map((a) => a.toLowerCase()));
    } catch (err) {
      console.error('Failed to read ignored addresses:', err);
    }
  }

  async function toggleMuteAddress(email: string) {
    const key = email.toLowerCase();
    if (mutedAddresses.has(key)) {
      await removeIgnoredAddress(key);
      const next = new Set(mutedAddresses);
      next.delete(key);
      mutedAddresses = next;
    } else {
      await addIgnoredAddress(key);
      mutedAddresses = new Set(mutedAddresses).add(key);
    }
  }

  async function refreshOfflineStatus() {
    if (!activeAccountId) { offlineStatus = null; return; }
    try {
      offlineStatus = await getOfflineDownloadStatus(activeAccountId);
    } catch (err) {
      console.error('Failed to read offline-download status:', err);
      offlineStatus = null;
    }
  }

  // Throttle re-query from the event stream — batches can fire every few
  // hundred ms during active download, we only need ~1 refresh/sec for the UI.
  let offlineStatusTimer: ReturnType<typeof setTimeout> | null = null;
  function scheduleOfflineStatusRefresh() {
    if (offlineStatusTimer) return;
    offlineStatusTimer = setTimeout(() => {
      offlineStatusTimer = null;
      refreshOfflineStatus();
    }, 1000);
  }

  // Refresh the offline status whenever the active account changes.
  $effect(() => {
    // Read the id so the effect depends on it.
    activeAccountId;
    refreshOfflineStatus();
  });

  /** Message for the title-bar info callout, or null to hide the icon. */
  let searchInfoText = $derived.by<string | null>(() => {
    if (activeNav !== 'mail') return null;
    if (!offlineStatus) return null;
    if (offlineStatus.totalCount === 0) return null;
    if (!offlineStatus.enabled) {
      return t('titleBar.searchInfoDisabled');
    }
    if (offlineStatus.pendingCount > 0) {
      const indexed = offlineStatus.totalCount - offlineStatus.pendingCount;
      return t('titleBar.searchInfoPending', {
        indexed: String(indexed),
        total: String(offlineStatus.totalCount),
      });
    }
    return null;
  });
  let lastSyncTime = new Map<string, number>(); // account id → last sync timestamp

  // Undo state (single-level per view). Each entry expires on its own.
  const UNDO_MS = 60_000;
  type TimedUndo = UndoEntry & { label: string; until: number };
  let undoMail = $state<TimedUndo | null>(null);
  let undoCalendar = $state<TimedUndo | null>(null);
  let undoContacts = $state<TimedUndo | null>(null);
  const undoLabel = $derived((activeNav === 'mail' ? undoMail : activeNav === 'calendar' ? undoCalendar : activeNav === 'contacts' ? undoContacts : null)?.label ?? '');

  function expireUndo(entry: TimedUndo | null, drop: () => void) {
    if (!entry) return;
    const timer = setTimeout(drop, entry.until - Date.now());
    return () => clearTimeout(timer);
  }
  $effect(() => expireUndo(undoMail, () => { undoMail = null; }));
  $effect(() => expireUndo(undoCalendar, () => { undoCalendar = null; }));
  $effect(() => expireUndo(undoContacts, () => { undoContacts = null; }));
  let toastMessage = $state<string | null>(null);
  /** What the last save, delete or retry sent to attendees, or could not send. */
  let invitationNotice = $state<{ text: string; failed: boolean } | null>(null);
  let toastTimerId: ReturnType<typeof setTimeout> | null = null;

  // ── Activity under the message list ─────────────────────
  // The pending operations that leave the machine, by server and account.
  const ACTIVITY_MAX_LINES = 3;

  function hostOf(url: string | undefined): string {
    if (!url) return '';
    try { return new URL(url).host; } catch { return url; }
  }

  /** Server settings for an account, or for the login it is a view onto. */
  function serverSettingsFor(account: Account | undefined) {
    if (!account) return undefined;
    if (account.serverSettings) return account.serverSettings;
    return accounts.find((a) => a.loginId && a.loginId === account.loginId && a.serverSettings)?.serverSettings;
  }
  function davSettingsFor(account: Account | undefined, which: 'calDavSettings' | 'cardDavSettings') {
    if (!account) return undefined;
    if (account[which]) return account[which];
    return accounts.find((a) => a.loginId && a.loginId === account.loginId && a[which])?.[which];
  }

  function describeActivity(kind: PendingActivity['kind'], accountId: string | undefined): string | null {
    const account = accounts.find((a) => a.id === accountId);
    const who = account?.alias || account?.email || '';
    const mail = serverSettingsFor(account);
    switch (kind) {
      case 'imap-fetch':
        return t('activity.receiving', { host: mail ? `${mail.incomingServer}:${mail.incomingPort}` : '…', account: who });
      case 'imap-update':
        return t('activity.updating', { host: mail ? `${mail.incomingServer}:${mail.incomingPort}` : '…', account: who });
      case 'smtp':
        return t('activity.sending', { host: mail ? `${mail.smtpServer}:${mail.smtpPort}` : '…', account: who });
      case 'caldav':
        return t('activity.calendar', { host: hostOf(davSettingsFor(account, 'calDavSettings')?.url) || '…', account: who });
      case 'carddav':
        return t('activity.contacts', { host: hostOf(davSettingsFor(account, 'cardDavSettings')?.url) || '…', account: who });
      case 'ai':
        return t('activity.ai');
      default:
        return null;   // local database work: counts, but is not worth a toast
    }
  }

  const activityLines = $derived.by(() => {
    const seen = new Map<string, number>();
    for (const op of networkActivity.active) {
      const line = describeActivity(op.kind, op.accountId);
      if (line) seen.set(line, (seen.get(line) ?? 0) + 1);
    }
    const lines = [...seen.keys()];
    if (lines.length <= ACTIVITY_MAX_LINES) return lines;
    return [...lines.slice(0, ACTIVITY_MAX_LINES), t('activity.more', { count: lines.length - ACTIVITY_MAX_LINES })];
  });

  /** The lines under the list, once activity has lasted 350 ms: a change that echoes at once shows nothing. */
  let listActivity = $state<string[]>([]);
  $effect(() => {
    const lines = activityLines;
    if (lines.length === 0) { listActivity = []; return; }
    const timer = setTimeout(() => { listActivity = lines; }, untrack(() => listActivity.length) ? 0 : 350);
    return () => clearTimeout(timer);
  });

  function pushUndo(entry: UndoEntry, key: string, count = 1) {
    const action = key === 'deleted' && count > 1 ? 'deletedMany' : key;
    const timed = { ...entry, label: t(`undoAction.${action}`, { count }), until: Date.now() + UNDO_MS };
    if (timed.view === 'mail')     undoMail = timed;
    if (timed.view === 'calendar') undoCalendar = timed;
    if (timed.view === 'contacts') undoContacts = timed;
    showToast(t(`toast.${key}`, { count }));
  }

  function showToast(message: string) {
    if (toastTimerId) clearTimeout(toastTimerId);
    toastMessage = message;
    toastTimerId = setTimeout(() => { toastMessage = null; toastTimerId = null; }, 5000);
  }

  function dismissToast() {
    if (toastTimerId) clearTimeout(toastTimerId);
    toastMessage = null;
    toastTimerId = null;
  }

  function applyMailUndo(entry: MailSingleUndo) {
    switch (entry.action) {
      case 'markRead':
      case 'markUnread':
        patchEmail(entry.emailId, { isRead: entry.prevIsRead });
        if (!entry.prevIsRead) keepUnread([entry.emailId]);
        fireMarkRead(ownerOf(entry.emailId), entry.emailId, entry.prevIsRead);
        break;
      case 'delete':
        // Re-home the row locally now (soft delete left it in 'deleted');
        // applyFolderEcho reconciles, restoring prevFolder on IMAP failure.
        patchEmail(entry.email.id, { folder: entry.prevFolder });
        fireMoveEmail(ownerOf(entry.email.id), entry.email.id, entry.prevFolder);
        if (entry.due) setReminder(reminderKey(entry.email), entry.due);
        break;
      case 'move':
      case 'archive':
      case 'junk':
        patchEmail(entry.emailId, { folder: entry.prevFolder });
        fireMoveEmail(ownerOf(entry.emailId), entry.emailId, entry.prevFolder);
        break;
      case 'flag':
        setFlag(entry.emailId, entry.prev);
        break;
      case 'togglePin':
        // Local-only: keep the optimistic UI update; echo will redundantly confirm.
        patchEmail(entry.emailId, { isPinned: entry.prevIsPinned });
        fireTogglePinned(entry.emailId, entry.prevIsPinned);
        break;
      case 'toggleFocused':
        patchEmail(entry.emailId, { isFocused: entry.prevIsFocused });
        fireToggleFocused(entry.emailId, entry.prevIsFocused);
        break;
      case 'senderRule':
        void entry.done.then((u) => undoSenderChoice(entry.accountId, u)).catch(() => {});
        break;
    }
  }

  async function performUndo() {
    let entry: UndoEntry | null = null;
    if (activeNav === 'mail')     { entry = undoMail;     undoMail = null; }
    if (activeNav === 'calendar') { entry = undoCalendar;  undoCalendar = null; }
    if (activeNav === 'contacts') { entry = undoContacts;  undoContacts = null; }
    if (!entry) return;
    dismissToast();
    // The undo's move must reach the server after the batched call, or it finds the old folder and does nothing.
    if (entry.view === 'mail') await lastMailOp;

    switch (entry.action) {
      // ── Mail ──
      case 'markRead':
      case 'markUnread':
      case 'delete':
      case 'move':
      case 'archive':
      case 'junk':
      case 'flag':
      case 'togglePin':
      case 'toggleFocused':
      case 'senderRule':
        applyMailUndo(entry);
        break;
      case 'batch':
        // Undo in reverse order so dependencies unwind cleanly
        for (let i = entry.entries.length - 1; i >= 0; i--) {
          applyMailUndo(entry.entries[i]);
        }
        break;
      // ── Calendar ──
      case 'editEvent': {
        const prev = entry.prevEvent;
        fireSaveCalendarEvent({
          accountId: calendarOwner(prev.calendarId),
          eventId: prev.id,
          title: prev.title,
          start: prev.start instanceof Date ? prev.start.toISOString() : String(prev.start),
          end: prev.end instanceof Date ? prev.end.toISOString() : String(prev.end),
          location: prev.location, description: prev.description,
          isAllDay: prev.isAllDay, calendarId: prev.calendarId,
          attendees: prev.attendees ?? [], recurrence: prev.recurrence,
          isOnlineMeeting: prev.isOnlineMeeting ?? false,
          meetingUrl: prev.meetingUrl, alertMinutes: prev.alertMinutes,
        });
        break;
      }
      case 'deleteEvent': {
        const prev = entry.prevEvent;
        // The row is gone: someone else's meeting names its organiser and UID again, or it returns as the
        // user's own and invites everyone. The user's own takes a new UID, as its cancellation raised SEQUENCE.
        const organizer = foreignOrganizer(prev.organizer);
        fireSaveCalendarEvent({
          accountId: calendarOwner(prev.calendarId),
          eventId: prev.id,
          title: prev.title,
          start: prev.start instanceof Date ? prev.start.toISOString() : String(prev.start),
          end: prev.end instanceof Date ? prev.end.toISOString() : String(prev.end),
          location: prev.location, description: prev.description,
          isAllDay: prev.isAllDay, calendarId: prev.calendarId,
          attendees: prev.attendees ?? [], recurrence: prev.recurrence,
          isOnlineMeeting: prev.isOnlineMeeting ?? false,
          meetingUrl: prev.meetingUrl, alertMinutes: prev.alertMinutes,
          organizer, uid: organizer ? prev.uid : undefined,
        });
        break;
      }
      case 'createEvent':
        { const owner = eventOwner(entry.eventId) ?? activeAccountId;
        fireDeleteCalendarEvent(owner, entry.eventId, accounts.find((a) => a.id === owner)?.calendarEvents.find((e) => e.id === entry.eventId)); }
        break;
      // ── Contacts ──
      case 'editContact': {
        fireSaveContactEntry(contactOwner(entry.prevContact.id), entry.prevContact);
        break;
      }
      case 'deleteContact': {
        fireSaveContactEntry(entry.accountId, entry.prevContact);
        break;
      }
      case 'createContact':
        fireDeleteContactEntry(contactOwner(entry.contactId), entry.contactId);
        break;
    }
  }

  // Detect OS color-scheme preference
  let osDark = $state(typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches);

  $effect(() => {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    const handler = (e: MediaQueryListEvent) => { osDark = e.matches; };
    mq.addEventListener('change', handler);
    return () => mq.removeEventListener('change', handler);
  });

  // Resolve 'system' theme to actual light/dark
  let resolvedTheme = $derived(theme === 'system' ? (osDark ? 'dark' : 'light') : theme);

  // Apply theme + accent color to document. The accent is one hue angle; the
  // shades that hang off it are derived per theme in app.css, so switching
  // theme needs nothing here beyond the attribute.
  $effect(() => {
    document.documentElement.setAttribute('data-theme', resolvedTheme);
    applyAccent(accentColor);
  });

  // Load data from SQLite on mount
  let globalKeyHandler: ((e: KeyboardEvent) => void) | null = null;

  onMount(async () => {
    requestNotificationPermission();
    void startReminders(openFromReminder);
    refreshMutedAddresses();

    // Background offline-download worker emits batches of newly-downloaded
    // bodies. Merge them into the visible emails when they belong to the
    // active account (bodies for other accounts live in SQLite and re-hydrate
    // with searchText when the user switches to them).
    unlistenOffline = await listen<{
      accountId: string;
      updates: Array<{ id: string; body: string; preview: string; hasAttachment: boolean; authResults: string }>;
    }>('offline-bodies-updated', (event) => {
      const { accountId, updates } = event.payload;
      // Always refresh the search-coverage indicator — even for inactive
      // accounts, in case the user switches back while downloads continue.
      const loginId = activeAccount?.loginId || activeAccountId;
      if (accountId === loginId) scheduleOfflineStatusRefresh();

      if (accountId !== loginId) return;
      const byId = new Map(updates.map((u) => [u.id, u]));
      emails = emails.map((e) => {
        const u = byId.get(e.id);
        if (!u) return e;
        // Index the downloaded text but keep only the body already in hand. The
        // downloader runs unattended for hours; retaining every body it delivers
        // is what let the array grow with nobody at the keyboard. The HTML stays
        // in SQLite and is re-fetched if the message is opened.
        return {
          ...e,
          searchText: buildSearchText(u.body),
          mentions: mentionedAddresses(u.body),
          preview: u.preview || e.preview,
          authResults: u.authResults || e.authResults,
          hasAttachment: u.hasAttachment,
        };
      });
    });

    globalKeyHandler = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const target = e.target as HTMLElement;
      const isEditing = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.isContentEditable;

      // ── Don't intercept shortcuts when a modal/overlay/dialog is open ──
      if (showSettings || requireAccountSetup || folderModal || movePicker || starMenu) return;
      if (target instanceof Element && target.closest('[role="alertdialog"]')) return;
      if (target instanceof Element && target.closest('.ev-modal')) return;
      if (document.querySelector('.ev-delete-recur-dialog')) return;
      if (target instanceof Element && target.closest('.ct-modal')) return;
      if (icsImport) return;
      // Buttons and fields of the invitation card take Enter, Space and Tab themselves.
      if (target instanceof Element && target.closest('.invite-card') && !mod) return;

      // ── Ctrl+, (Cmd+, on macOS): open Settings from anywhere, compose included ──
      if (mod && e.key === ',') { e.preventDefault(); showSettings = true; return; }

      // ── Escape during a send countdown cancels that send, and nothing else ──
      if (delayedSend && escCancelsSend(e)) { e.preventDefault(); e.stopPropagation(); void cancelDelayedSend(); return; }

      // ── Compose-pane shortcuts (when composing) ──
      // Ctrl+S, Ctrl+Shift+S, Escape are handled by ComposePane's own keydown handler
      if (composeMode && activeDraftId) {
        if (mod && e.key === 'Enter') { e.preventDefault(); triggerComposeSend(); return; }
        if (e.key === 'Escape' || (mod && e.key === 's')) return; // let ComposePane handle
      }

      // ── Ctrl+Enter during a send countdown: send that message at once, unless a new reply has been typed ──
      if (mod && e.key === 'Enter' && delayedSend) {
        const typed = target?.isContentEditable ? (target.textContent ?? '').trim() || target.querySelector('img')
          : target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement ? target.value.trim() : '';
        if (!typed) { e.preventDefault(); e.stopPropagation(); void sendDelayedNow(); return; }
      }

      // ── Escape: clear search (all views; Calendar result pane auto-dismisses) ──
      if (e.key === 'Escape' && searchQuery.trim()) {
        e.preventDefault();
        searchQuery = '';
        return;
      }

      // ── Escape: clear multi-select checkboxes ──
      if (e.key === 'Escape' && multiSelectCount > 0) {
        e.preventDefault();
        checkedEmailIds = new Set();
        return;
      }

      // ── Block Ctrl+R/Ctrl+Shift+R webview reload (let mail reply handler consume it instead) ──
      if (mod && e.key === 'r') {
        if (activeNav !== 'mail' || !selectedEmail) { e.preventDefault(); return; }
      }

      // ── Find: Ctrl+F ──
      if (mod && e.key === 'f' && !e.shiftKey && !e.altKey) { e.preventDefault(); prevSearchFocus = { focusedPane, calInnerPane, selectedEmailId, selectedContactId, activeNav }; titleBarRef?.focusSearch(); return; }

      // ── Folder in focus: F2, Ctrl+Shift+M, Delete, Ctrl+Shift+P and the tree's Left/Right ──
      if (activeNav === 'mail' && focusedPane === 'folders' && folderPaneVisible && !isEditing && activeFolder
        && folderPaneRef?.handleKey(e, activeFolder)) {
        e.preventDefault();
        e.stopPropagation();
        return;
      }

      // ── Print: Ctrl+P ──
      if (mod && e.key === 'p') { e.preventDefault(); handlePrint(); return; }

      // ── Ctrl+1..N: switch section, in the navigation rail's order (main row or keypad digits) ──
      const sectionDigit = /^(?:Digit|Numpad)([1-9])$/.exec(e.code);
      if (mod && sectionDigit && !e.altKey && !e.shiftKey) {
        const item = NAV_ITEMS[Number(sectionDigit[1]) - 1];
        if (item) { e.preventDefault(); activeNav = item; }
        return;
      }

      // ── Alt+1..N: Switch account ──
      if (e.altKey && !mod && /^[1-9]$/.test(e.key)) {
        const idx = parseInt(e.key) - 1;
        if (idx < accounts.length) { e.preventDefault(); handleSelectAccount(accounts[idx].id); }
        return;
      }

      // ── Undo: Ctrl+Z (not in text fields — let native undo work there) ──
      if (mod && e.key === 'z' && !e.shiftKey && !isEditing) { e.preventDefault(); performUndo(); return; }

      // ── Ctrl+T: Go to today (calendar) ──
      if (mod && e.key === 't' && activeNav === 'calendar') { e.preventDefault(); calendarViewRef?.goToToday(); return; }

      // ── Ctrl+O: open an iCalendar file (calendar) ──
      if (mod && !e.shiftKey && e.key.toLowerCase() === 'o' && activeNav === 'calendar') { e.preventDefault(); pickCalendarFile(); return; }

      // ── Ctrl+Shift+N: New contact list (contacts view only) ──
      if (mod && e.shiftKey && (e.key === 'N' || e.key === 'n') && !isEditing && activeNav === 'contacts') {
        e.preventDefault();
        newContactListTrigger++;
        return;
      }

      // ── Ctrl+A: every message in the listed folder ──
      if (mod && !e.shiftKey && e.key === 'a' && !isEditing && activeNav === 'mail' && focusedPane === 'messages') {
        e.preventDefault();
        messageListRef?.selectAll();
        return;
      }

      // ── Ctrl+Shift+N: New subfolder under the folder in focus (folder pane only) ──
      if (mod && e.shiftKey && (e.key === 'N' || e.key === 'n') && !isEditing && activeNav === 'mail') {
        e.preventDefault();
        if (focusedPane === 'folders' && folderPaneVisible && activeFolder) folderPaneRef?.startCreate(activeFolder);
        return;
      }

      // ── Ctrl+N: New item based on active view ──
      if (mod && !e.shiftKey && e.key === 'n' && !isEditing) {
        e.preventDefault();
        if (activeNav === 'mail') handleCompose('new');
        else if (activeNav === 'calendar') newEventTrigger++;
        else if (activeNav === 'contacts') newContactTrigger++;
        return;
      }

      // ── Contacts detail pane: trap Tab, allow arrow nav regardless of focus target ──
      if (contactsFocusedPane === 'detail' && activeNav === 'contacts') {
        if (e.key === 'Tab') {
          // Let ContactsView's handleDetailKeydown manage Tab trapping
          return;
        }
        if (e.key === 'ArrowLeft') {
          e.preventDefault();
          e.stopPropagation();
          contactsViewRef?.navigateArrow(e.key);
          return;
        }
      }

      // ── Contacts shortcuts ──
      if (activeNav === 'contacts' && !isEditing) {
        if (e.shiftKey && e.key === 'E') { e.preventDefault(); editContactTrigger++; return; }
        if (e.key === 'Delete' || (mod && e.key === 'd')) { e.preventDefault(); deleteContactTrigger++; return; }
        if (mod && e.key === 'e') { e.preventDefault(); contactsViewRef?.emailSelected(); return; }
        if (mod && e.key === 'm') { e.preventDefault(); contactsViewRef?.meetSelected(); return; }
        if (mod && e.key === 'c') { e.preventDefault(); contactsViewRef?.callSelected(); return; }
        if (e.altKey && e.key === 'f') { e.preventDefault(); contactsViewRef?.toggleSelectedFavorite(); return; }
        if (e.altKey && e.key === 'm') { e.preventDefault(); contactsViewRef?.toggleShowMuted(); return; }
      }

      // ── Calendar search shortcuts ──
      if (activeNav === 'calendar' && !isEditing && searchQuery.trim()) {
        if (mod && e.key === 'e') { e.preventDefault(); calendarViewRef?.editSearchSelectedEvent(); return; }
        if (e.key === 'Delete' || (mod && e.key === 'd')) { e.preventDefault(); calendarViewRef?.deleteSearchSelectedEvent(); return; }
      }

      // ── Shift+J: join online meeting ──
      if (activeNav === 'calendar' && !isEditing && e.shiftKey && e.key === 'J') {
        e.preventDefault(); calendarViewRef?.joinMeeting(); return;
      }

      // ── Tab key: cycle inbox tabs when in messages pane (not during compose) ──
      if (e.key === 'Tab' && !e.shiftKey && !isEditing && activeNav === 'mail' && focusedPane === 'messages' && !mod && !composeMode) {
        e.preventDefault();
        messageListRef?.cycleInboxTab();
        return;
      }

      // ── Tab key: block in calendar search, switch view mode otherwise ──
      if (e.key === 'Tab' && !isEditing && activeNav === 'calendar' && !mod && !document.querySelector('.ev-modal') && searchQuery.trim()) {
        e.preventDefault();
        return;
      }
      if (e.key === 'Tab' && !isEditing && activeNav === 'calendar' && !mod && !document.querySelector('.ev-modal') && !searchQuery.trim()) {
        e.preventDefault();
        const modes: CalendarViewMode[] = ['day', 'week', 'month'];
        const idx = modes.indexOf(calendarViewMode);
        calendarViewMode = modes[e.shiftKey ? (idx - 1 + 3) % 3 : (idx + 1) % 3];
        return;
      }

      // ── Alt+H: toggle all headers in reading pane ──
      if (e.altKey && e.key === 'h' && activeNav === 'mail') { e.preventDefault(); showAllHeaders = !showAllHeaders; return; }

      // ── Alt+S: open Settings ──
      if (e.altKey && e.key === 's') { e.preventDefault(); showSettings = true; return; }

      // ── Ctrl+F5: sync (same as CommandBar Sync button) ──
      if (e.ctrlKey && e.key === 'F5') {
        e.preventDefault();
        if (activeNav === 'calendar') handleSyncCalendars();
        else if (activeNav === 'contacts') handleSyncContacts();
        else handleSyncCurrentAccount();
        return;
      }

      // ── Alt+F: toggle FolderPane visibility ──
      if (e.altKey && e.key === 'f' && activeNav === 'mail' && !isEditing) {
        e.preventDefault();
        folderPaneVisible = !folderPaneVisible;
        if (!folderPaneVisible && focusedPane === 'folders') focusedPane = 'messages';
        return;
      }

      // ── Calendar: Enter/Space/Esc ──
      if (activeNav === 'calendar' && !isEditing && ['Enter', ' ', 'Escape'].includes(e.key)) {
        // Enter/Space in cal-list: toggle the focused calendar item
        if (['Enter', ' '].includes(e.key) && focusedPane === 'cal-sidebar' && calInnerPane === 'cal-list-inner') {
          e.preventDefault(); e.stopPropagation();
          calendarViewRef?.toggleFocusedCalListItem();
          return;
        }

        if (e.key === 'Enter' && focusedPane === 'cal-sidebar' && calInnerPane === 'none') {
          e.preventDefault(); e.stopPropagation();
          calInnerPane = 'cal-mini-inner';
          return;
        }

        if (e.key === 'Enter' && focusedPane === 'cal-main' && calInnerPane === 'cal-main-inner' && !calendarViewRef?.hasDetailModal()) {
          e.preventDefault(); e.stopPropagation();
          calendarViewRef?.navigateMainCal('Enter');
          return;
        }

        // ── Escape: exit calendar inner pane ──
        if (e.key === 'Escape' && !calendarViewRef?.hasDetailModal()) {
            e.preventDefault();
            if (calendarViewRef?.clearSelection()) return;
            focusedPane = 'cal-sidebar';
            calInnerPane = 'none';
            return;
        }
      }

      // ── Arrow key navigation (not editing) ──
      if (!isEditing && ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
        // Rail navigation (shared across mail & contacts)
        if (focusedPane === 'rail') {
          e.preventDefault();
          e.stopPropagation();
          const navItems: NavItem[] = ['mail', 'calendar', 'contacts', 'tasks'];
          if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
            const down = e.key === 'ArrowDown';
            const curIdx = navItems.indexOf(activeNav);
            const nextIdx = down ? Math.min(curIdx + 1, navItems.length - 1) : Math.max(curIdx - 1, 0);
            if (curIdx !== nextIdx) {
              activeNav = navItems[nextIdx];
              newEventTrigger = 0; newContactTrigger = 0; newContactListTrigger = 0; editContactTrigger = 0; deleteContactTrigger = 0; contactsInListMode = false;
            }
          } else if (e.key === 'ArrowRight') {
            if (activeNav === 'mail') {
              focusedPane = folderPaneVisible ? 'folders' : 'messages';
              if (!folderPaneVisible && !selectedEmailId && messageVisibleList.length > 0) {
                selectedEmailId = messageVisibleList[0].id;
              }
            }
            else if (activeNav === 'contacts') { focusedPane = 'folders'; contactsRequestFocusPane = 'nav'; }
            else if (activeNav === 'calendar') { focusedPane = 'cal-sidebar'; calInnerPane = 'none'; }
          }
          return;
        }

        // Mail arrow navigation
        if (activeNav === 'mail') {
          e.preventDefault();

          if (e.key === 'ArrowRight' && focusedPane === 'folders') {
            if (messageVisibleList.length === 0) return;
            focusedPane = 'messages';
            if (!selectedEmailId) {
              selectedEmailId = messageVisibleList[0].id;
            }
            return;
          }
          if (e.key === 'ArrowLeft' && focusedPane === 'messages') {
            focusedPane = folderPaneVisible ? 'folders' : 'rail';
            return;
          }
          if (e.key === 'ArrowRight' && focusedPane === 'messages') {
            if (composeMode) {
              focusedPane = 'compose';
              requestAnimationFrame(() => composePaneRef?.focus());
            } else if (selectedEmail) {
              focusedPane = 'reading';
              readingPaneRef?.focus();
            }
            return;
          }
          if (e.key === 'ArrowLeft' && (focusedPane === 'reading' || focusedPane === 'compose')) {
            focusedPane = 'messages';
            return;
          }
          if (e.key === 'ArrowLeft' && focusedPane === 'folders') {
            focusedPane = 'rail';
            return;
          }

          if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
            const down = e.key === 'ArrowDown';
            if (focusedPane === 'reading') {
              readingPaneRef?.scroll(down ? 100 : -100);
              return;
            }
            if (focusedPane === 'folders' && folderPaneVisible) {
              const next = folderPaneRef?.neighbour(down);
              if (next && next !== activeFolder) handleSelectFolder(next);
            } else if (focusedPane === 'messages' && e.shiftKey) {
              const next = messageListRef?.extend(down);
              if (next) selectedEmailId = next.id;
            } else if (focusedPane === 'messages') {
              const next = messageListRef?.neighbour(down);
              if (next && next.id !== selectedEmailId) selectedEmailId = next.id;
            }
          }
          return;
        }

        // Calendar arrow navigation
        if (activeNav === 'calendar') {
          // Let the event detail modal handle keys when it's open
          if (calendarViewRef?.hasDetailModal()) return;
          e.preventDefault();
          e.stopPropagation();
          // Inner pane navigation - forward to CalendarView
          if (calInnerPane === 'cal-mini-inner') { calendarViewRef?.navigateMiniCal(e.key); return; }
          if (calInnerPane === 'cal-main-inner' && !searchQuery.trim()) { calendarViewRef?.navigateMainCal(e.key, e.shiftKey); return; }
          if (focusedPane === 'cal-sidebar') {
            if (e.key === 'ArrowLeft') {
                calInnerPane = 'none';
                focusedPane = 'rail';
            }
            else if (e.key === 'ArrowRight') {
                focusedPane = 'cal-main';
                if (searchQuery.trim()) {
                  calendarViewRef?.focusSearchResults();
                } else {
                  calInnerPane = 'cal-main-inner';
                }
            }
            else if (e.key === 'ArrowDown' && calInnerPane === 'none') {
                calInnerPane = 'cal-list-inner';
                calendarViewRef?.navigateCalList(e.key);
            } 
            else if (['ArrowUp', 'ArrowDown'].includes(e.key) && calInnerPane === 'cal-list-inner') {
                const result = calendarViewRef?.navigateCalList(e.key);
                if (result === 'at-top') calInnerPane = 'none';
            }
          } else if (focusedPane === 'cal-main') {
            if (searchQuery.trim()) {
              const handled = calendarViewRef?.navigateSearchResults(e.key) ?? false;
              if (!handled) {
                focusedPane = 'cal-sidebar';
                calInnerPane = 'cal-list-inner';
                calendarViewRef?.navigateCalList('ArrowDown');
              }
            } else if (e.key === 'ArrowLeft') {
              focusedPane = 'cal-sidebar';
              calInnerPane = 'none';
            } else {
              calInnerPane = 'cal-main-inner';
            }
          }
          return;
        }

        // Contacts arrow navigation
        if (activeNav === 'contacts') {
          e.preventDefault();
          if (e.key === 'ArrowLeft' && contactsFocusedPane === 'nav') {
            focusedPane = 'rail';
            contactsRequestFocusPane = 'none';
            return;
          }
          contactsViewRef?.navigateArrow(e.key);
          return;
        }
      }

      // ── Mail shortcuts (mail view, with an open or a ticked message) ──
      if (activeNav !== 'mail' || (!selectedEmail && checkedEmailIds.size === 0)) return;

      // Message list: Space checks the current row, Enter opens it in the reading pane.
      if (selectedEmail && focusedPane === 'messages' && !isEditing && !mod && selectedEmail.folder !== 'drafts') {
        if (e.key === ' ') {
          e.preventDefault(); e.stopPropagation();
          const next = new Set(checkedEmailIds);
          if (!next.delete(selectedEmail.id)) next.add(selectedEmail.id);
          checkedEmailIds = next;
          return;
        }
        if (e.key === 'Enter') {
          e.preventDefault(); e.stopPropagation();
          handleSelectEmail(selectedEmail);
          focusedPane = 'reading';
          readingPaneRef?.focus();
          return;
        }
      }

      // Enter on a selected draft focuses its composer (the drafts auto-open
      // effect has already put it on screen)
      if (selectedEmail && e.key === 'Enter' && !mod && selectedEmail.folder === 'drafts' && !isEditing) {
        e.preventDefault();
        if (activeDraftId === selectedEmail.id) {
          focusedPane = 'compose';
          composePaneRef?.focus();
        }
        return;
      }

      // Keys typed in a field stay in the field; Ctrl+R is cancelled so the webview does not reload.
      if (isEditing) { if (mod && e.key === 'r') e.preventDefault(); return; }

      // Delete: Delete or Ctrl+D
      if (e.key === 'Delete' || (mod && e.key === 'd')) { e.preventDefault(); handleDeleteSelectedEmail(e.key === 'Delete' && e.shiftKey); return; }
      // Flag: Insert, as in Outlook
      if (e.key === 'Insert' && !mod && !e.shiftKey && !e.altKey && (focusedPane === 'messages' || focusedPane === 'reading')) { e.preventDefault(); toggleStarSelection(); return; }
      // Archive: Backspace
      if (e.key === 'Backspace' && !mod && !e.shiftKey) { e.preventDefault(); handleArchiveSelectedEmail(); return; }
      // Move: Ctrl+Shift+V — toggle move menu in CommandBar
      if (mod && e.shiftKey && e.key === 'V') { e.preventDefault(); showMoveMenu = !showMoveMenu; return; }
      // Move to…: Ctrl+Shift+M, a picker with a filter field (the folder pane uses it to move the folder)
      if (mod && e.shiftKey && !e.altKey && e.code === 'KeyM' && (focusedPane === 'messages' || focusedPane === 'reading')) { e.preventDefault(); openMovePicker(); return; }
      // Reply: Ctrl+R / Reply All: Ctrl+Shift+R
      if (mod && e.key === 'r') { e.preventDefault(); if (!selectedEmail?.noReply) handleCompose(e.shiftKey ? 'replyAll' : 'reply'); return; }
      // Forward: Ctrl+Shift+F
      if (selectedEmail && mod && e.shiftKey && e.key === 'F') { e.preventDefault(); handleCompose('forward'); return; }
      // Junk: Ctrl+J
      if (mod && e.key === 'j') { e.preventDefault(); handleJunkSelectedEmail(); return; }
      // Mark as read: Ctrl+Q
      if (mod && e.key === 'q') { e.preventDefault(); handleMarkSelectedRead(); return; }
      // Mark as unread: Ctrl+U
      if (mod && e.key === 'u') { e.preventDefault(); handleMarkSelectedUnread(); return; }
    };
    document.addEventListener('keydown', globalKeyHandler, true);

    // Suppress the default WebView2 context menu (which contains a "Print"
    // entry whose overlay sticks to the top edge of the webview).
    document.addEventListener('contextmenu', (e) => e.preventDefault());

    try {
      const loadedAccounts = await loadAccounts();
      const loadedTheme = await loadTheme();
      const loadedAccent = await loadAccentColor();
      const loadedLocale = await loadLocale();
      setLocale(loadedLocale ?? detectLocale());
      const [, lastAccountId, lastFolder, savedView] = await Promise.all([
        Promise.all([loadMailView(), loadFolderColours(), loadSendDelay(), loadShownSince(), loadRemoteImages(), loadBlockedTypes(), loadUpdateSettings()]),
        loadSetting('lastAccountId'), loadSetting('lastFolder'), loadSetting('accountView'),
      ]);
      if (savedView && loadedAccounts.some((a) => a.id === savedView)) accountView = savedView;
      accounts = loadedAccounts;
      theme = loadedTheme;
      accentColor = loadedAccent;
      if (accounts.length > 0) {
        const startAccount = accounts.find((a) => a.id === (accountView === 'all' ? lastAccountId : accountView)) ?? accounts[0];
        applyAccountState(startAccount.id, accounts);
        if (lastFolder && (lastFolder === 'outbox' || lastFolder === 'starred' || startAccount.folders.some((f) => f.id === lastFolder))) handleSelectFolder(lastFolder);
        if (accounts.length > 1 && accountView === 'all') handleSelectFolder(UNIFIED);
        contactLists = await allContactLists();
        try { hiddenBooks = JSON.parse((await loadSetting('contacts.hiddenBooks')) ?? '{}'); } catch { hiddenBooks = {}; }
        startupStatus = 'ready';
        launchMailArg().then((arg) => { if (arg) openMailArg(arg, startAccount.id, startAccount.signature ?? ''); }).catch(() => {});
        // Reading-path memory bench (debug builds, opt-in). Drives selection
        // directly so it never marks mail read or touches IMAP.
        const benchHost = {
          accounts: () => accounts.map((a) => ({ id: a.id })),
          activeAccountId: () => activeAccountId,
          selectAccount: (id: string) => handleSelectAccount(id),
          emails: () => emails,
          select: (id: string) => { selectedEmailId = id; },
          fetchBody: (accountId: string, id: string) => {
            if (fetchingBodyId !== id) { fetchingBodyId = id; fireFetchEmailBody(accountId, id); }
          },
        };
        installActivityConsole();
        installBenchConsole(benchHost);
        void startBenchIfConfigured(benchHost);
        // Trigger initial sync for configured accounts (non-blocking)
        handleSyncAll();
        void runSettingsSync().then((changed) => { if (changed) location.reload(); });
        // Set up periodic per-account sync check (every 60s)
        syncTimerId = setInterval(() => handlePerAccountSync(), 60_000);
        // Listen for backend push after a message is sent (sync Sent folder + \Answered flag).
        // MUST go through subscribeSent, not a raw listen: subscribeSent is what
        // decrements the send op's network-activity counter (fireSendEmail
        // increments it). A raw listen ran the sync but left the counter stuck,
        // so the activity indicator spun forever after every successful send.
        subscribeSent((acctId) => {
          if (!syncing) void reloadFromDb().catch(() => {});
          handleSyncAccount(acctId);
          void refreshOutbox();
        }).then((unlisten) => { unlistenMailSent = unlisten; });
        listen('mail:local-change', () => { if (!syncing) void reloadFromDb().catch(() => {}); }).then((unlisten) => { unlistenLocalChange = unlisten; });
        // IMAP IDLE saw the Inbox change: sync that Inbox now, or as soon as a running sync ends.
        listen<string>('mail:inbox-changed', (e) => syncInboxWhenFree(e.payload)).then((unlisten) => { unlistenInboxChanged = unlisten; });
        subscribeSyncProgress((p) => { if (syncing) syncProgress = p; }).then((unlisten) => { unlistenSyncProgress = unlisten; });
        // Phase 1: backend pushes echoes via the mail event channels. The store
        // filters stale echoes; we apply the new values to the relevant emails array.
        subscribeFlagEvents(applyFlagEcho).then((unlisten) => { unlistenFlagEvents = unlisten; });
        subscribeFolderEvents(applyFolderEcho).then((unlisten) => { unlistenFolderEvents = unlisten; });
        listen<{ emailId: string; by: string }>('mail:email-auto-moved', (ev) => applyAutoMovedEcho(ev.payload));
        subscribeRemovedEvents(applyRemovedEcho).then((unlisten) => { unlistenRemovedEvents = unlisten; });
        subscribeBodyFetched(applyBodyEcho).then((unlisten) => { unlistenBodyFetched = unlisten; });
        subscribePreviewsFetched(applyPreviewsEcho).then((unlisten) => { unlistenPreviewsFetched = unlisten; });
        subscribeSendFailed(applySendFailedEcho).then((unlisten) => { unlistenSendFailed = unlisten; });
        subscribeDraftGenerated(applyDraftGeneratedEcho).then((unlisten) => { unlistenDraftGenerated = unlisten; });
        // Phase 2: calendar event echoes.
        subscribeEventUpserted(applyEventUpsertedEcho).then((unlisten) => { unlistenEventUpserted = unlisten; });
        subscribeEventRemoved(applyEventRemovedEcho).then((unlisten) => { unlistenEventRemoved = unlisten; });
        subscribeInvitationResult(applyInvitationResult);
        listen<{ eventId: string; email: string; status: string }>('calendar:attendee-status', (ev) => applyAttendeeStatus(ev.payload));
        // Phase 3: contact + list echoes.
        subscribeContactUpserted(applyContactUpsertedEcho).then((unlisten) => { unlistenContactUpserted = unlisten; });
        subscribeContactRemoved(applyContactRemovedEcho).then((unlisten) => { unlistenContactRemoved = unlisten; });
        subscribeContactSaveFailed(applyContactSaveFailedEcho).then((unlisten) => { unlistenContactSaveFailed = unlisten; });
        subscribeContactFavoriteChanged(applyContactFavoriteEcho).then((unlisten) => { unlistenContactFavorite = unlisten; });
        subscribeContactListUpserted(applyContactListUpsertedEcho).then((unlisten) => { unlistenContactListUpserted = unlisten; });
        subscribeContactListRemoved(applyContactListRemovedEcho).then((unlisten) => { unlistenContactListRemoved = unlisten; });
      }

      // Phase 4: settings echoes. Registered regardless of whether accounts
      // exist — required so the account-upserted echo can populate state
      // when the user adds their first account in the setup flow.
      subscribeSettingsAccountUpserted(applySettingsAccountUpsertedEcho).then((u) => { unlistenSettingsAccountUpserted = u; });
      subscribeSettingsAccountRemoved(applySettingsAccountRemovedEcho).then((u) => { unlistenSettingsAccountRemoved = u; });
      subscribeSettingsAccountsReordered(applySettingsAccountsReorderedEcho).then((u) => { unlistenSettingsAccountsReordered = u; });
      subscribeSettingsKvChanged(applySettingsKvChangedEcho).then((u) => { unlistenSettingsKvChanged = u; });
      subscribeSettingsStorageQuotaChanged(applySettingsStorageQuotaEcho).then((u) => { unlistenSettingsStorageQuota = u; });
      subscribeSettingsOfflineDownloadChanged(applySettingsOfflineDownloadEcho).then((u) => { unlistenSettingsOfflineDownload = u; });
      subscribeSettingsMailServerSaved(applySettingsMailServerSavedEcho).then((u) => { unlistenSettingsMailServer = u; });
      subscribeSettingsCalDavSaved(applySettingsCalDavSavedEcho).then((u) => { unlistenSettingsCalDav = u; });
      subscribeSettingsCardDavSaved(applySettingsCardDavSavedEcho).then((u) => { unlistenSettingsCardDav = u; });
      subscribeSettingsDavServerChanged(applySettingsDavServerEcho).then((u) => { unlistenSettingsDavServer = u; });
      subscribeSettingsDavUsersChanged(applySettingsDavUsersEcho).then((u) => { unlistenSettingsDavUsers = u; });
      // AI config: track the global `enabled` flag so the "AI draft" button can
      // gate itself. Initial read + live updates via the settings echo.
      getAiConfig().then((c) => { if (c) aiDraftAvailable = c.enabled && c.baseUrl.trim() !== ''; }).catch(() => {});
      subscribeSettingsAiConfigChanged((ev) => { aiDraftAvailable = ev.enabled && ev.baseUrl.trim() !== ''; }).then((u) => { unlistenSettingsAiConfig = u; });

      // Initial settings reads — subsequent changes arrive via the echoes above.
      refreshStorageInfo();
      getDavServerStatus().then((addr) => { davServerAddr = addr; }).catch((err) => {
        console.error('Failed to read DAV server status:', err);
      });
      listDavUsers().then((users) => { davUsers = users; }).catch((err) => {
        console.error('Failed to read DAV users:', err);
      });
      Promise.all(
        accounts.map((a) => getAccountOfflineDownload(a.id).then((v) => [a.id, v] as const).catch(() => [a.id, false] as const)),
      ).then((pairs) => {
        offlineDownloadByAccount = Object.fromEntries(pairs);
      });

      if (accounts.length === 0) {
        requireAccountSetup = true;
        startupStatus = 'needs-account';
      }
    } catch (error) {
      console.error('Failed to initialize app state', error);
      startupError = error instanceof Error ? error.message : 'Failed to initialize app state';
      accounts = [];
      requireAccountSetup = true;
      startupStatus = 'needs-account';
    } finally {
      if (accounts.length === 0) {
        showSettings = true;
      }
      dataReady = true;
    }
  });

  const stopUpdateChecks = installUpdateChecks();

  onDestroy(() => {
    stopUpdateChecks();
    // Best-effort: catch a draft still inside the debounce window on teardown.
    flushPersistDraft();
    if (syncTimerId) clearInterval(syncTimerId);
    if (unlistenMailSent) unlistenMailSent();
    if (unlistenLocalChange) unlistenLocalChange();
    if (unlistenInboxChanged) unlistenInboxChanged();
    unlistenSyncProgress?.();
    if (unlistenOffline) unlistenOffline();
    if (unlistenFlagEvents) unlistenFlagEvents();
    if (unlistenFolderEvents) unlistenFolderEvents();
    if (unlistenRemovedEvents) unlistenRemovedEvents();
    if (unlistenBodyFetched) unlistenBodyFetched();
    if (unlistenPreviewsFetched) unlistenPreviewsFetched();
    if (unlistenSendFailed) unlistenSendFailed();
    if (unlistenDraftGenerated) unlistenDraftGenerated();
    if (unlistenSettingsAiConfig) unlistenSettingsAiConfig();
    if (unlistenEventUpserted) unlistenEventUpserted();
    if (unlistenEventRemoved) unlistenEventRemoved();
    if (unlistenContactUpserted) unlistenContactUpserted();
    if (unlistenContactRemoved) unlistenContactRemoved();
    if (unlistenContactSaveFailed) unlistenContactSaveFailed();
    if (unlistenContactFavorite) unlistenContactFavorite();
    if (unlistenContactListUpserted) unlistenContactListUpserted();
    if (unlistenContactListRemoved) unlistenContactListRemoved();
    if (unlistenSettingsAccountUpserted) unlistenSettingsAccountUpserted();
    if (unlistenSettingsAccountRemoved) unlistenSettingsAccountRemoved();
    if (unlistenSettingsAccountsReordered) unlistenSettingsAccountsReordered();
    if (unlistenSettingsKvChanged) unlistenSettingsKvChanged();
    if (unlistenSettingsStorageQuota) unlistenSettingsStorageQuota();
    if (unlistenSettingsOfflineDownload) unlistenSettingsOfflineDownload();
    if (unlistenSettingsMailServer) unlistenSettingsMailServer();
    if (unlistenSettingsCalDav) unlistenSettingsCalDav();
    if (unlistenSettingsCardDav) unlistenSettingsCardDav();
    if (unlistenSettingsDavServer) unlistenSettingsDavServer();
    if (unlistenSettingsDavUsers) unlistenSettingsDavUsers();
    if (globalKeyHandler) document.removeEventListener('keydown', globalKeyHandler, true);
    clearAlertQueue();
  });

  // Rebuild event alert queue whenever calendar events change across any account
  // Also rebuilt each new day: the queue looks a week ahead from when it was built.
  let todayKey = $derived(clockToday().toDateString());
  $effect(() => {
    const allEvents = accounts.flatMap((a) => a.calendarEvents);
    void todayKey;
    rebuildAlertQueue(allEvents);
  });

  let activeAccount = $derived(accounts.find((a) => a.id === activeAccountId) ?? null);
  let activeFolders = $derived(foldersOf(activeAccount));
  function foldersOf(acct: Account | null) {
    const list = (acct?.folders ?? []).map((f) => ({ ...f, colour: folderColour(acct!.id, f.id) }));
    // The Outbox is local to this PC; the server has no such folder.
    const outbox = { id: 'outbox', name: t('folders.outbox'), icon: 'outbox', isFavorite: false };
    const after = list.findIndex((f) => f.id === 'drafts');
    return after < 0 ? [...list, outbox] : [...list.slice(0, after + 1), outbox, ...list.slice(after + 1)];
  }

  // 'all', or the one account whose folders the sidebar shows.
  let accountView = $state('all');
  let sidebarAccounts = $derived(accountView === 'all' ? accounts : accounts.filter((a) => a.id === accountView));
  const accountName = (a: Account) => a.alias || a.name;
  /** The name, with the address where another account has the same name. */
  const accountLabel = (a: Account) =>
    accounts.some((b) => b.id !== a.id && accountName(b) === accountName(a)) ? `${accountName(a)} (${a.email})` : accountName(a);
  // Accounts collapsed in each sidebar, kept on this PC: the mail sidebar by account id, the
  // Calendar, Contacts and Tasks sidebars by `<sidebar>:<account id>`, each on its own.
  const SIDEBARS = ['', 'calendar:', 'contacts:', 'tasks:'];
  let collapsedAccounts = $state<Record<string, boolean>>({});
  const collapsedKey = (key: string) => `account.collapsed:${key}`;
  const collapsedLoaded = new Set<string>();
  $effect(() => {
    for (const { id } of accounts) {
      if (collapsedLoaded.has(id)) continue;
      collapsedLoaded.add(id);
      for (const sidebar of SIDEBARS) {
        const key = sidebar + id;
        loadSetting(collapsedKey(key)).then((v) => { if (v === 'true') collapsedAccounts[key] = true; }).catch(() => {});
      }
    }
  });
  function toggleAccountCollapsed(key: string) {
    collapsedAccounts[key] = !collapsedAccounts[key];
    fireSetSetting(collapsedKey(key), String(collapsedAccounts[key]));
  }
  /** What the Calendar, Contacts and Tasks sidebars take to collapse and manage an account. */
  const accountHeadFor = (sidebar: 'calendar' | 'contacts' | 'tasks') => ({
    collapsed: (id: string) => !!collapsedAccounts[`${sidebar}:${id}`],
    onToggle: (id: string) => toggleAccountCollapsed(`${sidebar}:${id}`),
    onManage: (id: string) => manageAccount(id),
  });

  // The account Settings opens on, set by "Manage account".
  let settingsAccountId = $state<string | null>(null);
  // "Create rule" opens Settings on Rules with the form filled in.
  let settingsTab = $state<'general' | 'rules'>('general');
  let settingsRuleDraft = $state<Partial<MailRule> | null>(null);
  function openCreateRule(draft: Partial<MailRule>) {
    settingsRuleDraft = draft;
    settingsTab = 'rules';
    showSettings = true;
  }
  /** After repeated hand moves of one sender to one folder, with AI configured: offer a rule, never make one. */
  let ruleSuggestion = $state<MailRuleSuggestion | null>(null);
  async function checkRuleSuggestion(accountId: string) {
    try { ruleSuggestion = await mailRuleSuggestion(accountId); } catch { /* a suggestion is optional */ }
  }
  function acceptRuleSuggestion(s: MailRuleSuggestion) {
    ruleSuggestion = null;
    void dismissMailRuleSuggestion(s).catch(() => {});
    openCreateRule({ accountId: s.accountId, fromContains: s.sender, action: 'move', targetFolder: s.folder });
  }
  function dismissRuleSuggestion(s: MailRuleSuggestion) {
    ruleSuggestion = null;
    void dismissMailRuleSuggestion(s).catch(() => {});
  }
  function manageAccount(id: string) {
    settingsAccountId = id;
    showSettings = true;
  }

  /** Calendar, Contacts and Tasks show every account; with one account there is no header. */
  const accountGroups = $derived(accounts.length > 1
    ? accounts.map((a) => ({ id: a.id, label: accountLabel(a), name: accountName(a), email: a.email, color: a.color, initials: a.initials, avatarUrl: a.avatarUrl }))
    : []);

  /** Every account's calendars, each account's own before its shared ones; a switch already moved keeps its setting. */
  function allCategories(list = accounts) {
    const shown = new Map(calendarCategories.map((c) => [`${c.accountId}|${c.id}`, c.visible]));
    return list.flatMap((a) => [...a.calendarCategories]
      .sort((x, y) => Number(x.group === 'other') - Number(y.group === 'other'))
      .map((c) => ({ ...c, accountId: a.id, visible: shown.get(`${a.id}|${c.id}`) ?? c.visible })));
  }
  const calendarOwner = (calendarId: string) => calendarCategories.find((c) => c.id === calendarId)?.accountId ?? activeAccountId;
  const eventOwner = (eventId: string) => accounts.find((a) => a.calendarEvents.some((e) => e.id === eventId))?.id;
  /** Every account's contact lists, each marked with its account. */
  async function allContactLists() {
    return (await Promise.all(accounts.map(async (a) => (await getContactLists(a.id)).map((l) => ({ ...l, accountId: a.id }))))).flat();
  }
  // Address books per account, and those switched off: account id → book URLs, '' for this computer.
  let addressBooks = $state<Record<string, AddressBook[]>>({});
  let hiddenBooks = $state<Record<string, string[]>>({});
  const accountIds = $derived(accounts.map((a) => a.id).join(' '));
  $effect(() => {
    if (activeNav !== 'contacts' || !accountIds) return;
    void Promise.all(accountIds.split(' ').map(async (id) => [id, await listAddressBooks(id)] as const)).then((pairs) => (addressBooks = Object.fromEntries(pairs)));
  });
  const bookShown = (accountId: string, book = '') => !hiddenBooks[accountId]?.includes(book);
  const visibleContacts = $derived(accounts.flatMap((a) => a.contacts.filter((c) => bookShown(a.id, c.book))));
  const bookGroups = $derived(accounts.map((a) => ({
    group: accountGroups.find((g) => g.id === a.id) ?? null,
    accountId: a.id,
    books: [
      ...(addressBooks[a.id] ?? []).map((b) => ({ url: b.url, name: b.name })),
      ...(a.contacts.some((c) => !c.book) || !addressBooks[a.id]?.length ? [{ url: '', name: t('contacts.localBook') }] : []),
    ].map((b) => ({ ...b, visible: bookShown(a.id, b.url) })),
  })));
  function toggleBook(accountId: string, url: string) {
    const hidden = hiddenBooks[accountId] ?? [];
    hiddenBooks = { ...hiddenBooks, [accountId]: hidden.includes(url) ? hidden.filter((u) => u !== url) : [...hidden, url] };
    fireSetSetting('contacts.hiddenBooks', JSON.stringify(hiddenBooks));
  }
  const contactOwner = (contactId: string) => accounts.find((a) => a.contacts.some((c) => c.id === contactId))?.id ?? activeAccountId;

  function saveCalendarVisibility() {
    for (const a of accounts) void saveHiddenCalendars(a.id, calendarCategories.filter((c) => c.accountId === a.id));
  }

  function chooseAccountView(value: string) {
    accountView = value;
    if (value !== 'all') void handleSelectAccount(value);
    if (value !== 'all' && unified) handleSelectFolder('inbox');
  }

  /** A folder action in another account's pane first puts that account on screen. */
  function inAccount<A extends unknown[]>(accountId: string, fn: (...args: A) => void) {
    return (...args: A) => {
      if (accountId !== activeAccountId) { void handleSelectAccount(accountId); focusedPane = 'folders'; }
      fn(...args);
    };
  }

  // ── Outbox: messages not yet accepted by the server ──
  let outboxEntries = $state<OutboxEntry[]>([]);
  async function refreshOutbox() {
    const id = activeAccountId;
    if (!id) return;
    const list = await listOutbox(id).catch(() => [] as OutboxEntry[]);
    if (id === activeAccountId) outboxEntries = list;
  }
  $effect(() => { if (activeAccountId) void refreshOutbox(); });
  function outboxState(o: OutboxEntry): string {
    if (o.status === 'sending') return t('outbox.sending');
    if (o.status === 'failed') return t('outbox.failed', { reason: o.error ?? '' });
    return o.error ? t('outbox.waitingAfterError', { reason: o.error }) : t('outbox.waiting');
  }
  let outboxEmails = $derived(outboxEntries.map((o): Email => {
    const acct = activeAccount;
    const contact = (a: string) => ({ name: a, email: a, initials: initialsOf('', a), color: '#666' });
    return {
      id: `outbox:${o.id}`,
      from: { name: acct?.alias || acct?.name || '', email: acct?.email ?? '', initials: acct?.initials ?? '', color: acct?.color ?? '#666' },
      to: o.to.map(contact),
      cc: o.cc.length ? o.cc.map(contact) : undefined,
      subject: o.subject || t('messageList.noSubject'),
      preview: outboxState(o),
      body: o.bodyHtml,
      date: new Date(o.createdAt),
      isRead: true, isStarred: false, isPinned: false,
      hasAttachment: o.attachments.length > 0,
      folder: 'outbox',
    };
  }));

  async function handleOutboxRetry(o: OutboxEntry) {
    await retryOutboxMessage(o.id).catch(() => {});
    await refreshOutbox();
    if (activeAccountId) await flushOutbox(activeAccountId).catch(() => {});
    await refreshOutbox();
  }

  async function handleOutboxDelete(o: OutboxEntry) {
    await deleteOutboxMessage(o.id, false).catch((e) => showToast(String(e)));
    if (selectedEmailId === `outbox:${o.id}`) selectedEmailId = '';
    await refreshOutbox();
  }

  // ── Settings stored on a newly added account: offer to follow them ──
  type StoredOffer = { accountId: string; pc: string | null; updated: string | null; passphrase: string; error: string; busy: boolean };
  let storedOffer = $state<StoredOffer | null>(null);

  /** Ask once the account's servers are first saved; the newest profile this PC does not follow is offered. */
  async function offerStoredSettings(accountId: string) {
    try {
      const found = (await storedSyncProfiles(accountId)).filter((p) => !p.followed);
      found.sort((a, b) => (b.updated ?? '').localeCompare(a.updated ?? ''));
      if (found.length) storedOffer = { accountId, pc: found[0].pc, updated: found[0].updated, passphrase: '', error: '', busy: false };
    } catch (e) {
      console.error('settings_sync_stored rejected:', e);
    }
  }

  async function useStoredSettings() {
    const offer = storedOffer;
    if (!offer || offer.busy) return;
    offer.busy = true;
    offer.error = '';
    try {
      const names = await discoverSyncProfiles(offer.accountId, offer.passphrase);
      if (names.length) { location.reload(); return; }
      offer.error = t('settingsSync.noneOpened');
    } catch (e) {
      offer.error = e instanceof Error ? e.message : String(e);
    } finally {
      offer.busy = false;
    }
  }

  // ── Delayed send: the message waits in the Outbox while a toast counts down ──
  type DelayedSend = { id: string; accountId: string; remaining: number; total: number; pendingId?: string; restore: { draft: ComposeDraft; mode: ComposeMode | null; replyTo: Email | null; quick?: { pendingId: string; text: string; options: QuickReplyOptions } } | null };
  let delayedSend = $state<DelayedSend | null>(null);

  // Replies from the reply box and the composer, shown in their conversation from the moment they are sent off.
  type PendingQuickReply = { id: string; replyToId: string; text: string; html?: string; from: string; createdAt: number; sent: boolean };
  let pendingQuickReplies = $state<PendingQuickReply[]>([]);
  let pendingReplyViews = $derived<PendingReply[]>(pendingQuickReplies.map((p) => ({
    ...p, remaining: !p.sent && delayedSend?.pendingId === p.id ? delayedSend.remaining : null, total: delayedSend?.total,
  })));
  const markPendingSent = (id: string | undefined) => {
    if (id) pendingQuickReplies = pendingQuickReplies.map((p) => (p.id === id ? { ...p, sent: true } : p));
  };
  // An undone reply goes back into the reply box it came from.
  let restoreQuickReply = $state<{ replyToId: string; text: string; options: QuickReplyOptions } | null>(null);
  let delayedTimer: ReturnType<typeof setInterval> | null = null;
  let sendDelayAsk = $state<((seconds: number) => void) | null>(null);

  function askSendDelay(): Promise<number> {
    return new Promise((resolve) => { sendDelayAsk = (s) => { sendDelayAsk = null; resolve(s); }; });
  }

  function delayLabel(s: number): string {
    return s === 0 ? t('sendDelay.off') : t('sendDelay.seconds', { seconds: s });
  }

  async function startDelayedSend(accountId: string, outbound: import('$lib/data/dataService').OutboundEmail, delay: number, restore: DelayedSend['restore'], pendingId = restore?.quick?.pendingId) {
    if (delayedSend) void sendDelayedNow();
    let id: string;
    try { id = await queueDelayedEmail(accountId, outbound, delay); }
    catch { fireSendEmail(accountId, outbound); markPendingSent(pendingId); return; }
    delayedSend = { id, accountId, remaining: delay, total: delay, restore, pendingId };
    void refreshOutbox();
    if (delayedTimer) clearInterval(delayedTimer);
    delayedTimer = setInterval(() => {
      if (!delayedSend) return;
      delayedSend.remaining -= 1;
      if (delayedSend.remaining <= 0) void sendDelayedNow();
    }, 1000);
  }

  function stopDelayedTimer() {
    if (delayedTimer) clearInterval(delayedTimer);
    delayedTimer = null;
  }

  async function sendDelayedNow() {
    const d = delayedSend;
    if (!d) return;
    delayedSend = null;
    stopDelayedTimer();
    markPendingSent(d.pendingId);
    await rescheduleOutboxMessage(d.id, 0).catch(() => {});
    await refreshOutbox();
    await flushOutbox(d.accountId).catch(() => {});
    void refreshOutbox();
  }

  /** Take the message back out of the Outbox and reopen it as it was. */
  async function cancelDelayedSend() {
    const d = delayedSend;
    if (!d) return;
    delayedSend = null;
    stopDelayedTimer();
    try { await deleteOutboxMessage(d.id, false); }
    catch { showToast(t('sendDelay.alreadySending')); void refreshOutbox(); return; }
    void refreshOutbox();
    pendingQuickReplies = pendingQuickReplies.filter((p) => p.id !== d.pendingId);
    if (!d.restore) return;
    const quick = d.restore.quick;
    if (quick) {
      const replyToId = d.restore.replyTo?.id ?? '';
      // Back into the reply box while its conversation is open and the box is empty; otherwise into the composer.
      if (activeNav === 'mail' && selectedConversation.some((m) => m.id === replyToId) && (readingPaneRef?.replyIsEmpty() ?? true)) {
        restoreQuickReply = { replyToId, text: quick.text, options: quick.options };
        return;
      }
    }
    activeNav = 'mail';
    activeDraftId = createDraftEmail();
    composeAutoFocus = true;
    composeMode = d.restore.mode ?? 'new';
    composeReplyTo = d.restore.replyTo;
    composeDraft = d.restore.draft;
    focusedPane = 'compose';
  }

  function changeSendDelay(seconds: number) {
    setSendDelay(seconds);
    const d = delayedSend;
    if (!d) return;
    if (seconds === 0) { void sendDelayedNow(); return; }
    d.remaining = d.total = seconds;
    void rescheduleOutboxMessage(d.id, seconds);
  }

  /** Open an Outbox message in the composer; it leaves the Outbox until sent again. */
  async function handleOutboxEdit(o: OutboxEntry) {
    try { await deleteOutboxMessage(o.id, true); } catch (e) { showToast(String(e)); return; }
    await refreshOutbox();
    const original = o.replyToEmailId ? mailPool.find((e) => e.id === o.replyToEmailId) ?? null : null;
    const draftId = createDraftEmail();
    composeAutoFocus = true;
    activeDraftId = draftId;
    composeFrom = activeAccountId;
    composeMode = original ? 'reply' : 'new';
    composeReplyTo = original;
    composeDraft = {
      to: o.to.join('; '), cc: o.cc.join('; '), bcc: o.bcc.join('; '),
      subject: o.subject, body: o.bodyHtml,
      showCc: o.cc.length > 0, showBcc: o.bcc.length > 0,
      attachments: o.attachments.map((a) => ({ ...a, size: 0 })),
    };
    focusedPane = 'compose';
  }
  let emails = $state<Email[]>([]);
  let calendarCategories = $state<any[]>([]);
  let contactLists = $state<ContactList[]>([]);

  // Keep accounts[activeAccountId].emails in sync with local mutations (for unread badge etc.)
  $effect(() => {
    const id = activeAccountId;
    const snapshot = emails;
    untrack(() => {
      accounts = accounts.map((a) => (a.id === id ? { ...a, emails: snapshot } : a));
    });
  });
  let selectedEmailId = $state<string>('');
  let checkedEmailIds = $state<Set<string>>(new Set());
  let multiSelectCount = $derived(checkedEmailIds.size);

  // Checked drives active:
  //   exactly 1 checked → that mail is active (shown in ReadingPane)
  //   more than 1 checked → no active mail
  //   0 checked → leave active as-is (user can click a row to activate)
  $effect(() => {
    const size = checkedEmailIds.size;
    if (size > 1) {
      if (selectedEmailId !== '') selectedEmailId = '';
    } else if (size === 1) {
      const onlyId = checkedEmailIds.values().next().value!;
      if (selectedEmailId !== onlyId) selectedEmailId = onlyId;
    }
  });
  let selectedContactId = $state<string>('');
  let selectedListId = $state<string>('');
  let showMoveMenu = $state(false);
  let showAllHeaders = $state(false);
  let focusedPane = $state<'rail' | 'folders' | 'messages' | 'reading' | 'compose' | 'cal-sidebar' | 'cal-main'>('rail');
  let calInnerPane = $state<'none'| 'cal-list-inner' | 'cal-mini-inner' | 'cal-main-inner'>('none');
  let messageVisibleList = $state<Email[]>([]);
  let contactVisibleList = $state<FullContact[]>([]);

  function isAccountFullyConfigured(account: Account) {
    const settings = account.serverSettings;
    return Boolean(
      account.name.trim() &&
      account.email.trim() &&
      account.initials.trim() &&
      settings?.incomingServer?.trim() &&
      settings?.incomingUsername?.trim() &&
      settings?.incomingPassword?.trim() &&
      settings?.smtpServer?.trim() &&
      settings?.smtpUsername?.trim() &&
      settings?.smtpPassword?.trim() &&
      Number.isFinite(settings?.incomingPort) &&
      Number(settings?.incomingPort) > 0 &&
      Number.isFinite(settings?.smtpPort) &&
      Number(settings?.smtpPort) > 0
    );
  }

  function applyAccountState(accountId: string, nextAccounts = accounts) {
    const acct = nextAccounts.find((a) => a.id === accountId);
    checkedEmailIds = new Set();
    if (!acct) {
      activeAccountId = '';
      emails = [];
      calendarCategories = [];
      selectedEmailId = '';
      return;
    }

    activeAccountId = acct.id;
    emails = [...acct.emails];
    calendarCategories = allCategories(nextAccounts);
    activeFolder = 'inbox';
    const inboxEmails = acct.emails.filter((e) => e.folder === 'inbox');
    selectedEmailId = inboxEmails[0]?.id ?? '';
  }

  // The next start opens on the account and folder in view now.
  $effect(() => {
    if (startupStatus !== 'ready' || !activeAccountId) return;
    fireSetSetting('lastAccountId', activeAccountId);
    fireSetSetting('lastFolder', activeFolder);
    fireSetSetting('accountView', accountView);
  });

  async function closeAppWindow() {
    try {
      await getCurrentWindow().close();
    } catch {
      if (typeof window !== 'undefined') {
        window.close();
      }
    }
  }

  async function handleSelectAccount(accountId: string) {
    if (accountView !== 'all') accountView = accountId;
    if (accountId === activeAccountId) return;
    // Persist any open draft, then hand the outgoing account's entry the live
    // drafts — they exist only in the emails array until a sync reloads from
    // the DB, and applyAccountState reads acct.emails on the way back.
    flushPersistDraft();
    if (activeAccountId) {
      const outgoingId = activeAccountId;
      const draftRows = emails.filter((e) => e.folder === 'drafts' && !e.isSending);
      accounts = accounts.map((a) => (a.id === outgoingId
        ? { ...a, emails: [...a.emails.filter((e) => e.folder !== 'drafts'), ...draftRows] }
        : a));
    }
    applyAccountState(accountId);
    searchQuery = '';
    composeMode = null;
    composeReplyTo = null;
    activeDraftId = null;
    composeDraft = null;
    focusedPane = 'rail';
  }

  // ── Sync ──────────────────────────────────────────────

  async function handleSyncAll() {
    if (syncing) return;
    syncing = true;
    syncErrors = [];
    const errors: string[] = [];

    // Sync once per login, not once per account: several accounts can be views
    // onto one set of credentials, and syncing each would fetch the same
    // mailbox twice. The backend also guards this, but only against overlapping
    // passes — this loop awaits each one, so the guard would never see them
    // collide. Deduping here is what actually saves the round trip.
    const syncedLogins = new Set<string>();

    for (const acct of accounts) {
      if (!isAccountFullyConfigured(acct)) continue;
      const loginId = acct.loginId ?? acct.id;
      if (!syncedLogins.has(loginId)) {
        syncedLogins.add(loginId);
        try {
          const result = await syncMail(acct.id);
          if (result?.errors?.length) {
            errors.push(...result.errors.map((e) => `${acct.email}: ${e}`));
          }
        } catch (e) {
          errors.push(`${acct.email}: ${e instanceof Error ? e.message : String(e)}`);
        }
        // Sync calendars if CalDAV configured
        if (acct.calDavSettings?.url) {
          try { await syncCalendars(acct.id); } catch { /* best-effort */ }
        }
        // Sync contacts if CardDAV configured
        if (acct.cardDavSettings?.url) {
          try { await syncContacts(acct.id); } catch { /* best-effort */ }
        }
      }
      // The outbox is per-account, not per-login — each mailbox sends as its
      // own address, so every account's queue still needs flushing.
      try {
        await flushOutbox(acct.id);
      } catch { /* best-effort */ }
      void refreshOutbox();
      lastSyncTime.set(loginId, Date.now());
    }

    // Reload all accounts to pick up new/deleted/updated emails
    try {
      const refreshed = await loadAccounts();
      const prevActiveId = activeAccountId;
      const prevFolder = activeFolder;
      const prevSelectedId = selectedEmailId;
      accounts = refreshed;
      // Restore view state
      const acct = refreshed.find((a) => a.id === prevActiveId);
      if (acct) {
        activeAccountId = acct.id;
        emails = keepBodies(acct.emails);
        calendarCategories = allCategories();
        activeFolder = prevFolder;
        restoreSelection(prevSelectedId);
      } else if (refreshed.length > 0) {
        applyAccountState(refreshed[0].id, refreshed);
      }
    } catch (e) {
      errors.push(`Reload failed: ${e instanceof Error ? e.message : String(e)}`);
    }

    syncErrors = errors;
    syncing = false;
    void fileMeetingRequests();
  }

  /** Show what the database holds now, without a sync: a sent message or a draft saved in another window. */
  async function reloadFromDb() {
    const refreshed = await loadAccounts();
    const acct = refreshed.find((a) => a.id === activeAccountId);
    if (!acct) return;
    accounts = refreshed;
    emails = keepBodies(acct.emails);
    restoreSelection(selectedEmailId);
  }

  /** An Inbox sync asked for by IMAP IDLE; waits for a running sync rather than being dropped. */
  function syncInboxWhenFree(accountId: string) {
    if (syncing) { setTimeout(() => syncInboxWhenFree(accountId), 2000); return; }
    void handleSyncAccount(accountId, 'inbox');
  }

  // The backend runs one Inbox IDLE watch per login whose inbox push is on and whose server supports it.
  $effect(() => {
    for (const acct of accounts) {
      if (isAccountFullyConfigured(acct)) void watchInbox(acct.id).catch((e) => console.warn('Inbox watch failed:', e));
    }
  });

  /** `folder` syncs that local folder alone and leaves the interval's clock alone. */
  async function handleSyncAccount(accountId: string, folder?: string) {
    if (syncing) return;
    syncing = true;
    try {
      await syncMail(accountId, folder);
      if (!folder) lastSyncTime.set(accountId, Date.now());
      const refreshed = await loadAccounts();
      const prevActiveId = activeAccountId;
      const prevFolder = activeFolder;
      const prevSelectedId = selectedEmailId;
      accounts = refreshed;
      const acct = refreshed.find((a) => a.id === prevActiveId);
      if (acct) {
        activeAccountId = acct.id;
        emails = keepBodies(acct.emails);
        calendarCategories = allCategories();
        activeFolder = prevFolder;
        restoreSelection(prevSelectedId);
      }
    } catch (e) {
      console.error('Post-send sync failed:', e);
      // The folder tree is stored before any folder syncs, so it follows the server even when a folder fails.
      try {
        const refreshed = await loadAccounts();
        accounts = accounts.map((a) => ({ ...a, folders: refreshed.find((r) => r.id === a.id)?.folders ?? a.folders }));
      } catch { /* the next sync shows it */ }
    } finally {
      syncing = false;
    }
  }

  async function handlePerAccountSync() {
    if (syncing) return;
    const now = Date.now();
    // The interval belongs to the login: its credentials, its cadence setting
    // and its data are all shared, so `lastSyncTime` is keyed by login. Keying
    // it by account would let each mailbox on a shared login come due
    // separately and re-fetch the same mailbox.
    const due = accounts.filter(acct => {
      if (!isAccountFullyConfigured(acct)) return false;
      const intervalMs = (acct.serverSettings?.syncIntervalMinutes ?? 5) * 60_000;
      const last = lastSyncTime.get(acct.loginId ?? acct.id) ?? 0;
      return now - last >= intervalMs;
    });
    if (due.length === 0) return;

    syncing = true;
    syncErrors = [];
    const errors: string[] = [];

    const syncedLogins = new Set<string>();
    for (const acct of due) {
      const loginId = acct.loginId ?? acct.id;
      if (!syncedLogins.has(loginId)) {
        syncedLogins.add(loginId);
        try {
          const result = await syncMail(acct.id);
          if (result?.errors?.length) {
            errors.push(...result.errors.map((e: string) => `${acct.email}: ${e}`));
          }
        } catch (e) {
          errors.push(`${acct.email}: ${e instanceof Error ? e.message : String(e)}`);
        }
        if (acct.calDavSettings?.url) {
          try { await syncCalendars(acct.id); } catch { /* best-effort */ }
          try { const data = await syncTasks(acct.id); putTasks(acct.id, data); } catch { /* best-effort */ }
        }
        if (acct.cardDavSettings?.url) {
          try { await syncContacts(acct.id); } catch { /* best-effort */ }
        }
        lastSyncTime.set(loginId, Date.now());
      }
      // Per-account: each mailbox sends as its own address.
      try { await flushOutbox(acct.id); } catch { /* best-effort */ }
      void refreshOutbox();
    }

    // Another PC's settings replace what every view has loaded, so the window starts again.
    if (await runSettingsSync()) { location.reload(); return; }

    // Reload all accounts to pick up changes
    try {
      const refreshed = await loadAccounts();
      const prevActiveId = activeAccountId;
      const prevFolder = activeFolder;
      const prevSelectedId = selectedEmailId;
      accounts = refreshed;
      const acct = refreshed.find((a) => a.id === prevActiveId);
      if (acct) {
        activeAccountId = acct.id;
        emails = keepBodies(acct.emails);
        calendarCategories = allCategories();
        activeFolder = prevFolder;
        restoreSelection(prevSelectedId);
      } else if (refreshed.length > 0) {
        applyAccountState(refreshed[0].id, refreshed);
      }
    } catch (e) {
      errors.push(`Reload failed: ${e instanceof Error ? e.message : String(e)}`);
    }

    syncErrors = errors;
    syncing = false;
    void fileMeetingRequests();
  }

  async function handleSyncCurrentAccount() {
    if (syncing || !activeAccount) return;
    if (!isAccountFullyConfigured(activeAccount)) return;
    syncing = true;
    syncErrors = [];
    const errors: string[] = [];

    const mailPromise = (async () => {
      try {
        const result = await syncMail(activeAccount.id);
        if (result?.errors?.length) errors.push(...result.errors);
      } catch (e) {
        errors.push(e instanceof Error ? e.message : String(e));
      }
    })();
    const calPromise = activeAccount.calDavSettings?.url
      ? syncCalendars(activeAccount.id).catch(() => { /* best-effort */ })
      : Promise.resolve();
    const contactsPromise = activeAccount.cardDavSettings?.url
      ? syncContacts(activeAccount.id).catch(() => { /* best-effort */ })
      : Promise.resolve();
    const outboxPromise = flushOutbox(activeAccount.id).catch(() => { /* best-effort */ });
    await Promise.all([mailPromise, calPromise, contactsPromise, outboxPromise]);
    void refreshOutbox();

    // Reload
    try {
      const refreshed = await loadAccounts();
      const prevFolder = activeFolder;
      const prevSelectedId = selectedEmailId;
      accounts = refreshed;
      const acct = refreshed.find((a) => a.id === activeAccountId);
      if (acct) {
        emails = keepBodies(acct.emails);
        calendarCategories = allCategories();
        activeFolder = prevFolder;
        restoreSelection(prevSelectedId);
      }
    } catch (e) {
      errors.push(`Reload failed: ${e instanceof Error ? e.message : String(e)}`);
    }
    syncErrors = errors;
    syncing = false;
    void fileMeetingRequests();
  }

  async function handleSyncCalendars() {
    if (syncing || !activeAccount?.calDavSettings?.url) return;
    syncing = true;
    try {
      await syncCalendars(activeAccount.id);
      const refreshed = await loadAccounts();
      accounts = refreshed;
      const acct = refreshed.find((a) => a.id === activeAccountId);
      if (acct) calendarCategories = allCategories();
    } catch (e) {
      syncErrors = [e instanceof Error ? e.message : String(e)];
    }
    syncing = false;
  }

  async function handleSyncContacts() {
    if (syncing || !activeAccount?.cardDavSettings?.url) return;
    syncing = true;
    try {
      await syncContacts(activeAccount.id);
      const refreshed = await loadAccounts();
      accounts = refreshed;
    } catch (e) {
      syncErrors = [e instanceof Error ? e.message : String(e)];
    }
    syncing = false;
  }

  /** A message is listed in its own folder and in every user folder (Gmail label) holding a copy. */
  const inFolder = (e: Email, id: string) => id === 'starred'
    ? e.isStarred && e.folder !== 'deleted' && e.folder !== 'junk'
    : e.folder === id || !!e.labelFolders?.includes(id);

  // Ignored senders are hidden from the message list (drafts/sent stay
  // visible even if you've muted yourself — the filter only applies to the
  // sender on received mail).
  const mailSince = $derived(sinceDate(shownSince.mail));
  // ── Combined inbox: every account's Inbox in one list ──
  const UNIFIED = 'unified';
  let unified = $derived(activeFolder === UNIFIED);
  /** The folder whose messages are listed: Inbox in the combined inbox. */
  let listedFolder = $derived(unified ? 'inbox' : activeFolder);
  /** Each account's mail, the live list standing for the account on screen. */
  const mailOf = (a: Account) => (a.id === activeAccountId ? emails : a.emails);
  /** Every account's mail with the account owning each; a login shared by two accounts counts once. */
  function allHeld(): Held[] {
    const seen = new Set<string>();
    const out: Held[] = [];
    for (const a of accounts) {
      for (const e of mailOf(a)) {
        if (seen.has(e.id)) continue;
        seen.add(e.id);
        out.push({ email: e, account: a.id });
      }
    }
    return out;
  }
  /** The listed mail. In the combined inbox a message delivered to two accounts is listed once:
   *  `copies` holds all of its copies and `head` the listed one, both by message id. */
  let pool = $derived.by(() => {
    const owner = new Map<string, string>();
    const copies = new Map<string, Email[]>();
    const head = new Map<string, string>();
    if (!unified) return { list: emails, owner, copies, head };
    const held = allHeld();
    for (const h of held) owner.set(h.email.id, h.account);
    const list = groupCopies(held).map((group) => {
      if (group.length === 1) return group[0].email;
      const members = primaryFirst(group, addressesOf).map((h) => h.email);
      copies.set(members[0].id, members);
      for (const e of members) head.set(e.id, members[0].id);
      return asOne(members);
    });
    return { list, owner, copies, head };
  });
  /** The messages with every copy of each, as the actions on them need. */
  const withCopies = (list: Email[]) => list.flatMap((e) => pool.copies.get(e.id) ?? [e]);
  /** How many listed messages these are. */
  const shownCount = (list: Email[]) => new Set(list.map((e) => pool.head.get(e.id) ?? e.id)).size;
  let mailPool = $derived(pool.list);
  // True if at least one checked email is unread. Drives CommandBar's
  // Read/Unread toggle: any unread → show "Mark as read"; all read → show "Mark as unread".
  let multiSelectHasUnread = $derived(
    mailPool.some((e) => checkedEmailIds.has(e.id) && !e.isRead)
  );
  const ownerOf = (emailId: string) => pool.owner.get(emailId) ?? activeAccountId;
  /** Messages grouped by the account owning each. */
  function byOwner(list: Email[]): [string, Email[]][] {
    const groups = new Map<string, Email[]>();
    for (const e of list) {
      const o = ownerOf(e.id);
      groups.set(o, [...(groups.get(o) ?? []), e]);
    }
    return [...groups];
  }
  let unifiedUnread = $derived.by(() => {
    return groupCopies(allHeld()).filter((g) => g.some((h) => h.email.folder === 'inbox') && g.some((h) => !h.email.isRead)).length;
  });
  const accountMarks = (e: Email) => withCopies([e]).flatMap((c) => {
    const a = accounts.find((x) => x.id === ownerOf(c.id));
    return a ? [{ name: accountName(a), colour: a.color }] : [];
  });

  /** Show another account's mail as the working list without leaving the view. */
  function showAccount(id: string) {
    if (id === activeAccountId) return;
    const current = emails;
    accounts = accounts.map((a) => (a.id === activeAccountId ? { ...a, emails: current } : a));
    activeAccountId = id;
    emails = [...(accounts.find((a) => a.id === id)?.emails ?? [])];
  }

  // In the combined inbox the account on screen follows the selected message, so reading and answering
  // act for the account that received it. An open composer keeps its account.
  $effect(() => {
    const id = selectedEmailId;
    if (!unified || !id || composeMode) return;
    untrack(() => showAccount(ownerOf(id)));
  });

  /** A reload lists every body empty. Bodies in hand stay, so an open message is not taken down and drawn
   *  again; a draft changes under the same id and is taken as loaded. */
  function keepBodies(next: Email[]): Email[] {
    const held = new Map(emails.filter((e) => e.body && e.folder !== 'drafts').map((e) => [e.id, e.body]));
    return next.map((e) => (!e.body && held.has(e.id) ? { ...e, body: held.get(e.id)! } : e));
  }

  /** After a reload the selected message stays selected while it is still listed, else the first listed one. */
  function restoreSelection(prevId: string) {
    selectedEmailId = folderEmails.some((e) => e.id === prevId) ? prevId : folderEmails[0]?.id ?? '';
  }

  let folderEmails = $derived(activeFolder === 'outbox' ? outboxEmails : mailPool.filter((e) =>
    inFolder(e, listedFolder) &&
    !(mailSince && e.date < mailSince) &&
    !e.isSending &&
    !(e.folder !== 'sent' && e.folder !== 'drafts' && mutedAddresses.has(e.from.email.toLowerCase()))
  ));

  let parsedSearchClauses = $derived(parseSearchQuery(searchQuery));
  let filteredEmails = $derived(
    parsedSearchClauses.length === 0
      ? folderEmails
      : folderEmails.filter((e) => emailMatchesQuery(e, parsedSearchClauses))
  );

  let selectedEmail = $derived(mailPool.find((e) => e.id === selectedEmailId) ?? outboxEmails.find((e) => e.id === selectedEmailId) ?? null);
  let selectedOutbox = $derived(selectedEmailId.startsWith('outbox:') ? outboxEntries.find((o) => `outbox:${o.id}` === selectedEmailId) ?? null : null);

  // The body loads for whatever is selected, however it came to be selected
  // — click, arrow keys, a folder or account change, a sync reload, undo —
  // not only on click. Bodies are no longer in memory at launch (see
  // `query_emails`), so every path that moves the selection depends on this,
  // and one effect on the selection is the only way to be sure none is
  // missed. Drafts are the exception: the composer path below fetches those.
  //
  // The fetch waits for the selection to rest. A body that is not in SQLite
  // costs an IMAP connection, and the arrow keys move the selection through
  // every row on the way to the one wanted; fetching each as it passed opened
  // a connection per row and kept the network indicator lit long after the
  // keys stopped. A short pause after the last move is below what a reader
  // notices and skips the rows only passed through.
  const BODY_FETCH_SETTLE_MS = 250;
  $effect(() => {
    const email = selectedEmail;
    if (!email || email.body || email.folder === 'drafts') return;
    if (!activeAccountId || fetchingBodyId === email.id) return;
    const accountId = ownerOf(email.id);
    const id = email.id;
    const timer = setTimeout(() => {
      // Re-check on the live state: the selection may have moved on, or the
      // body may have arrived by another route (a scroll window, the
      // downloader) while waiting.
      const current = mailPool.find((e) => e.id === id);
      if (selectedEmailId !== id || !current || current.body || fetchingBodyId === id) return;
      fetchingBodyId = id;
      bodyFetchFailedId = null;
      void fireFetchEmailBody(accountId, id).then((accepted) => {
        // A rejected fetch would otherwise leave the pane loading for ever:
        // nothing clears `fetchingBodyId`, and this effect will not fire again
        // while it names the message. Clear it and say so.
        if (!accepted && fetchingBodyId === id) {
          fetchingBodyId = null;
          bodyFetchFailedId = id;
        }
      });
    }, BODY_FETCH_SETTLE_MS);
    return () => clearTimeout(timer);
  });
  /** Message whose last body fetch was rejected; the pane shows why it is empty. */
  let bodyFetchFailedId = $state<string | null>(null);

  let unreadCounts = $derived(unreadCountsOf(emails));
  function unreadCountsOf(list: Email[]) {
    return list.reduce(
      (acc, e) => {
        if (e.folder === 'drafts' && !e.isSending) {
          acc[e.folder] = (acc[e.folder] || 0) + 1;
        } else if (!e.isRead) {
          for (const f of [e.folder, ...(e.labelFolders ?? [])]) acc[f] = (acc[f] || 0) + 1;
        }
        return acc;
      },
      {} as Record<string, number>
    );
  }

  let folderEmailCounts = $derived(folderCountsOf(emails));
  function folderCountsOf(list: Email[]) {
    return list.reduce(
      (acc, e) => { acc[e.folder] = (acc[e.folder] || 0) + 1; return acc; },
      {} as Record<string, number>
    );
  }

  // Track body-fetch in-flight to dedupe fire calls. Cleared when the
  // mail:email-body-fetched echo arrives.
  let fetchingBodyId = $state<string | null>(null);

  // The message opened by hand is read once it has stayed selected for a moment; one then marked
  // unread by hand stays unread while it stays open.
  let toRead = $state('');
  let keptUnread = '';
  function keepUnread(ids: string[]) {
    if (!ids.includes(selectedEmailId)) return;
    keptUnread = selectedEmailId;
    toRead = '';
  }
  $effect(() => {
    const id = toRead;
    if (!id || selectedEmailId !== id) return;
    return whenSeen(() => {
      toRead = '';
      const m = mailPool.find((e) => e.id === id);
      for (const e of m ? withCopies([m]).filter((c) => !c.isRead) : []) {
        patchEmail(e.id, { isRead: true });
        fireMarkRead(ownerOf(e.id), e.id, true);
      }
    });
  });

  function handleSelectEmail(email: Email) {
    // Clicking a row activates only that mail — clear any checked set so the
    // checked/active invariant (0 checked ⇒ 0–1 active, N checked ⇒ N active) holds.
    if (checkedEmailIds.size > 0) checkedEmailIds = new Set();
    selectedEmailId = email.id;

    // Close compose when selecting a different email (unless it's the active draft)
    if (composeMode && activeDraftId && activeDraftId !== email.id) {
      flushPersistDraft();
      composeMode = null;
      composeReplyTo = null;
      composeDraft = null;
      activeDraftId = null;
    }

    // A conversation shown as a chat is read card by card, so opening it marks nothing.
    if (email.id !== keptUnread) {
      keptUnread = '';
      const chat = readingPaneRef?.opensAsChat(email, threadedList ? conversationOf(email) : [], threadKeys.get(email.id) ?? '');
      toRead = email.isRead || chat ? '' : email.id;
    }

    // The body fetch follows the selection itself — see the effect on
    // `selectedEmail` — so it is not repeated here.
  }

  /** Patch the active emails array when the backend has fetched a body.
   *  This is the one path that retains a body: it runs because the user opened
   *  the message. Retaining it evicts the least-recently-viewed body, whose
   *  `searchText` stays behind so search coverage is unaffected. */
  function applyBodyEcho(ev: EmailBodyFetchedEvent) {
    applyBodies(ev.accountId, [ev]);
  }

  /** Bodies of one account's messages, written in one pass so a conversation updates once. */
  function applyBodies(accountId: string, evs: Omit<EmailBodyFetchedEvent, 'accountId' | 'seq'>[]) {
    if (!evs.length) return;
    const byId = new Map(evs.map((ev) => [ev.emailId, ev]));
    const evicted = new Set(evs.flatMap((ev) => retainBody(ev.emailId)));
    const patch = (e: Email): Email => {
      const ev = byId.get(e.id);
      if (ev) {
        return {
          ...e,
          body: ev.body,
          searchText: buildSearchText(ev.body),
          mentions: mentionedAddresses(ev.body),
          preview: e.preview || ev.preview,
          authResults: ev.authResults || e.authResults,
          hasAttachment: ev.hasAttachment ?? e.hasAttachment,
          attachments: ev.attachments ?? e.attachments,
        };
      }
      if (e.body && evicted.has(e.id)) return { ...e, body: '' };
      return e;
    };
    if (accountId === activeAccountId) {
      emails = emails.map(patch);
    } else {
      accounts = accounts.map((a) =>
        a.id === accountId ? { ...a, emails: a.emails.map(patch) } : a);
    }
    if (fetchingBodyId && byId.has(fetchingBodyId)) fetchingBodyId = null;
    for (const id of byId.keys()) conversationBodyFetches.delete(id);
  }

  // Bodies of a conversation's messages, asked for together when it opens and written in one pass.
  const conversationBodyFetches = new Set<string>();
  function handleConversationBodies(list: Email[]) {
    const wanted = list.filter((m) => !conversationBodyFetches.has(m.id) && fetchingBodyId !== m.id);
    if (!activeAccountId || !wanted.length) return;
    const byAccount = new Map<string, string[]>();
    for (const m of wanted) {
      conversationBodyFetches.add(m.id);
      const owner = ownerOf(m.id);
      byAccount.set(owner, [...(byAccount.get(owner) ?? []), m.id]);
    }
    for (const [accountId, ids] of byAccount) {
      void fetchEmailBodies(accountId, ids).then((evs) => {
        applyBodies(accountId, evs);
        // What did not arrive may be asked for again.
        for (const id of ids) conversationBodyFetches.delete(id);
      });
    }
  }

  /** What the reply box sends: the typed text above the sending account's signature and the quoted original. */
  function quickReplyDraft(target: Email, text: string, options: QuickReplyOptions): ComposeDraft {
    const { to, cc } = replyRecipients(target, loginAddresses, options.all);
    const account = accounts.find((a) => a.id === options.accountId) ?? activeAccount;
    return {
      to: to.map((r) => r.display).join('; '), cc: cc.map((r) => r.display).join('; '), bcc: '',
      subject: replySubject(target),
      // Formatted mode sends the box's own HTML (pictures as data: images, sent as inline parts).
      body: `${options.html ? restoreRemoteImages(options.html) : textToHtml(text)}<br>${signatureBlock(account?.signature ?? '')}${buildQuotedBody(target)}`,
      showCc: cc.length > 0, showBcc: false, attachments: [...options.attachments],
    };
  }

  // The accounts a reply can go out from: those delivered to the active login, the active one first.
  let sendAccounts = $derived.by(() => {
    const login = activeAccount?.loginId ?? activeAccountId;
    return accounts.filter((a) => (a.loginId ?? a.id) === login)
      .sort((a, b) => Number(b.id === activeAccountId) - Number(a.id === activeAccountId))
      .map((a) => ({ id: a.id, email: a.email }));
  });

  async function handleQuickReply(target: Email, text: string, options: QuickReplyOptions) {
    const accountId = options.accountId || activeAccountId;
    if (!accountId) return;
    const draft = quickReplyDraft(target, text, options);
    const { to, cc } = replyRecipients(target, loginAddresses, options.all);
    if (to.length + cc.length === 0) return;
    // The first send asks once whether to hold messages back for a moment.
    if (sendDelay.seconds === null) setSendDelay(await askSendDelay());
    const delay = sendDelay.seconds ?? 0;
    const outbound: OutboundEmail = {
      to: to.map((r) => r.email), cc: cc.map((r) => r.email), bcc: [],
      subject: draft.subject, bodyHtml: draft.body,
      attachments: options.attachments.map((a) => ({ name: a.name, path: a.path })),
      replyToEmailId: target.id,
    };
    undoMail = null; dismissToast();
    const pending: PendingQuickReply = {
      id: crypto.randomUUID(), replyToId: target.id, text, html: options.html,
      from: accounts.find((a) => a.id === accountId)?.email ?? '', createdAt: Date.now(), sent: delay <= 0,
    };
    pendingQuickReplies = [...pendingQuickReplies, pending];
    // Answering a message reads it and everything before it in the conversation, in the listed folder.
    handleMarkThreadRead(conversationOf(target).filter((m) => m.folder === listedFolder && m.date <= target.date));
    if (delay > 0) {
      void startDelayedSend(accountId, outbound, delay, {
        draft, mode: options.all ? 'replyAll' : 'reply', replyTo: target, quick: { pendingId: pending.id, text, options },
      });
    } else fireSendEmail(accountId, outbound);
    setTimeout(() => void refreshOutbox(), 300);
  }

  /** Mark messages of a conversation read at once, with one batched server call. */
  function handleMarkThreadRead(list: Email[]) {
    const unread = withCopies(list).filter((m) => !m.isRead);
    if (unread.length === 0) return;
    unread.forEach((m) => patchEmail(m.id, { isRead: true }));
    sendReadState(unread, true);
  }

  /** Leave a message's mailing list in one click; a list that offers only a web page gets it opened. */
  async function handleUnsubscribe(target: Email): Promise<boolean> {
    if (!activeAccountId) return false;
    try {
      const page = await leaveMailingList(activeAccountId, target.id);
      if (page) await shellOpen(page);
      else showToast(t('readingPane.unsubscribed'));
      return true;
    } catch (e) {
      showToast(String(e));
      return false;
    }
  }

  /** Continue a quick reply in the full composer, the typed text kept. */
  function handleFullReply(target: Email, text: string, options: QuickReplyOptions) {
    activeDraftId = createDraftEmail();
    composeFrom = options.accountId || activeAccountId;
    composeAutoFocus = true;
    composeMode = options.all ? 'replyAll' : 'reply';
    composeReplyTo = target;
    composeDraft = quickReplyDraft(target, text, options);
    focusedPane = 'compose';
  }

  // Track in-flight preview-window fetches to avoid hammering IMAP while the
  // user scrolls fast. Keyed by anchor email id; cleared when the echo arrives.
  const previewFetchesInFlight = new Set<string>();

  function handlePreviewMissing(email: Email) {
    if (!activeAccountId || previewFetchesInFlight.has(email.id)) return;
    previewFetchesInFlight.add(email.id);
    fireFetchPreviewsAround(ownerOf(email.id), email.id, 20, 10);
    // The echo arrives via mail:email-previews-fetched (applyPreviewsEcho).
    // We optimistically clear the in-flight marker after a short window so a
    // failed fetch (no event) doesn't prevent a retry on the next scroll-in.
    setTimeout(() => previewFetchesInFlight.delete(email.id), 5000);
  }

  /** Apply a batch of preview updates pushed from the backend. */
  function applyPreviewsEcho(ev: EmailPreviewsFetchedEvent) {
    const byId = new Map(ev.updates.map((u) => [u.id, u]));
    for (const id of byId.keys()) previewFetchesInFlight.delete(id);
    const patchAccountEmails = (list: Email[]): Email[] => list.map((e) => {
      const u = byId.get(e.id);
      if (!u) return e;
      // Scrolling fetches a window of messages around the anchor. Index their
      // text, but leave `body` as-is — these were never opened, and keeping 30
      // bodies per scroll is what the retention set exists to avoid.
      return {
        ...e,
        searchText: u.body ? buildSearchText(u.body) : e.searchText,
        mentions: u.body ? mentionedAddresses(u.body) : e.mentions,
        preview: u.preview || e.preview,
        authResults: u.authResults ?? e.authResults,
        hasAttachment: u.hasAttachment ?? e.hasAttachment,
        attachments: u.attachments ?? e.attachments,
      };
    });
    if (ev.accountId === activeAccountId) {
      emails = patchAccountEmails(emails);
    } else {
      accounts = accounts.map((a) =>
        a.id === ev.accountId ? { ...a, emails: patchAccountEmails(a.emails) } : a);
    }
  }

  /** Surface an outbox send outcome. Transient (still queued, will retry) is an
   *  informational notice, not an error — the mail is safe, so panicking the
   *  user with a red banner over a Bridge blip or a wifi drop is wrong. Only a
   *  terminal failure (retries exhausted, message kept in the Outbox as failed)
   *  is an error. */
  function applySendFailedEcho(ev: MailSendFailedEvent) {
    const subject = ev.subject || '(no subject)';
    if (ev.transient) {
      console.warn(`Send delayed for ${ev.accountId}:`, ev.error);
      showToast(t('toast.sendRetrying', { subject }));
      void refreshOutbox();
      return;
    }
    console.error(`Send failed for ${ev.accountId}:`, ev.error);
    showToast(t('toast.sendFailed', { subject }));
    void refreshOutbox();
  }

  // ── Calendar echo handlers ──────────────────────────────

  /** Backend confirmed a calendar event was created or updated. Reconcile any
   * optimistic placeholder with the canonical event (the requestedId may
   * differ from event.id when the backend assigned a fresh UUID). */
  function applyEventUpsertedEcho(ev: CalendarEventUpsertedEvent) {
    const reified: CalendarEvent = {
      ...ev.event,
      start: new Date(ev.event.start),
      end: new Date(ev.event.end),
    } as unknown as CalendarEvent;
    accounts = accounts.map((a) => {
      if (a.id !== ev.accountId) return a;
      const idx = a.calendarEvents.findIndex((e) => e.id === ev.requestedId || e.id === reified.id);
      const next = idx >= 0
        ? a.calendarEvents.map((e, i) => (i === idx ? reified : e))
        : [...a.calendarEvents, reified];
      return { ...a, calendarEvents: next };
    });
    // A new event made from a message's suggestion: the mail and its tickets are linked to it now it is saved.
    const suggested = suggestedEvents.get(ev.requestedId);
    if (suggested) {
      suggestedEvents.delete(ev.requestedId);
      for (const m of suggested) void linkMailToEvent(reified.id, m.accountId, m.emailId, reified.title).catch(() => {});
    }
    // If undo registered the old (requested) id, swap it to the canonical id.
    if (undoCalendar?.action === 'createEvent' && undoCalendar.eventId === ev.requestedId) {
      undoCalendar = { ...undoCalendar, eventId: reified.id };
    }
  }

  function applyEventRemovedEcho(ev: CalendarEventRemovedEvent) {
    accounts = accounts.map((a) =>
      a.id === ev.accountId
        ? { ...a, calendarEvents: a.calendarEvents.filter((e) => e.id !== ev.eventId) }
        : a);
  }

  // ── Contact echo handlers ───────────────────────────────

  // Optimistic contact writes in flight, keyed by the contact id the UI used.
  // `prev` is the contact as it was before the edit (null for a creation), so
  // a contacts:contact-save-failed echo can put it back. Cleared by the
  // upserted/removed echo that confirms the write.
  const pendingContactOps = new Map<string, { accountId: string; prev: FullContact | null }>();

  function applyContactSaveFailedEcho(ev: ContactSaveFailedEvent) {
    const pending = pendingContactOps.get(ev.contactId);
    pendingContactOps.delete(ev.contactId);
    if (pending) {
      accounts = accounts.map((a) => {
        if (a.id !== pending.accountId) return a;
        if (pending.prev === null) {
          return { ...a, contacts: a.contacts.filter((c) => c.id !== ev.contactId) };
        }
        const prev = pending.prev;
        const idx = a.contacts.findIndex((c) => c.id === prev.id);
        const next = idx >= 0 ? a.contacts.map((c, i) => (i === idx ? prev : c)) : [...a.contacts, prev];
        return { ...a, contacts: next };
      });
      if (ev.op === 'delete' && pending.prev) selectedContactId = pending.prev.id;
    }
    const name = pending?.prev?.name ?? t('toast.contactFallback');
    showToast(t(ev.op === 'delete' ? 'toast.contactDeleteFailed' : 'toast.contactSaveFailed', { name, error: ev.error }));
  }

  function applyContactUpsertedEcho(ev: ContactUpsertedEvent) {
    pendingContactOps.delete(ev.requestedId);
    accounts = accounts.map((a) => {
      if (a.id !== ev.accountId) return a;
      const idx = a.contacts.findIndex((c) => c.id === ev.requestedId || c.id === ev.contact.id);
      const next = idx >= 0
        ? a.contacts.map((c, i) => (i === idx ? ev.contact : c))
        : [...a.contacts, ev.contact];
      return { ...a, contacts: next };
    });
    if (undoContacts?.action === 'createContact' && undoContacts.contactId === ev.requestedId) {
      undoContacts = { ...undoContacts, contactId: ev.contact.id };
    }
  }

  function applyContactRemovedEcho(ev: ContactRemovedEvent) {
    pendingContactOps.delete(ev.contactId);
    accounts = accounts.map((a) =>
      a.id === ev.accountId
        ? { ...a, contacts: a.contacts.filter((c) => c.id !== ev.contactId) }
        : a);
  }

  function applyContactFavoriteEcho(ev: ContactFavoriteChangedEvent) {
    accounts = accounts.map((a) => ({
      ...a,
      contacts: a.contacts.map((c) => (c.id === ev.contactId ? { ...c, isFavorite: ev.isFavorite } : c)),
    }));
  }

  function applyContactListUpsertedEcho(ev: ContactListUpsertedEvent) {
    const idx = contactLists.findIndex((l) => l.id === ev.requestedId || l.id === ev.list.id);
    if (idx >= 0) {
      contactLists = contactLists.map((l, i) => (i === idx ? { ...ev.list, accountId: ev.accountId } : l));
    } else {
      contactLists = [...contactLists, { ...ev.list, accountId: ev.accountId }];
    }
  }

  function applyContactListRemovedEcho(ev: ContactListRemovedEvent) {
    contactLists = contactLists.filter((l) => l.id !== ev.listId);
  }

  // ── Settings echoes ──────────────────────────────────────
  //
  // Backend update_account / add_account emits a full Account row, but the
  // client-only hydration fields (serverSettings, calDavSettings,
  // cardDavSettings, signature) live outside the DB row — preserve them
  // from the existing local entry on merge.
  function applySettingsAccountUpsertedEcho(ev: SettingsAccountUpsertedEvent) {
    const existing = accounts.find((a) => a.id === ev.account.id);
    const merged: Account = {
      // The echo carries dates as strings; calendar code calls getTime() on them.
      ...hydrateEchoedAccount(ev.account),
      serverSettings: existing?.serverSettings,
      calDavSettings: existing?.calDavSettings,
      cardDavSettings: existing?.cardDavSettings,
      signature: existing?.signature,
    };
    if (existing) {
      accounts = accounts.map((a) => (a.id === merged.id ? merged : a));
      calendarCategories = allCategories();
      // Re-hydrate the visible list too when this is the account on screen.
      // The echo can carry a DIFFERENT set of emails than we're rendering —
      // toggling `isMailbox` re-runs the mailbox filter, so mail appears or
      // disappears. `emails` is a separate copy of the active account's list,
      // and the effect that syncs it only tracks `emails` itself, so updating
      // `accounts` alone moves the unread badge while leaving the message list
      // stale. Every earlier upsert (name, colour) left the mail untouched,
      // which is why this only surfaces now.
      if (merged.id === activeAccountId) {
        emails = keepBodies(merged.emails);
        if (selectedEmailId && !merged.emails.some((e) => e.id === selectedEmailId)) {
          selectedEmailId = '';
        }
      }
    } else {
      const next = [...accounts, merged];
      accounts = next;
      // A new account never takes the others out of sight.
      accountView = 'all';
      applyAccountState(merged.id, next);
      // A new account still needs its servers; setup ends when they are saved.
      if (isAccountFullyConfigured(merged)) requireAccountSetup = false;
    }
  }

  function applySettingsAccountRemovedEcho(ev: SettingsAccountRemovedEvent) {
    if (!accounts.some((a) => a.id === ev.accountId)) return;
    accounts = accounts.filter((a) => a.id !== ev.accountId);
    if (accountView === ev.accountId) accountView = 'all';
    if (unified && accounts.length < 2) handleSelectFolder('inbox');
    if (activeAccountId === ev.accountId) {
      const fallback = accounts[0];
      if (fallback) {
        handleSelectAccount(fallback.id);
      } else {
        applyAccountState('', accounts);
        requireAccountSetup = true;
      }
    }
  }

  function applySettingsAccountsReorderedEcho(ev: SettingsAccountsReorderedEvent) {
    const byId = new Map(accounts.map((a) => [a.id, a]));
    const reordered = ev.orderedIds
      .map((id) => byId.get(id))
      .filter((a): a is Account => !!a);
    if (reordered.length === accounts.length) {
      accounts = reordered;
    }
  }

  function applySettingsKvChangedEcho(ev: SettingsKvChangedEvent) {
    if (ev.key === 'theme') {
      if (ev.value === 'dark' || ev.value === 'light' || ev.value === 'system') theme = ev.value;
    } else if (ev.key === 'accentColor') {
      accentColor = ev.value;
    } else if (ev.key === 'locale') {
      if (ev.value && ev.value !== locale()) setLocale(ev.value);
    } else {
      applyRemoteImagesSetting(ev.key, ev.value);
    }
  }

  function applySettingsStorageQuotaEcho(ev: SettingsStorageQuotaChangedEvent) {
    // Quota changes also alter the usedBytes/maxQuotaBytes view; refetch.
    if (storageInfo) {
      storageInfo = { ...storageInfo, quotaBytes: ev.quotaBytes };
    }
    refreshStorageInfo();
  }

  function applySettingsOfflineDownloadEcho(ev: SettingsOfflineDownloadChangedEvent) {
    offlineDownloadByAccount = { ...offlineDownloadByAccount, [ev.accountId]: ev.enabled };
  }

  function applySettingsMailServerSavedEcho(ev: SettingsMailServerSavedEvent) {
    accounts = accounts.map((a) =>
      a.id === ev.accountId ? { ...a, serverSettings: ev.settings } : a
    );
  }

  function applySettingsCalDavSavedEcho(ev: SettingsDavSavedEvent) {
    accounts = accounts.map((a) =>
      a.id === ev.accountId ? { ...a, calDavSettings: ev.settings } : a
    );
  }

  function applySettingsCardDavSavedEcho(ev: SettingsDavSavedEvent) {
    accounts = accounts.map((a) =>
      a.id === ev.accountId ? { ...a, cardDavSettings: ev.settings } : a
    );
  }

  function applySettingsDavServerEcho(ev: SettingsDavServerChangedEvent) {
    davServerAddr = ev.addr;
  }

  function applySettingsDavUsersEcho(ev: SettingsDavUsersChangedEvent) {
    davUsers = ev.users;
  }

  async function refreshStorageInfo() {
    try {
      storageInfo = await getStorageInfo();
    } catch (err) {
      console.error('Failed to read storage info:', err);
    }
  }

  function handleLabelClick(label: string) {
    // Route to operator-aware search. Quote labels that contain whitespace.
    const value = /\s/.test(label) ? `"${label}"` : label;
    searchQuery = `label:${value}`;
  }

  async function handleOpenAttachment(attachmentIndex: number, target: Email | null = selectedEmail) {
    if (!target || !activeAccountId) return;
    try {
      await openAttachment(activeAccountId, target.id, attachmentIndex);
      syncErrors = [];
    } catch (err) {
      // A missing desktop handler lands here too. Surfacing it is the whole
      // point: silently doing nothing reads as a broken app.
      console.error('Failed to open attachment:', err);
      syncErrors = [String(err)];
    }
  }

  async function handleOpenDraftAttachment(attachmentIndex: number) {
    if (!selectedEmail || !activeAccountId) return;
    try {
      await openDraftAttachment(activeAccountId, selectedEmail.id, attachmentIndex);
      syncErrors = [];
    } catch (err) {
      console.error('Failed to open draft attachment:', err);
      syncErrors = [String(err)];
    }
  }

  async function handleSaveAttachment(attachmentIndex: number, filename: string, target: Email | null = selectedEmail) {
    if (!target || !activeAccountId) return;
    try {
      const savePath = await dialogSave({ defaultPath: filename });
      if (!savePath) return; // user cancelled
      await saveAttachment(activeAccountId, target.id, attachmentIndex, savePath);
      syncErrors = [];
    } catch (err) {
      console.error('Failed to save attachment:', err);
      syncErrors = [String(err)];
    }
  }

  async function handleCopyAttachment(attachmentIndex: number, target: Email) {
    if (!activeAccountId) return;
    try {
      await copyAttachment(activeAccountId, target.id, attachmentIndex);
      syncErrors = [];
    } catch (err) {
      console.error('Failed to copy attachment:', err);
      syncErrors = [String(err)];
    }
  }

  async function handleLoadAttachment(attachmentIndex: number, target: Email): Promise<ArrayBuffer> {
    const bytes = await attachmentContent(activeAccountId, target.id, attachmentIndex);
    syncErrors = [];
    return bytes;
  }

  async function handleSaveAllAttachments(target: Email) {
    if (!activeAccountId) return;
    try {
      const dir = await dialogOpen({ directory: true });
      if (typeof dir !== 'string') return;
      await saveAllAttachments(activeAccountId, target.id, dir);
      syncErrors = [];
    } catch (err) {
      syncErrors = [String(err)];
    }
  }

  // ── Calendar invitations and iCalendar files ──
  // A meeting request, cancellation or reply in a message is shown as a card in
  // the reading pane. Other .ics attachments and files open the import dialog.
  // Mail goes to an organiser only from a button press on the card.

  type Invite = import('$lib/types').CalendarInvite;
  type InlineInvite = { emailId: string; accountId: string; attachmentIndex: number; invite: Invite; from: string };
  let inlineInvite = $state<InlineInvite | null>(null);

  function addressesOf(accountId: string | null | undefined): string[] {
    const a = accounts.find((x) => x.id === accountId);
    return [a?.email, a?.alias].filter((x): x is string => !!x).map((x) => x.toLowerCase());
  }
  let ownAddresses = $derived(addressesOf(activeAccountId));
  let allOwnAddresses = $derived(accounts.flatMap((a) => addressesOf(a.id)));
  let allContacts = $derived(accounts.flatMap((a) => a.contacts));
  // Reply All leaves out every address delivered to the same login, not only the active one.
  let loginAddresses = $derived.by(() => {
    const login = activeAccount?.loginId ?? activeAccountId;
    return accounts.filter((a) => (a.loginId ?? a.id) === login).flatMap((a) => addressesOf(a.id));
  });

  // Conversations span folders, Archive included; Trash, Junk and drafts never join one, and an
  // ignored sender's mail stays out as it does from the folder list.
  let threadPool = $derived(mailPool.filter((e) =>
    e.folder !== 'deleted' && e.folder !== 'drafts' && e.folder !== 'junk' && !e.isSending &&
    !(e.folder !== 'sent' && mutedAddresses.has(e.from.email.toLowerCase()))
  ));
  // Grouping costs ~100 ms at 20000 messages; a flag change must not pay it.
  let lastThreadSignature = '';
  let lastThreadKeys = new Map<string, string>();
  let threadKeys = $derived.by(() => {
    const signature = ownAddresses.join() + threadPool.map((e) => `${e.id} ${e.messageId ?? ''} ${e.inReplyTo ?? ''} ${e.references ?? ''} ${e.threadIndex ?? ''} ${e.replyTo ?? ''} ${e.subject}`).join('\n');
    if (signature !== lastThreadSignature) {
      lastThreadSignature = signature;
      lastThreadKeys = groupThreads(threadPool, ownAddresses);
    }
    return lastThreadKeys;
  });
  let threadMembers = $derived.by(() => {
    const byKey = new Map<string, Email[]>();
    for (const e of threadPool) {
      const key = threadKeys.get(e.id)!;
      const list = byKey.get(key);
      if (list) list.push(e); else byKey.set(key, [e]);
    }
    for (const list of byKey.values()) list.sort((a, b) => a.date.getTime() - b.date.getTime());
    return byKey;
  });
  function conversationOf(email: Email): Email[] {
    const key = threadKeys.get(email.id);
    return (key && threadMembers.get(key)) || [email];
  }
  let threadedList = $derived(mailView.threaded && !FLAT_FOLDERS.has(activeFolder));
  /** Messages shown as a whole conversation's row; an action on one reaches the conversation. */
  let threadRowIds = $state<Set<string>>(new Set());
  let selectedConversation = $derived(threadedList && selectedEmail ? conversationOf(selectedEmail) : []);

  /** A conversation row's action covers its messages in the listed folder. */
  function expandThreads(targets: Email[], _removing = false): Email[] {
    if (!threadedList) return targets;
    const out = new Map<string, Email>();
    for (const target of targets) {
      const whole = threadRowIds.has(target.id);
      for (const m of whole ? conversationOf(target) : [target]) {
        if (whole && m.folder !== listedFolder) continue;
        out.set(m.id, m);
      }
    }
    return [...out.values()];
  }

  /** The organiser when someone else organised the meeting. */
  function foreignOrganizer(o: EventAttendee | undefined, own = ownAddresses): EventAttendee | undefined {
    return o && !own.includes(o.email.toLowerCase()) ? o : undefined;
  }

  function eventWithUid(uid: string, calendarId?: string, accountId = activeAccountId): CalendarEvent | undefined {
    return accounts.find((a) => a.id === accountId)?.calendarEvents.find((e) => (e.uid ?? e.id) === uid && (!calendarId || e.calendarId === calendarId));
  }

  function myStatus(attendees: EventAttendee[] | undefined, own = ownAddresses): string | undefined {
    return attendees?.find((a) => own.includes(a.email.toLowerCase()))?.status;
  }

  // Look for an invitation whenever another message with a calendar part is shown.
  // In a conversation the invitation is looked for in the shown message first, then in the others,
  // newest first: a conversation opened on the answer already sent still offers to change it.
  let inviteKey = '';
  const calendarPart = (m: Email) => m.attachments?.find((a) => isCalendarAttachment(a.filename, a.mimeType))?.index;
  $effect(() => {
    const email = selectedEmail;
    // Own messages are left out: an answer sent, or a meeting organised here, offers nothing to change.
    const others = selectedConversation.filter((m) => m.id !== email?.id && !ownAddresses.includes(m.from.email.toLowerCase())).reverse();
    const candidates = email ? [email, ...others].filter((m) => calendarPart(m) !== undefined) : [];
    const key = email ? `${email.id}|${candidates.map((m) => m.id).join(',')}` : '';
    if (key === inviteKey) return;
    inviteKey = key;
    inlineInvite = null;
    if (!email || !candidates.length) return;
    void (async () => {
      let answerShown: InlineInvite | null = null;
      for (const m of candidates) {
        const idx = calendarPart(m)!;
        const accountId = ownerOf(m.id);
        const invite = await previewCalendarAttachment(accountId, m.id, idx).catch((err) => {
          console.error('Failed to read calendar attachment:', err);
          return null;
        });
        if (inviteKey !== key) return;
        if (!invite) continue;
        const card = { emailId: m.id, accountId, attachmentIndex: idx, invite, from: m.from.email };
        if (invite.method === 'REQUEST' || invite.method === 'CANCEL') { inlineInvite = card; return; }
        if (invite.method === 'REPLY' && m.id === email.id) answerShown = card;
      }
      inlineInvite = answerShown;
    })();
  });

  let sendingRsvp = $state(false);

  /** RSVP, then file the meeting with the answer. The reply is real mail to
   *  the organiser, so it goes first: if it fails, nothing is filed. A decline
   *  is filed only when the meeting is already in the calendar. */
  async function handleRespondInvite(response: 'accepted' | 'declined' | 'tentative' | 'followed', calendarId: string, calendarAccount?: string, comment = '') {
    const card = inlineInvite;
    // The account the invitation was read in, whatever is on screen when it is answered.
    const accountId = card?.accountId;
    if (!card || !accountId) return;
    sendingRsvp = true;
    try {
      // Following sends an ordinary decline; only the calendar treats it differently.
      const organizer = await respondToCalendarInvite(accountId, card.emailId, card.attachmentIndex, response === 'followed' ? 'declined' : response, comment);
      rememberAnswer(accountId, card.invite.uid, response, card.invite.sequence ?? 0);
      const existing = eventWithUid(card.invite.uid, undefined, accountId);
      if (response === 'followed') {
        // The stored copy keeps its answer: writing the decline there would have a scheduling server send it again.
        const filed = existing ? true : await saveInvitation(card.invite, calendarId, undefined, undefined, calendarAccount ?? accountId, true, accountId);
        if (filed && !card.invite.recurrenceId) void followedAsFree(existing ? accountId : calendarAccount ?? accountId, card.invite.uid);
      }
      // A declined meeting leaves the calendar, unless the answer is about one occurrence of a stored series.
      else if (response === 'declined' && existing && !(card.invite.recurrenceId && existing.recurrence)) fireDeleteCalendarEvent(accountId, existing.id, existing);
      // A new meeting is filed with the account of the picked calendar.
      else if (existing || response !== 'declined') saveInvitation(card.invite, existing?.calendarId ?? calendarId, existing, response, existing ? accountId : calendarAccount ?? accountId, true, accountId);
      showToast(t(`invite.replySent.${response}`, { organizer: organizer ?? card.invite.organizer?.email ?? '' }));
      return true;
    } catch (err) {
      console.error('Failed to send invitation reply:', err);
      syncErrors = [String(err)];
    } finally {
      sendingRsvp = false;
    }
  }

  function followedAsFree(accountId: string, uid: string) {
    return markEventFree(accountId, uid).catch((err) => {
      console.error('Failed to mark the followed meeting free:', err);
      syncErrors = [String(err)];
    });
  }

  /** File an invitation or imported event without mailing anyone; `response` sets the user's own answer. */
  function saveInvitation(invite: Invite, calendarId: string, existing: CalendarEvent | undefined, response?: string, accountId = activeAccountId, undo = true, replyAccount = accountId) {
    // A change to one occurrence of a stored series is not filed: it would replace the whole series.
    if (invite.recurrenceId && existing?.recurrence) return;
    const category = accounts.find((a) => a.id === accountId)?.calendarCategories.find((c) => c.id === calendarId);
    const partstat = response?.toUpperCase();
    const attendees = withOwnAnswer(invite.attendees, replyAccount, partstat);
    return handleSaveEvent({
      id: existing?.id ?? invite.uid,
      uid: invite.uid,
      title: invite.title || t('invite.untitled'),
      start: new Date(invite.start),
      end: new Date(invite.end),
      color: category?.color ?? '#0078d4',
      location: invite.location,
      description: invite.description,
      isAllDay: invite.isAllDay,
      calendarId,
      calendarName: category?.name ?? '',
      attendees: attendees.length > 0 ? attendees : undefined,
      organizer: invite.organizer,
      recurrence: invite.recurrence,
      isOnlineMeeting: false,
      alertMinutes: invite.alertMinutes,
      sourceTzid: invite.sourceTzid,
    }, { notify: false, sequence: invite.sequence, dtstamp: invite.dtstamp, accountId, undo });
  }

  /** The attendees with the account's own answer. An invitation need not name its recipient (one
   *  converted from winmail.dat names nobody), so the account is added where missing: the answer
   *  has nowhere else to be kept. */
  function withOwnAnswer(attendees: EventAttendee[], accountId: string, partstat?: string): EventAttendee[] {
    const own = addressesOf(accountId);
    const mine = (a: EventAttendee) => own.includes(a.email.toLowerCase());
    if (attendees.some(mine)) return attendees.map((a) => (partstat && mine(a) ? { ...a, status: partstat } : a));
    const account = accounts.find((a) => a.id === accountId);
    if (!account) return attendees;
    return [...attendees, { name: account.name, email: account.email, initials: account.initials, color: account.color, role: 'required', status: partstat ?? 'NEEDS-ACTION' }];
  }

  let filingRequests = false;

  /** File each new meeting request in the Inbox in the default calendar, unanswered and without
   *  mailing anyone (RFC 5546 REQUEST, PARTSTAT NEEDS-ACTION). Each message is looked at once per
   *  login, so a meeting removed or declined later is not filed again. */
  async function fileMeetingRequests() {
    if (filingRequests) return;
    filingRequests = true;
    try {
      const seen = new Set<string>();
      for (const acct of accounts) {
        const loginId = acct.loginId ?? acct.id;
        // The server's default calendar, else its first writable one; never a local calendar.
        const calendar = acct.calendarCategories.find((c) => onServer(c) && c.isDefault) ?? acct.calendarCategories.find((c) => onServer(c) && !c.readOnly);
        if (seen.has(loginId) || !calendar) continue;
        seen.add(loginId);
        const filed = new Set(await filedMeetingRequests(loginId));
        const own = addressesOf(acct.id);
        const done: string[] = [];
        for (const email of acct.emails) {
          if (email.folder !== 'inbox' || filed.has(email.id)) continue;
          const idx = email.attachments?.find((a) => isCalendarAttachment(a.filename, a.mimeType))?.index;
          if (idx === undefined) continue;
          let invite: Invite | null;
          try {
            invite = await previewCalendarAttachment(acct.id, email.id, idx);
          } catch (err) {
            // Unreadable now (offline, server busy): looked at again after the next sync.
            console.error('Failed to read meeting request:', err);
            continue;
          }
          done.push(email.id);
          if (!invite || invite.method !== 'REQUEST' || invite.problem || invite.recurrenceId) continue;
          if (!foreignOrganizer(invite.organizer, own) || eventWithUid(invite.uid, undefined, acct.id)) continue;
          if (!invite.recurrence && new Date(invite.end).getTime() < Date.now()) continue;
          saveInvitation(invite, calendar.id, undefined, undefined, acct.id, false);
        }
        await markMeetingRequestsFiled(loginId, done);
      }
    } catch (err) {
      console.error('Failed to file meeting requests:', err);
    } finally {
      filingRequests = false;
    }
  }

  async function showInCalendar(event: CalendarEvent, on: Date) {
    activeNav = 'calendar';
    await tick();
    // A series opens on the invitation's date, a single event on its own.
    calendarViewRef?.showEvent(event, event.recurrence && !isNaN(on.getTime()) ? on : event.start);
  }

  function handleRemoveCancelled() {
    const card = inlineInvite;
    const existing = card && eventWithUid(card.invite.uid);
    if (!card || !existing || !cancellationApplies(card.invite, existing, card.from, ownAddresses)) return;
    // A cancelled occurrence of a stored series removes that occurrence only.
    const rid = card.invite.recurrenceId;
    if (rid && existing.recurrence) {
      const d = new Date(rid);
      handleDeleteEvent(existing.id, `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`, 'single');
    } else {
      handleDeleteEvent(existing.id, undefined, 'all');
    }
  }

  /** Change the answer to a meeting in the calendar: reply to the organiser, then save the answer. */
  async function handleRespondEvent(event: CalendarEvent, response: 'accepted' | 'declined' | 'tentative' | 'followed', comment = '') {
    const accountId = eventOwner(event.id) ?? activeAccountId;
    if (!accountId) return;
    try {
      const organizer = await respondToCalendarEvent(accountId, event.id, response === 'followed' ? 'declined' : response, comment);
      // The stored meeting's SEQUENCE is not carried here, so a later version is told by what was already answered.
      const uid = event.uid ?? event.id;
      rememberAnswer(accountId, uid, response, answerTo(accountId, uid)?.sequence ?? 0);
      const partstat = response.toUpperCase();
      // The card may show one occurrence; the answer is saved on the stored series.
      const stored = accounts.find((a) => a.id === accountId)?.calendarEvents.find((e) => e.id === event.id) ?? event;
      if (response === 'followed') {
        void followedAsFree(accountId, uid);
        showToast(t('invite.replySent.followed', { organizer: organizer ?? event.organizer?.email ?? '' }));
        return true;
      }
      if (response === 'declined') {
        fireDeleteCalendarEvent(accountId, stored.id, stored);
        showToast(t('invite.replySent.declined', { organizer: organizer ?? event.organizer?.email ?? '' }));
        return true;
      }
      handleSaveEvent({
        ...stored,
        attendees: withOwnAnswer(stored.attendees ?? [], accountId, partstat),
      }, { notify: false, accountId });
      showToast(t(`invite.replySent.${response}`, { organizer: organizer ?? event.organizer?.email ?? '' }));
      return true;
    } catch (err) {
      console.error('Failed to send invitation reply:', err);
      syncErrors = [String(err)];
    }
  }

  // ── Import dialog ──
  let icsImport = $state<{ fileName: string; invites: Invite[]; calendarId?: string; onImport?: (calendarId: string, selected: Invite[]) => void } | null>(null);
  let lastImportCalendarId = $state('');
  let writableCategories = $derived(calendarCategories.filter((c) => c.group !== 'other' && !c.readOnly));

  function showCalendarFile(fileName: string, invites: Invite[]) {
    if (invites.some((i) => i.method === 'CANCEL' || i.method === 'REPLY')) {
      showToast(t('icsImport.error.answer'));
      return;
    }
    icsImport = { fileName, invites };
  }

  function calendarFileError(err: unknown) {
    const code = String(err);
    showToast(t(['too-large', 'unreadable', 'no-events'].includes(code) ? `icsImport.error.${code}` : 'icsImport.error.no-events'));
  }

  async function openCalendarPath(path: string) {
    try {
      showCalendarFile(path.split(/[\\/]/).pop() ?? path, await readCalendarFile(path));
    } catch (err) {
      calendarFileError(err);
    }
  }

  async function pickCalendarFile() {
    const path = await dialogOpen({ multiple: false, directory: false, filters: [{ name: t('icsImport.fileType'), extensions: ['ics'] }] });
    if (typeof path === 'string') await openCalendarPath(path);
  }

  /** A non-invitation .ics attachment opens the import dialog. */
  async function handlePreviewCalendar(attachmentIndex: number, target: Email | null = selectedEmail) {
    if (!target || !activeAccountId) return;
    const name = target.attachments?.find((a) => a.index === attachmentIndex)?.filename ?? '';
    try {
      showCalendarFile(name, await readCalendarAttachment(activeAccountId, target.id, attachmentIndex));
    } catch (err) {
      calendarFileError(err);
    }
  }

  /** Import every selected event into one calendar; an event whose UID is already there is updated. */
  function handleImportEvents(calendarId: string, selected: Invite[]) {
    const owner = calendarOwner(calendarId);
    for (const invite of selected) saveInvitation(invite, calendarId, eventWithUid(invite.uid, calendarId, owner), undefined, owner);
    lastImportCalendarId = calendarId;
    saveLastImportCalendar(calendarId).catch(() => {});
    const name = calendarCategories.find((c) => c.id === calendarId)?.name ?? '';
    icsImport = null;
    showToast(t('icsImport.done', { count: selected.length, calendar: name }));
  }

  onMount(() => {
    let unlistenOpen: (() => void) | undefined;
    let unlistenDrop: (() => void) | undefined;
    let unlistenMailArg: (() => void) | undefined;
    void loadLastCalendar();
    void loadAnswers();
    loadLastImportCalendar().then((id) => { if (id) lastImportCalendarId = id; }).catch(() => {});
    launchCalendarFile().then((path) => { if (path) { activeNav = 'calendar'; openCalendarPath(path); } }).catch(() => {});
    listen<string>('calendar:open-file', (e) => { activeNav = 'calendar'; openCalendarPath(e.payload); }).then((u) => (unlistenOpen = u));
    listen<string>('mail:open-arg', (e) => openMailArg(e.payload, activeAccountId, activeAccount?.signature ?? '')).then((u) => (unlistenMailArg = u));
    if ('__TAURI_INTERNALS__' in window) {
      getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type !== 'drop' || isOverCompose(e.payload.position) || isOverChatReply(e.payload.position)) return;
        const path = e.payload.paths.find((p) => p.toLowerCase().endsWith('.ics'));
        if (path) { activeNav = 'calendar'; openCalendarPath(path); }
      }).then((u) => (unlistenDrop = u)).catch(() => {});
    }
    return () => { unlistenOpen?.(); unlistenDrop?.(); unlistenMailArg?.(); };
  });

  function handleSelectFolder(folderId: string) {
    activeFolder = folderId;
    checkedEmailIds = new Set();
    const fe = folderEmails;

    // When switching folders, close any open compose (draft stays saved in emails array)
    if (composeMode && activeDraftId) {
      flushPersistDraft();
      composeMode = null;
      composeReplyTo = null;
      composeDraft = null;
      activeDraftId = null;
    }

    if (fe.length > 0) {
      selectedEmailId = fe[0].id;
    } else {
      selectedEmailId = '';
    }
  }

  /**
   * Return the emails a bulk-capable CommandBar action should target.
   * Any checked mails win over the active mail; when nothing is checked,
   * actions apply to the active mail (shown in ReadingPane).
   */
  function getActionTargets(conversations: 'single' | 'all' | 'removing' = 'all'): Email[] {
    const base = checkedEmailIds.size > 0
      ? mailPool.filter((e) => checkedEmailIds.has(e.id))
      : selectedEmail ? [selectedEmail] : [];
    return conversations === 'single' ? base : expandThreads(base, conversations === 'removing');
  }

  function clearBatchSelection() {
    if (checkedEmailIds.size > 0) checkedEmailIds = new Set();
  }

  function handleMarkSelectedRead() {
    if (!activeAccountId) return;
    const targets = withCopies(getActionTargets()).filter((e) => e.folder !== 'drafts' && !e.isRead);
    if (targets.length === 0) return;
    const entries: MailSingleUndo[] = targets.map((e) => ({
      view: 'mail', action: 'markRead', emailId: e.id, prevIsRead: e.isRead,
    }));
    targets.forEach((e) => patchEmail(e.id, { isRead: true }));
    sendReadState(targets, true);
    const count = shownCount(targets);
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, count === 1 ? 'markedRead' : 'markedReadMany', count);
    clearBatchSelection();
  }

  function handleMarkSelectedUnread() {
    if (!activeAccountId) return;
    const targets = withCopies(getActionTargets()).filter((e) => e.folder !== 'drafts' && e.isRead);
    if (targets.length === 0) return;
    const entries: MailSingleUndo[] = targets.map((e) => ({
      view: 'mail', action: 'markUnread', emailId: e.id, prevIsRead: e.isRead,
    }));
    keepUnread(targets.map((e) => e.id));
    targets.forEach((e) => patchEmail(e.id, { isRead: false }));
    sendReadState(targets, false);
    const count = shownCount(targets);
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, count === 1 ? 'markedUnread' : 'markedUnreadMany', count);
    clearBatchSelection();
  }

  /** Delete: to Deleted; from Deleted, or with Shift (`forever`), for good after a confirmation. */
  function handleDeleteSelectedEmail(forever = false) {
    if (!activeAccountId) return;
    const targets = getActionTargets('removing');
    if (targets.length === 0) return;
    if (targets.length === 1 && targets[0].folder === 'outbox') {
      handleDeleteEmail(targets[0], false);
      return;
    }
    deleteMany(targets, forever);
  }

  /** Every message in a folder read: shown at once, sent as one server command, put back if refused. */
  function handleMarkFolderRead(folder: string) {
    const accountId = activeAccountId;
    const targets = emails.filter((e) => e.folder === folder && !e.isRead);
    targets.forEach((e) => patchEmail(e.id, { isRead: true }));
    markFolderRead(accountId, folder).catch((err) => {
      targets.forEach((e) => patchEmail(e.id, { isRead: false }));
      syncErrors = [t('messageList.changeFailed', { error: String(err) })];
    });
  }

  /** Read state to the server in one batched call; a refusal puts the old state back. */
  function sendReadState(targets: Email[], read: boolean) {
    for (const [accountId, list] of byOwner(targets)) {
      setReadMany(accountId, list.map((e) => e.id), read).catch((err) => {
        list.forEach((e) => patchEmail(e.id, { isRead: e.isRead }));
        syncErrors = [t('messageList.changeFailed', { error: String(err) })];
      });
    }
  }

  /** The row to select once `gone` leave the list: the next one after them, else the one before. */
  function selectAfter(gone: Email[]) {
    const ids = new Set(gone.map((e) => e.id));
    if (!ids.has(selectedEmailId) && checkedEmailIds.size === 0) return;
    const list = messageVisibleList;
    const last = Math.max(...list.map((e, i) => (ids.has(e.id) ? i : -1)));
    const next = list.slice(last + 1).find((e) => !ids.has(e.id)) ?? list.slice(0, Math.max(0, last)).reverse().find((e) => !ids.has(e.id));
    selectedEmailId = next?.id ?? '';
  }

  /** The last batched delete or move; an undo waits for it to settle. */
  let lastMailOp: Promise<unknown> = Promise.resolve();

  function deleteMany(listed: Email[], forever = false) {
    const targets = withCopies(listed);
    // Mail already in Deleted, or on an account without a Deleted folder, only ever goes for good, and that is asked first.
    const hasTrash = (e: Email) => {
      const a = accounts.find((x) => x.id === ownerOf(e.id));
      return !a?.folders.length || a.folders.some((f) => f.id === 'deleted');
    };
    if (forever || targets.some((e) => !hasTrash(e) || e.folder === 'deleted')) {
      folderModal = { kind: 'deleteForever', ids: listed.map((e) => e.id) };
      return;
    }
    const groups = byOwner(targets);
    selectAfter(targets);
    targets.forEach((e) => applyOptimisticDelete(e));
    const entries: MailSingleUndo[] = targets.map((e) => ({
      view: 'mail', action: 'delete', email: { ...e }, prevFolder: e.folder, due: dueOf(e),
    }));
    lastMailOp = Promise.all(groups.map(([accountId, list]) =>
      deleteEmails(accountId, list.map((e) => e.id), false, false).then(() => forgetReminders(list.map(reminderKey))).catch((err) => {
        list.forEach((e) => patchEmail(e.id, { folder: e.folder }));
        const error = String(err).includes('needs confirmation') ? t('messageList.confirmationNeeded') : String(err);
        syncErrors = [t('messageList.changeFailed', { error })];
      })));
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, 'deleted', listed.length);
    clearBatchSelection();
  }

  /** Delete for good, after the confirmation. A refusal puts the messages back. */
  async function commitDeleteForever(ids: string[]) {
    const gone = withCopies(mailPool.filter((e) => ids.includes(e.id)));
    const groups = byOwner(gone);
    undoMail = null; dismissToast();
    selectAfter(gone);
    dropEmails(new Set(ids));
    clearBatchSelection();
    for (const [accountId, list] of groups) {
      try {
        await deleteEmails(accountId, list.map((e) => e.id), true, true);
        forgetReminders(list.map(reminderKey));
      } catch (err) {
        void reloadFromDb();
        syncErrors = [t('messageList.changeFailed', { error: String(err) })];
      }
    }
  }

  /** Take messages out of every list holding them. */
  function dropEmails(ids: Set<string>) {
    emails = emails.filter((e) => !ids.has(e.id));
    accounts = accounts.map((a) => (a.id !== activeAccountId && a.emails.some((e) => ids.has(e.id)) ? { ...a, emails: a.emails.filter((e) => !ids.has(e.id)) } : a));
  }

  /** Move messages at once in the list with one batched server call; a refusal puts them back and says why. */
  function moveMany(targets: Email[], targetFolder: string, action: 'move' | 'archive' | 'junk', toastKey: 'moved' | 'archived' | 'movedToJunk' | 'movedToInbox', targetAccount = '') {
    if (!activeAccountId || targets.length === 0) return;
    const shown = targets.length;
    // A folder of another account: each message's account is its source. Of a message with copies one
    // goes across; each other stays with its account, in that folder if it has it, else in Archive.
    const across: Email[] = [];
    const own: Email[] = [];
    const elsewhere = new Map<string, string>();
    const hasFolder = (account: string, folder: string) => {
      const a = accounts.find((x) => x.id === account);
      return !a?.folders.length || a.folders.some((f) => f.id === folder);
    };
    for (const target of targets) {
      const copies = pool.copies.get(target.id);
      const primary = copies?.find((e) => ownerOf(e.id) === targetAccount) ?? copies?.[0] ?? target;
      for (const e of copies ?? [target]) {
        if (targetAccount && ownerOf(e.id) !== targetAccount) {
          if (e.id === primary.id) { across.push(e); continue; }
          if (!hasFolder(ownerOf(e.id), targetFolder)) elsewhere.set(e.id, 'archive');
        }
        own.push(e);
      }
    }
    if (across.length > 0) moveAcross(across, targetAccount, targetFolder);
    const folderFor = (e: Email) => elsewhere.get(e.id) ?? targetFolder;
    targets = own.filter((e) => e.folder !== folderFor(e));
    if (targets.length === 0) return;
    const entries: MailSingleUndo[] = targets.map((e): MailSingleUndo => ({ view: 'mail', action, emailId: e.id, prevFolder: e.folder }));
    entries.push(...junkRuleEntries(targets, folderFor));
    selectAfter(targets);
    const moves = byOwner(targets).flatMap(([accountId, list]) =>
      [...new Set(list.map(folderFor))].map((folder) => ({ accountId, folder, list: list.filter((e) => folderFor(e) === folder) })));
    targets.forEach((e) => patchEmail(e.id, { folder: folderFor(e) }));
    lastMailOp = Promise.all(moves.map(({ accountId, folder, list }) =>
      moveEmails(accountId, list.map((e) => e.id), folder).then(() => checkRuleSuggestion(accountId)).catch((err) => {
        list.forEach((e) => patchEmail(e.id, { folder: e.folder }));
        syncErrors = [t('messageList.changeFailed', { error: String(err) })];
      })));
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, shown === 1 ? toastKey : `${toastKey}Many`, shown);
    clearBatchSelection();
  }

  /** Every move into Junk records its senders as junk, and every move out of it as not junk; deleting
   *  from Junk records nothing. */
  function junkRuleEntries(targets: Email[], folderFor: (e: Email) => string): MailSingleUndo[] {
    return [
      ...senderRuleEntry(targets.filter((e) => e.folder !== 'junk' && folderFor(e) === 'junk'), 'junk'),
      ...senderRuleEntry(targets.filter((e) => e.folder === 'junk' && !['junk', 'deleted'].includes(folderFor(e))), 'not_junk'),
    ];
  }

  /** Move to a folder of another account: stored there first, removed from the source once stored. The
   *  messages leave the list at once; the copies show when the target account has synced that folder. */
  function moveAcross(targets: Email[], targetAccount: string, targetFolder: string) {
    const groups = byOwner(targets);
    undoMail = null;
    junkRuleEntries(targets, () => targetFolder); // No undo: a move across accounts has none.
    selectAfter(targets);
    dropEmails(new Set(targets.map((e) => e.id)));
    const target = accounts.find((a) => a.id === targetAccount);
    lastMailOp = Promise.all(groups.map(([accountId, list]) => moveEmailsToAccount(accountId, list.map((e) => e.id), targetAccount, targetFolder)))
      .then(() => handleSyncAccount(targetAccount, targetFolder))
      .catch((err) => {
        void reloadFromDb();
        syncErrors = [t('messageList.changeFailed', { error: String(err) })];
      });
    showToast(t('toast.movedToAccount', { count: targets.length, account: target ? accountName(target) : '' }));
    clearBatchSelection();
  }

  // ── Dragging messages onto a folder ──
  let dragIds: string[] = [];
  function handleDragMessages(ids: string[]): number {
    dragIds = expandThreads(mailPool.filter((e) => ids.includes(e.id))).map((e) => e.id);
    return dragIds.length;
  }
  function handleDropMessages(folderId: string, accountId: string) {
    const targets = mailPool.filter((e) => dragIds.includes(e.id) && (e.folder !== folderId || ownerOf(e.id) !== accountId));
    dragIds = [];
    moveMany(targets, folderId, 'move', 'moved', accountId);
  }

  /** Optimistically mirror the backend's up-front local change so the list
   * updates on click instead of waiting for the IMAP round-trip echo. Soft
   * delete moves the row to 'deleted'; permanent delete (already there) drops
   * it. applyFolderEcho / applyRemovedEcho reconcile when the echo arrives —
   * including the backend's folder rollback if the IMAP move fails. */
  function applyOptimisticDelete(email: Email) {
    if (email.folder === 'deleted') dropEmails(new Set([email.id]));
    else patchEmail(email.id, { folder: 'deleted' });
  }

  function handleDeleteEmail(email: Email, wholeConversation = true) {
    if (!activeAccountId) return;
    const queued = email.folder === 'outbox' ? outboxEntries.find((o) => `outbox:${o.id}` === email.id) : undefined;
    if (queued) { void handleOutboxDelete(queued); return; }
    const conversation = wholeConversation ? expandThreads([email], true) : [email];
    if (conversation.length === 0) return;
    deleteMany(conversation);
  }

  // Per login, since logins sharing credentials share one folder tree.
  let recentMoveFolders = $state<string[]>([]);
  let recentFoldersKey = $derived(`recentMoveFolders:${activeAccount?.loginId || activeAccountId}`);
  $effect(() => {
    const key = recentFoldersKey;
    loadSetting(key).then((v) => { if (key === recentFoldersKey) recentMoveFolders = parseRecentFolders(v); }).catch(() => {});
  });

  let rowMenu = $state<{ x: number; y: number; open: boolean } | null>(null);
  function openMessageWindow(email: Email) {
    const acct = accounts.find((a) => a.id === ownerOf(email.id)) ?? activeAccount;
    const hasTrash = !acct?.folders.length || acct.folders.some((f) => f.id === 'deleted');
    openMailWindow({ kind: 'message', accountId: acct?.id ?? activeAccountId, email, signature: acct?.signature ?? '', ownAddresses: loginAddresses, hasTrash,
      copies: pool.copies.get(email.id)?.filter((e) => e.id !== email.id).map((e) => {
        const a = accounts.find((x) => x.id === ownerOf(e.id));
        return { accountId: ownerOf(e.id), id: e.id, hasTrash: !a?.folders.length || a.folders.some((f) => f.id === 'deleted') };
      }) });
  }

  function handleRowContextMenu(email: Email, ev: MouseEvent) {
    ev.preventDefault();
    if (!checkedEmailIds.has(email.id)) handleSelectEmail(email);
    rowMenu = { x: Math.min(ev.clientX, window.innerWidth - 248), y: Math.min(ev.clientY, window.innerHeight - 40), open: false };
  }
  $effect(() => {
    if (!rowMenu) return;
    const onEsc = (e: KeyboardEvent) => { if (e.key === 'Escape') rowMenu = null; };
    window.addEventListener('keydown', onEsc);
    return () => window.removeEventListener('keydown', onEsc);
  });

  // Ctrl+Shift+M: Move to… under the selected row, keyboard first.
  let movePicker = $state<{ x: number; y: number } | null>(null);
  let movePickerReturn: HTMLElement | null = null;
  function openMovePicker() {
    const row = document.querySelector<HTMLElement>('.email-item.selected')?.getBoundingClientRect();
    movePickerReturn = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    rowMenu = null;
    showMoveMenu = false;
    movePicker = {
      x: Math.max(8, Math.min(row ? row.left + 24 : window.innerWidth / 2 - 130, window.innerWidth - 280)),
      y: Math.max(8, Math.min(row ? row.bottom + 2 : 120, window.innerHeight - 380)),
    };
  }
  function closeMovePicker() {
    movePicker = null;
    movePickerReturn?.focus();
    movePickerReturn = null;
  }

  function handleMoveEmail(targetFolder: string, targetAccount = '') {
    rowMenu = null;
    if (!activeAccountId) return;
    if (!targetAccount) {
      recentMoveFolders = rememberFolder(recentMoveFolders, targetFolder);
      fireSetSetting(recentFoldersKey, JSON.stringify(recentMoveFolders));
    }
    const account = targetAccount || activeAccountId;
    moveMany(getActionTargets().filter((e) => e.folder !== targetFolder || ownerOf(e.id) !== account), targetFolder, 'move', 'moved', account);
  }
  /** The other accounts' folders, offered in the move menus. */
  let moveAccounts = $derived(accounts.length > 1
    ? accounts.filter((a) => a.id !== activeAccountId).map((a) => ({ id: a.id, name: accountLabel(a), folders: foldersOf(a) }))
    : []);

  function handleArchiveSelectedEmail() {
    if (!activeAccountId) return;
    moveMany(getActionTargets('removing').filter((e) => e.folder !== 'archive'), 'archive', 'archive', 'archived');
  }

  function handleJunkSelectedEmail() {
    if (!activeAccountId) return;
    const targets = getActionTargets('single');
    if (targets.length === 0) return;
    // Batch rule: if *any* target is not in junk, move everything to junk;
    // otherwise (all already in junk) move everything back to inbox. This
    // matches the single-item toggle behavior in the predominant direction.
    const anyNonJunk = targets.some((e) => e.folder !== 'junk');
    const target: string = anyNonJunk ? 'junk' : 'inbox';
    const toMove = targets.filter((e) => e.folder !== target);
    if (toMove.length === 0) return;
    moveMany(toMove, target, 'junk', target === 'junk' ? 'movedToJunk' : 'movedToInbox');
  }

  /** Apply a backend-pushed echo to every view holding the message.
   *
   * Patches are matched on `emailId` alone, NOT narrowed by `ev.accountId`.
   * A message is stored once per login and can therefore appear in more than
   * one account's list — a mailbox and a catch-all on the same login both show
   * it. Narrowing by account would update one view and leave the other showing
   * stale state (e.g. still unread) until the next full reload. Email ids are
   * UUIDs, unique across the database, so matching on id alone is safe;
   * `ev.accountId` is advisory, naming whoever triggered the change.
   *
   * `emails` is the active-account view; the `$effect` at the top of the script
   * syncs it back into `accounts`. */
  function patchEmailEverywhere(emailId: string, patch: (e: Email) => Email) {
    emails = emails.map((e) => (e.id === emailId ? patch(e) : e));
    accounts = accounts.map((a) => {
      if (!a.emails.some((e) => e.id === emailId)) return a;
      return { ...a, emails: a.emails.map((e) => (e.id === emailId ? patch(e) : e)) };
    });
  }

  function applyFlagEcho(ev: EmailFlagChangedEvent) {
    const patch = (e: Email): Email => {
      switch (ev.field) {
        case 'read':    return { ...e, isRead:    ev.value };
        case 'starred': return { ...e, isStarred: ev.value };
        case 'completed': return { ...e, isCompleted: ev.value };
        case 'replied': return { ...e, isReplied: ev.value };
        case 'pinned':  return { ...e, isPinned:  ev.value };
        case 'focused': return { ...e, isFocused: ev.value };
        case 'noReply': return { ...e, noReply: ev.value };
      }
    };
    patchEmailEverywhere(ev.emailId, patch);
  }

  /** A rule or the AI moved a message: the row carries the mark. */
  /** A reply to the user's own invitation was recorded. */
  function applyAttendeeStatus(ev: { eventId: string; email: string; status: string }) {
    const answered = (e: CalendarEvent) => e.id === ev.eventId
      ? { ...e, attendees: e.attendees?.map((a) => (a.email.toLowerCase() === ev.email.toLowerCase() ? { ...a, status: ev.status } : a)) }
      : e;
    accounts = accounts.map((a) => ({ ...a, calendarEvents: a.calendarEvents.map(answered) }));
  }

  function applyAutoMovedEcho(ev: { emailId: string; by: string }) {
    patchEmailEverywhere(ev.emailId, (e) => ({ ...e, autoMoved: ev.by }));
  }

  function applyFolderEcho(ev: EmailFolderChangedEvent) {
    patchEmailEverywhere(ev.emailId, (e) => ({ ...e, folder: ev.folder }));
  }

  function applyRemovedEcho(ev: EmailRemovedEvent) {
    const ids = new Set(ev.emailIds);
    // Removal fans out like the other echoes: a deleted message must disappear
    // from every view on the login, not just the account that deleted it.
    for (const id of ids) releaseBody(id);
    emails = emails.filter((e) => !ids.has(e.id));
    if (selectedEmailId && ids.has(selectedEmailId)) selectedEmailId = '';
    accounts = accounts.map((a) =>
      a.emails.some((e) => ids.has(e.id))
        ? { ...a, emails: a.emails.filter((e) => !ids.has(e.id)) }
        : a);
  }

  /** Optimistically apply a flag locally so the UI flips on click instead of
   * waiting for the IMAP round-trip echo. The backend commits the value up
   * front and emits mail:email-flag-changed — carrying the rolled-back value
   * on IMAP failure — which applyFlagEcho reconciles (idempotent set). */
  function patchEmail(emailId: string, patch: Partial<Email>) {
    if (unified && ownerOf(emailId) !== activeAccountId) patchEmailEverywhere(emailId, (e) => ({ ...e, ...patch }));
    else emails = emails.map((e) => (e.id === emailId ? { ...e, ...patch } : e));
  }

  const FLAG_TOAST = { flagged: 'starred', completed: 'completed', none: 'unstarred' } as const;

  function setFlag(id: string, flag: FlagState) {
    patchEmail(id, { isStarred: flag === 'flagged', isCompleted: flag === 'completed' });
    fireSetFlag(ownerOf(id), id, flag);
  }

  /** A click on the flag of a row: the conversation moves on as one, from its most advanced state. */
  function handleToggleStar(email: Email) {
    flagMany(expandThreads([email]));
  }

  function flagMany(listed: Email[]) {
    const list = withCopies(listed);
    const now: FlagState = list.some((e) => e.isStarred) ? 'flagged' : list.some((e) => e.isCompleted) ? 'completed' : 'none';
    const next = NEXT_FLAG[now];
    // A flag no longer set takes its reminder with it.
    if (next !== 'flagged') list.forEach((e) => { if (dueOf(e)) setReminder(reminderKey(e), null); });
    const changed = list.filter((e) => flagOf(e) !== next);
    if (changed.length === 0) return;
    const entries: MailSingleUndo[] = changed.map((e) => ({ view: 'mail', action: 'flag', emailId: e.id, prev: flagOf(e) }));
    changed.forEach((e) => setFlag(e.id, next));
    const count = shownCount(changed);
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, count === 1 ? FLAG_TOAST[next] : `${FLAG_TOAST[next]}Many`, count);
  }

  /** One message to one flag state; a reminder stays only on a flagged message. */
  function flagTo(email: Email, flag: FlagState) {
    starMenu = null;
    if (flag !== 'flagged' && dueOf(email)) setReminder(reminderKey(email), null);
    const changed = withCopies([email]).filter((e) => flagOf(e) !== flag);
    if (changed.length === 0) return;
    const entries: MailSingleUndo[] = changed.map((e) => ({ view: 'mail', action: 'flag', emailId: e.id, prev: flagOf(e) }));
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, FLAG_TOAST[flag]);
    changed.forEach((e) => setFlag(e.id, flag));
  }

  // ── Star reminders ──
  let starMenu = $state<{ emailId: string; x: number; y: number } | null>(null);
  let starMenuEmail = $derived(starMenu ? mailPool.find((e) => e.id === starMenu!.emailId) ?? null : null);

  /** The reminder menu, under the control clicked or at the pointer for a right-click. */
  function openStarMenu(email: Email, ev: MouseEvent) {
    ev.preventDefault();
    ev.stopPropagation();
    const r = ev.type === 'contextmenu' ? null : (ev.currentTarget as HTMLElement | null)?.getBoundingClientRect();
    rowMenu = null;
    starMenu = { emailId: email.id, x: r ? r.left : ev.clientX, y: r ? r.bottom + 4 : ev.clientY };
  }

  /** Star the message if it is not, and remind at `at`. */
  function remindAt(email: Email, at: Date) {
    flagTo(email, 'flagged');
    setReminder(reminderKey(email), at);
  }

  function removeReminder(email: Email) {
    starMenu = null;
    setReminder(reminderKey(email), null);
  }

  /** Clear flag: the flag and its reminder go. */
  function removeStar(email: Email) {
    flagTo(email, 'none');
  }

  /** Insert: the flag of the checked messages, else the selected one, moves on as a click does. */
  function toggleStarSelection() {
    if (checkedEmailIds.size === 0) { if (selectedEmail) handleToggleStar(selectedEmail); return; }
    flagMany(mailPool.filter((e) => checkedEmailIds.has(e.id)));
  }

  /** A reminder notification was clicked: the message opens in the Starred view of its account. */
  async function openFromReminder(target: ReminderTarget) {
    void getCurrentWindow().setFocus();
    activeNav = 'mail';
    const loginOf = (a: Account) => a.loginId || a.id;
    const acct = accounts.find((a) => a.id === activeAccountId && loginOf(a) === target.loginId) ?? accounts.find((a) => loginOf(a) === target.loginId);
    if (acct && acct.id !== activeAccountId) await handleSelectAccount(acct.id);
    handleSelectFolder('starred');
    selectedEmailId = target.emailId;
  }

  /** Starred messages whose reminder is due, for the count beside Starred. */
  let dueCount = $derived(dueCountOf(emails));
  function dueCountOf(list: Email[]) {
    const now = clockNow().getTime();
    return list.filter((e) => isDue(e, now) && e.folder !== 'deleted').length;
  }

  // Pin and focus set one value on every message of a conversation row, as star does.
  function handleTogglePin(email: Email) {
    const members = expandThreads([email]);
    const newVal = !members.some((e) => e.isPinned);
    const entries: MailSingleUndo[] = members.map((e) => ({ view: 'mail', action: 'togglePin', emailId: e.id, prevIsPinned: e.isPinned }));
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, newVal ? 'pinned' : 'unpinned');
    // Local-only: optimistic update is appropriate; the echo will redundantly confirm.
    members.forEach((e) => { patchEmail(e.id, { isPinned: newVal }); fireTogglePinned(e.id, newVal); });
  }

  function handleToggleFocused(email: Email) {
    setFocused(expandThreads([email]), !(email.isFocused ?? true));
  }

  /** The distinct senders of these messages other than the owner's own addresses, lower-cased. */
  function otherSenders(list: Email[]): string[] {
    const own = new Set(loginAddresses.map((a) => a.toLowerCase()));
    return [...new Set(list.map((e) => e.from.email.toLowerCase()).filter((a) => a && !own.has(a)))];
  }

  /** An undo entry for the sender rule a choice writes; the rule is written now. */
  function senderRuleEntry(list: Email[], choice: 'priority' | 'regular' | 'junk' | 'not_junk'): MailSingleUndo[] {
    return byOwner(list).flatMap(([accountId, own]): MailSingleUndo[] => {
      const senders = otherSenders(own);
      if (senders.length === 0) return [];
      const done = recordSenderChoice(accountId, senders, choice).catch(() => [] as SenderChoiceUndo);
      return [{ view: 'mail', action: 'senderRule', accountId, done }];
    });
  }

  /** Move messages to Priority or Regular by hand, and remember the choice for their senders. */
  function setFocused(members: Email[], value: boolean) {
    if (members.length === 0) return;
    const entries: MailSingleUndo[] = members.map((e) => ({ view: 'mail', action: 'toggleFocused', emailId: e.id, prevIsFocused: e.isFocused ?? true }));
    entries.push(...senderRuleEntry(members, value ? 'priority' : 'regular'));
    pushUndo(entries.length === 1 ? entries[0] : { view: 'mail', action: 'batch', entries }, 'focusToggled');
    members.forEach((e) => { patchEmail(e.id, { isFocused: value, focusSource: 'manual' }); fireToggleFocused(e.id, value); });
  }

  /** The whole text of HTML, whitespace collapsed. Parsed into an inert
   *  document: an element of the live one loads its images and runs handlers
   *  even while detached. */
  function htmlText(html: string): string {
    // A line break or block boundary separates words: "Hei<br>Da" reads "Hei Da".
    const spaced = html.replace(/<\/?(br|p|div|li|tr|td|th|h[1-6]|blockquote)\b[^>]*>/gi, '$& ');
    const doc = new DOMParser().parseFromString(spaced, 'text/html');
    return (doc.body.textContent || '').replace(/\s+/g, ' ').trim();
  }

  /** A plain-text preview of HTML for the message list. */
  function stripHtmlPreview(html: string): string {
    return htmlText(html).slice(0, 150);
  }

  /** Build a ComposeDraft from an Email (for drafts without draftData) */
  function buildDraftFromEmail(email: Email): ComposeDraft {
    return {
      to: email.to.map((c) => `${c.name} <${c.email}>`).join('; '),
      cc: '',
      bcc: '',
      subject: email.subject,
      body: email.body,
      showCc: false,
      showBcc: false,
      attachments: [],
    };
  }

  /** Create a new draft Email and add it to the emails array */
  function createDraftEmail(): string {
    const acct = activeAccount;
    if (!acct) {
      throw new Error('No active account selected');
    }
    const draftId = crypto.randomUUID();
    const draftEmail: Email = {
      id: draftId,
      from: { name: acct.alias || acct.name, email: acct.email, initials: acct.initials, color: acct.color },
      to: [],
      subject: '',
      preview: '',
      body: '',
      date: new Date(),
      isRead: true,
      isStarred: false,
      isPinned: false,
      hasAttachment: false,
      folder: 'drafts',
      isFocused: true,
    };
    emails = [...emails, draftEmail];
    return draftId;
  }

  // The state a Drafts-folder draft had when it was opened in the composer.
  // Discard restores this instead of deleting: an already-saved draft is only
  // ever deleted through an explicit Delete, never through Esc/Discard.
  // Draft ids are never reused, so a stale snapshot is inert — it's only
  // honored while activeDraftId matches.
  let openedDraftSnapshot = $state<{ id: string; email: Email } | null>(null);
  // Dirty tracking for the opened saved draft. The composer emits one
  // onDraftChange on mount with normalized-but-unedited content — that
  // emission becomes the baseline, and until an emission differs from it the
  // draft is "clean": close paths skip the save/upload (no server churn or
  // date bumps from merely viewing a draft).
  let openedDraftBaseline: string | null = null;
  let openedDraftDirty = false;
  // Whether the next ComposePane mount should grab focus. Selection-driven
  // opens (the drafts auto-open effect) leave focus in the message list.
  let composeAutoFocus = $state(true);

  /** Open a draft email in the ComposePane */
  function openDraftInCompose(email: Email, focus = true) {
    // Arrow navigation between drafts bypasses handleSelectEmail's close
    // path — flush the previously open draft before replacing it.
    if (activeDraftId && activeDraftId !== email.id) flushPersistDraft();
    composeAutoFocus = focus;
    activeDraftId = email.id;
    composeFrom = activeAccountId;
    composeMode = 'new';
    composeReplyTo = null;
    const d = email.draftData ?? buildDraftFromEmail(email);
    // Repair drafts stored before paste sanitization existed: drop inline
    // text colors that are unreadable on the mail canvas, so the re-saved
    // (and eventually sent) body is clean.
    composeDraft = { ...d, body: ensureReadableTextColors(d.body) };
    openedDraftSnapshot = { id: email.id, email: { ...email, body: composeDraft.body, draftData: composeDraft } };
    openedDraftBaseline = null;
    openedDraftDirty = false;
    if (focus) focusedPane = 'compose';
  }

  // Drafts are always editable (Outlook-style): whenever the selected mail is
  // a draft, the composer replaces the reading pane — there is no read-only
  // draft view, and Send is always available. Opened without stealing focus
  // so arrow-key navigation in the list keeps working; Enter or a click into
  // the pane focuses the editor. Server-synced drafts without a cached body
  // fetch it first; the effect re-fires when the body echo lands.
  $effect(() => {
    if (activeNav !== 'mail') return;
    const email = emails.find((e) => e.id === selectedEmailId);
    if (!email || email.folder !== 'drafts' || email.isSending) return;
    if (activeDraftId === email.id) return;
    if (!email.draftData && !email.body) {
      if (activeAccountId && fetchingBodyId !== email.id) {
        fetchingBodyId = email.id;
        const accountId = activeAccountId;
        untrack(() => fireFetchEmailBody(accountId, email.id));
      }
      return;
    }
    untrack(() => openDraftInCompose(email, false));
  });

  // The reverse guard: close the composer when its draft vanishes from the
  // Drafts folder under it (deleted from the list, archived, moved) — without
  // flushing, since whatever removed it owns the outcome. Sending is excluded
  // via isSending; explicit close paths null activeDraftId before this runs.
  $effect(() => {
    if (!composeMode || !activeDraftId) return;
    const email = emails.find((e) => e.id === activeDraftId);
    if (email && (email.folder === 'drafts' || email.isSending)) return;
    untrack(() => {
      cancelPersistDraft();
      composeMode = null;
      composeReplyTo = null;
      composeDraft = null;
      activeDraftId = null;
    });
  });

  /** Request an AI-generated reply to the email the composer is answering.
   * The text arrives asynchronously via `mail:draft-generated`
   * (applyDraftGeneratedEcho) and lands in the open composer. */
  function handleAiDraft() {
    requestAiDraft(composeReplyTo, false);
  }

  /** The same request from the chat view's reply box; the text lands in that box. */
  function handleReplyBoxAiDraft(email: Email) {
    requestAiDraft(email, true);
  }

  function requestAiDraft(email: Email | null, replyBox: boolean) {
    const acct = activeAccount;
    if (!acct || !email || aiDraftLoading) return;
    aiDraftLoading = true;
    if (replyBox) aiDraftReplyBoxTarget = email.id; else aiDraftComposerTarget = email.id;
    fireAiDraftReply(acct.id, email.id).catch((err) => {
      aiDraftLoading = false;
      aiDraftComposerTarget = null;
      aiDraftReplyBoxTarget = null;
      syncErrors = [...syncErrors, `${t('compose.aiDraftFailed')}: ${err}`];
    });
  }

  /** Route a generated draft. One the composer asked for goes into that
   * composer — or nowhere, if it was closed or moved on meanwhile. Any other
   * (the MCP `mail.draft` tool) becomes an ephemeral Drafts entry opened in the
   * composer; that is applied only for the active account the request came
   * from, so a mid-flight account switch silently drops it. */
  function applyDraftGeneratedEcho(ev: MailDraftGeneratedEvent) {
    aiDraftLoading = false;
    if (aiDraftComposerTarget !== null && ev.inReplyTo === aiDraftComposerTarget) {
      aiDraftComposerTarget = null;
      if (composeReplyTo?.id === ev.inReplyTo) composePaneRef?.insertAiDraft(ev.bodyHtml);
      return;
    }
    if (aiDraftReplyBoxTarget !== null && ev.inReplyTo === aiDraftReplyBoxTarget) {
      aiDraftReplyBoxTarget = null;
      readingPaneRef?.insertAiDraft(ev.inReplyTo, sanitizeComposeHtml(ev.bodyHtml));
      return;
    }
    if (ev.accountId !== activeAccountId) return;
    const acct = activeAccount;
    if (!acct) return;

    const draftId = crypto.randomUUID();
    const body = sanitizeComposeHtml(ev.bodyHtml);
    const draftData: ComposeDraft = {
      to: ev.to.join('; '),
      cc: ev.cc.join('; '),
      bcc: '',
      subject: ev.subject,
      body,
      showCc: ev.cc.length > 0,
      showBcc: false,
      attachments: [],
    };
    const draftEmail: Email = {
      id: draftId,
      from: { name: acct.alias || acct.name, email: acct.email, initials: acct.initials, color: acct.color },
      to: ev.to.map((e) => ({ name: e, email: e, initials: initialsOf('', e), color: '#666' })),
      subject: ev.subject || '(No subject)',
      preview: stripHtmlPreview(body),
      body,
      date: new Date(),
      isRead: true,
      isStarred: false,
      isPinned: false,
      hasAttachment: false,
      folder: 'drafts',
      isFocused: true,
      draftData,
    };
    emails = [...emails, draftEmail];

    activeNav = 'mail';
    composeAutoFocus = true;
    activeDraftId = draftId;
    composeMode = 'new';
    composeReplyTo = null;
    composeDraft = draftData;
    focusedPane = 'compose';
  }

  // ── Draft persistence ───────────────────────────────────
  // Drafts live in the in-memory emails array while composing; these helpers
  // mirror the active draft into the local DB (save_draft / delete_draft) so
  // it survives an app restart. Saves are debounced while typing and flushed
  // on every path that closes the composer.
  let draftSaveTimer: ReturnType<typeof setTimeout> | null = null;

  /** True when the composer holds no user content — recipients, subject and
   * attachments empty, and the body blank or just the account signature
   * (a fresh compose seeds `<br>` + signature). */
  function isDraftEmpty(d: ComposeDraft, signature: string): boolean {
    if (d.to.trim() || d.cc.trim() || d.bcc.trim() || d.subject.trim() || d.attachments.length > 0) return false;
    const bodyText = htmlText(d.body);
    return !bodyText || bodyText === htmlText(signature);
  }

  /** Mirror draft `id` into the DB — upsert when it has content, delete when
   * it's empty (so clearing out a saved draft also clears the persisted copy).
   * With `upload`, the backend also replaces the server's Drafts copy. */
  function persistDraft(accountId: string, id: string, upload = false) {
    const email = emails.find((e) => e.id === id);
    if (!email || email.folder !== 'drafts' || email.isSending) return;
    const d = email.draftData;
    if (!d) return;
    const signature = accounts.find((a) => a.id === accountId)?.signature ?? '';
    if (isDraftEmpty(d, signature)) {
      fireDeleteDraft(accountId, id);
      return;
    }
    const strip = (c: Contact) => ({ name: c.name, email: c.email, initials: c.initials, color: c.color });
    fireSaveDraft(accountId, {
      id,
      subject: email.subject,
      preview: email.preview,
      body: email.body,
      date: email.date.toISOString(),
      hasAttachment: email.hasAttachment,
      to: email.to.map(strip),
      cc: (email.cc ?? []).map(strip),
      draftData: d,
    }, upload);
  }

  /** Debounced save while typing (handleDraftChange fires per keystroke). */
  function schedulePersistDraft() {
    if (!activeDraftId || !activeAccountId) return;
    const accountId = activeAccountId;
    const id = activeDraftId;
    if (draftSaveTimer) clearTimeout(draftSaveTimer);
    draftSaveTimer = setTimeout(() => {
      draftSaveTimer = null;
      persistDraft(accountId, id);
    }, 1500);
  }

  /** Persist the active draft now, including the server's Drafts copy. Must
   * run before any state reset that closes the composer — it reads
   * activeDraftId and the emails array. Opened-but-unedited saved drafts have
   * nothing to write; skipping them keeps Drafts-folder navigation free of
   * save and server-upload churn. */
  function flushPersistDraft() {
    if (draftSaveTimer) {
      clearTimeout(draftSaveTimer);
      draftSaveTimer = null;
    }
    if (!activeDraftId || !activeAccountId) return;
    if (openedDraftSnapshot?.id === activeDraftId && !openedDraftDirty) return;
    persistDraft(activeAccountId, activeDraftId, true);
  }

  /** Drop any scheduled save (the draft is being discarded or sent). */
  function cancelPersistDraft() {
    if (draftSaveTimer) {
      clearTimeout(draftSaveTimer);
      draftSaveTimer = null;
    }
  }

  /** Update the draft email in the emails array from compose state */
  function handleDraftChange(d: ComposeDraft) {
    composeDraft = d;
    if (!activeDraftId) return;

    // Baseline/dirty tracking for opened saved drafts: the first emission is
    // the composer's normalized copy of unedited content. Until an emission
    // differs from it, skip the array update entirely — viewing a draft must
    // not bump its date (which reorders the list) or schedule saves.
    if (openedDraftSnapshot?.id === activeDraftId && !openedDraftDirty) {
      const serialized = JSON.stringify(d);
      if (openedDraftBaseline === null) {
        openedDraftBaseline = serialized;
        return;
      }
      if (serialized === openedDraftBaseline) return;
      openedDraftDirty = true;
    }

    // Parse recipients from "Name <email>" format.
    // Commas inside "Last, First <email>" must not be treated as separators.
    const parseRecipients = (str: string): { name: string; email: string; initials: string; color: string }[] => {
      if (!str.trim()) return [];
      const semiParts = str.split(';');
      const parts: string[] = [];
      for (const seg of semiParts) {
        if (seg.includes('<') && seg.includes('>')) {
          parts.push(seg);
        } else {
          parts.push(...seg.split(','));
        }
      }
      return parts.map((s) => s.trim()).filter(Boolean).map((s) => {
        const match = s.match(/^(.*?)\s*<(.+)>$/);
        const name = match ? match[1].trim() : s;
        const email = match ? match[2] : s;
        return { name, email, initials: initialsOf(name, email), color: '#666' };
      });
    };

    emails = emails.map((e) => {
      if (e.id !== activeDraftId) return e;
      return {
        ...e,
        to: parseRecipients(d.to),
        subject: d.subject || '(No subject)',
        preview: stripHtmlPreview(d.body),
        body: d.body,
        searchText: buildSearchText(d.body),
        hasAttachment: d.attachments.length > 0,
        date: new Date(),
        draftData: d,
      };
    });

    schedulePersistDraft();
  }

  function handlePrint() {
    // Temporarily replace the URL so the print footer doesn't show "localhost:2040"
    const originalUrl = location.href;
    try {
      history.replaceState(null, '', '/');
    } catch { /* ignore */ }
    window.print();
    try {
      history.replaceState(null, '', originalUrl);
    } catch { /* ignore */ }
  }

  function handleEmailContact(email: string, name: string) {
    activeNav = 'mail';
    const draftId = createDraftEmail();
    composeAutoFocus = true;
    activeDraftId = draftId;
    composeMode = 'new';
    composeReplyTo = null;
    composeDraft = {
      to: name ? `${name} <${email}>` : email,
      cc: '', bcc: '', subject: '', body: '',
      showCc: false, showBcc: false, attachments: [],
    };
    focusedPane = 'compose';
  }

  /** The account the open composer sends from. */
  let composeFrom = $state('');

  function handleCompose(mode: ComposeMode) {
    // New mail from the combined inbox starts from the first account.
    if (mode === 'new' && unified && accounts[0]) showAccount(accounts[0].id);
    composeFrom = activeAccountId;
    // If already composing, the current draft is already saved in emails array via handleDraftChange
    // Just create a new draft
    const draftId = createDraftEmail();
    composeAutoFocus = true;
    activeDraftId = draftId;
    composeMode = mode;
    composeReplyTo = mode === 'new' ? null : selectedEmail;
    composeDraft = null; // ComposePane will init from mode/replyTo
    focusedPane = 'compose';

    // If we're in the drafts folder, select the new draft
    if (activeFolder === 'drafts') {
      selectedEmailId = draftId;
    }
  }


  function triggerComposeSend() {
    composePaneRef?.handleSend();
  }

  async function handleComposeSend(draft: { to: string; cc: string; bcc: string; subject: string; body: string; attachments: { name: string; path: string; size: number }[] }) {
    if (!activeAccountId) return;

    // Parse semicolon-separated recipient strings into email addresses.
    // Commas inside "Last, First <email>" must not be treated as separators.
    const parseAddresses = (str: string): string[] => {
      const semiParts = str.split(';');
      const parts: string[] = [];
      for (const seg of semiParts) {
        if (seg.includes('<') && seg.includes('>')) {
          parts.push(seg);
        } else {
          parts.push(...seg.split(','));
        }
      }
      return parts.map((s) => {
        const match = s.trim().match(/<(.+)>/);
        return match ? match[1] : s.trim();
      }).filter(Boolean);
    };

    const outbound: OutboundEmail = {
      to: parseAddresses(draft.to),
      cc: parseAddresses(draft.cc),
      bcc: parseAddresses(draft.bcc),
      subject: draft.subject,
      bodyHtml: draft.body,
      attachments: draft.attachments.map((a) => ({ name: a.name, path: a.path })),
      replyToEmailId:
        (composeMode === 'reply' || composeMode === 'replyAll') && composeReplyTo
          ? composeReplyTo.id
          : null,
    };

    // Capture state before closing the compose pane
    const draftId = activeDraftId;
    const mode = composeMode;
    const replyTo = composeReplyTo;
    const accountId = activeAccountId;
    const from = composeFrom || accountId;

    // The first send asks once whether to hold messages back for a moment.
    if (sendDelay.seconds === null) setSendDelay(await askSendDelay());
    const delay = sendDelay.seconds ?? 0;
    const restore = composeDraft ? { draft: composeDraft, mode, replyTo } : null;

    // Mark draft as in-flight — hides it from the drafts list immediately
    cancelPersistDraft();
    if (draftId) {
      emails = emails.map((e) => e.id === draftId ? { ...e, isSending: true } : e);
    }

    // Send is irreversible — clear undo
    undoMail = null; dismissToast();

    // Close the compose pane right away so the UI is responsive and the
    // send button cannot be clicked a second time
    composeMode = null;
    composeReplyTo = null;
    composeDraft = null;
    activeDraftId = null;
    focusedPane = 'messages';

    // A reply shows in its conversation at once, without the quoted original; else the first listed message is selected.
    const replied = (mode === 'reply' || mode === 'replyAll') && replyTo ? replyTo : null;
    let pendingId: string | undefined;
    if (replied) {
      const own = new DOMParser().parseFromString(draft.body, 'text/html');
      own.querySelectorAll('.quote-block').forEach((q) => q.remove());
      pendingId = crypto.randomUUID();
      pendingQuickReplies = [...pendingQuickReplies, {
        id: pendingId, replyToId: replied.id, text: '', html: own.body.innerHTML,
        from: accounts.find((a) => a.id === from)?.email ?? '', createdAt: Date.now(), sent: delay <= 0,
      }];
    }
    selectedEmailId = replied?.id ?? folderEmails[0]?.id ?? '';

    // Fire the send — backend queues to outbox, spawns SMTP + IMAP APPEND,
    // emits `mail:sent` on success and `mail:send-failed` on SMTP rejection.
    // The compose-side cleanup happens immediately; the post-send sync is
    // triggered by the mail:sent listener wired in onMount.
    if (delay > 0) void startDelayedSend(from, outbound, delay, restore, pendingId);
    else fireSendEmail(from, outbound);

    // The \Answered flag is no longer set optimistically here: the backend sets
    // it only once SMTP accepts (replyToEmailId on the outbound), then emits a
    // 'replied' flag echo. Marking it at compose time mislabelled a reply that
    // in fact failed to send as "You replied".

    // Remove the sent draft from the emails array and the DB copy: the message
    // now lives in the Outbox until the server accepts it.
    if (draftId) {
      fireDeleteDraft(accountId, draftId);
      emails = emails.filter((e) => e.id !== draftId);
    }

    // The queued row exists once the backend has taken the message.
    setTimeout(() => void refreshOutbox(), 300);
  }

  function handleComposeDiscard() {
    // Remember the email we were replying to / forwarding before clearing state
    const previousEmailId = composeReplyTo?.id;

    cancelPersistDraft();
    if (activeDraftId && openedDraftSnapshot?.id === activeDraftId) {
      // The draft pre-existed this compose session: discard reverts the edits,
      // never the saved draft (deleting takes an explicit Delete). When dirty,
      // restore the state it was opened with and re-persist it (server copy
      // included), since the debounced auto-save may already have written the
      // now-discarded edits to the DB. When clean there is nothing to revert.
      if (openedDraftDirty) {
        const snapshot = openedDraftSnapshot.email;
        emails = emails.map((e) => (e.id === activeDraftId ? snapshot : e));
        if (activeAccountId) persistDraft(activeAccountId, activeDraftId, true);
      }
    } else if (activeDraftId) {
      // Never-saved draft: discard removes it from the array and the DB copy
      if (activeAccountId) fireDeleteDraft(activeAccountId, activeDraftId);
      emails = emails.filter((e) => e.id !== activeDraftId);
    }
    composeMode = null;
    composeReplyTo = null;
    composeDraft = null;
    activeDraftId = null;
    focusedPane = 'messages';

    // Restore selection to the original email, or fall back to first in folder
    if (previousEmailId && mailPool.some((e) => e.id === previousEmailId)) {
      selectedEmailId = previousEmailId;
    } else {
      selectedEmailId = folderEmails[0]?.id ?? '';
    }
  }

  /** The bin button on a saved draft deletes it, as deleting it from the list does. */
  function handleComposeDelete() {
    const draftEmail = emails.find((e) => e.id === activeDraftId);
    cancelPersistDraft();
    composeMode = null;
    composeReplyTo = null;
    composeDraft = null;
    activeDraftId = null;
    focusedPane = 'messages';
    if (draftEmail) handleDeleteEmail(draftEmail, false);
  }

  function handleComposeSaveDraft() {
    // The emails array already has the draft via onDraftChange — persist it
    // to the DB now (Ctrl+S is the explicit save), then close the pane.
    flushPersistDraft();
    composeMode = null;
    composeReplyTo = null;
    composeDraft = null;
    activeDraftId = null;
    focusedPane = 'messages';
  }

  // Matches the backend's message for an expired or revoked Google sign-in.
  const GOOGLE_EXPIRED_MARKER = 'Google sign-in has expired';

  /** One click: sign in to Google again and store the new sign-in wherever the old one was. */
  async function signInToGoogleAgain() {
    // Sync errors start with the account's address.
    const expired = syncErrors.find((e) => e.includes(GOOGLE_EXPIRED_MARKER)) ?? '';
    const account = accounts.find((a) => expired.startsWith(`${a.email}:`)) ?? accounts.find((a) => a.id === activeAccountId);
    const ss = account?.serverSettings;
    if (!account || !ss) return;
    try {
      const { token } = await googleSignIn(ss.incomingUsername || account.email);
      const renew = (p: string) => (p.startsWith(GOOGLE_TOKEN_PREFIX) ? token : p);
      await handleUpdateAccount({
        ...account,
        serverSettings: { ...ss, incomingPassword: renew(ss.incomingPassword), smtpPassword: renew(ss.smtpPassword) },
        calDavSettings: account.calDavSettings && { ...account.calDavSettings, password: renew(account.calDavSettings.password) },
        cardDavSettings: account.cardDavSettings && { ...account.cardDavSettings, password: renew(account.cardDavSettings.password) },
      });
      syncErrors = [];
    } catch (e) {
      syncErrors = [...syncErrors, e instanceof Error ? e.message : String(e)];
    }
  }

  // Settings handlers
  function handleOpenSettings() {
    showSettings = true;
  }

  async function handleCloseSettings() {
    if (requireAccountSetup) {
      if (!accounts.some(isAccountFullyConfigured)) {
        await closeAppWindow();
        return;
      }
      requireAccountSetup = false;
    }

    showSettings = false;
    settingsAccountId = null;
    settingsTab = 'general';
    settingsRuleDraft = null;
  }

  function handleChangeTheme(newTheme: Theme) {
    theme = newTheme;
    fireSetSetting('theme', newTheme);
  }

  function handleChangeAccentColor(colorId: string) {
    accentColor = colorId;
    fireSetSetting('accentColor', colorId);
  }

  function handleChangeLocale(code: string) {
    setLocale(code);
    fireSetSetting('locale', code);
  }

  /**
   * Awaits the credential writes so a rejection reaches the settings form.
   * They can fail for real (no OS secret store ⇒ the password can't be
   * encrypted), and a silent failure there reads as "the app won't save".
   * The metadata write stays fire-and-forget; it has no such failure mode.
   */
  async function handleUpdateAccount(updated: Account) {
    const before = accounts.find((a) => a.id === updated.id)?.serverSettings;
    const firstServers = !before?.incomingServer?.trim()
      && updated.serverSettings?.protocol === 'imap' && !!updated.serverSettings.incomingServer.trim();
    fireUpdateAccount(updated);
    // The signature is a synced setting per account; the local entry carries it so the account echo keeps it.
    const signature = updated.signature ?? '';
    accounts = accounts.map((a) => (a.id === updated.id ? { ...a, signature } : a));
    fireSetSetting(`signature:${updated.id}`, signature);
    const writes: Promise<void>[] = [];
    if (updated.serverSettings) {
      writes.push(fireSaveMailSettings(updated.id, updated.serverSettings));
    }
    if (updated.calDavSettings) {
      writes.push(fireSaveCalDavSettings(updated.id, updated.calDavSettings));
    }
    if (updated.cardDavSettings) {
      writes.push(fireSaveCardDavSettings(updated.id, updated.cardDavSettings));
    }
    // all, not allSettled: the first rejection is the one worth showing.
    await Promise.all(writes);
    if (firstServers) void offerStoredSettings(updated.id);
  }

  function handleDeleteAccount(accountId: string) {
    if (accounts.length <= 1) return;
    fireDeleteAccount(accountId);
  }

  function handleReorderAccounts(orderedIds: string[]) {
    fireSetAccountPositions(orderedIds);
  }

  function handleAddAccount(data: { name: string; email: string; initials: string; color: string; avatarUrl?: string }) {
    const newId = crypto.randomUUID();
    const newAccount: Account = {
      id: newId,
      name: data.name,
      email: data.email,
      initials: data.initials,
      color: data.color,
      avatarUrl: data.avatarUrl,
      folders: [
        { id: 'inbox', name: 'Inbox', icon: 'inbox', isFavorite: true },
        { id: 'sent', name: 'Sent Items', icon: 'sent', isFavorite: true },
        { id: 'drafts', name: 'Drafts', icon: 'drafts', isFavorite: false },
        { id: 'archive', name: 'Archive', icon: 'archive', isFavorite: false },
        { id: 'deleted', name: 'Deleted Items', icon: 'trash', isFavorite: false },
        { id: 'junk', name: 'Junk Email', icon: 'junk', isFavorite: false },
      ],
      emails: [],
      calendarEvents: [],
      calendarCategories: [],
      contacts: [],
    };
    fireAddAccount({ id: newId, name: data.name, email: data.email, initials: data.initials, color: data.color, avatarUrl: data.avatarUrl });
    // Echo from settings:account-upserted will replace the placeholder with
    // the canonical row (including default folders/calendars seeded backend-side).
    return newAccount;
  }

  async function handleCompleteRequiredSetup() {
    // Settings calls this only after complete server details were saved; the
    // saved echo can arrive after the save returns, so it is not waited for.
    if (!accounts.some((account) => account.id === activeAccountId)) return;
    requireAccountSetup = false;
    showSettings = false;
  }

  function updateActiveAccountFolders(updater: (folders: Account['folders']) => Account['folders']) {
    const acct = accounts.find((a) => a.id === activeAccountId);
    if (!acct) return;
    const updated = { ...acct, folders: updater(acct.folders) };
    accounts = accounts.map((a) => (a.id === updated.id ? updated : a));
  }

  async function commitCreateFolder(parent: string, name: string) {
    const accountId = activeAccountId;
    try {
      const [folders] = await createFolder(accountId, parent, name);
      accounts = accounts.map((a) => (a.id === accountId ? { ...a, folders } : a));
    } catch (err) {
      syncErrors = [t('folders.createFailed', { name, error: String(err) })];
    }
  }

  /** The folder and every folder below it, in the active account. */
  function folderSubtree(id: string): string[] {
    const all = activeAccount?.folders ?? [];
    const out = [id];
    for (let i = 0; i < out.length; i++) for (const f of all) if (f.parentId === out[i]) out.push(f.id);
    return out;
  }

  /** Show a folder's new tree; the open folder follows a rename or move of itself or an ancestor. */
  function applyFolderChange(accountId: string, folders: Folder[], oldId?: string, newId?: string) {
    const moved = oldId && newId && oldId !== newId ? folderSubtree(oldId) : [];
    accounts = accounts.map((a) => (a.id === accountId ? { ...a, folders } : a));
    if (moved.length) moveFolderColours(accountId, moved, oldId!, newId!);
    if (moved.includes(activeFolder)) {
      activeFolder = newId + activeFolder.slice(oldId!.length);
      void handleSyncAccount(accountId, activeFolder);
    } else if (moved.length) {
      void handleSyncAccount(accountId);
    }
  }

  async function commitRelocateFolder(id: string, parent: string, name: string) {
    const accountId = activeAccountId;
    try {
      const [folders, newId] = await relocateFolder(accountId, id, parent, name);
      applyFolderChange(accountId, folders, id, newId);
      if (accountId === activeAccountId) folderPaneRef?.folderRenamed(id, newId);
    } catch (err) {
      syncErrors = [t('folders.changeFailed', { name, error: String(err) })];
    }
  }

  function handleRenameFolder(id: string, name: string) {
    const f = activeAccount?.folders.find((x) => x.id === id);
    if (f) void commitRelocateFolder(id, f.parentId ?? '', name);
  }

  function handleMoveFolder(id: string, parent: string, dragged: boolean) {
    const f = activeAccount?.folders.find((x) => x.id === id);
    if (!f) return;
    if (!dragged) { void commitRelocateFolder(id, parent, f.name); return; }
    const target = parent ? folderTitle(activeFolders, parent) : t('folders.topLevel');
    folderModal = { kind: 'moveFolder', folderId: id, parent, folderName: f.name, target };
  }

  function handleDeleteFolder(id: string) {
    const f = activeAccount?.folders.find((x) => x.id === id);
    if (!f) return;
    const ids = folderSubtree(id);
    const messages = emails.filter((e) => ids.includes(e.folder)).length;
    folderModal = { kind: 'deleteFolder', folderId: id, folderName: f.name, messages, subfolders: ids.length - 1 };
  }

  async function commitDeleteFolder(id: string) {
    folderModal = null;
    const accountId = activeAccountId;
    const ids = folderSubtree(id);
    try {
      const folders = await deleteFolder(accountId, id);
      accounts = accounts.map((a) => (a.id === accountId ? { ...a, folders, emails: a.emails.filter((e) => !ids.includes(e.folder)) } : a));
      emails = emails.filter((e) => !ids.includes(e.folder));
      if (ids.includes(activeFolder)) handleSelectFolder('inbox');
    } catch (err) {
      syncErrors = [t('folders.changeFailed', { name: folderTitle(activeFolders, id), error: String(err) })];
      void handleSyncAccount(accountId);
    }
  }

  function handleToggleFolderFavorite(folderId: string) {
    const acct = accounts.find((a) => a.id === activeAccountId);
    const folder = acct?.folders.find((f) => f.id === folderId);
    if (!folder) return;

    updateActiveAccountFolders((folders) =>
      folders.map((f) => (f.id === folderId ? { ...f, isFavorite: !f.isFavorite } : f))
    );
  }

  function handleEmptyFolder(folderId: string) {
    const acct = accounts.find((a) => a.id === activeAccountId);
    const folder = acct?.folders.find((f) => f.id === folderId);
    if (!folder) return;
    folderModal = { kind: 'empty', folderId, folderName: folder.name };
  }

  function commitEmptyFolder(folderId: string) {
    folderModal = null;
    const acct = accounts.find((a) => a.id === activeAccountId);
    if (!acct) return;

    // Clear the reading pane immediately if the selected email is in the
    // folder being emptied. The backend echoes mail:email-removed when the
    // DB delete completes; applyRemovedEcho strips the rows from `emails`.
    if (selectedEmail?.folder === folderId) {
      selectedEmail = null;
    }
    fireEmptyFolder(acct.id, folderId);
  }

  // Calendar event handlers — network-bearing per the hybrid rule, so we
  // don't optimistically mutate state. The backend's calendar:event-upserted
  // echo (handled in applyEventUpsertedEcho) inserts/updates the event with
  // the canonical id; applyEventRemovedEcho strips deletes.
  function invitationSentText(ev: CalendarInvitationResultEvent): string {
    const part = (names: string[], kind: string) =>
      names.length === 0 ? null : t(`invitation.sent.${kind}.${names.length === 1 ? 'one' : 'many'}`, { count: names.length });
    return [part(ev.invited, 'invitation'), part(ev.updated, 'update'), part(ev.cancelled, 'cancellation')].filter(Boolean).join(' · ');
  }

  function applyInvitationResult(ev: CalendarInvitationResultEvent) {
    const sent = invitationSentText(ev);
    if (ev.error) {
      const [code, detail] = ev.error;
      const cause = t(`invitation.cause.${code}`, { detail, address: detail });
      const notSent = ev.failed.length > 0 ? t('invitation.notSent', { names: ev.failed.join(', '), cause }) : cause;
      const failedText = ev.retrying?.length ? `${notSent} ${t('invitation.retrying')}` : notSent;
      invitationNotice = { text: [`${ev.title}: ${failedText}`, sent].filter(Boolean).join(' · '), failed: true };
    } else if (sent) {
      invitationNotice = { text: sent, failed: false };
    }
  }

  /** `notify: false` files the event without mailing its attendees; `sequence` is a filed invitation's own. */
  function handleSaveEvent(event: CalendarEvent, opts: { notify?: boolean; sequence?: number; dtstamp?: string | null; accountId?: string | null; undo?: boolean } = {}): Promise<boolean> {
    const acct = accounts.find((a) => a.id === (opts.accountId ?? eventOwner(event.id) ?? calendarOwner(event.calendarId)));
    if (!acct) return Promise.resolve(false);

    const existing = acct.calendarEvents.findIndex((e) => e.id === event.id);
    if (opts.undo === false) {
      // Filed by the app, not by a person: nothing to undo.
    } else if (existing >= 0) {
      pushUndo({ view: 'calendar', action: 'editEvent', prevEvent: { ...acct.calendarEvents[existing] } }, 'eventUpdated');
    } else {
      pushUndo({ view: 'calendar', action: 'createEvent', eventId: event.id }, 'eventCreated');
    }

    return fireSaveCalendarEvent({
      accountId: acct.id, eventId: event.id, title: event.title,
      start: event.start.toISOString(), end: event.end.toISOString(),
      location: event.location, description: event.description,
      isAllDay: event.isAllDay, calendarId: event.calendarId,
      attendees: event.attendees ?? [], recurrence: event.recurrence,
      isOnlineMeeting: event.isOnlineMeeting ?? false,
      meetingUrl: event.meetingUrl, alertMinutes: event.alertMinutes,
      organizer: foreignOrganizer(event.organizer, addressesOf(acct.id)), uid: event.uid,
      notify: opts.notify, sequence: opts.sequence, sourceTzid: event.sourceTzid, dtstamp: opts.dtstamp,
    });
  }

  /** What an edit can change besides the calendar. */
  const eventFields = (e: CalendarEvent) => JSON.stringify([e.title, +e.start, +e.end, e.location ?? '', e.description ?? '', e.isAllDay,
    !!e.isOnlineMeeting, e.meetingUrl ?? '', e.alertMinutes ?? null, (e.attendees ?? []).map((a) => `${a.email} ${a.role}`),
    e.recurrence ? [e.recurrence.freq, e.recurrence.interval, e.recurrence.endDate ?? '', e.recurrence.byDay ?? ''] : null]);

  /** The form's save. A saved event whose calendar changed keeps its edits in its own calendar, then moves whole, to any account. */
  async function saveOrMoveEvent(event: CalendarEvent, accountId?: string) {
    const owner = eventOwner(event.id);
    const stored = accounts.find((a) => a.id === owner)?.calendarEvents.find((e) => e.id === event.id);
    if (!owner || !stored) { void handleSaveEvent(event, { accountId: accountId ?? null }); return; }
    const target = accountId ?? owner;
    if (target === owner && stored.calendarId === event.calendarId) { void handleSaveEvent(event); return; }
    if (eventFields(stored) !== eventFields(event) && !(await handleSaveEvent({ ...event, calendarId: stored.calendarId }))) return;
    try {
      await copyCalendarEvent(owner, event.id, target, event.calendarId, true);
      showToast(t('toast.eventMoved'));
    } catch (err) {
      showToast(t('toast.eventCopyFailed', { error: String(err) }));
    }
  }

  async function duplicateEvent(eventId: string, accountId: string | undefined, calendarId: string) {
    const owner = eventOwner(eventId);
    if (!owner) return;
    try {
      await copyCalendarEvent(owner, eventId, accountId ?? owner, calendarId, false);
      showToast(t('toast.eventDuplicated'));
    } catch (err) {
      showToast(t('toast.eventCopyFailed', { error: String(err) }));
    }
  }

  function handleDeleteEvent(eventId: string, instanceDate?: string, deleteMode?: 'single' | 'future' | 'all') {
    const acct = accounts.find((a) => a.id === eventOwner(eventId));
    if (!acct) return;

    const event = acct.calendarEvents.find((e) => e.id === eventId);
    if (!event) return;

    if (deleteMode === 'single' && instanceDate && event.recurrence) {
      // Add exception date — this is an edit, not a delete.
      const prevEvent = { ...event, recurrence: event.recurrence ? { ...event.recurrence } : undefined };
      pushUndo({ view: 'calendar', action: 'editEvent', prevEvent }, 'occurrenceRemoved');
      const exdates = [...(event.recurrence.exdates ?? []), instanceDate];
      fireSaveCalendarEvent({
        accountId: acct.id, eventId: event.id, title: event.title,
        start: event.start.toISOString(), end: event.end.toISOString(),
        location: event.location, description: event.description,
        isAllDay: event.isAllDay, calendarId: event.calendarId,
        attendees: event.attendees ?? [],
        recurrence: { ...event.recurrence, exdates },
        isOnlineMeeting: event.isOnlineMeeting ?? false, meetingUrl: event.meetingUrl,
        alertMinutes: event.alertMinutes,
      });
      return;
    }

    if (deleteMode === 'future' && instanceDate && event.recurrence) {
      const d = new Date(instanceDate + 'T00:00:00');
      d.setDate(d.getDate() - 1);
      const endDate = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
      const prevEvent = { ...event, recurrence: event.recurrence ? { ...event.recurrence } : undefined };
      pushUndo({ view: 'calendar', action: 'editEvent', prevEvent }, 'futureOccurrencesRemoved');
      fireSaveCalendarEvent({
        accountId: acct.id, eventId: event.id, title: event.title,
        start: event.start.toISOString(), end: event.end.toISOString(),
        location: event.location, description: event.description,
        isAllDay: event.isAllDay, calendarId: event.calendarId,
        attendees: event.attendees ?? [],
        recurrence: { ...event.recurrence, endDate },
        isOnlineMeeting: event.isOnlineMeeting ?? false, meetingUrl: event.meetingUrl,
        alertMinutes: event.alertMinutes,
      });
      return;
    }

    // Mode "all" or non-recurring: delete entire event.
    pushUndo({ view: 'calendar', action: 'deleteEvent', prevEvent: { ...event } }, 'eventDeleted');
    fireDeleteCalendarEvent(acct.id, eventId, event);
  }

  // Contact handlers — network-bearing (CardDAV), no optimistic update.
  /** The form's save: a new contact goes to the chosen address book, a saved one whose book changed moves there. */
  function saveContactTo(contact: FullContact, accountId: string, book: string) {
    const owner = accounts.find((a) => a.contacts.some((c) => c.id === contact.id));
    const stored = owner?.contacts.find((c) => c.id === contact.id);
    if (!owner || !stored) { handleSaveContact(contact, book === '', accountId, book); return; }
    if (owner.id === accountId && (stored.book ?? '') === book) { handleSaveContact(contact); return; }
    void copyContact(contact, accountId, book, true);
  }

  /** Stores the contact as a new one in the chosen address book; a move removes the original only once the copy is stored. */
  async function copyContact(contact: FullContact, accountId: string, book: string, move: boolean) {
    const owner = contactOwner(contact.id);
    try {
      await saveContactEntry(accountId, { ...contact, id: crypto.randomUUID() }, { localOnly: book === '', bookUrl: book, copyFrom: contact.id });
    } catch (err) {
      showToast(t('toast.contactCopyFailed', { error: String(err) }));
      return;
    }
    try {
      if (move) await deleteContactEntry(owner, contact.id);
      showToast(t(move ? 'toast.contactMoved' : 'toast.contactDuplicated'));
    } catch (err) {
      showToast(t('toast.contactOriginalKept', { error: String(err) }));
    }
  }

  function handleSaveContact(contact: FullContact, localOnly = false, accountId?: string, book?: string) {
    const acct = accounts.find((a) => a.id === (accountId ?? contactOwner(contact.id)));
    if (!acct) return;

    const existing = acct.contacts.findIndex((c) => c.id === contact.id);
    if (existing >= 0) {
      pushUndo({ view: 'contacts', action: 'editContact', prevContact: { ...acct.contacts[existing] } }, 'contactUpdated');
    } else {
      pushUndo({ view: 'contacts', action: 'createContact', contactId: contact.id }, 'contactCreated');
    }

    // Optimistic, like mail: the edit shows at once, the upserted echo confirms it
    // and contacts:contact-save-failed rolls it back.
    pendingContactOps.set(contact.id, { accountId: acct.id, prev: existing >= 0 ? { ...acct.contacts[existing] } : null });
    accounts = accounts.map((a) => {
      if (a.id !== acct.id) return a;
      const next = existing >= 0 ? a.contacts.map((c, i) => (i === existing ? contact : c)) : [...a.contacts, contact];
      return { ...a, contacts: next };
    });
    // Loaded messages from any of the contact's addresses show the picture at once.
    const addresses = new Set([contact.email, ...contact.emails.map((e) => e.email)].map((e) => e.toLowerCase()));
    emails = emails.map((e) => (addresses.has(e.from.email.toLowerCase()) && e.from.photoUrl !== contact.photoUrl
      ? { ...e, from: { ...e.from, photoUrl: contact.photoUrl } } : e));

    // Without an address book the backend keeps the contact locally.
    fireSaveContactEntry(acct.id, contact, localOnly, book);
  }

  /** Sends an emoji reaction; the Sent copy shows it once the account reloads. */
  async function sendReaction(email: Email, emoji: string) {
    if (!activeAccountId) return;
    try {
      await sendReactionCommand(activeAccountId, email.id, emoji);
    } catch (err) {
      showToast(t('readingPane.reactionFailed', { error: String(err) }));
    }
  }

  /** A picture set on a sender's avatar: the matching contact gets it, or a new local contact is made. */
  async function setSenderPicture(sender: { name: string; email: string }, file: File) {
    const photoUrl = await pictureFromBlob(file);
    const acct = accounts.find((a) => a.id === activeAccountId);
    if (!photoUrl || !acct) return;
    const key = sender.email.toLowerCase();
    const match = acct.contacts.find((c) => c.email.toLowerCase() === key || c.emails.some((e) => e.email.toLowerCase() === key));
    if (match) {
      if (!match.isReadOnly) handleSaveContact({ ...match, photoUrl });
      return;
    }
    const name = sender.name || sender.email;
    handleSaveContact({
      id: crypto.randomUUID(), name, email: sender.email,
      initials: initialsOf(sender.name, sender.email),
      color: contactColour(sender.email), photoUrl,
      emails: [{ email: sender.email, label: 'work', isDefault: true }], phones: [], addresses: [], isFavorite: false,
    }, true);
  }

  function handleDeleteContact(contactId: string) {
    const acct = accounts.find((a) => a.id === contactOwner(contactId));
    if (!acct) return;

    const contactToDelete = acct.contacts.find((c) => c.id === contactId);
    if (contactToDelete) {
      pushUndo({ view: 'contacts', action: 'deleteContact', prevContact: { ...contactToDelete }, accountId: acct.id }, 'contactDeleted');
      // Optimistic removal; restored by the save-failed echo if the DELETE fails.
      pendingContactOps.set(contactId, { accountId: acct.id, prev: { ...contactToDelete } });
      accounts = accounts.map((a) => (a.id === acct.id ? { ...a, contacts: a.contacts.filter((c) => c.id !== contactId) } : a));
    }

    {
      fireDeleteContactEntry(acct.id, contactId);
    }
  }

  // Contact lists are local-only — optimistic per the hybrid rule.
  function handleSaveContactList(list: ContactList) {
    const existing = contactLists.findIndex(l => l.id === list.id);
    if (existing >= 0) {
      contactLists = contactLists.map(l => l.id === list.id ? list : l);
    } else {
      contactLists = [...contactLists, list];
    }
    fireSaveContactList(list.accountId ?? activeAccountId, list.id, list.name, list.members);
  }

  function handleDeleteContactList(listId: string) {
    contactLists = contactLists.filter(l => l.id !== listId);
    fireDeleteContactList(listId);
  }

  // Trigger counters — bumped to signal child components to open modals
  let newEventTrigger = $state(0);
  let prefillMeeting = $state<{ title: string; attendees: import('$lib/types').EventAttendee[]; id?: string; start?: string; end?: string; allDay?: boolean; location?: string; calendarKey?: string } | null>(null);

  // ── AI calendar suggestion for the opened message (calendar_suggest.rs) ──
  let calendarSuggest = $state<{ emailId: string; accountId: string; s: CalendarSuggestion } | null>(null);
  /** New events opened from a suggestion, by the id the editor saves them under: the mail to link once saved. */
  const suggestedEvents = new Map<string, { emailId: string; accountId: string }[]>();
  /** The AI service is reading: for the opened message, or on the user's command. */
  let calendarReading = $state(false);
  let calendarError = $state<{ emailId: string; text: string } | null>(null);
  let suggestAsked = '';
  $effect(() => {
    const m = selectedEmail;
    const accountId = m ? ownerOf(m.id) || activeAccountId : activeAccountId;
    // Read once the body is there; the backend answers from its stored reading after the first time.
    const key = m && m.body && accountId ? m.id : '';
    if (key === suggestAsked) return;
    suggestAsked = key;
    calendarSuggest = null;
    calendarError = null;
    calendarReading = false;
    if (!m || !key || !accountId) return;
    // Answers from the store and messages that are not read come back at once; only a real read shows.
    const slow = setTimeout(() => { if (selectedEmailId === m.id) calendarReading = true; }, 400);
    calendarSuggestion(accountId, m.id)
      .then((s) => { if (s && selectedEmailId === m.id) calendarSuggest = { emailId: m.id, accountId, s }; })
      .catch((err) => { if (selectedEmailId === m.id) calendarError = { emailId: m.id, text: String(err) }; })
      .finally(() => { clearTimeout(slow); if (selectedEmailId === m.id) calendarReading = false; });
  });

  let calendarCommandBusy = $state(false);

  /** The row menu's command: one event from the selected messages, opened in the editor. */
  async function makeEventFromSelection() {
    const ids = checkedEmailIds.size > 0 ? [...checkedEmailIds] : selectedEmail ? [selectedEmail.id] : [];
    const messages = ids.map((id) => ({ emailId: id, accountId: ownerOf(id) || activeAccountId }));
    if (messages.length === 0 || calendarCommandBusy) return;
    calendarCommandBusy = true;
    try {
      const s = await calendarFromMessages(messages);
      if (s.more?.length) { reviewSuggestions(s, messages); return; }
      const target = suggestedTarget({ s });
      const id = crypto.randomUUID();
      suggestedEvents.set(id, messages);
      prefillMeeting = { id, title: s.title, attendees: [], start: s.start, end: s.end, allDay: s.allDay, location: s.place, calendarKey: s.calendarKey };
      activeNav = 'calendar';
      if (target) showToast(t('calendarSuggest.alreadyThere', { title: target.title }));
    } catch (err) {
      showToast(String(err));
    } finally {
      calendarCommandBusy = false;
    }
  }
  const suggestedTarget = (c: { s: CalendarSuggestion }) =>
    c.s.matchKind === 'none' ? undefined : accounts.flatMap((a) => a.calendarEvents).find((e) => e.id === c.s.eventId);

  /** Several events from one message, listed to be confirmed. Those already in the calendar are named and left out. */
  function reviewSuggestions(first: CalendarSuggestion, messages: { emailId: string; accountId: string }[]) {
    const all = [first, ...first.more];
    const fresh = all.filter((s) => !suggestedTarget({ s }));
    const known = all.map((s) => suggestedTarget({ s })?.title).filter(Boolean);
    if (known.length) showToast(t('calendarSuggest.alreadyThere', { title: known.join(', ') }));
    if (!fresh.length) return;
    // Local times; a day without one runs from midnight to the last day's end, a time without an end for an hour.
    const invites: Invite[] = fresh.map((s) => {
      const start = new Date(s.allDay ? `${s.start.slice(0, 10)}T00:00` : s.start);
      let end = new Date(s.allDay ? `${(s.end || s.start).slice(0, 10)}T23:59` : s.end);
      if (!(end > start)) end = new Date(start.getTime() + 3600000);
      const uid = crypto.randomUUID();
      suggestedEvents.set(uid, messages);
      return { uid, method: '', title: s.title, start: start.toISOString(), end: end.toISOString(), isAllDay: s.allDay, location: s.place || undefined, attendees: [], filename: '' };
    });
    calendarSuggest = null;
    activeNav = 'calendar';
    const key = first.calendarKey.slice(first.calendarKey.indexOf('|') + 1);
    icsImport = {
      fileName: mailPool.find((e) => e.id === messages[0].emailId)?.subject ?? '',
      invites,
      calendarId: key,
      onImport: (calendarId, selected) => {
        const accountId = calendarOwner(calendarId);
        const category = writableCategories.find((c) => c.id === calendarId);
        for (const i of selected) {
          void handleSaveEvent({ id: i.uid, title: i.title, start: new Date(i.start), end: new Date(i.end), isAllDay: i.isAllDay, location: i.location, color: category?.color ?? '#0078d4', calendarId, calendarName: category?.name ?? '' }, { notify: false, accountId });
        }
        icsImport = null;
        showToast(t('icsImport.done', { count: selected.length, calendar: category?.name ?? '' }));
      },
    };
  }

  function newEventFromSuggestion(c: { emailId: string; accountId: string; s: CalendarSuggestion }) {
    const id = crypto.randomUUID();
    suggestedEvents.set(id, [{ emailId: c.emailId, accountId: c.accountId }]);
    prefillMeeting = { id, title: c.s.title, attendees: [], start: c.s.start, end: c.s.end, allDay: c.s.allDay, location: c.s.place, calendarKey: c.s.calendarKey };
    calendarSuggest = null;
    activeNav = 'calendar';
  }

  /** The mail and its tickets join the event; a reference it labels is appended to the event's title. */
  async function addSuggestionToEvent(c: { emailId: string; accountId: string }, ev: CalendarEvent) {
    calendarSuggest = null;
    try {
      const title = await linkMailToEvent(ev.id, c.accountId, c.emailId, ev.title);
      // Someone else's meeting, a meeting with attendees or a series keeps its title.
      if (title !== ev.title && !ev.organizer && !ev.attendees?.length && !ev.recurrence) void handleSaveEvent({ ...ev, title }, { notify: false });
      showToast(t('calendarSuggest.added', { title }));
    } catch (err) {
      showToast(String(err));
    }
  }

  async function openLinkedAttachment(mail: LinkedMail, index: number) {
    try {
      await openAttachment(mail.accountId, mail.emailId, index);
    } catch (err) {
      showToast(String(err));
    }
  }
  let newContactTrigger = $state(0);
  let newContactListTrigger = $state(0);
  let editContactTrigger = $state(0);
  let deleteContactTrigger = $state(0);
  let selectedContactReadOnly = $state(false);
  let contactsInListMode = $state(false);
  let contactsFocusedPane = $state<'nav' | 'list' | 'detail' | null>('list');
  let contactsRequestFocusPane = $state<'nav' | 'list' | 'detail' | 'none' | null>(null);
  let contactsViewRef = $state<{ navigateArrow: (key: string) => void; emailSelected: () => void; meetSelected: () => void; callSelected: () => void; toggleSelectedFavorite: () => void; toggleShowMuted: () => void } | null>(null);
  let calendarViewRef = $state<{ navigateCalList: (key: string) => 'at-top' | 'at-bottom' | 'moved'; navigateMiniCal: (key: string) => void; navigateMainCal: (key: string, shift?: boolean) => void; clearSelection: () => boolean; goToToday: () => void; focusSearchResults: () => void; navigateSearchResults: (key: string) => boolean; toggleFocusedCalListItem: () => boolean; editSearchSelectedEvent: () => void; deleteSearchSelectedEvent: () => void; joinMeeting: () => boolean; hasDetailModal: () => boolean; showEvent: (event: CalendarEvent, on?: Date) => void } | null>(null);
  let messageListRef = $state<{ cycleInboxTab: () => boolean; neighbour: (down: boolean) => Email | null; extend: (down: boolean) => Email | null; selectAll: () => void } | null>(null);
  type FolderPaneApi = { neighbour: (down: boolean) => string | null; startCreate: (parent: string) => void; handleKey: (ev: KeyboardEvent, id: string) => boolean; folderRenamed: (oldId: string, newId: string) => void };
  let folderPanes = $state<Record<string, FolderPaneApi>>({});
  let folderPaneRef = $derived(folderPanes[activeAccountId] ?? null);

  /** A folder's name in the interface language, or its id when the account has no such folder. */
  function folderTitle(folders: Account['folders'] | undefined, id: string): string {
    if (id === 'starred') return t('folders.starred');
    const f = folders?.find((x) => x.id === id);
    return f ? folderDisplayName(f) : id;
  }
  let readingPaneRef = $state<{ focus: () => void; scroll: (delta: number) => void; opensAsChat: (m: Email, conv: Email[], key: string) => boolean; replyIsEmpty: () => boolean; insertAiDraft: (replyToId: string, html: string) => void } | null>(null);
  let composePaneRef = $state<{ focus: () => void; insertAiDraft: (html: string) => void; handleSend: () => void } | null>(null);
  let titleBarRef = $state<{ focusSearch: () => void } | null>(null);

  let prevSearchFocus = $state<{ focusedPane: typeof focusedPane; calInnerPane: typeof calInnerPane; selectedEmailId: string; selectedContactId: string; activeNav: typeof activeNav } | null>(null);

  function handleSearchEsc() {
    if (!prevSearchFocus || prevSearchFocus.activeNav !== activeNav) { prevSearchFocus = null; return; }
    const prev = prevSearchFocus;
    prevSearchFocus = null;
    focusedPane = prev.focusedPane;
    calInnerPane = prev.calInnerPane;
    selectedEmailId = prev.selectedEmailId;
    selectedContactId = prev.selectedContactId;
    if (prev.activeNav === 'contacts') contactsRequestFocusPane = 'list';
  }

  function handleSearchTab() {
    if (activeNav === 'mail') {
      focusedPane = 'messages';
      if (messageVisibleList.length > 0) {
        selectedEmailId = messageVisibleList[0].id;
      } else {
        selectedEmailId = '';
      }
    } else if (activeNav === 'calendar') {
      focusedPane = 'cal-main';
      calInnerPane = 'none';
      calendarViewRef?.focusSearchResults();
    } else if (activeNav === 'contacts') {
      focusedPane = 'folders';
      contactsRequestFocusPane = 'list';
      if (contactVisibleList.length > 0) {
        selectedContactId = contactVisibleList[0].id;
      } else {
        selectedContactId = '';
      }
    }
  }

  // Folder modal state
  type FolderModalState =
    | { kind: 'empty'; folderId: string; folderName: string }
    | { kind: 'moveFolder'; folderId: string; parent: string; folderName: string; target: string }
    | { kind: 'deleteFolder'; folderId: string; folderName: string; messages: number; subfolders: number }
    | { kind: 'deleteForever'; ids: string[] }
    | null;
  let folderModal = $state<FolderModalState>(null);
</script>

{#if startupStatus === 'loading'}
  <div class="startup-empty-state">
    <p>Loading Mail…</p>
  </div>
{:else}
{#if activeAccount}
<div class="app-layout">
  <TitleBar
    bind:this={titleBarRef}
    {activeNav}
    {folderPaneVisible}
    onToggleFolderPane={() => (folderPaneVisible = !folderPaneVisible)}
    {searchQuery}
    onSearch={(q) => (searchQuery = q)}
    {accounts}
    {activeAccountId}
    onSearchTab={handleSearchTab}
    onSearchEsc={handleSearchEsc}
    searchInfoText={searchInfoText}
  />

  <div class="app-body">
    <NavigationRail 
      selectedItem={activeNav} 
      active={focusedPane === 'rail'} 
      onSelectItem={(item) => { activeNav = item; newEventTrigger = 0; newContactTrigger = 0; newContactListTrigger = 0; editContactTrigger = 0; deleteContactTrigger = 0; contactsInListMode = false; focusedPane = 'rail'; contactsRequestFocusPane = 'none'; calInnerPane = 'none'; }}
      onOpenSettings={handleOpenSettings}
      />

    <div class="app-main">
      <CommandBar
        activeView={activeNav}
        email={selectedEmail}
        currentFolder={listedFolder}
        folders={activeFolders}
        onCompose={handleCompose}
        onMarkRead={handleMarkSelectedRead}
        onMarkUnread={handleMarkSelectedUnread}
        onDelete={() => handleDeleteSelectedEmail()}
        onArchive={handleArchiveSelectedEmail}
        onJunk={handleJunkSelectedEmail}
        onMove={handleMoveEmail}
        {moveAccounts}
        onPrint={handlePrint}
        {showAllHeaders}
        onToggleHeaders={() => (showAllHeaders = !showAllHeaders)}
        onUndo={performUndo}
        undoAction={undoLabel}
        onSync={activeNav === 'calendar' ? handleSyncCalendars : activeNav === 'contacts' ? handleSyncContacts : handleSyncCurrentAccount}
        {syncing}
        hasDav={activeNav === 'calendar' ? !!activeAccount?.calDavSettings?.url : !!activeAccount?.cardDavSettings?.url}
        {calendarViewMode}
        onChangeCalendarViewMode={(mode) => (calendarViewMode = mode)}
        onNewEvent={() => (newEventTrigger++)}
        onOpenCalendarFile={pickCalendarFile}
        onNewContact={() => { if (activeNav === 'contacts' && contactsInListMode) newContactListTrigger++; else newContactTrigger++; }}
        onNewTask={() => (newTaskTrigger++)}
        onEditContact={() => (editContactTrigger++)}
        onDeleteContact={() => (deleteContactTrigger++)}
        contactReadOnly={activeNav === 'contacts' && selectedContactReadOnly}
        contactListMode={activeNav === 'contacts' && contactsInListMode}
        bind:showMoveMenu
        recentFolders={recentMoveFolders}
        {multiSelectCount}
        {multiSelectHasUnread}
      />


      {#if rowMenu}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="row-menu-backdrop" onclick={() => (rowMenu = null)} oncontextmenu={(e) => { e.preventDefault(); rowMenu = null; }}></div>
        <div class="row-menu" role="menu" tabindex="-1" style="left: {rowMenu.x}px; top: {rowMenu.y}px;">
          {#if selectedEmail && selectedEmail.folder !== 'drafts'}
            {@const target = selectedEmail}
            <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; openMessageWindow(target); }}>
              <span>{t('readingPane.openInNewWindow')}</span>
            </button>
          {/if}
          {#if selectedEmail && selectedEmail.folder !== 'drafts' && selectedEmail.folder !== 'outbox'}
            {@const target = selectedEmail}
            <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; toggleStarSelection(); }}>
              <span>{t(flagActionKey(target))}</span><span class="row-menu-shortcut">Insert</span>
            </button>
            {#if target.isStarred}
              <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; flagTo(target, 'none'); }}>
                <span>{t('star.removeStar')}</span>
              </button>
            {/if}
            <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { if (rowMenu) starMenu = { emailId: target.id, x: rowMenu.x, y: rowMenu.y }; rowMenu = null; }}>
              <span>{t('star.remindMe')}…</span>
            </button>
          {/if}
          {#if selectedEmail && selectedEmail.folder === 'inbox'}
            <!-- Only the move that applies; a mixed selection offers both. -->
            {@const targets = expandThreads(getActionTargets())}
            {#if targets.some((e) => !(e.isFocused ?? true))}
              <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; setFocused(targets, true); }}>
                <span>{t('messageList.moveToPriority')}</span>
              </button>
            {/if}
            {#if targets.some((e) => e.isFocused ?? true)}
              <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; setFocused(targets, false); }}>
                <span>{t('messageList.moveToRegular')}</span>
              </button>
            {/if}
          {/if}
          {#if selectedEmail && !['drafts', 'outbox', 'sent'].includes(selectedEmail.folder)}
            <!-- The same toggle as the command bar: Not junk only when every target is in Junk. -->
            {@const allJunk = getActionTargets('single').every((e) => e.folder === 'junk')}
            <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; handleJunkSelectedEmail(); }}>
              <span>{allJunk ? t('commandBar.notJunk') : t('commandBar.junk')}</span><span class="row-menu-shortcut">Ctrl+J</span>
            </button>
          {/if}
          {#if selectedEmail && !['drafts', 'outbox', 'sent'].includes(selectedEmail.folder)}
            {@const target = selectedEmail}
            <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = false)}
              onclick={() => { rowMenu = null; openCreateRule({ accountId: ownerOf(target.id) || activeAccountId, fromContains: target.from.email, action: 'move' }); }}>
              <span>{t('rules.createRule')}…</span>
            </button>
          {/if}
          {#if selectedEmail?.folder !== 'drafts' && selectedEmail?.folder !== 'outbox'}
            <button class="row-menu-item" tabindex="-1" title={t('calendarSuggest.commandStatement')} onmouseenter={() => rowMenu && (rowMenu.open = false)} onclick={() => { rowMenu = null; void makeEventFromSelection(); }}>
              <span><span class="ai-mark">AI</span> {t('calendarSuggest.command')}</span>
            </button>
          {/if}
          <button class="row-menu-item" tabindex="-1" onmouseenter={() => rowMenu && (rowMenu.open = true)} onclick={() => rowMenu && (rowMenu.open = true)}>
            <span>{t('folders.moveTo')}</span><span class="row-menu-shortcut">Ctrl+Shift+M ›</span>
          </button>
          {#if rowMenu.open}
            {@const top = Math.max(8, Math.min(rowMenu.y, window.innerHeight - 420))}
            <div class="row-submenu" style="top: {top}px; max-height: calc(100vh - {top + 8}px); {rowMenu.x + 448 > window.innerWidth ? `right: ${window.innerWidth - rowMenu.x}px` : `left: ${rowMenu.x + 244}px`};">
              <MoveMenu folders={activeFolders} currentFolder={listedFolder} recent={recentMoveFolders} others={moveAccounts} onMove={handleMoveEmail} />
            </div>
          {/if}
        </div>
      {/if}

      {#if starMenu && starMenuEmail}
        {@const target = starMenuEmail}
        <StarMenu x={starMenu.x} y={starMenu.y} starred={flagOf(target) !== 'none'} hasReminder={!!dueOf(target)}
          onPick={(at) => remindAt(target, at)} onRemoveReminder={() => removeReminder(target)} onRemoveStar={() => removeStar(target)} onClose={() => (starMenu = null)} />
      {/if}

      {#if movePicker}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="row-menu-backdrop" onclick={closeMovePicker} oncontextmenu={(e) => { e.preventDefault(); closeMovePicker(); }}></div>
        <div class="row-submenu" role="menu" tabindex="-1" style="left: {movePicker.x}px; top: {movePicker.y}px; max-height: calc(100vh - {movePicker.y + 8}px);">
          <MoveMenu folders={activeFolders} currentFolder={listedFolder} recent={recentMoveFolders} others={moveAccounts} filterable onMove={(id, acct) => { closeMovePicker(); handleMoveEmail(id, acct); }} onCancel={closeMovePicker} />
        </div>
      {/if}

      <!-- In the mail view the error shows under the message list instead. -->
      {#if shownError && activeNav !== 'mail'}
        {@render errorBanner()}
      {/if}

      <div class="app-content">
        <!-- An error in one view stops that view, not the whole window. -->
        <svelte:boundary onerror={(e) => console.error(e)}>
        {#snippet failed(_error, reset)}
          <div class="view-failed">{t('common.viewFailed')} <button type="button" onclick={reset}>{t('common.reloadView')}</button></div>
        {/snippet}
        {#if activeNav === 'mail'}
          <div style="display:contents">
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div style="display:contents" onmousedown={() => (focusedPane = 'folders')}>
            {#if folderPaneVisible}
              <aside class="sidebar">
                {#if accounts.length > 1}
                  <div class="account-view">
                    <Select value={accountView} ariaLabel={t('folders.account')} onchange={(v) => chooseAccountView(v as string)}
                      options={[{ value: 'all', label: t('folders.allAccounts') }, ...accounts.map((a) => ({ value: a.id, label: accountLabel(a) }))]} />
                  </div>
                {/if}
                {#if accountView === 'all' && accounts.length > 1}
                  <button class="unified-row" class:selected={unified} onclick={() => handleSelectFolder(UNIFIED)}>
                    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M22 12h-6l-2 3h-4l-2-3H2" /><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" />
                    </svg>
                    <span class="unified-name">{t('folders.allInboxes')}</span>
                    {#if unifiedUnread > 0}<span class="unified-count">{unifiedUnread}</span>{/if}
                  </button>
                {/if}
                {#each sidebarAccounts as acct (acct.id)}
                  {@const current = acct.id === activeAccountId}
                  {@const headed = accountView === 'all' && accounts.length > 1}
                  {@const collapsed = headed && !!collapsedAccounts[acct.id]}
                  {#if headed}
                    <AccountHead group={accountGroups.find((g) => g.id === acct.id)!} {collapsed}
                      unread={(current ? unreadCounts : unreadCountsOf(acct.emails)).inbox ?? 0}
                      onToggle={() => toggleAccountCollapsed(acct.id)}
                      onManage={() => manageAccount(acct.id)} />
                  {/if}
                  {#if !collapsed}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <FolderPane bind:this={folderPanes[acct.id]}
                  folders={current ? activeFolders : foldersOf(acct)}
                  accountKey={acct.id}
                  {current}
                  activeFolder={current ? activeFolder : ''}
                  onSelectFolder={inAccount(acct.id, handleSelectFolder)}
                  unreadCounts={current ? unreadCounts : unreadCountsOf(acct.emails)}
                  onCreateFolder={inAccount(acct.id, commitCreateFolder)}
                  onRenameFolder={inAccount(acct.id, handleRenameFolder)}
                  onMoveFolder={inAccount(acct.id, handleMoveFolder)}
                  onDeleteFolder={inAccount(acct.id, handleDeleteFolder)}
                  onDropMessages={(folder: string) => handleDropMessages(folder, acct.id)}
                  dueCount={current ? dueCount : dueCountOf(acct.emails)}
                  onToggleFolderFavorite={inAccount(acct.id, handleToggleFolderFavorite)}
                  onEmptyFolder={inAccount(acct.id, handleEmptyFolder)}
                  onMarkFolderRead={inAccount(acct.id, handleMarkFolderRead)}
                  onSetFolderColour={(id: string, colour: FolderColour | null) => setFolderColour(acct.id, id, colour)}
                  folderEmailCounts={current ? folderEmailCounts : folderCountsOf(acct.emails)}
                  active={current && focusedPane === 'folders'}
                  />
                  {/if}
                {/each}
              </aside>
            {/if}
            </div>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div style="display:contents" onmousedown={() => (focusedPane = 'messages')}>
                <MessageList
                bind:this={messageListRef}
                emails={filteredEmails}
                {selectedEmail}
                currentFolder={listedFolder}
                folderName={unified ? t('folders.allInboxes') : folderTitle(activeFolders, activeFolder)}
                accountsOf={unified ? accountMarks : undefined}
                onSelectEmail={handleSelectEmail}
                onOpenWindow={openMessageWindow}
                onOpenDraft={(email) => {
                  // The auto-open effect already opened it — double-click just focuses
                  if (activeDraftId === email.id) {
                    focusedPane = 'compose';
                    composePaneRef?.focus();
                  }
                }}
                onToggleStar={handleToggleStar}
                onTogglePin={handleTogglePin}
                onToggleFocused={handleToggleFocused}
                onDeleteEmail={(email) => handleDeleteEmail(email)}
                threaded={threadedList}
                {conversationOf}
                ownAddresses={unified ? allOwnAddresses : ownAddresses}
                folderLabel={(id) => folderTitle(activeAccount?.folders, id)}
                bind:threadRowIds
                onClearSelection={() => { checkedEmailIds = new Set(); selectedEmailId = ''; }}
                onContextMenu={handleRowContextMenu}
                onPreviewMissing={handlePreviewMissing}
                bind:visibleList={messageVisibleList}
                active={focusedPane === 'messages'}
                onFocusList={() => (focusedPane = 'messages')}
                bind:checkedIds={checkedEmailIds}
                onDragMessages={handleDragMessages}
                order={activeFolder === 'starred' ? starredOrder : undefined}
                onStarMenu={openStarMenu}
                footer={listFooter}
            />
            </div>
          </div>
          {#if composeMode}
            {#key activeDraftId}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div style="display:contents" onmousedown={() => (focusedPane = 'compose')}><ComposePane
              bind:this={composePaneRef}
              mode={composeMode}
              replyTo={composeReplyTo}
              draft={composeDraft}
              accountId={activeAccountId}
              signature={activeAccount?.signature ?? ''}
              onDraftChange={handleDraftChange}
              onSend={handleComposeSend}
              onDiscard={handleComposeDiscard}
              onDelete={handleComposeDelete}
              onSaveDraft={handleComposeSaveDraft}
              isSavedDraft={openedDraftSnapshot?.id === activeDraftId}
              autoFocus={composeAutoFocus}
              aiDraftEnabled={aiDraftAvailable && !!composeReplyTo && (composeMode === 'reply' || composeMode === 'replyAll')}
              {aiDraftLoading}
              onAiDraft={handleAiDraft}
              ownAddresses={loginAddresses}
              fromAccounts={accounts.map((a) => ({ id: a.id, email: a.email }))}
              fromAccountId={composeFrom}
              onChangeFrom={(id) => (composeFrom = id)}
            /></div>
            {/key}
          {:else}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="outbox-reading" class:active={!!selectedOutbox}>
              {#if selectedOutbox}
                {@const o = selectedOutbox}
                <div class="outbox-bar" class:failed={o.status === 'failed'}>
                  <span class="outbox-state">{outboxState(o)}</span>
                  {#if o.status !== 'sending'}
                    {#if o.status === 'failed'}<button class="outbox-action" onclick={() => handleOutboxRetry(o)}>{t('outbox.retry')}</button>{/if}
                    <button class="outbox-action" onclick={() => handleOutboxEdit(o)}>{t('common.edit')}</button>
                    <button class="outbox-action" onclick={() => handleOutboxDelete(o)}>{t('common.delete')}</button>
                  {/if}
                </div>
              {/if}
              <div style="display:contents" onmousedown={() => (focusedPane = 'reading')}><ReadingPane bind:this={readingPaneRef} email={selectedEmail} onMailto={(href) => openMailWindow({ kind: 'compose', accountId: activeAccountId, mode: 'new', mailto: href, signature: activeAccount?.signature ?? '' })} loadingBody={fetchingBodyId === selectedEmailId} bodyFailed={bodyFetchFailedId === selectedEmailId} darkMode={resolvedTheme === 'dark'} isJunk={activeFolder === 'junk' || selectedEmail?.folder === 'junk'} focused={focusedPane === 'reading'} onFocus={() => (focusedPane = 'reading')} onOpenAttachment={handleOpenAttachment} onCopyAttachment={handleCopyAttachment} onSaveAttachment={handleSaveAttachment} onLoadAttachment={handleLoadAttachment} onSaveAllAttachments={handleSaveAllAttachments} onPreviewCalendar={handlePreviewCalendar} onOpenDraftAttachment={handleOpenDraftAttachment} bind:showAllHeaders {multiSelectCount} onLabelClick={handleLabelClick} invitationCard={inlineInvite ? invitationCard : undefined} invitationFor={inlineInvite?.emailId} calendarLine={calendarReading || calendarError || (calendarSuggest && calendarSuggest.emailId === selectedEmailId) ? calendarLine : undefined} conversation={selectedConversation} threadKey={selectedEmail ? threadKeys.get(selectedEmail.id) ?? '' : ''} newestFirst={mailView.order === 'newestFirst'} onSelectMessage={handleSelectEmail} onMarkRead={handleMarkThreadRead} {ownAddresses} onNeedBodies={handleConversationBodies} onQuickReply={handleQuickReply} onFullReply={handleFullReply} onUnsubscribe={handleUnsubscribe} onToggleOrder={() => setConversationOrder(mailView.order === 'newestFirst' ? 'newestLast' : 'newestFirst')} chatView={mailView.view === 'chat'} onToggleView={(chat) => setConversationView(chat ? 'chat' : 'classic')} {sendAccounts} pendingReplies={pendingReplyViews} onUndoPending={cancelDelayedSend} onSendPendingNow={sendDelayedNow} onSetSenderPicture={setSenderPicture} onReact={sendReaction} onToggleStar={handleToggleStar} onStarMenu={openStarMenu} onReminderDone={(m) => flagTo(m, 'completed')} restoreReply={restoreQuickReply} onReplyRestored={() => (restoreQuickReply = null)} aiDraftEnabled={aiDraftAvailable} aiDraftBusy={aiDraftLoading} onAiDraft={handleReplyBoxAiDraft} /></div>
            </div>
          {/if}
        {:else if activeNav === 'calendar'}
          <CalendarView
            bind:this={calendarViewRef}
            events={[...accounts.flatMap((a) => a.calendarEvents), ...taskEvents]}
            {accountGroups}
            accountHead={accountHeadFor('calendar')}
            categories={calendarCategories}
            viewMode={calendarViewMode}
            contacts={allContacts}
            onSaveEvent={saveOrMoveEvent}
            onDuplicateEvent={duplicateEvent}
            onDeleteEvent={handleDeleteEvent}
            onRespondEvent={handleRespondEvent}
            isFollowed={(e) => answerTo(eventOwner(e.id) ?? '', e.uid ?? e.id)?.status === 'FOLLOWED'}
            onVisibilityChange={saveCalendarVisibility}
            ownAddresses={allOwnAddresses}
            requestNewEvent={newEventTrigger}
            onResetNewEvent={() => (newEventTrigger = 0)}
            {prefillMeeting}
            onResetPrefillMeeting={() => (prefillMeeting = null)}
            loadLinkedMail={eventLinkedMail}
            onOpenLinkedAttachment={openLinkedAttachment}
            {searchQuery}
            calFocusedPane={focusedPane === 'cal-sidebar' || focusedPane === 'cal-main' ? focusedPane : 'none'}
            {calInnerPane}
            onFocusPaneRequest={(pane) => {
              if (pane === 'cal-mini-inner') {
                focusedPane = 'cal-sidebar';
                calInnerPane = 'cal-mini-inner';
              }
              else if (pane === 'cal-list-inner') {
                focusedPane = 'cal-sidebar';
                calInnerPane = 'cal-list-inner';
              }
              else if (pane === 'cal-main') {
                focusedPane = 'cal-main';
                calInnerPane = 'cal-main-inner';
              }
              else calInnerPane = 'none';
            }}
          />
        {:else if activeNav === 'contacts'}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div style="display:contents" role="region" onmousedown={() => { if (focusedPane === 'rail') focusedPane = 'folders'; }}>
            <ContactsView
            bind:this={contactsViewRef}
            contacts={visibleContacts}
            {bookGroups}
            accountHead={accountHeadFor('contacts')}
            onToggleBook={toggleBook}
            {mutedAddresses}
            onToggleMute={toggleMuteAddress}
            onSaveContact={handleSaveContact}
            contactAccount={contactOwner}
            onSaveContactTo={saveContactTo}
            onCopyContact={(contact, accountId, book) => void copyContact(contact, accountId, book, false)}
            onDeleteContact={handleDeleteContact}
            onEmailContact={handleEmailContact}
            requestNewContact={newContactTrigger}
            requestNewContactList={newContactListTrigger}
            requestEditContact={editContactTrigger}
            requestDeleteContact={deleteContactTrigger}
            onResetContactTriggers={() => { newContactTrigger = 0; newContactListTrigger = 0; editContactTrigger = 0; deleteContactTrigger = 0; }}
            onSelectedContactChange={(c) => { selectedContactReadOnly = c?.isReadOnly ?? false; }}
            {contactLists}
            onSaveContactList={handleSaveContactList}
            onDeleteContactList={handleDeleteContactList}
            onListModeChange={(v) => (contactsInListMode = v)}
            onMeetContact={(contact) => {
              prefillMeeting = {
                title: 'Meeting',
                attendees: [{ name: contact.name, email: contact.email, initials: contact.initials, color: contact.color, role: 'required' }],
              };
              activeNav = 'calendar';
            }}
            onCallContact={(phone) => { shellOpen(`tel:${phone}`).catch(() => {}); }}
            onToggleFavorite={(contactId, isFavorite) => {
              const owner = contactOwner(contactId);
              accounts = accounts.map((a) => a.id === owner ? { ...a, contacts: a.contacts.map((c) => c.id === contactId ? { ...c, isFavorite } : c) } : a);
            }}
            onFocusPaneChange={(p) => { contactsFocusedPane = p; contactsRequestFocusPane = null; }}
            requestFocusPane={contactsRequestFocusPane}
            {searchQuery}
            selectedContactId={selectedContactId}
            onSelectedContactIdChange={(id) => (selectedContactId = id)}
            bind:filteredContactsList={contactVisibleList}
            selectedListId={selectedListId}
            onSelectedListIdChange={(id) => (selectedListId = id)}
          /></div>
        {:else if activeNav === 'tasks'}
          <TasksView
            lists={taskData.lists}
            tasks={taskData.tasks}
            error={tasksError}
            requestNewTask={newTaskTrigger}
            onSave={handleSaveTask}
            onDelete={handleDeleteTask}
            onToggleList={handleToggleTaskList}
            {accountGroups}
            accountHead={accountHeadFor('tasks')}
          />
        {/if}
        </svelte:boundary>
      </div>
    </div>
  </div>
</div>
{/if}

{#if showSettings || requireAccountSetup || accounts.length === 0}
  <SettingsView
    {theme}
    {accentColor}
    {accounts}
    locale={locale()}
    languageNames={LANGUAGE_NAMES}
    initialTab={requireAccountSetup ? 'accounts' : settingsTab}
    ruleDraft={settingsRuleDraft}
    requireAccount={requireAccountSetup}
    initialAccountId={settingsAccountId}
    {storageInfo}
    {davServerAddr}
    {davUsers}
    {offlineDownloadByAccount}
    {tasksInCalendar}
    onTasksInCalendarChange={(on) => { tasksInCalendar = on; void saveShowInCalendar(on); }}
    onChangeTheme={handleChangeTheme}
    onChangeAccentColor={handleChangeAccentColor}
    onChangeLocale={handleChangeLocale}
    onUpdateAccount={handleUpdateAccount}
    onDeleteAccount={handleDeleteAccount}
    onAddAccount={handleAddAccount}
    onReorderAccounts={handleReorderAccounts}
    onFoldersChanged={(id) => void handleSyncAccount(id)}
    onCompleteRequiredSetup={handleCompleteRequiredSetup}
    onClose={handleCloseSettings}
  />
{/if}

{#if !activeAccount && !showSettings && !requireAccountSetup}
  <div class="startup-empty-state">
    <p>{startupError ?? 'No account is available.'}</p>
    <button class="startup-action" onclick={() => { requireAccountSetup = true; showSettings = true; }}>Open account setup</button>
  </div>
{/if}
{/if}

{#if folderModal?.kind === 'moveFolder'}
  {@const m = folderModal}
  <FolderModal
    kind="confirm"
    title={t('folders.moveTo')}
    message={t('folders.moveConfirm', { name: m.folderName, target: m.target })}
    confirmLabel={t('commandBar.move')}
    onSubmit={() => { folderModal = null; void commitRelocateFolder(m.folderId, m.parent, m.folderName); }}
    onCancel={() => (folderModal = null)}
  />
{:else if folderModal?.kind === 'deleteFolder'}
  {@const m = folderModal}
  <FolderModal
    kind="confirm"
    title={t('common.delete')}
    message={t('folders.deleteConfirm', { name: m.folderName, messages: m.messages, folders: m.subfolders })}
    confirmLabel={t('common.delete')}
    dangerConfirm={true}
    onSubmit={() => commitDeleteFolder(m.folderId)}
    onCancel={() => (folderModal = null)}
  />
{:else if folderModal?.kind === 'deleteForever'}
  {@const ids = folderModal.ids}
  <FolderModal
    kind="confirm"
    title={t('common.delete')}
    message={t('messageList.deleteForeverConfirm', { count: ids.length })}
    confirmLabel={t('common.delete')}
    dangerConfirm={true}
    onSubmit={() => { folderModal = null; void commitDeleteForever(ids); }}
    onCancel={() => (folderModal = null)}
  />
{:else if folderModal?.kind === 'empty'}
  {@const emptyId = folderModal.folderId}
  {@const emptyName = folderModal.folderName}
  <FolderModal
    kind="confirm"
    title="Empty folder"
    message={`Are you sure you want to permanently delete all emails in "${emptyName}"? This cannot be undone.`}
    confirmLabel="Empty"
    dangerConfirm={true}
    onSubmit={() => commitEmptyFolder(emptyId)}
    onCancel={() => (folderModal = null)}
  />
{/if}

{#snippet errorBanner()}
  <div class="sync-error-banner">
    <p>{shownError}</p>
    {#if shownError.includes(GOOGLE_EXPIRED_MARKER)}
      <button class="sync-error-dismiss" onclick={signInToGoogleAgain}>{t('settings.googleSignInAgain')}</button>
    {/if}
    <button class="sync-error-dismiss" aria-label={t('common.close')} title={t('common.close')} onclick={() => (syncErrors = [])}>✕</button>
  </div>
{/snippet}

<!-- Under the message list: what is being fetched or sent, quietly, and an error that needs action. -->
{#snippet listFooter()}
  {#if ruleSuggestion && ruleSuggestion.accountId === activeAccountId}
    {@const s = ruleSuggestion}
    <div class="rule-suggestion" role="status">
      <span><span class="ai-mark">AI</span> {t('rules.suggestion', { sender: s.sender, folder: folderTitle(activeFolders, s.folder) })}</span>
      <button class="sync-error-dismiss" onclick={() => acceptRuleSuggestion(s)}>{t('rules.createRule')}</button>
      <button class="sync-error-dismiss" onclick={() => dismissRuleSuggestion(s)}>{t('rules.suggestionDismiss')}</button>
    </div>
  {/if}
  {#if listActivity.length > 0}
    <div class="list-activity" role="status" aria-live="polite">
      {#each listActivity as line (line)}<div class="list-activity-line">{line}</div>{/each}
    </div>
  {/if}
  {#if shownError}
    {@render errorBanner()}
  {/if}
{/snippet}

{#snippet calendarLine()}
  {#if calendarReading}
    <div class="calendar-suggestion" role="status"><span class="ai-mark">AI</span><span>{t('calendarSuggest.reading')}</span></div>
  {:else if calendarError && calendarError.emailId === selectedEmailId}
    <div class="calendar-suggestion" role="alert"><span class="ai-mark">AI</span><span>{calendarError.text}</span></div>
  {/if}
  {#if calendarSuggest}
    {@const c = calendarSuggest}
    {@const target = suggestedTarget(c)}
    {@const when = c.s.start ? formatRegional(new Date(c.s.allDay ? c.s.start.slice(0, 10) + 'T00:00:00' : c.s.start), c.s.allDay ? { weekday: 'short', day: 'numeric', month: 'short' } : { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : ''}
    {#if target || c.s.start}
      <div class="calendar-suggestion" role="status">
        <span class="ai-mark">AI</span>
        {#if c.s.more?.length}
          <span>{[c.s, ...c.s.more].map((s) => s.title).join(' · ')}</span>
          <button class="sync-error-dismiss" onclick={() => reviewSuggestions(c.s, [{ emailId: c.emailId, accountId: c.accountId }])}>{t('calendarSuggest.addToCalendar')}</button>
        {:else if target && c.s.matchKind === 'sure'}
          <span>{t('calendarSuggest.belongs', { event: target.title })}</span>
          <button class="sync-error-dismiss" onclick={() => addSuggestionToEvent(c, target)}>{t('calendarSuggest.addToEvent')}</button>
        {:else if target}
          <span>{t('calendarSuggest.askAdd', { event: target.title })}</span>
          <button class="sync-error-dismiss" onclick={() => addSuggestionToEvent(c, target)}>{t('calendarSuggest.addToEvent')}</button>
          <button class="sync-error-dismiss" onclick={() => newEventFromSuggestion(c)}>{t('calendarSuggest.newEvent')}</button>
        {:else}
          <span>{t('calendarSuggest.found', { title: c.s.title, when })}</span>
          <button class="sync-error-dismiss" onclick={() => newEventFromSuggestion(c)}>{t('calendarSuggest.addToCalendar')}</button>
        {/if}
      </div>
    {/if}
  {/if}
{/snippet}

{#snippet invitationCard()}
  {#if inlineInvite}
    {@const card = inlineInvite}
    {@const existing = eventWithUid(card.invite.uid, undefined, card.accountId) ?? accounts.flatMap((a) => a.calendarEvents).find((e) => (e.uid ?? e.id) === card.invite.uid)}
    {@const given = answerTo(card.accountId, card.invite.uid)}
    {@const stored = myStatus(existing?.attendees, addressesOf(card.accountId))}
    <!-- A later version of the meeting asks again: a higher SEQUENCE, or another time than the one answered. -->
    {@const renewed = given ? (card.invite.sequence ?? 0) > given.sequence : !!existing && !existing.recurrence && +new Date(card.invite.start) !== +existing.start}
    {@const status = renewed ? undefined : given?.status === 'FOLLOWED' ? 'FOLLOWED' : stored && stored !== 'NEEDS-ACTION' ? stored : given?.status}
    <InvitePreview
      answeredAt={given && given.status === status ? new Date(given.at) : undefined}
      invite={card.invite}
      bodyHtml={mailPool.find((e) => e.id === card.emailId)?.body}
      categories={writableCategories}
      {accountGroups}
      currentCalendarId={existing?.calendarId}
      inCalendar={!!existing}
      canRemove={!!existing && cancellationApplies(card.invite, existing, card.from, ownAddresses)}
      savedStatus={status}
      onRespond={handleRespondInvite}
      onRemove={handleRemoveCancelled}
      onShow={existing ? () => showInCalendar(existing, new Date(card.invite.recurrenceId ?? card.invite.start)) : undefined}
      onSaveAs={() => handleSaveAttachment(card.attachmentIndex, card.invite.filename)}
      sending={sendingRsvp}
    />
  {/if}
{/snippet}

{#if icsImport}
  <IcsImportDialog
    fileName={icsImport.fileName}
    invites={icsImport.invites}
    categories={writableCategories}
    events={activeAccount?.calendarEvents ?? []}
    initialCalendarId={icsImport.calendarId ?? lastImportCalendarId}
    onImport={icsImport.onImport ?? handleImportEvents}
    onClose={() => (icsImport = null)}
  />
{/if}

{#if syncing}
  <div
    class="sync-progress"
    role="progressbar"
    aria-label={t('activity.syncProgress')}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={syncFraction === null ? undefined : Math.round(syncFraction * 100)}
  >
    <div class="sync-progress-fill" class:indeterminate={syncFraction === null} style:width={syncFraction === null ? null : `${syncFraction * 100}%`}></div>
  </div>
{/if}
{#if invitationNotice}
  {#key invitationNotice}
  <InvitationNotice
    text={invitationNotice.text}
    failed={invitationNotice.failed}
    stacked={toastMessage !== null}
    onDismiss={() => (invitationNotice = null)}
  />
  {/key}
{/if}
{#if calendarCommandBusy}
  <div class="undo-toast" role="status"><span class="ai-mark">AI</span><span>{t('calendarSuggest.reading')}</span></div>
{/if}
{#if delayedSend}
  <div class="undo-toast send-toast" class:stacked={toastMessage !== null} role="status">
    <span>{t('sendDelay.sending', { seconds: delayedSend.remaining })}</span>
    <button class="undo-toast-btn" onclick={cancelDelayedSend}>{t('sendDelay.cancel')}</button>
    <button class="undo-toast-btn" title={t('sendDelay.sendNowShortcut')} onclick={sendDelayedNow}>{t('sendDelay.sendNow')}</button>
    <select class="send-toast-delay" aria-label={t('sendDelay.delay')} value={sendDelay.seconds ?? 0} onchange={(e) => changeSendDelay(Number(e.currentTarget.value))}>
      {#each SEND_DELAY_CHOICES as s (s)}<option value={s}>{delayLabel(s)}</option>{/each}
    </select>
    {#key `${delayedSend.id}:${delayedSend.total}`}<SendCountdownLine total={delayedSend.total} remaining={delayedSend.remaining} />{/key}
  </div>
{/if}

{#if sendDelayAsk}
  <div class="send-delay-overlay" role="presentation"></div>
  <div class="send-delay-dialog" role="dialog" aria-modal="true" aria-labelledby="send-delay-title">
    <h3 id="send-delay-title">{t('sendDelay.askTitle')}</h3>
    <p>{t('sendDelay.askText')}</p>
    <div class="send-delay-choices">
      {#each SEND_DELAY_CHOICES as s (s)}
        <button class="send-delay-choice" onclick={() => sendDelayAsk?.(s)}>{delayLabel(s)}</button>
      {/each}
    </div>
  </div>
{/if}

{#if storedOffer}
  <div class="send-delay-overlay" role="presentation"></div>
  <div class="send-delay-dialog" role="dialog" aria-modal="true" aria-labelledby="stored-settings-title">
    <h3 id="stored-settings-title">{t('settingsSync.foundTitle')}</h3>
    <p>
      {t('settingsSync.foundFrom', { pc: storedOffer.pc || t('settingsSync.unknown') })}<br />
      {t('settingsSync.foundUpdated', { time: storedOffer.updated ? formatFullDate(new Date(storedOffer.updated)) : t('settingsSync.unknown') })}
    </p>
    <label class="stored-settings-label">
      {t('settingsSync.passphrase')}
      <input class="stored-settings-input" type="password" autocomplete="off" bind:value={storedOffer.passphrase} onkeydown={(e) => { if (e.key === 'Enter') void useStoredSettings(); }} />
    </label>
    {#if storedOffer.error}<p class="stored-settings-error" role="alert">{storedOffer.error}</p>{/if}
    <div class="send-delay-choices">
      <button class="send-delay-choice" disabled={storedOffer.busy || !storedOffer.passphrase} onclick={useStoredSettings}>{storedOffer.busy ? t('settingsSync.working') : t('settingsSync.useThese')}</button>
      <button class="send-delay-choice" disabled={storedOffer.busy} onclick={() => { storedOffer = null; }}>{t('settingsSync.notNow')}</button>
    </div>
  </div>
{/if}

{#if toastMessage}
  <div class="undo-toast" role="status">
    <span>{toastMessage}</span>
    <button class="undo-toast-btn" title={undoLabel ? t('commandBar.undoShortcut', { action: undoLabel }) : undefined} onclick={() => { performUndo(); }}>{t('common.undo')}</button>
    <button class="undo-toast-dismiss" onclick={dismissToast} aria-label={t('toast.dismiss')}>
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
      </svg>
    </button>
  </div>
{/if}

<style>
  .app-layout {
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: hidden;
    background: var(--bg-primary);
  }

  .app-body {
    display: flex;
    flex: 1;
    overflow: hidden;
  }

  .app-main {
    display: flex;
    flex-direction: column;
    flex: 1;
    gap: 0;
    min-width: 0;
    padding: 4px 0 5px 4px;
    background-color: var(--bg-primary);
  }

  .sync-progress {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    height: 1px;
    overflow: hidden;
    z-index: 2000;
    pointer-events: none;
  }

  .sync-progress-fill {
    height: 100%;
    background: var(--accent-active);
    transition: width 0.3s ease;
  }

  .sync-progress-fill.indeterminate {
    width: 30%;
    animation: sync-slide 1.4s linear infinite;
  }

  @keyframes sync-slide {
    from { transform: translateX(-100%); }
    to   { transform: translateX(340%); }
  }

  @media (prefers-reduced-motion: reduce) {
    .sync-progress-fill { transition: none; }
    .sync-progress-fill.indeterminate { animation: none; opacity: 0.6; }
  }

  .row-menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 999;
  }

  .row-menu,
  .row-submenu {
    position: fixed;
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
    z-index: 1000;
    padding: 4px;
  }

  .row-menu {
    width: 240px;
  }

  .row-submenu {
    min-width: 200px;
    overflow-y: auto;
  }

  .row-menu-item {
    display: flex;
    justify-content: space-between;
    width: 100%;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--text-primary);
    border-radius: 4px;
    text-align: left;
  }

  .row-menu-shortcut {
    color: var(--text-secondary);
  }

  .row-menu-item:hover {
    background: var(--bg-hover);
  }

  .sync-error-banner {
    background: #fde7e9;
    border-bottom: 1px solid #d13438;
    color: #a4262c;
    padding: 6px 12px;
    font-size: 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .sync-error-banner p {
    margin: 0;
  }

  .sync-error-dismiss {
    margin-left: auto;
    background: none;
    border: 1px solid #a4262c;
    color: #a4262c;
    border-radius: 4px;
    padding: 2px 8px;
    cursor: pointer;
    font-size: 11px;
  }

  :global([data-theme="dark"]) .sync-error-banner {
    background: #442726;
    border-color: #d13438;
    color: #f1bbbc;
  }

  :global([data-theme="dark"]) .sync-error-dismiss {
    border-color: #f1bbbc;
    color: #f1bbbc;
  }

  .sidebar {
    width: 15%;
    min-width: 180px;
    max-width: 270px;
    background: var(--bg-secondary);
    border-right: 1px solid var(--border-light);
    border-radius: 4px;
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    flex-shrink: 0;
  }

  .account-view {
    padding: 8px 12px;
  }

  .unified-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px 6px 16px;
    font-size: 13px;
    color: var(--text-primary);
    border-left: 4px solid transparent;
    text-align: left;
  }

  .unified-row:hover {
    background: var(--bg-hover);
  }

  .unified-row.selected {
    background: var(--bg-selected);
    border-left-color: var(--accent-text-active);
    font-weight: 600;
  }

  .unified-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unified-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text-active);
  }

  .app-content {
    display: flex;
    flex: 1;
    overflow: hidden;
    gap: 4px;
  }

  .startup-empty-state {
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    background: var(--bg-primary);
    color: var(--text-secondary);
  }

  .startup-action {
    border: 1px solid var(--border-light);
    background: var(--bg-secondary);
    color: var(--text-primary);
    padding: 10px 16px;
    border-radius: 8px;
    cursor: pointer;
    font: inherit;
  }

  .startup-action:hover {
    background: var(--bg-hover);
  }

  /* ── Undo Toast ── */
  .undo-toast {
    position: fixed;
    bottom: calc(24px + var(--toast-lift, 0px));
    left: 50%;
    transform: translateX(-50%);
    background: var(--bg-tertiary, #333);
    color: var(--text-primary);
    padding: 10px 16px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    gap: 12px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.2);
    z-index: 9999;
    font-size: 13px;
    animation: toast-slide-up 0.2s ease-out;
  }

  .undo-toast-btn {
    color: var(--accent-text);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    padding: 2px 8px;
    border-radius: 4px;
  }

  .undo-toast-btn:hover {
    background: var(--bg-hover);
  }

  .undo-toast-dismiss {
    color: var(--text-tertiary);
    cursor: pointer;
    display: flex;
    align-items: center;
    padding: 2px;
    border-radius: 4px;
  }

  .undo-toast-dismiss:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .rule-suggestion {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-top: 1px solid var(--border-light);
    font-size: 12px;
  }
  .calendar-suggestion {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 0 8px;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    font-size: 13px;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }
  .calendar-suggestion > span:not(.ai-mark) { flex: 1; min-width: 0; }
  .calendar-suggestion .sync-error-dismiss { margin-left: 0; border-color: var(--border); color: var(--text-primary); }
  .rule-suggestion .sync-error-dismiss { margin-left: 0; border-color: var(--border); color: var(--text-primary); }
  .ai-mark {
    display: inline-block;
    padding: 0 4px;
    border-radius: 3px;
    font-size: 10px;
    font-weight: 600;
    line-height: 14px;
    color: var(--accent-text);
    border: 1px solid currentColor;
  }
  .list-activity {
    flex: none;
    padding: 4px 12px;
    border-top: 1px solid var(--border-light);
    font-size: 11px;
    color: var(--text-tertiary, var(--text-secondary));
    font-variant-numeric: tabular-nums;
  }
  .list-activity-line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes toast-slide-up {
    from { opacity: 0; transform: translateX(-50%) translateY(10px); }
    to   { opacity: 1; transform: translateX(-50%) translateY(0); }
  }
  .outbox-reading { display: contents; }
  .outbox-reading.active { display: flex; flex-direction: column; flex: 1; min-width: 300px; overflow: hidden; }
  .outbox-bar { display: flex; align-items: center; gap: 8px; padding: 8px 16px; border-bottom: 1px solid var(--border-light); background: var(--bg-primary); }
  .outbox-bar.failed .outbox-state { color: var(--danger, #c4314b); }
  .outbox-state { flex: 1; min-width: 0; overflow-wrap: anywhere; color: var(--text-secondary); }
  .outbox-action { padding: 4px 12px; border: 1px solid var(--border-light); border-radius: 4px; background: transparent; color: inherit; cursor: pointer; }
  .outbox-action:hover { background: var(--bg-hover, rgba(127, 127, 127, 0.12)); }
  .send-toast.stacked { bottom: calc(76px + var(--toast-lift, 0px)); }
  .send-toast-delay { background: transparent; color: inherit; border: 1px solid var(--border-light); border-radius: 4px; padding: 2px 4px; font-size: 13px; }
  .send-toast-delay option { background: var(--bg-tertiary, #333); }
  .send-delay-overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.4); z-index: 10000; }
  .send-delay-dialog { position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%); z-index: 10001; width: min(420px, calc(100vw - 32px)); background: var(--bg-primary); color: var(--text-primary); border-radius: 8px; padding: 20px; box-shadow: 0 8px 32px rgba(0, 0, 0, 0.3); }
  .send-delay-dialog h3 { margin: 0 0 8px; font-size: 16px; }
  .send-delay-dialog p { margin: 0 0 16px; color: var(--text-secondary); font-size: 13px; }
  .send-delay-choices { display: flex; flex-wrap: wrap; gap: 8px; }
  .send-delay-choice { padding: 6px 12px; border: 1px solid var(--border-light); border-radius: 4px; background: transparent; color: inherit; cursor: pointer; }
  .send-delay-choice:hover { background: var(--bg-hover, rgba(127, 127, 127, 0.12)); }
  .stored-settings-label { display: flex; flex-direction: column; gap: 4px; margin: 0 0 12px; font-size: 13px; }
  .stored-settings-input { padding: 6px 8px; border: 1px solid var(--border-light); border-radius: 4px; background: transparent; color: inherit; font-size: 13px; }
  .send-delay-dialog .stored-settings-error { color: var(--danger, #d13438); margin: 0 0 12px; }
</style>
