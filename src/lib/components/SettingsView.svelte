<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount, untrack } from 'svelte';
  import { initialsOf } from '$lib/initials';

  // ── Blocked file types ──
  let newBlockedType = $state('');
  async function removeBlockedType(ext: string) {
    if (!(await ask(t('settings.blockedTypesRemoveConfirm', { ext })))) return;
    setBlockedTypes(blockedTypes.list.filter((e) => e !== ext));
  }
  function addBlockedType() {
    const ext = newBlockedType.trim().replace(/^\.+/, '').toLowerCase();
    if (ext) setBlockedTypes([...blockedTypes.list, ext]);
    newBlockedType = '';
  }
  import { getVersion } from '@tauri-apps/api/app';
  import appLogo from '../../../src-tauri/icons/128x128.png';
  import type { Account, MailServerSettings, CalDavSettings, CardDavSettings, Theme, AiConfigInput, AccountAiFeatures } from '$lib/types';
  import { standardFolderChoices, setStandardFolder, type StandardFolderChoices } from '$lib/data/dataService';
  import { getAiOverview, listSenderRules, removeSenderRule, type AiOverview, type SenderRule } from '$lib/data/dataService';
  import { listMailRules, saveMailRule, removeMailRule, reorderMailRules, setMailRuleEnabled, previewMailRule, runMailRule, type MailRule } from '$lib/data/dataService';
  import { folderDisplayName } from '$lib/folderName';
  import { discoverMailSettings, testImapConnection, testSmtpConnection, listCalDavCalendars, discoverDavServices, setCalDavCalendarChoice, type ServerCalendar, googleSignInAvailable, googleSignIn, GOOGLE_TOKEN_PREFIX, userDisplayName } from '$lib/data/dataService';
  import { open as shellOpen } from '@tauri-apps/plugin-shell';
  import { mailView, setThreaded, setConversationOrder, type ConversationOrder } from '$lib/mailView.svelte';
  import { sendDelay, setSendDelay, SEND_DELAY_CHOICES } from '$lib/sendDelay.svelte';
  import { shownSince, setShownSince, parseSince, SINCE_UNITS } from '$lib/shownSince.svelte';
  import { loadSetting } from '$lib/data/dataService';
  import { fireSetSetting } from '$lib/stores/settingsStore.svelte';
  import { updates, setCheckForUpdates, setInstallAutomatically, checkForUpdateNow } from '$lib/updates.svelte';
  import { remoteImages, forgetSender, forgetDomain } from '$lib/remoteImages.svelte';
  import { blockedTypes, setBlockedTypes, restoreBlockedTypes } from '$lib/blockedTypes.svelte';
  import { calendarPickerOptions } from '$lib/calendarPicker.svelte';
  import CollapsibleSection from './CollapsibleSection.svelte';
  import { ask } from '@tauri-apps/plugin-dialog';
  import type { StorageInfo } from '$lib/data/dataService';
  import { PALETTE, ACCOUNT_COLOURS, DEFAULT_ACCOUNT_COLOUR, accentColour } from '$lib/theme';
  import {
    fireStartDavServer,
    fireStopDavServer,
    fireAddDavUser,
    fireRemoveDavUser,
    fireSetStorageQuota,
    fireSetAccountOfflineDownload,
    fireSetAccountIsMailbox,
    getLoginSiblings,
    getAccountCollections,
    fireSetAccountCollection,
    type AssignableCollection,
    getAiConfig,
    fireSetAiConfig,
    fireTestAiConfig,
    fireTestDecisionConfig,
    getAccountAiFeatures,
    fireSetAccountAiFeatures,
    getAgentServerStatus,
    fireStartAgentServer,
    fireStopAgentServer,
    generateAgentKey,
    listAgentKeys,
    revokeAgentKey,
    type AgentKeyInfo,
  } from '$lib/stores/settingsStore.svelte';
  import { t } from '$lib/i18n/index.svelte';
  import { isLikelyEmail, formatShortDate, formatTime, weekdayNames } from '$lib/utils';
  import { computerRegional, regionalOverrides, setRegionalOverride, formatLocale, type RegionalOverrides } from '$lib/regional.svelte';
  import type { DiscoveredConfig, ServerConfig } from '$lib/data/dataService';
  import Select from './Select.svelte';
  import { fonts, setFont, type FontChoice } from '$lib/fonts.svelte';
  import { pictureFromBlob, pictureFile, PICTURE_ACCEPT } from '$lib/picture';
  import { listSyncProfiles, createSyncProfile, addAccountToSyncProfile, setSyncCarrier, setSyncFolder, forgetSyncProfile, exportSyncProfile, syncPassphrase, importSyncFile, discoverSyncProfiles, runSettingsSync, type SyncProfile } from '$lib/settingsSync';
  import { save as dialogSave, open as dialogOpen } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';

  const DEFAULT_DECISION_BASE_URL = 'https://api.typesafe.ai/v1';

  // 'computer' stands for no override in the regional dropdowns.
  const COMPUTER = 'computer';
  const DATE_PATTERNS = ['dd.MM.yyyy', 'dd/MM/yyyy', 'dd-MM-yyyy', 'M/d/yyyy', 'yyyy-MM-dd'];
  const sampleDate = new Date(new Date().getFullYear(), 11, 31, 13, 45);

  let regionalLabels = $derived.by(() => {
    const pc = computerRegional();
    const days = weekdayNames(0, 'long');
    const clock = (h12: boolean) => t(h12 ? 'settings.time12' : 'settings.time24', {
      example: sampleDate.toLocaleTimeString(formatLocale(), { hour: 'numeric', minute: '2-digit', hour12: h12 }),
    });
    const weekRules = [t('settings.firstWeekJanuary1'), t('settings.firstWeekFull'), t('settings.firstWeekFourDays')];
    const useComputer = { value: COMPUTER, label: t('settings.useComputerSetting') };
    return {
      firstDay: { computer: days[pc.firstDay], options: [useComputer, ...days.map((label, value) => ({ value, label }))] },
      firstWeek: { computer: weekRules[pc.firstWeek], options: [useComputer, ...weekRules.map((label, value) => ({ value, label }))] },
      dateFormat: {
        computer: formatShortDate(sampleDate, true, pc.dateFormat),
        options: [useComputer, ...DATE_PATTERNS.map((p) => ({ value: p, label: formatShortDate(sampleDate, true, p) }))],
      },
      hour12: { computer: clock(pc.hour12), options: [useComputer, { value: true, label: clock(true) }, { value: false, label: clock(false) }] },
    };
  });

  function onRegionalChange(key: Exclude<keyof RegionalOverrides, 'showWeekNumbers'>, value: unknown) {
    setRegionalOverride(key, (value === COMPUTER ? null : value) as never);
  }

  interface Props {
    theme: Theme;
    accentColor: string;
    accounts: Account[];
    locale: string;
    languageNames: Record<string, string>;
    initialTab?: 'general' | 'accounts' | 'rules';
    /** Open the rule form with these values: "Create rule" from a message. */
    ruleDraft?: Partial<MailRule> | null;
    requireAccount?: boolean;
    /** Open on this account's settings. */
    initialAccountId?: string | null;
    /** Storage quota info; pushed from +page.svelte. */
    storageInfo: StorageInfo | null;
    /** Address the embedded DAV server is bound to, or null if stopped. */
    davServerAddr: string | null;
    /** `[email, accountId]` pairs registered on the embedded DAV server. */
    davUsers: [string, string][];
    /** Per-account offline-download enabled flags. */
    offlineDownloadByAccount: Record<string, boolean>;
    /** Whether tasks with a due date appear in the calendar. */
    tasksInCalendar: boolean;
    onTasksInCalendarChange: (on: boolean) => void;
    onChangeTheme: (theme: Theme) => void;
    onChangeAccentColor: (colorId: string) => void;
    onChangeLocale: (code: string) => void;
    onUpdateAccount: (account: Account) => void | Promise<void>;
    onDeleteAccount: (accountId: string) => void;
    onAddAccount: (account: { name: string; email: string; initials: string; color: string; avatarUrl?: string }) => Account | Promise<Account>;
    onReorderAccounts?: (orderedIds: string[]) => void | Promise<void>;
    /** An account's folders changed on this PC; sync it and show the result. */
    onFoldersChanged?: (accountId: string) => void;
    onCompleteRequiredSetup?: () => void | Promise<void>;
    onClose: () => void;
  }

  let {
    theme,
    accentColor,
    accounts,
    locale,
    languageNames,
    initialTab = 'general',
    ruleDraft = null,
    requireAccount = false,
    initialAccountId = null,
    storageInfo,
    davServerAddr,
    davUsers,
    offlineDownloadByAccount,
    tasksInCalendar,
    onTasksInCalendarChange,
    onChangeTheme,
    onChangeAccentColor,
    onChangeLocale,
    onUpdateAccount,
    onDeleteAccount,
    onAddAccount,
    onReorderAccounts,
    onFoldersChanged,
    onCompleteRequiredSetup,
    onClose,
  }: Props = $props();

  // ── Standard folders: which server mailbox is Sent, Drafts, Deleted, Junk and Archive ──
  const STANDARD_ROLES = ['sent', 'drafts', 'deleted', 'junk', 'archive'] as const;
  let folderChoices = $state<StandardFolderChoices | null>(null);
  let folderChoicesFor = '';

  async function loadFolderChoices(accountId: string) {
    folderChoicesFor = accountId;
    folderChoices = null;
    try {
      const found = await standardFolderChoices(accountId);
      if (folderChoicesFor === accountId) folderChoices = found;
    } catch (e) {
      console.warn('Standard folders could not be listed:', e);
    }
  }

  function standardFolderOptions(role: string): { value: unknown; label: string }[] {
    const c = folderChoices;
    if (!c) return [];
    const auto = c.mailboxes.find(([name]) => name === c.automatic[role])?.[1] ?? c.automatic[role];
    return [
      { value: '', label: auto ? t('settings.automaticFolder', { folder: auto }) : t('settings.automatic') },
      ...c.mailboxes.map(([name, label]) => ({ value: name, label })),
    ];
  }

  function chosenFolder(role: string): string {
    const c = folderChoices;
    const name = c?.chosen[role];
    return name && c.mailboxes.some(([n]) => n === name) ? name : '';
  }

  async function chooseStandardFolder(accountId: string, role: string, value: unknown) {
    try {
      await setStandardFolder(accountId, role, (value as string) || null);
    } catch (e) {
      saveFailure(e, false);
    }
    await loadFolderChoices(accountId);
    onFoldersChanged?.(accountId);
  }

  $effect(() => {
    const acct = selectedAccount;
    if (acct && acct.serverSettings?.protocol === 'imap' && acct.serverSettings.incomingServer && acct.id !== folderChoicesFor) {
      void loadFolderChoices(acct.id);
    }
  });

  function moveAccount(accountId: string, direction: -1 | 1) {
    const idx = accounts.findIndex(a => a.id === accountId);
    if (idx < 0) return;
    const newIdx = idx + direction;
    if (newIdx < 0 || newIdx >= accounts.length) return;
    const reordered = accounts.slice();
    [reordered[idx], reordered[newIdx]] = [reordered[newIdx], reordered[idx]];
    onReorderAccounts?.(reordered.map(a => a.id));
  }

  let selectedTab = $state<'general' | 'mail' | 'calendar' | 'localisation' | 'accounts' | 'sync-server' | 'rules' | 'ai' | 'settings-sync'>('general');
  let didInitTab = false;

  // ── Account selection & form ──
  let selectedAccountId = $state<string | null>(null);
  let showAddForm = $state(false);
  // The account page's tab; kept while moving between accounts.
  const ACCOUNT_TABS = [
    { id: 'mail', label: 'settings.accountTabMail' },
    { id: 'dav', label: 'settings.accountTabDav' },
    { id: 'ai', label: 'settings.ai' },
  ] as const;
  let accountTab = $state<(typeof ACCOUNT_TABS)[number]['id']>('mail');

  /** Arrow keys, Home and End move between the account tabs. */
  function accountTabKeydown(e: KeyboardEvent) {
    const at = ACCOUNT_TABS.findIndex((tab) => tab.id === accountTab);
    const next = e.key === 'ArrowRight' ? at + 1 : e.key === 'ArrowLeft' ? at - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? ACCOUNT_TABS.length - 1 : null;
    if (next === null) return;
    e.preventDefault();
    accountTab = ACCOUNT_TABS[(next + ACCOUNT_TABS.length) % ACCOUNT_TABS.length].id;
    const list = (e.currentTarget as HTMLElement).parentElement;
    queueMicrotask(() => (list?.querySelector('[aria-selected="true"]') as HTMLElement | null)?.focus());
  }
  let saveSuccessLabel = $state<string | null>(null);
  let saveSuccessTimer: ReturnType<typeof setTimeout> | null = null;

  function flashSaveSuccess(label = t('settings.saved')) {
    if (saveSuccessTimer) clearTimeout(saveSuccessTimer);
    saveSuccessLabel = label;
    saveSuccessTimer = setTimeout(() => { saveSuccessLabel = null; saveSuccessTimer = null; }, 1500);
  }

  let accountForm = $state({
    firstName: '',
    lastName: '',
    alias: '',
    email: '',
    initials: '',
    color: DEFAULT_ACCOUNT_COLOUR,
    protocol: 'imap' as 'imap' | 'pop3',
    incomingServer: '',
    incomingPort: 993,
    incomingUsername: '',
    incomingPassword: '',
    incomingSecurity: 'ssl' as 'ssl' | 'tls' | 'none',
    smtpServer: '',
    smtpPort: 587,
    smtpUsername: '',
    smtpPassword: '',
    smtpSecurity: 'tls' as 'ssl' | 'tls' | 'none',
    calDavUrl: '',
    calDavUsername: '',
    calDavPassword: '',
    cardDavUrl: '',
    cardDavUsername: '',
    cardDavPassword: '',
    signature: '',
    syncIntervalMinutes: 5,
    inboxPush: true,
    avatarUrl: '',
  });

  let colorPickerOpen = $state<'add' | 'edit' | 'accent' | null>(null);
  let colorPickerPos = $state({ top: 0, left: 0 });

  /** Position a swatch popup, left-aligned to the right edge of its trigger.
   *
   *  `cols` sizes the grid — both pickers show the one palette, 6x6. `prefer` is which side of the trigger to try first,
   *  and it flips when there is no room: the avatar swatches sit low in a
   *  scrolling form so they open upward, while the accent swatch sits mid-panel
   *  with the theme cards above it, so it opens downward. */
  function openColorPicker(
    which: 'add' | 'edit' | 'accent',
    e: MouseEvent,
    cols = 6,
    prefer: 'above' | 'below' = 'above',
  ) {
    const btn = e.currentTarget as HTMLElement;
    const rect = btn.getBoundingClientRect();
    // cols * cell(24) + gaps(2) + padding(6 each side)
    const size = cols * 24 + (cols - 1) * 2 + 12;
    let left = rect.left - size + rect.width;
    if (left < 4) left = 4;

    const above = rect.top - size - 4;
    const below = rect.bottom + 4;
    let top = prefer === 'above' ? above : below;
    if (prefer === 'above' && above < 4) top = below;
    if (prefer === 'below' && below + size > window.innerHeight - 4) top = Math.max(4, above);

    colorPickerPos = { top, left };
    colorPickerOpen = colorPickerOpen === which ? null : which;
  }

  let showIncomingPassword = $state(false);
  let showSmtpPassword = $state(false);
  let showCalDavPassword = $state(false);
  let showCardDavPassword = $state(false);
  let autodiscoverState = $state<'idle' | 'loading' | 'done' | 'error'>('idle');
  let autodiscoverMessage = $state('');

  // The provider that hosts the mail: known by its servers, or named by the settings discovery found.
  let discoveredProvider = $state({ host: '', name: '' });
  const KNOWN_PROVIDER_HOSTS: [RegExp, string][] = [
    [/(^|\.)(gmail|googlemail)\.com$/i, 'Google'],
    [/(^|\.)(office365|outlook)\.com$/i, 'Outlook'],
    [/(^|\.)yahoo\.com$/i, 'Yahoo'],
    [/(^|\.)mail\.me\.com$/i, 'iCloud'],
  ];
  let detectedProvider = $derived.by(() => {
    const host = accountForm.incomingServer.trim().toLowerCase();
    if (!host) return '';
    const known = KNOWN_PROVIDER_HOSTS.find(([re]) => re.test(host));
    if (known) return known[1];
    return discoveredProvider.host === host ? discoveredProvider.name : '';
  });
  let checkingServers = $state(false);

  // ── Calendar and contacts: one server login; each service may have a login of its own ──
  type DavRow = { on: boolean; own: boolean; status: '' | 'found' | 'notFound' | 'signInFailed' };
  const DAV_STATUS = { found: 'settings.davFound', notFound: 'settings.davNotFound', signInFailed: 'settings.davSignInFailed' } as const;
  let davServer = $state('');
  let davUsername = $state('');
  let davPassword = $state('');
  let showLoginPassword = $state(false);
  let calRow = $state<DavRow>({ on: false, own: false, status: '' });
  let cardRow = $state<DavRow>({ on: false, own: false, status: '' });
  let davSearching = $state(false);
  let davFindError = $state('');
  let davSearchKey = '';
  let davSearchNonce = 0;

  const hostOf = (address: string) => { try { return new URL(/:\/\//.test(address) ? address : `https://${address}`).hostname.toLowerCase(); } catch { return ''; } };
  /** The server address a stored calendar or contacts address belongs to: up to Nextcloud's DAV root, else the host. */
  function serverOf(address: string): string {
    const nextcloud = address.indexOf('/remote.php/');
    if (nextcloud > 0) return address.slice(0, nextcloud);
    try { return new URL(address).origin; } catch { return address; }
  }

  /** The stored calendar and contacts settings, read into the shared login and the two rows. */
  function loadDavForm(account: Account | null) {
    const cal = account?.calDavSettings?.url ? account.calDavSettings : null;
    const card = account?.cardDavSettings?.url ? account.cardDavSettings : null;
    const shared = [cal, card].find((d) => d && !isGoogleToken(d.password)) ?? null;
    davServer = shared ? serverOf(shared.url) : '';
    davUsername = shared?.username ?? '';
    davPassword = shared?.password ?? '';
    const own = (d: typeof cal) => !!d && (d.username !== davUsername || d.password !== davPassword || hostOf(d.url) !== hostOf(davServer));
    calRow = { on: !!cal, own: own(cal), status: cal ? 'found' : '' };
    cardRow = { on: !!card, own: own(card), status: card ? 'found' : '' };
    davFindError = '';
    davSearching = false;
    davSearchKey = shared ? `${davServer}|${davUsername}|${davPassword}` : '';
    davSearchNonce++;
  }

  /** Opens or closes a row's own login. Closed, the row takes the shared login, so an address on another host is dropped. */
  function toggleOwnLogin(kind: 'cal' | 'card') {
    const row = kind === 'cal' ? calRow : cardRow;
    row.own = !row.own;
    if (row.own) return;
    const url = kind === 'cal' ? accountForm.calDavUrl : accountForm.cardDavUrl;
    if (url && hostOf(url) !== hostOf(davServer)) {
      if (kind === 'cal') accountForm.calDavUrl = ''; else accountForm.cardDavUrl = '';
      row.on = false;
      row.status = '';
    }
  }

  /** The login a row uses: its own, or the shared one. */
  function davLogin(kind: 'cal' | 'card'): { username: string; password: string } {
    const own = kind === 'cal' ? calRow.own : cardRow.own;
    if (own) return kind === 'cal'
      ? { username: accountForm.calDavUsername || accountForm.email, password: accountForm.calDavPassword }
      : { username: accountForm.cardDavUsername || accountForm.email, password: accountForm.cardDavPassword };
    return { username: davUsername || accountForm.email, password: davPassword };
  }

  /** Looks up the calendar and contacts addresses on the server typed; on leaving a field only when something changed. */
  async function findDav(always: boolean) {
    const server = davServer.trim();
    if (!server) return;
    const key = `${server}|${davUsername}|${davPassword}`;
    if (!always && key === davSearchKey) return;
    davSearchKey = key;
    const nonce = ++davSearchNonce;
    davSearching = true;
    davFindError = '';
    try {
      const found = await discoverDavServices(server, davUsername || accountForm.email, davPassword);
      if (nonce !== davSearchNonce) return;
      if (!calRow.own) {
        calRow.status = found.calendar.status;
        if (found.calendar.status === 'found') { accountForm.calDavUrl = found.calendar.url; calRow.on = true; serverCalendars = null; }
      }
      if (!cardRow.own) {
        cardRow.status = found.contacts.status;
        if (found.contacts.status === 'found') { accountForm.cardDavUrl = found.contacts.url; cardRow.on = true; }
      }
    } catch (e) {
      if (nonce === davSearchNonce) davFindError = e instanceof Error ? e.message : String(e);
    } finally {
      if (nonce === davSearchNonce) davSearching = false;
    }
  }
  // Calendars fetched from the CalDAV server for the picker; null until fetched.
  let serverCalendars = $state<(ServerCalendar & { visible: boolean })[] | null>(null);
  let calendarFetch = $state<'idle' | 'loading' | 'error'>('idle');
  let calendarFetchError = $state('');

  async function fetchServerCalendars() {
    const forAccount = selectedAccountId;
    calendarFetch = 'loading';
    calendarFetchError = '';
    try {
      const login = davLogin('cal');
      const found = await listCalDavCalendars(accountForm.calDavUrl, login.username, login.password);
      if (selectedAccountId !== forAccount) return;
      serverCalendars = found.map((c) => ({ ...c, visible: true }));
      calendarFetch = 'idle';
    } catch (e) {
      if (selectedAccountId !== forAccount) return;
      serverCalendars = null;
      calendarFetchError = e instanceof Error ? e.message : String(e);
      calendarFetch = 'error';
    }
  }
  // Gmail refuses the account password over IMAP and SMTP; only an app password works with a password login.
  const GMAIL_APP_PASSWORD_HELP = 'https://support.google.com/accounts/answer/185833';

  // ── Sign-in with Google ──
  let googleAvailable = $state(false);
  let googleSigningIn = $state(false);
  let googleError = $state('');
  googleSignInAvailable().then((v) => { googleAvailable = v; }).catch(() => {});

  function isGoogleToken(value: string): boolean {
    return value.startsWith(GOOGLE_TOKEN_PREFIX);
  }

  // The backend sends the token only to Google's servers, so any other server's row must take a password.
  function hidesToken(password: string, server: string): boolean {
    let host = server.trim();
    try { host = new URL(host).hostname; } catch { /* a bare host name */ }
    return isGoogleToken(password) && /(^|\.)(gmail|googlemail|google|googleapis)\.com$|^apidata\.googleusercontent\.com$/i.test(host);
  }

  // Google's CalDAV principal and CardDAV principal, as Google documents them.
  const googleCalDavUrl = (email: string) => `https://apidata.googleusercontent.com/caldav/v2/${encodeURIComponent(email)}/user`;
  const googleCardDavUrl = (email: string) => `https://www.googleapis.com/carddav/v1/principals/${encodeURIComponent(email)}`;

  let googleImportCalendars = $derived(isGoogleToken(accountForm.calDavPassword));
  let googleImportContacts = $derived(isGoogleToken(accountForm.cardDavPassword));

  function setGoogleImport(kind: 'calendars' | 'contacts', on: boolean) {
    const token = accountForm.incomingPassword;
    const email = accountForm.email.trim();
    const row = kind === 'calendars' ? calRow : cardRow;
    row.on = on;
    row.own = on;
    row.status = on ? 'found' : '';
    if (kind === 'calendars') {
      accountForm.calDavUrl = on ? googleCalDavUrl(email) : '';
      accountForm.calDavUsername = on ? email : '';
      accountForm.calDavPassword = on ? token : '';
    } else {
      accountForm.cardDavUrl = on ? googleCardDavUrl(email) : '';
      accountForm.cardDavUsername = on ? email : '';
      accountForm.cardDavPassword = on ? token : '';
    }
  }

  function toggleGoogleImport(kind: 'calendars' | 'contacts') {
    setGoogleImport(kind, kind === 'calendars' ? !googleImportCalendars : !googleImportContacts);
  }

  /** Signs in and stores the token; resolves to Gmail's display name, empty when none or on failure. */
  async function signInWithGoogle(): Promise<string> {
    const forAccount = selectedAccountId;
    googleSigningIn = true;
    googleError = '';
    try {
      const { token, name } = await googleSignIn(accountForm.email || accountForm.incomingUsername);
      if (selectedAccountId !== forAccount) return '';
      const hadCalendars = googleImportCalendars;
      const hadContacts = googleImportContacts;
      const first = !isGoogleToken(accountForm.incomingPassword);
      accountForm.incomingPassword = token;
      accountForm.smtpPassword = token;
      // A first sign-in fills an empty calendar or contacts server; Google's own gets the new token; another server stays.
      if (hadCalendars || (first && !accountForm.calDavUrl.trim())) setGoogleImport('calendars', true);
      if (hadContacts || (first && !accountForm.cardDavUrl.trim())) setGoogleImport('contacts', true);
      return name;
    } catch (e) {
      if (selectedAccountId === forAccount) googleError = e instanceof Error ? e.message : String(e);
      return '';
    } finally {
      googleSigningIn = false;
    }
  }

  // Gmail (or Google-hosted mail) with a registration in this build: Sign in with Google leads and the
  // password fields wait behind "Use an app password instead".
  let gmailForm = $derived(/(^|\.)gmail\.com$/i.test(accountForm.incomingServer.trim()));
  let appPasswordChosen = $state(false);
  let googleFirst = $derived(gmailForm && googleAvailable && !appPasswordChosen && !accountForm.incomingPassword);
  // Another account, or a new one, starts with Google first again.
  $effect(() => {
    void selectedAccountId; void showAddForm;
    appPasswordChosen = false;
  });

  function useAppPasswordInstead() {
    appPasswordChosen = true;
    accountForm.incomingPassword = '';
    accountForm.smtpPassword = '';
    if (googleImportCalendars) setGoogleImport('calendars', false);
    if (googleImportContacts) setGoogleImport('contacts', false);
  }
  let accountFormError = $state('');
  /** The server's own words behind a failed save, shown under Details. */
  let accountFormDetail = $state('');

  // The page's outcome notices, shown in one banner above the scrolling content.
  let pageNotice = $derived.by((): { kind: 'error' | 'notice' | 'status'; message: string; detail: string } | null => {
    if (checkingServers) return { kind: 'status', message: t('settings.checkingServers'), detail: '' };
    if (accountFormError) return { kind: 'error', message: accountFormError, detail: accountFormDetail };
    // A message from the sync dialogue shows in the dialogue, not behind it.
    const error = aiSaveError || (syncDialog ? '' : syncError) || storageError || davError || agentError || googleError;
    if (error) return { kind: 'error', message: error, detail: '' };
    return syncNote && !syncDialog ? { kind: 'notice', message: syncNote, detail: '' } : null;
  });

  function clearPageNotices() {
    accountFormError = ''; accountFormDetail = '';
    aiSaveError = null; syncError = ''; syncNote = ''; storageError = ''; davError = ''; agentError = null; googleError = '';
  }

  // Another page shown: its predecessor's notices go.
  $effect(() => {
    void selectedTab; void selectedAccountId; void showAddForm;
    untrack(clearPageNotices);
  });

  /** A failed server check as one plain sentence; the server's text goes to Details. */
  function saveFailure(e: unknown, checkingLogin: boolean) {
    const detail = e instanceof Error ? e.message : String(e);
    accountFormDetail = detail;
    accountFormError = !checkingLogin ? t('settings.saveFailedPlain')
      : /auth|login|password|credential|\b53[45]\b|username/i.test(detail) ? t('settings.serverRejectedLogin')
      : /time.?out|timed out|dns|resolve|lookup|refused|unreachable|no route|host/i.test(detail) ? t('settings.serverUnreachable')
      : t('settings.saveFailedPlain');
  }
  let autodiscoverTimer: ReturnType<typeof setTimeout> | null = null;
  let autodiscoverNonce = 0;
  let editPhotoInput = $state<HTMLInputElement | undefined>();

  // DAV server form state (server addr + user list are pushed in via props)
  // Loopback by default: the server speaks plain HTTP with Basic auth.
  let davBindAddr = $state('127.0.0.1:5232');
  let davNewEmail = $state('');
  let davNewPassword = $state('');
  let davNewAccountId = $state('');
  let showDavPassword = $state(false);
  let davError = $state('');
  let pendingDavAdds = $state<Array<{ email: string; password: string; acctId: string }>>([]);

  async function toggleDavServer() {
    davError = '';
    if (davServerAddr) {
      fireStopDavServer();
    } else {
      try {
        await fireStartDavServer(davBindAddr);
      } catch (e: any) {
        davError = e?.toString() ?? 'Failed to start server';
      }
    }
  }

  function handleAddDavUser() {
    if (!davNewEmail || !davNewPassword || !davNewAccountId) return;
    if (!isLikelyEmail(davNewEmail)) {
      davError = t('settings.invalidEmail');
      return;
    }
    if (davUsers.some(([e]) => e === davNewEmail) || pendingDavAdds.some(p => p.email === davNewEmail)) {
      davError = 'User already exists';
      return;
    }
    davError = '';
    pendingDavAdds = [...pendingDavAdds, { email: davNewEmail, password: davNewPassword, acctId: davNewAccountId }];
    davNewEmail = '';
    davNewPassword = '';
    davNewAccountId = '';
  }

  function removePendingDavAdd(email: string) {
    pendingDavAdds = pendingDavAdds.filter(p => p.email !== email);
  }

  function handleRemoveDavUser(email: string) {
    fireRemoveDavUser(email);
  }

  async function saveLocalSync() {
    davError = '';
    for (const p of pendingDavAdds) {
      try {
        await fireAddDavUser(p.email, p.password, p.acctId);
      } catch (e: any) {
        davError = e?.toString() ?? 'Failed to add user';
        return;
      }
    }
    pendingDavAdds = [];
    flashSaveSuccess();
  }

  function saveFromHeader() {
    if (selectedTab === 'accounts') {
      if (showAddForm) advanceAdd();
      else if (selectedAccount) saveAccount();
    } else if (selectedTab === 'sync-server') {
      saveLocalSync();
    }
  }

  let selectedAccount = $derived(accounts.find(a => a.id === selectedAccountId) ?? null);
  // Unknown until the account's first sync reads the server's capabilities.
  let idleSupported = $derived(!showAddForm && !!selectedAccount?.serverSettings?.idleSupported);

  function selectAccount(account: Account) {
    selectedAccountId = account.id;
    showAddForm = false;
    loadForm(account);
  }

  /** Fills the account form from a saved account, or empties it for a new one. */
  function loadForm(account: Account | null) {
    accountFormError = '';
    autodiscoverState = 'idle';
    autodiscoverMessage = '';
    if (autodiscoverTimer) {
      clearTimeout(autodiscoverTimer);
      autodiscoverTimer = null;
    }
    autodiscoverNonce++;
    showIncomingPassword = false;
    showSmtpPassword = false;
    showCalDavPassword = false;
    showCardDavPassword = false;
    const ss = account?.serverSettings;
    lastPropagated = {};
    serverCalendars = null;
    calendarFetch = 'idle';
    calendarFetchError = '';
    const nameParts = (account?.name ?? '').split(' ');
    const email = account?.email ?? '';
    accountForm = {
      firstName: nameParts[0] ?? '',
      lastName: nameParts.slice(1).join(' '),
      alias: account?.alias ?? '',
      email,
      initials: account?.initials ?? '',
      color: account?.color ?? DEFAULT_ACCOUNT_COLOUR,
      protocol: ss?.protocol ?? 'imap',
      incomingServer: ss?.incomingServer ?? '',
      incomingPort: ss?.incomingPort ?? (ss?.protocol === 'pop3' ? 995 : 993),
      incomingUsername: ss?.incomingUsername ?? email,
      incomingPassword: ss?.incomingPassword ?? '',
      incomingSecurity: ss?.incomingSecurity ?? 'ssl',
      smtpServer: ss?.smtpServer ?? '',
      smtpPort: ss?.smtpPort ?? 587,
      smtpUsername: ss?.smtpUsername ?? email,
      smtpPassword: ss?.smtpPassword ?? '',
      smtpSecurity: ss?.smtpSecurity ?? 'tls',
      syncIntervalMinutes: ss?.syncIntervalMinutes ?? 5,
      inboxPush: ss?.inboxPush ?? true,
      calDavUrl: account?.calDavSettings?.url ?? '',
      calDavUsername: account?.calDavSettings?.username ?? '',
      calDavPassword: account?.calDavSettings?.password ?? '',
      cardDavUrl: account?.cardDavSettings?.url ?? '',
      cardDavUsername: account?.cardDavSettings?.username ?? '',
      cardDavPassword: account?.cardDavSettings?.password ?? '',
      signature: account?.signature ?? '',
      avatarUrl: account?.avatarUrl ?? '',
    };
    loadDavForm(account);
    // An account saved without servers gets them filled from its address.
    if (account && !ss?.incomingServer) queueAutoDiscover();
  }

  function buildAccountName(form: { firstName: string; lastName: string }): string {
    return [form.firstName.trim(), form.lastName.trim()].filter(Boolean).join(' ');
  }

  function hasRequiredAccountDetails() {
    return Boolean(
      buildAccountName(accountForm) &&
      accountForm.email.trim() &&
      accountForm.initials.trim() &&
      accountForm.incomingServer.trim() &&
      hasValidPort(accountForm.incomingPort) &&
      accountForm.incomingUsername.trim() &&
      accountForm.incomingPassword.trim() &&
      accountForm.smtpServer.trim() &&
      hasValidPort(accountForm.smtpPort) &&
      accountForm.smtpUsername.trim() &&
      accountForm.smtpPassword.trim()
    );
  }

  function formServerSettings(): MailServerSettings {
    const f = accountForm;
    return {
      protocol: f.protocol, incomingServer: f.incomingServer, incomingPort: f.incomingPort, incomingUsername: f.incomingUsername,
      incomingPassword: f.incomingPassword, incomingSecurity: f.incomingSecurity, smtpServer: f.smtpServer, smtpPort: f.smtpPort,
      smtpUsername: f.smtpUsername, smtpPassword: f.smtpPassword, smtpSecurity: f.smtpSecurity,
      syncIntervalMinutes: f.syncIntervalMinutes, inboxPush: f.inboxPush,
    };
  }

  /** Names a wrong or empty field, else tests the login; 'failed' when the servers refused or were not reached. */
  async function checkServers(s: MailServerSettings, stillShown: () => boolean): Promise<'ok' | 'incomplete' | 'failed'> {
    const incomingProblem = addressProblem(s.incomingServer, s.incomingPort);
    const outgoingProblem = addressProblem(s.smtpServer, s.smtpPort);
    if (incomingProblem || outgoingProblem) {
      accountFormError = incomingProblem
        ? t('settings.incomingServerProblem', { problem: incomingProblem })
        : t('settings.outgoingServerProblem', { problem: outgoingProblem });
      return 'incomplete';
    }
    const imap = s.protocol === 'imap' && !!s.incomingServer.trim();
    const smtp = !!s.smtpServer.trim();
    const empty = [
      [imap && !s.incomingUsername.trim(), t('settings.incomingMailServer'), t('settings.username')],
      [imap && !s.incomingPassword, t('settings.incomingMailServer'), t('settings.password')],
      [smtp && !s.smtpUsername.trim(), t('settings.smtpServer'), t('settings.username')],
      [smtp && !s.smtpPassword, t('settings.smtpServer'), t('settings.password')],
    ].find(([missing]) => missing);
    if (empty) {
      accountFormError = t('settings.fieldEmpty', { server: String(empty[1]), field: String(empty[2]) });
      return 'incomplete';
    }
    checkingServers = true;
    try {
      if (imap) await testImapConnection(s);
      if (smtp) await testSmtpConnection(s);
      return 'ok';
    } catch (e) {
      if (stillShown()) saveFailure(e, true);
      return 'failed';
    } finally {
      checkingServers = false;
    }
  }

  // ── Adding an account: the address, then only what signing in needs, then the name ──
  let addStep = $state<'address' | 'login' | 'name'>('address');
  let addServers = $state(false);
  let addBusy = $state(false);
  let addName = $state('');
  const focusOnMount = (el: HTMLElement) => { el.focus(); };

  function advanceAdd() {
    if (addBusy || checkingServers || googleSigningIn) return;
    if (addStep === 'address') void findServers();
    else if (addStep === 'login') void (googleFirst && !addServers ? addWithGoogle() : connectNewAccount());
    else void finishAdd();
  }

  /** The servers for the typed address: a known provider, else the settings discovery finds. */
  async function findServers() {
    const email = accountForm.email.trim();
    if (!isLikelyEmail(email)) { accountFormError = t('settings.invalidEmail'); return; }
    accountFormError = '';
    Object.assign(accountForm, {
      email, protocol: 'imap', incomingServer: '', incomingPort: 993, incomingSecurity: 'ssl', incomingUsername: '', incomingPassword: '',
      smtpServer: '', smtpPort: 587, smtpSecurity: 'tls', smtpUsername: '', smtpPassword: '',
      calDavUrl: '', calDavUsername: '', calDavPassword: '', cardDavUrl: '', cardDavUsername: '', cardDavPassword: '',
    });
    lastPropagated = {};
    discoveredProvider = { host: '', name: '' };
    loadDavForm(null);
    appPasswordChosen = false;
    const form = accountForm;
    if (!tryApplyKnownProviderDefaults(email.split('@')[1])) {
      addBusy = true;
      const cfg = await discoverMailSettings(email).catch(() => null);
      addBusy = false;
      if (!showAddForm || accountForm !== form || addStep !== 'address') return;
      if (cfg) maybeApplyDiscoveredConfig(cfg, email);
    }
    autodiscoverState = 'idle';
    autodiscoverMessage = '';
    if (!accountForm.incomingUsername) accountForm.incomingUsername = email;
    propagateField(accountForm.incomingUsername, 'imap', 'smtpUsername');
    addServers = !hasCoreMailServerInfo();
    addStep = 'login';
  }

  async function addWithGoogle() {
    const name = await signInWithGoogle();
    if (!showAddForm || !isGoogleToken(accountForm.incomingPassword)) return;
    if (name) addName = name;
    await connectNewAccount(!!name);
  }

  /** Tests the login; on success the name follows, or the account is created at once when the name came with the sign-in. */
  async function connectNewAccount(named = false) {
    accountFormError = '';
    accountFormDetail = '';
    const result = await checkServers(formServerSettings(), () => showAddForm);
    if (!showAddForm) return;
    if (result !== 'ok') {
      if (result === 'failed' || !hasCoreMailServerInfo()) addServers = true;
      return;
    }
    if (!named) addName = addName.trim() || buildAccountName(accountForm) || accounts[0]?.name || '';
    addStep = 'name';
    if (named) await finishAdd();
  }

  async function finishAdd() {
    const name = addName.trim();
    accountForm.firstName = name;
    accountForm.lastName = '';
    accountForm.initials = initialsOf(name);
    await saveAccount();
  }

  async function saveAccount() {
    const adding = showAddForm;
    const existing = adding ? null : selectedAccount;
    if (!adding && !existing) return;
    accountFormDetail = '';
    if (requireAccount && !hasRequiredAccountDetails()) {
      accountFormError = t('settings.completeSettings');
      return;
    }
    if (adding && (!buildAccountName(accountForm) || !accountForm.email.trim())) {
      accountFormError = t('settings.nameEmailRequired');
      return;
    }
    if (accountForm.email.trim() && !isLikelyEmail(accountForm.email)) {
      accountFormError = t('settings.invalidEmail');
      return;
    }
    accountFormError = '';
    const serverSettings = formServerSettings();
    // A server switched off is stored empty, so its old settings stop syncing.
    const cleared = () => ({ url: '', username: '', password: '' });
    // The shared login is written into both, unless a row has a login of its own.
    const calDavSettings: CalDavSettings | undefined = calRow.on && accountForm.calDavUrl.trim()
      ? { url: accountForm.calDavUrl, ...davLogin('cal') }
      : existing?.calDavSettings?.url ? cleared() : undefined;
    const cardDavSettings: CardDavSettings | undefined = cardRow.on && accountForm.cardDavUrl.trim()
      ? { url: accountForm.cardDavUrl, ...davLogin('card') }
      : existing?.cardDavSettings?.url ? cleared() : undefined;
    // Built before the login test: another account may be shown by the time it ends.
    const fields = {
      name: buildAccountName(accountForm),
      alias: accountForm.alias || undefined,
      email: accountForm.email,
      initials: accountForm.initials,
      color: accountForm.color,
      avatarUrl: accountForm.avatarUrl || undefined,
      signature: accountForm.signature,
      serverSettings,
      calDavSettings,
      cardDavSettings,
    };
    const calendarChoice = serverCalendars;
    // The form on screen: the account's, or the new-account form until it is created.
    let shownId: string | null = existing?.id ?? null;
    const stillShown = () => (shownId === null ? showAddForm : selectedAccountId === shownId);
    // Test the login only when the server details changed, so saving a
    // signature does not wait on the network. A new account was tested before its name step.
    const saved = existing?.serverSettings;
    const serverChanged = !adding && (!saved || (Object.keys(serverSettings) as (keyof MailServerSettings)[])
      .some((k) => k !== 'syncIntervalMinutes' && k !== 'inboxPush' && saved[k] !== serverSettings[k]));
    if (serverChanged && (await checkServers(serverSettings, stillShown)) !== 'ok') return;
    let account = existing;
    if (!account) {
      if (!stillShown()) return;
      try {
        account = await onAddAccount({
          name: fields.name, email: fields.email, color: fields.color, avatarUrl: fields.avatarUrl,
          initials: fields.initials.trim() || initialsOf(fields.name),
        });
      } catch (e) {
        saveFailure(e, false);
        return;
      }
      // The form stays as typed: it now belongs to the created account.
      showAddForm = false;
      selectedAccountId = account.id;
      shownId = account.id;
      fields.initials = fields.initials.trim() || account.initials;
    }
    try {
      await onUpdateAccount({ ...account, ...fields });
    } catch (e) {
      // Storing credentials can be refused outright (no OS secret store to hold
      // the encryption key). Reporting success here would leave the user
      // re-entering a server that never persisted.
      if (stillShown()) saveFailure(e, false);
      return;
    }
    if (calendarChoice?.length) {
      await setCalDavCalendarChoice(account.id, calendarChoice).catch((e) => console.error('Saving the calendar choice failed:', e));
    }
    if (requireAccount) {
      await onCompleteRequiredSetup?.();
    } else if (stillShown()) {
      flashSaveSuccess(existing ? undefined : t('settings.accountAdded'));
    }
  }

  function confirmDelete(account: Account) {
    if (accounts.length <= 1) return;
    onDeleteAccount(account.id);
    if (selectedAccountId === account.id) {
      selectedAccountId = accounts.find(a => a.id !== account.id)?.id ?? null;
      if (selectedAccountId) {
        const next = accounts.find(a => a.id === selectedAccountId);
        if (next) selectAccount(next);
      }
    }
  }

  function openAddForm() {
    selectedTab = 'accounts';
    selectedAccountId = null;
    showAddForm = true;
    addStep = 'address';
    addServers = false;
    addName = '';
    loadForm(null);
    fillNameFromWindows();
  }

  // The first account is usually the Windows user's own: fill its name from Windows.
  function fillNameFromWindows() {
    if (accounts.length > 0) return;
    userDisplayName().then((full) => {
      if (!full || !showAddForm || accountForm.firstName || accountForm.lastName) return;
      [accountForm.firstName, accountForm.lastName] = splitDisplayName(full);
      accountForm.initials = initialsOf(buildAccountName(accountForm));
    }).catch(() => {});
  }

  /** "First Last" splits on the first space, "Last, First" on the comma. */
  function splitDisplayName(full: string): [string, string] {
    const comma = full.indexOf(',');
    if (comma >= 0) return [full.slice(comma + 1).trim(), full.slice(0, comma).trim()];
    const space = full.indexOf(' ');
    return space < 0 ? [full, ''] : [full.slice(0, space), full.slice(space + 1).trim()];
  }

  function cancelAdd() {
    showAddForm = false;
    if (requireAccount && accounts.length === 0) {
      onClose();
      return;
    }
    if (accounts.length > 0) selectAccount(accounts[0]);
  }

  async function takeAccountPicture(file: File | null | undefined) {
    if (!file) return;
    const url = await pictureFromBlob(file);
    if (url) accountForm.avatarUrl = url;
  }

  function handleEditPhotoChange(e: Event) {
    const input = e.target as HTMLInputElement;
    void takeAccountPicture(input.files?.[0]);
    input.value = '';
  }

  /** A picture pasted onto the account's circle. */
  function handleAccountPictureTransfer(e: Event, data: DataTransfer | null) {
    const file = pictureFile(data);
    if (!file) return;
    e.preventDefault();
    void takeAccountPicture(file);
  }

  function defaultIncomingPort(protocol: 'imap' | 'pop3', security: 'ssl' | 'tls' | 'none') {
    if (protocol === 'imap') return security === 'ssl' ? 993 : 143;
    return security === 'ssl' ? 995 : 110;
  }

  function defaultSmtpPort(security: 'ssl' | 'tls' | 'none') {
    return security === 'ssl' ? 465 : (security === 'tls' ? 587 : 25);
  }

  function isKnownIncomingDefaultPort(port: number) {
    return port === 993 || port === 143 || port === 995 || port === 110;
  }

  function isKnownSmtpDefaultPort(port: number) {
    return port === 465 || port === 587 || port === 25;
  }

  function onProtocolChange() {
    if (isKnownIncomingDefaultPort(accountForm.incomingPort)) {
      accountForm.incomingPort = defaultIncomingPort(accountForm.protocol, accountForm.incomingSecurity);
    }
    queueAutoDiscover();
  }

  function onIncomingSecurityChange() {
    if (isKnownIncomingDefaultPort(accountForm.incomingPort)) {
      accountForm.incomingPort = defaultIncomingPort(accountForm.protocol, accountForm.incomingSecurity);
    }
  }

  function onSmtpSecurityChange() {
    if (isKnownSmtpDefaultPort(accountForm.smtpPort)) {
      accountForm.smtpPort = defaultSmtpPort(accountForm.smtpSecurity);
    }
  }

  function normalizeDomainFromServer(server: string): string {
    let s = server.trim().toLowerCase();
    if (!s) return '';
    s = s.replace(/^\w+:\/\//, '');
    s = s.split('/')[0];
    s = s.split(':')[0];

    const knownPrefixes = ['imap.', 'pop.', 'pop3.', 'smtp.', 'mail.', 'autodiscover.'];
    for (const p of knownPrefixes) {
      if (s.startsWith(p)) {
        s = s.slice(p.length);
        break;
      }
    }

    if (!/^[a-z0-9.-]+\.[a-z]{2,}$/i.test(s)) return '';
    return s;
  }

  function resolveDiscoveryEmail(): string {
    const incomingUser = accountForm.incomingUsername.trim();
    const acctEmail = accountForm.email.trim();
    if (incomingUser.includes('@')) return incomingUser;
    if (acctEmail.includes('@')) return acctEmail;
    const domain = normalizeDomainFromServer(accountForm.incomingServer);
    if (domain) return `user@${domain}`;
    return '';
  }

  // ── Dropdown option sets ────────────────────────────────
  // Derived where the labels are translated, so they follow a locale switch.

  const protocolOptions = [
    { value: 'imap', label: 'IMAP' },
    { value: 'pop3', label: 'POP3' },
  ];

  const securityOptions = [
    { value: 'ssl',  label: 'SSL/TLS' },
    { value: 'tls',  label: 'STARTTLS' },
    { value: 'none', label: 'None' },
  ];

  let syncIntervalOptions = $derived([
    { value: 1,  label: t('settings.every1Minute') },
    ...[2, 5, 10, 15, 30, 60].map((n) => ({
      value: n,
      label: t('settings.everyNMinutes', { n }),
    })),
  ]);

  let davAccountOptions = $derived([
    { value: '', label: t('settings.selectAccountOption') },
    ...accounts.map((a) => ({ value: a.id, label: `${a.name} (${a.email})` })),
  ]);

  function mapSocketType(value: string): 'ssl' | 'tls' | 'none' {
    const v = value.toLowerCase();
    if (v.includes('ssl')) return 'ssl';
    if (v.includes('starttls') || v.includes('tls')) return 'tls';
    return 'none';
  }

  // Propagate a value downward to fields that are empty or were previously
  // auto-filled (i.e. still hold the same value — user hasn't customised them yet).
  type FollowingField = 'smtpServer' | 'smtpPassword' | 'incomingUsername' | 'smtpUsername' | 'calDavUsername' | 'cardDavUsername';

  /** SMTP server still empty or still following the typed IMAP server, so discovery may replace it. */
  function smtpServerUnset(): boolean {
    return !accountForm.smtpServer.trim() || accountForm.smtpServer === (lastPropagated.incomingServer ?? '');
  }

  // Track the last value we propagated from each source so we can detect
  // whether a downstream field was manually edited or is still "following".
  let lastPropagated: Record<string, string> = {};

  function propagateField(newVal: string, sourceKey: string, ...fields: FollowingField[]) {
    const prev = lastPropagated[sourceKey] ?? '';
    for (const f of fields) {
      const cur = accountForm[f];
      // Propagate only if downstream is empty or still equals what we last pushed
      if (!cur || cur === prev) accountForm[f] = newVal;
    }
    lastPropagated[sourceKey] = newVal;
  }

  function expandUsernameTemplate(template: string, email: string): string {
    const at = email.lastIndexOf('@');
    const local = at >= 0 ? email.slice(0, at) : email;
    const domain = at >= 0 ? email.slice(at + 1) : '';
    return template
      .replaceAll('%EMAILADDRESS%', email)
      .replaceAll('%EMAILLOCALPART%', local)
      .replaceAll('%EMAILDOMAIN%', domain);
  }

  function hasValidPort(value: unknown): boolean {
    const n = Number(value);
    return Number.isFinite(n) && n > 0 && n <= 65535;
  }

  /** Host name, IPv4 or IPv6 address as typed into a server field. */
  function isValidHost(value: string): boolean {
    const host = value.trim();
    if (host.includes(':')) return /^[0-9a-f:.]+$/i.test(host);
    return host.length <= 253 && /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*\.?$/i.test(host);
  }

  /** What is wrong with a typed server address and port, or '' when nothing is (or nothing is typed). */
  function addressProblem(server: string, port: unknown): string {
    if (!server.trim()) return '';
    if (!isValidHost(server)) return t('settings.invalidServerAddress');
    if (!hasValidPort(port)) return t('settings.invalidPort');
    return '';
  }

  function tryApplyKnownProviderDefaults(domainRaw: string): boolean {
    const domain = domainRaw.toLowerCase();
    const map: Record<string, { incomingHost: string; incomingPort: number; incomingSecurity: 'ssl' | 'tls' | 'none'; smtpHost: string; smtpPort: number; smtpSecurity: 'ssl' | 'tls' | 'none' }> = {
      'gmail.com': { incomingHost: 'imap.gmail.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.gmail.com', smtpPort: 587, smtpSecurity: 'tls' },
      'googlemail.com': { incomingHost: 'imap.gmail.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.gmail.com', smtpPort: 587, smtpSecurity: 'tls' },
      'outlook.com': { incomingHost: 'outlook.office365.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.office365.com', smtpPort: 587, smtpSecurity: 'tls' },
      'hotmail.com': { incomingHost: 'outlook.office365.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.office365.com', smtpPort: 587, smtpSecurity: 'tls' },
      'live.com': { incomingHost: 'outlook.office365.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.office365.com', smtpPort: 587, smtpSecurity: 'tls' },
      'yahoo.com': { incomingHost: 'imap.mail.yahoo.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.mail.yahoo.com', smtpPort: 465, smtpSecurity: 'ssl' },
      'icloud.com': { incomingHost: 'imap.mail.me.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.mail.me.com', smtpPort: 587, smtpSecurity: 'tls' },
      'me.com': { incomingHost: 'imap.mail.me.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.mail.me.com', smtpPort: 587, smtpSecurity: 'tls' },
      'mac.com': { incomingHost: 'imap.mail.me.com', incomingPort: 993, incomingSecurity: 'ssl', smtpHost: 'smtp.mail.me.com', smtpPort: 587, smtpSecurity: 'tls' },
    };

    const hit = map[domain];
    if (!hit) return false;

    if (!accountForm.incomingServer.trim() || normalizeDomainFromServer(accountForm.incomingServer) === domain) {
      accountForm.incomingServer = hit.incomingHost;
    }
    if (!hasValidPort(accountForm.incomingPort)) {
      accountForm.incomingPort = hit.incomingPort;
    }
    accountForm.incomingSecurity = hit.incomingSecurity;

    if (smtpServerUnset()) {
      accountForm.smtpServer = hit.smtpHost;
    }
    if (!hasValidPort(accountForm.smtpPort)) {
      accountForm.smtpPort = hit.smtpPort;
    }
    accountForm.smtpSecurity = hit.smtpSecurity;

    return true;
  }

  function hasCoreMailServerInfo(): boolean {
    return Boolean(
      accountForm.incomingServer.trim() &&
      hasValidPort(accountForm.incomingPort) &&
      accountForm.smtpServer.trim() &&
      hasValidPort(accountForm.smtpPort)
    );
  }

  function pickIncomingServer(cfg: DiscoveredConfig): ServerConfig | null {
    const preferred = accountForm.protocol === 'pop3' ? 'pop3' : 'imap';
    return cfg.incoming.find((s) => s.protocol.toLowerCase() === preferred)
      ?? cfg.incoming.find((s) => s.protocol.toLowerCase() === 'imap')
      ?? cfg.incoming.find((s) => s.protocol.toLowerCase() === 'pop3')
      ?? null;
  }

  function maybeApplyDiscoveredConfig(cfg: DiscoveredConfig, email: string) {
    const incoming = pickIncomingServer(cfg);
    const smtp = cfg.outgoing.find((s) => s.protocol.toLowerCase() === 'smtp') ?? null;
    const discoveryDomain = email.includes('@') ? email.split('@')[1].toLowerCase() : '';
    const currentIncomingServer = accountForm.incomingServer.trim().toLowerCase();
    let changed = false;

    if (incoming) {
      if (!accountForm.incomingServer.trim() || (discoveryDomain && currentIncomingServer === discoveryDomain)) {
        accountForm.incomingServer = incoming.hostname;
        changed = true;
      }

      const defaultIncomingPort = accountForm.protocol === 'pop3'
        ? (accountForm.incomingSecurity === 'ssl' ? 995 : 110)
        : (accountForm.incomingSecurity === 'ssl' ? 993 : 143);
      if (!hasValidPort(accountForm.incomingPort) || accountForm.incomingPort === defaultIncomingPort) {
        accountForm.incomingPort = incoming.port;
        changed = true;
      }

      if (!accountForm.incomingSecurity || accountForm.incomingSecurity === 'ssl') {
        accountForm.incomingSecurity = mapSocketType(incoming.socketType);
        changed = true;
      }

      if (!accountForm.incomingUsername.trim()) {
        accountForm.incomingUsername = expandUsernameTemplate(incoming.usernameTemplate || '%EMAILADDRESS%', email);
        changed = true;
      }
    }

    // Only settings files name their provider; the other sources report the domain.
    if (incoming && cfg.displayName && ['mozilla-ispdb', 'autoconfig', 'wellknown-autoconfig'].includes(cfg.source)) {
      discoveredProvider = { host: incoming.hostname.toLowerCase(), name: cfg.displayName };
    }

    if (smtp) {
      if (smtpServerUnset()) {
        accountForm.smtpServer = smtp.hostname;
        changed = true;
      }

      const defaultSmtpPort = accountForm.smtpSecurity === 'ssl' ? 465 : (accountForm.smtpSecurity === 'tls' ? 587 : 25);
      if (!hasValidPort(accountForm.smtpPort) || accountForm.smtpPort === defaultSmtpPort) {
        accountForm.smtpPort = smtp.port;
        changed = true;
      }

      if (!accountForm.smtpSecurity || accountForm.smtpSecurity === 'tls') {
        accountForm.smtpSecurity = mapSocketType(smtp.socketType);
        changed = true;
      }

      if (!accountForm.smtpUsername.trim()) {
        accountForm.smtpUsername = expandUsernameTemplate(smtp.usernameTemplate || '%EMAILADDRESS%', email);
        changed = true;
      }
    }

    if (changed) {
      autodiscoverState = 'done';
      autodiscoverMessage = t('settings.discoverSuccess', { source: cfg.source });
    }
  }

  function queueAutoDiscover() {
    const email = resolveDiscoveryEmail();
    const domain = normalizeDomainFromServer(accountForm.incomingServer) || (email.includes('@') ? email.split('@')[1] : '');

    // Immediate known-provider fill to make UX responsive.
    if (domain && tryApplyKnownProviderDefaults(domain)) {
      // Do not show noisy status here; defaults are a friendly silent bonus.
      autodiscoverState = 'idle';
      autodiscoverMessage = '';
      return;
    }

    if (!email) return;

    if (autodiscoverTimer) {
      clearTimeout(autodiscoverTimer);
    }

    autodiscoverTimer = setTimeout(async () => {
      const nonce = ++autodiscoverNonce;
      const quietMode = hasCoreMailServerInfo();
      if (!quietMode) {
        autodiscoverState = 'loading';
        autodiscoverMessage = t('settings.discovering');
      }

      try {
        const cfg = await discoverMailSettings(email).catch((err) => {
          // A custom domain hosted elsewhere publishes no settings itself; the
          // provider named by the typed server may (mail.runbox.com for a domain at Runbox).
          const hostDomain = normalizeDomainFromServer(accountForm.incomingServer);
          if (!hostDomain || email.toLowerCase().endsWith(`@${hostDomain}`)) throw err;
          return discoverMailSettings(`${email.split('@')[0]}@${hostDomain}`);
        });
        if (nonce !== autodiscoverNonce) return;
        if (cfg) {
          maybeApplyDiscoveredConfig(cfg, email);
        } else {
          autodiscoverState = 'idle';
          autodiscoverMessage = '';
        }
      } catch {
        if (nonce !== autodiscoverNonce) return;
        if (quietMode || hasCoreMailServerInfo()) {
          autodiscoverState = 'idle';
          autodiscoverMessage = '';
        } else {
          autodiscoverState = 'error';
          autodiscoverMessage = t('settings.discoverFailed');
        }
      }
    }, 600);
  }

  // Auto-select first account when switching to accounts tab
  $effect(() => {
    if (!didInitTab) {
      const asked = accounts.find((a) => a.id === initialAccountId);
      selectedTab = requireAccount || asked ? 'accounts' : initialTab;
      didInitTab = true;
      if (asked) {
        selectAccount(asked);
        return;
      }
    } else if (requireAccount && selectedTab !== 'accounts') {
      selectedTab = 'accounts';
    }
    if (selectedTab === 'accounts' && !selectedAccountId && !showAddForm && accounts.length > 0) {
      selectAccount(accounts[0]);
    }
  });

  $effect(() => {
    // An added account is selected before it arrives back from the backend;
    // reopening the add form then would wipe the setup's second step.
    if (requireAccount && accounts.length === 0 && !showAddForm && !selectedAccountId) {
      openAddForm();
    }
  });

  let settingsPanelEl = $state<HTMLDivElement | null>(null);

  type NavItem =
    | { kind: 'tab'; tab: 'general' | 'mail' | 'calendar' | 'localisation' | 'sync-server' | 'rules' | 'ai' }
    | { kind: 'account'; accountId: string }
    | { kind: 'add-account' };

  let navOrder = $derived.by<NavItem[]>(() => {
    const items: NavItem[] = [];
    if (!requireAccount) items.push({ kind: 'tab', tab: 'general' }, { kind: 'tab', tab: 'mail' }, { kind: 'tab', tab: 'calendar' }, { kind: 'tab', tab: 'localisation' });
    for (const a of accounts) items.push({ kind: 'account', accountId: a.id });
    items.push({ kind: 'add-account' });
    if (!requireAccount) items.push({ kind: 'tab', tab: 'rules' }, { kind: 'tab', tab: 'ai' });
    if (!requireAccount) items.push({ kind: 'tab', tab: 'sync-server' });
    return items;
  });

  function navIndexOfCurrent(): number {
    if (selectedTab === 'general' || selectedTab === 'mail' || selectedTab === 'calendar' || selectedTab === 'localisation') return navOrder.findIndex(i => i.kind === 'tab' && i.tab === selectedTab);
    if (selectedTab === 'sync-server') return navOrder.findIndex(i => i.kind === 'tab' && i.tab === 'sync-server');
    if (selectedTab === 'ai' || selectedTab === 'rules') return navOrder.findIndex(i => i.kind === 'tab' && i.tab === selectedTab);
    if (showAddForm) return navOrder.findIndex(i => i.kind === 'add-account');
    if (selectedAccountId) return navOrder.findIndex(i => i.kind === 'account' && i.accountId === selectedAccountId);
    return -1;
  }

  function activateNavItem(item: NavItem) {
    if (item.kind === 'tab') {
      selectedTab = item.tab;
    } else if (item.kind === 'account') {
      selectedTab = 'accounts';
      const acc = accounts.find(a => a.id === item.accountId);
      if (acc) selectAccount(acc);
    } else {
      selectedTab = 'accounts';
      openAddForm();
    }
  }

  function handleSettingsKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') { onClose(); return; }
    const target = e.target as HTMLElement;
    const isEditing = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.isContentEditable;

    const modCtrl = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey;
    const keyS = e.key === 's' || e.key === 'S';
    const keyD = e.key === 'd' || e.key === 'D';

    if (modCtrl && keyS && selectedTab === 'ai') {
      e.preventDefault();
      saveAiConfig();
      return;
    }
    if (modCtrl && keyS && (selectedTab === 'accounts' || selectedTab === 'sync-server' || selectedTab === 'settings-sync')) {
      e.preventDefault();
      saveFromHeader();
      return;
    }
    if (modCtrl && keyD && selectedTab === 'accounts' && selectedAccount && accounts.length > 1 && !showAddForm) {
      e.preventDefault();
      confirmDelete(selectedAccount);
      return;
    }
    if (!isEditing && e.key === 'Delete' && selectedTab === 'accounts' && selectedAccount && accounts.length > 1 && !showAddForm) {
      e.preventDefault();
      confirmDelete(selectedAccount);
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.metaKey && keyS && selectedTab === 'sync-server') {
      e.preventDefault();
      if (e.shiftKey && davServerAddr) toggleDavServer();
      else if (!e.shiftKey && !davServerAddr) toggleDavServer();
      return;
    }

    if (isEditing) return;

    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      if (navOrder.length === 0) return;
      const cur = navIndexOfCurrent();
      const down = e.key === 'ArrowDown';
      let next: number;
      if (cur < 0) {
        next = down ? 0 : navOrder.length - 1;
      } else {
        next = down ? Math.min(cur + 1, navOrder.length - 1) : Math.max(cur - 1, 0);
      }
      if (next !== cur) activateNavItem(navOrder[next]);
    }
  }

  // ── Storage quota (General tab) — storageInfo is pushed in via props ──
  let storageEditing = $state(false);
  let storageDraftMB = $state(100);
  let storageError = $state('');

  function bytesToMB(n: number): number {
    return Math.floor(n / (1024 * 1024));
  }

  function formatBytes(n: number): string {
    const num = (v: number, digits: number) =>
      new Intl.NumberFormat(formatLocale(), { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(v);
    if (n >= 1024 * 1024 * 1024) return `${num(n / (1024 * 1024 * 1024), 1)} GB`;
    if (n >= 1024 * 1024) return `${num(n / (1024 * 1024), 0)} MB`;
    if (n >= 1024) return `${num(n / 1024, 0)} KB`;
    return `${num(n, 0)} B`;
  }

  function beginEditStorage() {
    if (!storageInfo) return;
    storageError = '';
    const minMB = bytesToMB(storageInfo.minQuotaBytes);
    const maxMB = bytesToMB(storageInfo.maxQuotaBytes);
    const curMB = storageInfo.quotaBytes ? bytesToMB(storageInfo.quotaBytes) : minMB;
    storageDraftMB = Math.min(Math.max(curMB, minMB), maxMB);
    storageEditing = true;
  }

  function cancelEditStorage() {
    storageEditing = false;
    storageError = '';
  }

  function clampStorageDraft() {
    if (!storageInfo) return;
    const minMB = bytesToMB(storageInfo.minQuotaBytes);
    const maxMB = bytesToMB(storageInfo.maxQuotaBytes);
    const n = Number(storageDraftMB);
    if (!Number.isFinite(n)) {
      storageDraftMB = minMB;
    } else {
      storageDraftMB = Math.min(Math.max(Math.round(n), minMB), maxMB);
    }
  }

  async function saveStorageQuota() {
    if (!storageInfo) return;
    const minMB = bytesToMB(storageInfo.minQuotaBytes);
    const maxMB = bytesToMB(storageInfo.maxQuotaBytes);
    if (!Number.isFinite(storageDraftMB) || storageDraftMB < minMB || storageDraftMB > maxMB) {
      storageError = t('settings.storageMaxHint', {
        min: `${minMB} MB`,
        max: `${maxMB} MB`,
      });
      return;
    }
    try {
      await fireSetStorageQuota(storageDraftMB * 1024 * 1024);
      storageEditing = false;
      storageError = '';
    } catch (err) {
      storageError = String(err);
    }
  }

  function clearStorageQuota() {
    storageEditing = false;
    fireSetStorageQuota(0).catch((err) => {
      console.error('Failed to clear storage quota:', err);
    });
  }

  // ── Per-account offline-download toggle (pushed via prop map) ──
  let offlineDownloadBusy = $state(false);
  let offlineDownloadEnabled = $derived(
    selectedAccountId ? (offlineDownloadByAccount[selectedAccountId] ?? false) : false
  );
  // How far back to download: "1 year" until set, '' for everything.
  let offlineSince = $state('1 year');
  $effect(() => {
    const id = selectedAccountId;
    offlineSince = '1 year';
    if (id) loadSetting(`offline_download_since_${id}`).then((v) => { if (id === selectedAccountId) offlineSince = v ?? '1 year'; });
  });
  function setOfflineSince(v: string) {
    offlineSince = v;
    if (selectedAccountId) fireSetSetting(`offline_download_since_${selectedAccountId}`, v);
  }

  async function toggleOfflineDownload(accountId: string, next: boolean) {
    offlineDownloadBusy = true;
    try {
      await fireSetAccountOfflineDownload(accountId, next);
    } catch (err) {
      console.error('Failed to update offline-download setting:', err);
    } finally {
      offlineDownloadBusy = false;
    }
  }

  // ── Per-account mailbox filter ──
  //
  // Read straight off the account rather than a local copy: the backend echoes
  // `settings:account-upserted` for every account on the login when this flips
  // (one mailbox claiming an address changes what its siblings show), and the
  // page routes those echoes back into `accounts`. Mirroring the flag locally
  // would fight that.
  let isMailboxEnabled = $derived(
    accounts.find((a) => a.id === selectedAccountId)?.isMailbox ?? false
  );

  /** Addresses of other accounts on the same login — drives the shared-login notes. */
  let loginSiblings = $state<string[]>([]);

  $effect(() => {
    const id = selectedAccountId;
    if (!id) {
      loginSiblings = [];
      return;
    }
    let stale = false;
    getLoginSiblings(id).then((s) => { if (!stale) loginSiblings = s; });
    return () => { stale = true; };
  });

  async function toggleIsMailbox(accountId: string, next: boolean) {
    fireSetAccountIsMailbox(accountId, next);
  }

  // ── Collection assignment (mailbox accounts only) ──
  //
  // Calendars and address books carry no address, so unlike mail they can't be
  // split automatically — two mailboxes on one login discover the same ones.
  // The user assigns them. Assigning nothing means "show them all", so this
  // only ever narrows.
  let calCollections = $state<AssignableCollection[]>([]);
  let cardCollections = $state<AssignableCollection[]>([]);

  $effect(() => {
    const id = selectedAccountId;
    // Re-read whenever the account's own state changes, so the ticks reflect
    // the echo that set_account_collection just pushed back.
    void accounts.find((a) => a.id === id)?.isMailbox;
    if (!id) {
      calCollections = [];
      cardCollections = [];
      return;
    }
    let stale = false;
    getAccountCollections(id, 'caldav').then((c) => { if (!stale) calCollections = c; });
    getAccountCollections(id, 'carddav').then((c) => { if (!stale) cardCollections = c; });
    return () => { stale = true; };
  });

  function toggleCollection(
    accountId: string,
    kind: 'caldav' | 'carddav',
    url: string,
    next: boolean,
  ) {
    fireSetAccountCollection(accountId, kind, url, next);
    // Reflect immediately; the echo re-reads the authoritative list.
    const list = kind === 'caldav' ? calCollections : cardCollections;
    const updated = list.map((c) => (c.url === url ? { ...c, assigned: next } : c));
    if (kind === 'caldav') calCollections = updated;
    else cardCollections = updated;
  }

  // ── AI settings (global config + per-account feature toggles) ──
  const AI_FEATURE_ROWS: { key: keyof AccountAiFeatures; labelKey: string }[] = [
    { key: 'junkFilter', labelKey: 'settings.aiJunkFilter' },
    { key: 'priorityDetect', labelKey: 'settings.aiPriorityDetect' },
    { key: 'replyDetect', labelKey: 'settings.aiReplyDetect' },
    { key: 'externalAccess', labelKey: 'settings.aiExternalAccess' },
  ];

  let aiForm = $state({
    enabled: false,
    baseUrl: '',
    apiKey: '',
    classifyModel: 'gpt-4o-mini',
    draftModel: 'gpt-4o-mini',
    maxTokens: 1024,
    temperature: 0.2,
    decisionBaseUrl: DEFAULT_DECISION_BASE_URL,
    decisionApiKey: '',
    decisionModel: 'jev-latest',
  });
  let decisionHasKey = $state(false);
  let decisionKeyDirty = $state(false);
  let showDecisionKey = $state(false);
  let decisionTesting = $state(false);
  let decisionTestResult = $state<string | null>(null);
  let decisionTestError = $state<string | null>(null);
  let decisionTestMissing = $state<string | null>(null);
  let aiTestMissing = $state<string | null>(null);
  let aiHasKey = $state(false);
  let aiKeyDirty = $state(false);
  let showAiKey = $state(false);
  let aiSaving = $state(false);
  let aiSaveError = $state<string | null>(null);
  let aiTesting = $state(false);
  let aiTestResult = $state<string | null>(null);
  let aiTestError = $state<string | null>(null);
  let aiFeaturesByAccount = $state<Record<string, AccountAiFeatures>>({});
  let aiFeatureBusy = $state<string | null>(null);

  // ── Sorting overview, read afresh each time the AI page opens; rules each time the Rules page opens ──
  let aiOverview = $state<AiOverview>({ status: null, recent: [] });
  let senderRules = $state<SenderRule[]>([]);
  $effect(() => {
    if (selectedTab !== 'ai') return;
    getAiOverview().then((o) => { aiOverview = o; }).catch(() => {});
  });
  $effect(() => {
    if (selectedTab !== 'rules') return;
    listSenderRules().then((r) => { senderRules = r; }).catch(() => {});
    void loadMailRules();
  });

  // ── Invitation replies: the moment the setting was switched on, '' when off ──
  const INVITE_REPLIES_KEY = 'invite_replies_since';
  let inviteRepliesSince = $state('');
  $effect(() => {
    if (selectedTab !== 'calendar') return;
    loadSetting(INVITE_REPLIES_KEY).then((v) => { inviteRepliesSince = v ?? ''; }).catch(() => {});
  });
  function toggleInviteReplies() {
    inviteRepliesSince = inviteRepliesSince ? '' : new Date().toISOString();
    fireSetSetting(INVITE_REPLIES_KEY, inviteRepliesSince);
  }

  // ── Per account: one-time codes (when switched on) and calendar suggestions (the target calendar
  // as "account|calendar"), each '' when off ──
  const codeExpiryKey = (accountId: string) => `ai_code_expiry_since:${accountId}`;
  const calendarSuggestKey = (accountId: string) => `ai_calendar_target:${accountId}`;
  let codeExpirySince = $state('');
  let calendarTarget = $state('');
  /** Switched on and waiting for a calendar: nothing is stored until one is chosen. */
  let calendarChoosing = $state(false);
  $effect(() => {
    const id = selectedAccountId;
    codeExpirySince = '';
    calendarTarget = '';
    calendarChoosing = false;
    if (!id) return;
    loadSetting(codeExpiryKey(id)).then((v) => { if (selectedAccountId === id) codeExpirySince = v ?? ''; }).catch(() => {});
    loadSetting(calendarSuggestKey(id)).then((v) => { if (selectedAccountId === id) calendarTarget = v ?? ''; }).catch(() => {});
  });
  function toggleCodeExpiry() {
    if (!selectedAccountId) return;
    codeExpirySince = codeExpirySince ? '' : new Date().toISOString();
    fireSetSetting(codeExpiryKey(selectedAccountId), codeExpirySince);
  }
  let calendarTargetOptions = $derived(calendarPickerOptions(
    accounts.flatMap((a) => a.calendarCategories.filter((c) => c.group !== 'other').map((c) => ({ ...c, accountId: a.id }))),
    accounts.length > 1 ? accounts.map((a) => ({ id: a.id, label: a.email, name: a.name, email: a.email, color: a.color, initials: a.initials })) : [],
    calendarTarget,
  ));
  function toggleCalendarSuggest() {
    if (calendarTarget || calendarChoosing) {
      calendarTarget = '';
      calendarChoosing = false;
      if (selectedAccountId) fireSetSetting(calendarSuggestKey(selectedAccountId), '');
    } else {
      calendarChoosing = true;
    }
  }
  function chooseCalendarTarget(v: unknown) {
    calendarTarget = String(v ?? '');
    calendarChoosing = !calendarTarget;
    if (selectedAccountId) fireSetSetting(calendarSuggestKey(selectedAccountId), calendarTarget);
  }

  // ── Mail rules ──
  let mailRules = $state<MailRule[]>([]);
  let rulesAiAvailable = $state(false);
  let ruleForm = $state<MailRule | null>(null);
  let ruleError = $state('');
  let ruleNote = $state('');
  const RESERVED_FOLDERS = ['inbox', 'deleted', 'junk', 'drafts', 'sent', 'outbox'];
  function blankRule(): MailRule {
    return { id: '', position: 0, enabled: true, accountId: '', name: '', fromContains: '', toContains: '', subjectContains: '', aiCriterion: '', action: 'move', targetFolder: '', markRead: false };
  }
  async function loadMailRules() {
    try {
      const r = await listMailRules();
      mailRules = r.rules;
      rulesAiAvailable = r.aiAvailable;
    } catch (e) {
      ruleError = String(e);
    }
  }
  function editRule(r: MailRule | null) {
    ruleError = '';
    ruleNote = '';
    ruleForm = r ? { ...r } : blankRule();
  }
  // "Create rule" from a message opens the form once, filled in.
  let draftUsed = false;
  $effect(() => {
    if (draftUsed || !ruleDraft || selectedTab !== 'rules') return;
    draftUsed = true;
    ruleForm = { ...blankRule(), ...ruleDraft };
  });
  // A rule for every account offers the folders of every account, each id once.
  let ruleFolderOptions = $derived.by(() => {
    const scope = ruleForm?.accountId ? accounts.filter((a) => a.id === ruleForm?.accountId) : accounts;
    const seen = new Set<string>();
    return scope.flatMap((a) => a.folders)
      .filter((f) => f.selectable !== false && !RESERVED_FOLDERS.includes(f.id) && !seen.has(f.id) && seen.add(f.id))
      .map((f) => ({ value: f.id, label: folderDisplayName(f) }));
  });
  function accountName(id: string): string {
    const a = accounts.find((x) => x.id === id);
    return a ? (a.alias || a.email) : t('rules.allAccounts');
  }
  function ruleSummary(r: MailRule): string {
    const when = [
      r.fromContains && t('rules.summaryFrom', { text: r.fromContains }),
      r.toContains && t('rules.summaryTo', { text: r.toContains }),
      r.subjectContains && t('rules.summarySubject', { text: r.subjectContains }),
      r.aiCriterion && `“${r.aiCriterion}”`,
    ].filter(Boolean).join(' · ');
    const folder = accounts.filter((a) => !r.accountId || a.id === r.accountId).flatMap((a) => a.folders).find((f) => f.id === r.targetFolder);
    const action = r.action === 'move' ? t('rules.summaryMove', { folder: folder ? folderDisplayName(folder) : r.targetFolder })
      : r.action === 'delete' ? t('rules.actionDelete') : t('rules.actionJunk');
    return `${when} → ${action}${r.markRead ? ' · ' + t('rules.markRead') : ''}`;
  }
  async function submitRule() {
    if (!ruleForm) return;
    ruleError = '';
    const r = ruleForm;
    const hasCriterion = [r.fromContains, r.toContains, r.subjectContains, rulesAiAvailable ? r.aiCriterion : ''].some((c) => c.trim());
    if (!hasCriterion) { ruleError = t('rules.needCriterion'); return; }
    if (r.action === 'move' && !r.targetFolder) { ruleError = t('rules.moveNeedsFolder'); return; }
    try {
      await saveMailRule({ ...r, aiCriterion: rulesAiAvailable ? r.aiCriterion.trim() : '' });
      ruleForm = null;
      await loadMailRules();
    } catch (e) {
      ruleError = String(e);
    }
  }
  async function dropMailRule(r: MailRule) {
    if (!(await ask(t('rules.removeConfirm')))) return;
    try { await removeMailRule(r.id); await loadMailRules(); } catch (e) { ruleError = String(e); }
  }
  async function moveRule(index: number, delta: number) {
    const ids = mailRules.map((r) => r.id);
    const j = index + delta;
    if (j < 0 || j >= ids.length) return;
    [ids[index], ids[j]] = [ids[j], ids[index]];
    try { await reorderMailRules(ids); await loadMailRules(); } catch (e) { ruleError = String(e); }
  }
  async function toggleRule(r: MailRule) {
    try { await setMailRuleEnabled(r.id, !r.enabled); await loadMailRules(); } catch (e) { ruleError = String(e); }
  }
  /** Count first, move only after a yes. */
  async function runRuleNow(r: MailRule) {
    ruleError = '';
    ruleNote = '';
    try {
      if (r.aiCriterion) ruleNote = t('rules.runAsking');
      const ids = await previewMailRule(r.id);
      ruleNote = '';
      if (ids.length === 0) { ruleNote = t('rules.runNone'); return; }
      if (!(await ask(t('rules.runConfirm', { count: ids.length })))) return;
      ruleNote = t('rules.runDone', { count: await runMailRule(r.id, ids) });
    } catch (e) {
      ruleError = String(e);
    }
  }
  async function dropSenderRule(id: string) {
    try {
      await removeSenderRule(id);
      senderRules = senderRules.filter((r) => r.id !== id);
    } catch (e) {
      aiSaveError = String(e);
    }
  }
  function ruleText(r: SenderRule): string {
    return [
      r.priority === 'priority' ? t('settings.ruleAlwaysPriority') : r.priority === 'regular' ? t('settings.ruleAlwaysRegular') : '',
      r.junk === 'junk' ? t('settings.ruleAlwaysJunk') : r.junk === 'not_junk' ? t('settings.ruleNeverJunk') : '',
    ].filter(Boolean).join(' · ');
  }
  function actionText(action: string): string {
    switch (action) {
      case 'junk': return t('settings.aiActionJunk');
      case 'priority': return t('settings.aiActionPriority');
      case 'regular': return t('settings.aiActionRegular');
      default: return t('settings.aiActionNone');
    }
  }
  function sourceText(source: string, folder: string): string {
    if (folder !== 'inbox') return folder === 'junk' ? t('settings.aiActionJunk') : '';
    switch (source) {
      case 'manual': return t('sorting.byHand');
      case 'sender_priority': case 'sender_regular': return t('settings.aiSourceSender');
      case 'ai_priority': case 'ai_regular': return t('settings.aiSourceAi');
      case '': return '';
      default: return t('settings.aiSourceRule');
    }
  }
  const whenText = (iso: string) => (iso ? new Date(iso).toLocaleString() : '');

  // Feature flags for the account currently open in the Accounts tab.
  let selectedAccountAiFeatures = $derived<AccountAiFeatures>(
    (selectedAccountId ? aiFeaturesByAccount[selectedAccountId] : undefined)
      ?? { junkFilter: false, priorityDetect: false, externalAccess: false, replyDetect: false }
  );

  async function loadAiSettings() {
    const cfg = await getAiConfig();
    if (cfg) {
      aiForm.enabled = cfg.enabled;
      aiForm.baseUrl = cfg.baseUrl;
      aiForm.classifyModel = cfg.classifyModel;
      aiForm.draftModel = cfg.draftModel;
      aiForm.maxTokens = cfg.maxTokens;
      aiForm.temperature = cfg.temperature;
      aiHasKey = cfg.hasKey;
      aiForm.apiKey = '';
      aiKeyDirty = false;
      aiForm.decisionBaseUrl = cfg.decisionBaseUrl || DEFAULT_DECISION_BASE_URL;
      aiForm.decisionModel = cfg.decisionModel || 'jev-latest';
      decisionHasKey = cfg.hasDecisionKey;
      aiForm.decisionApiKey = '';
      decisionKeyDirty = false;
    }
    const map: Record<string, AccountAiFeatures> = {};
    for (const a of accounts) {
      const f = await getAccountAiFeatures(a.id);
      if (f) map[a.id] = f;
    }
    aiFeaturesByAccount = map;
  }

  function aiConfigInput(): AiConfigInput {
    return {
      enabled: aiForm.enabled,
      baseUrl: aiForm.baseUrl.trim(),
      // Empty apiKey preserves the stored key unless the user typed a new one.
      apiKey: aiKeyDirty ? aiForm.apiKey : '',
      classifyModel: aiForm.classifyModel.trim(),
      draftModel: aiForm.draftModel.trim(),
      maxTokens: aiForm.maxTokens,
      temperature: aiForm.temperature,
      decisionBaseUrl: aiForm.decisionBaseUrl.trim(),
      decisionApiKey: decisionKeyDirty ? aiForm.decisionApiKey : '',
      decisionModel: aiForm.decisionModel.trim() || 'jev-latest',
    };
  }

  async function saveAiConfig() {
    aiSaving = true; aiSaveError = null;
    try {
      await fireSetAiConfig(aiConfigInput());
      // A save that changes a base URL's host drops its stored key, so the stored state is read back.
      const cfg = await getAiConfig();
      aiHasKey = cfg?.hasKey ?? (aiHasKey || (aiKeyDirty && !!aiForm.apiKey));
      decisionHasKey = cfg?.hasDecisionKey ?? (decisionHasKey || (decisionKeyDirty && !!aiForm.decisionApiKey));
      aiForm.apiKey = ''; aiKeyDirty = false;
      aiForm.decisionApiKey = ''; decisionKeyDirty = false;
      flashSaveSuccess();
    } catch (e) {
      aiSaveError = String(e);
    } finally {
      aiSaving = false;
    }
  }

  /** What a test still needs, named, or null when nothing is missing. */
  function missingFor(address: string, keyNeeded: boolean, model: string): string | null {
    if (!address.trim()) return t('settings.aiMissingAddress');
    if (keyNeeded) return t('settings.aiMissingKey');
    if (!model.trim()) return t('settings.aiMissingModel');
    return null;
  }

  async function testAiConfig() {
    aiTestResult = null; aiTestError = null;
    aiTestMissing = missingFor(aiForm.baseUrl, false, aiForm.classifyModel);
    if (aiTestMissing) return;
    aiTesting = true;
    try {
      await fireTestAiConfig(aiConfigInput());
      aiTestResult = t('settings.aiTestOk', { model: aiForm.classifyModel.trim() });
    } catch (e) {
      aiTestError = String(e);
    } finally {
      aiTesting = false;
    }
  }

  async function testDecisionConfig() {
    decisionTestResult = null; decisionTestError = null;
    decisionTestMissing = missingFor(aiForm.decisionBaseUrl, !decisionHasKey && !aiForm.decisionApiKey, aiForm.decisionModel);
    if (decisionTestMissing) return;
    decisionTesting = true;
    try {
      await fireTestDecisionConfig(aiConfigInput());
      decisionTestResult = t('settings.aiTestOk', { model: aiForm.decisionModel.trim() });
    } catch (e) {
      decisionTestError = String(e);
    } finally {
      decisionTesting = false;
    }
  }

  async function removeDecisionKey() {
    try {
      await invoke('remove_decision_key');
      decisionHasKey = false;
      aiForm.decisionApiKey = ''; decisionKeyDirty = false;
      decisionTestResult = null;
    } catch (e) {
      aiSaveError = String(e);
    }
  }

  async function toggleAiFeature(accountId: string, key: keyof AccountAiFeatures) {
    const cur: AccountAiFeatures = aiFeaturesByAccount[accountId]
      ?? { junkFilter: false, priorityDetect: false, externalAccess: false, replyDetect: false };
    const next: AccountAiFeatures = { ...cur, [key]: !cur[key] };
    aiFeaturesByAccount = { ...aiFeaturesByAccount, [accountId]: next };
    aiFeatureBusy = accountId;
    try {
      await fireSetAccountAiFeatures(accountId, next);
    } catch (e) {
      // Roll back on failure.
      aiFeaturesByAccount = { ...aiFeaturesByAccount, [accountId]: cur };
      console.error('set_account_ai_features failed:', e);
    } finally {
      aiFeatureBusy = null;
    }
  }

  // ── MCP agent server + app keys ──
  const DEFAULT_AGENT_BIND = '127.0.0.1:8765';
  let agentServerAddr = $state<string | null>(null);
  let agentBindAddr = $state(DEFAULT_AGENT_BIND);
  let agentBusy = $state(false);
  let agentError = $state<string | null>(null);
  let agentKeys = $state<AgentKeyInfo[]>([]);
  let newKeyLabel = $state('');
  // Plaintext of a just-generated key, shown once until dismissed.
  let revealedKey = $state<string | null>(null);

  async function loadAgentSettings() {
    agentServerAddr = await getAgentServerStatus();
    if (agentServerAddr) agentBindAddr = agentServerAddr;
    agentKeys = await listAgentKeys();
  }

  async function toggleAgentServer() {
    agentBusy = true; agentError = null;
    try {
      if (agentServerAddr) {
        await fireStopAgentServer();
        agentServerAddr = null;
      } else {
        agentServerAddr = await fireStartAgentServer(agentBindAddr.trim() || DEFAULT_AGENT_BIND);
        agentBindAddr = agentServerAddr;
      }
    } catch (e) {
      agentError = String(e);
    } finally {
      agentBusy = false;
    }
  }

  async function createAgentKey() {
    agentBusy = true; agentError = null;
    try {
      const { key } = await generateAgentKey(newKeyLabel.trim());
      revealedKey = key;
      newKeyLabel = '';
      agentKeys = await listAgentKeys();
    } catch (e) {
      agentError = String(e);
    } finally {
      agentBusy = false;
    }
  }

  async function removeAgentKey(id: string) {
    agentBusy = true; agentError = null;
    try {
      await revokeAgentKey(id);
      agentKeys = await listAgentKeys();
    } catch (e) {
      agentError = String(e);
    } finally {
      agentBusy = false;
    }
  }

  let appVersion = $state('');
  let updateChecking = $state(false);
  let updateOutcome = $state('');

  async function handleCheckForUpdate() {
    updateChecking = true;
    updateOutcome = await checkForUpdateNow();
    updateChecking = false;
  }

  onMount(() => {
    getVersion().then(v => { appVersion = v; }).catch(err => {
      console.error('Failed to read app version:', err);
    });
    loadAiSettings().catch((err) => console.error('Failed to load AI settings:', err));
    loadAgentSettings().catch((err) => console.error('Failed to load agent settings:', err));
    // Focus first nav item (General, or Accounts in requireAccount mode)
    setTimeout(() => {
      settingsPanelEl?.querySelector<HTMLButtonElement>('.settings-nav-item')?.focus();
    }, 0);

    // Trap Tab within the settings panel
    function trapTab(e: KeyboardEvent) {
      if (e.key !== 'Tab' || !settingsPanelEl) return;
      const focusable = Array.from(settingsPanelEl.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
      ));
      if (!focusable.length) { e.preventDefault(); return; }
      const first = focusable[0], last = focusable[focusable.length - 1];
      const active = document.activeElement;
      if (e.shiftKey) {
        if (!settingsPanelEl.contains(active) || active === first) { e.preventDefault(); last.focus(); }
      } else {
        if (!settingsPanelEl.contains(active) || active === last) { e.preventDefault(); first.focus(); }
      }
    }
    document.addEventListener('keydown', trapTab, true);
    return () => document.removeEventListener('keydown', trapTab, true);
  });
  // ── Settings sync across PCs ──
  let syncProfiles = $state<SyncProfile[]>([]);
  let syncBusy = $state(false);
  let syncError = $state('');
  let syncNote = $state('');
  let syncNew = $state({ name: '', passphrase: '', accountIds: [] as string[], carrier: '' });
  let syncOpenPass = $state('');
  /** The open dialogue for creating or joining a profile; null when none is open. */
  let syncDialog = $state<'create' | 'join' | null>(null);
  let showSyncPass = $state(false);
  /** Passphrases of profiles shown in clear, fetched when Show is pressed. */
  let shownSyncPass = $state<Record<string, string>>({});

  /** A profile's kept passphrase, or null with a note when this PC does not keep it. */
  async function keptSyncPassphrase(p: SyncProfile): Promise<string | null> {
    syncError = '';
    syncNote = '';
    try {
      const pass = await syncPassphrase(p.id);
      if (!pass) syncNote = t('settingsSync.passphraseNotKept', { open: t('settingsSync.open'), look: t('settingsSync.look') });
      return pass || null;
    } catch (e) {
      syncError = e instanceof Error ? e.message : String(e);
      return null;
    }
  }

  async function toggleSyncPassphrase(p: SyncProfile) {
    if (p.id in shownSyncPass) { const { [p.id]: _, ...rest } = shownSyncPass; shownSyncPass = rest; return; }
    const pass = await keptSyncPassphrase(p);
    if (pass) shownSyncPass = { ...shownSyncPass, [p.id]: pass };
  }

  async function copySyncPassphrase(p: SyncProfile) {
    const pass = await keptSyncPassphrase(p);
    if (pass) await copySyncText(pass);
  }

  // A message left in a closed dialogue does not move into the page banner.
  $effect(() => { if (!syncDialog) { syncError = ''; syncNote = ''; } });

  function openSyncDialog(kind: 'create' | 'join') {
    syncError = '';
    syncNote = '';
    showSyncPass = false;
    syncDialog = kind;
  }

  async function copySyncText(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      syncNote = t('settingsSync.copied');
    } catch (e) {
      syncError = String(e);
    }
  }
  let syncLookIn = $state('');
  const syncFree = $derived(accounts.filter((a) => !syncProfiles.some((p) => p.accountIds.includes(a.id))));
  const syncFileFilter = $derived([{ name: t('settingsSync.fileType'), extensions: ['smsync'] }]);

  $effect(() => {
    if (selectedTab === 'settings-sync') void listSyncProfiles().then((p) => { syncProfiles = p; }).catch(() => {});
  });

  function syncCarrierOptions(ids: string[]) {
    return [{ value: '', label: t('settingsSync.carrierOff') }, ...accounts.filter((a) => ids.includes(a.id)).map((a) => ({ value: a.id, label: t('settingsSync.carrierVia', { account: a.email }) }))];
  }

  /** The select's value for a profile carried by a file in a folder. */
  const SYNC_FOLDER = 'folder:';
  function syncProfileOptions(p: SyncProfile) {
    return [...syncCarrierOptions(p.accountIds), { value: SYNC_FOLDER, label: p.folder ? t('settingsSync.carrierFolder', { folder: p.folder }) : t('settingsSync.carrierFolderPick') }];
  }

  function chooseSyncCarrier(p: SyncProfile, v: string) {
    void syncAction(async () => {
      if (v !== SYNC_FOLDER) return setSyncCarrier(p.id, v);
      const folder = await dialogOpen({ directory: true, multiple: false });
      // No folder chosen: the select goes back to what is set.
      if (typeof folder !== 'string') { syncSelectReset++; return; }
      await setSyncFolder(p.id, folder);
      if (await runSettingsSync()) location.reload();
    });
  }
  let syncSelectReset = $state(0);

  function syncStatus(p: SyncProfile): string {
    if (p.lastError) return t('settingsSync.failed', { error: p.lastError.split('\n')[0] });
    if (!p.carrierAccountId && !p.folder) return t('settingsSync.autoOff');
    if (!p.lastSync) return t('settingsSync.neverSynced');
    const at = new Date(p.lastSync.replace(' ', 'T') + 'Z');
    const synced = t('settingsSync.lastSync', { time: `${formatShortDate(at)} ${formatTime(at)}` });
    if (!p.lastChange) return synced;
    const changedAt = new Date(p.lastChange);
    const time = `${formatShortDate(changedAt)} ${formatTime(changedAt)}`;
    const changed = p.lastChangePc
      ? t('settingsSync.lastChange', { time, pc: p.lastChangePc })
      : t('settingsSync.lastChangeNoPc', { time });
    return `${synced} · ${changed}`;
  }

  async function syncAction(work: () => Promise<void>) {
    syncBusy = true;
    syncError = '';
    syncNote = '';
    try {
      await work();
      syncProfiles = await listSyncProfiles();
    } catch (e) {
      syncError = e instanceof Error ? e.message : String(e);
    } finally {
      syncBusy = false;
    }
  }

  function handleCreateSyncProfile() {
    if (!syncNew.name.trim()) { syncError = t('settingsSync.nameMissing'); return; }
    if (!syncNew.passphrase) { syncError = t('settingsSync.passphraseMissing'); return; }
    if (syncNew.accountIds.length === 0) { syncError = t('settingsSync.accountsMissing'); return; }
    void syncAction(async () => {
      await createSyncProfile(syncNew.name.trim(),syncNew.passphrase, syncNew.accountIds, syncNew.carrier);
      syncNew = { name: '', passphrase: '', accountIds: [], carrier: '' };
      syncDialog = null;
      await runSettingsSync();
    });
  }

  function handleExportSyncProfile(p: SyncProfile) {
    void syncAction(async () => {
      const path = await dialogSave({ defaultPath: `${p.name || 'settings'}.smsync`, filters: syncFileFilter });
      if (path) await exportSyncProfile(p.id, path);
    });
  }

  // Another PC's settings replace what every view has loaded, so the window starts again.
  function handleImportSyncFile() {
    void syncAction(async () => {
      const path = await dialogOpen({ multiple: false, directory: false, filters: syncFileFilter });
      if (typeof path !== 'string') return;
      await importSyncFile(path, syncOpenPass);
      location.reload();
    });
  }

  function handleDiscoverSyncProfiles() {
    void syncAction(async () => {
      const names = await discoverSyncProfiles(syncLookIn, syncOpenPass);
      if (names.length === 0) { syncNote = t('settingsSync.noneOpened'); return; }
      location.reload();
    });
  }

  function handleSyncNow() {
    void syncAction(async () => { if (await runSettingsSync()) location.reload(); });
  }

  // A press inside the panel released over the backdrop still fires click on
  // the backdrop; only a press that starts there closes the dialogue.
  let backdropPressed = false;
</script>

          {#snippet eyeIcon(shown: boolean)}
            {#if shown}
              <svg width="16" height="16" viewBox="0 0 24 24"><path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/></svg>
            {:else}
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" /><circle cx="12" cy="12" r="3" /></svg>
            {/if}
          {/snippet}
          {#snippet copyIcon()}
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" /></svg>
          {/snippet}

{#snippet aiFeature(title: string, description: string, statement: string, on: boolean, disabled: boolean, toggle: () => void, extra?: Snippet)}
  <section class="settings-section">
    <h4 class="section-title"><span class="ai-mark">AI</span> {t(title)}</h4>
    <p class="dav-description">{t(description)}</p>
    <div class="detail-form">
      <div class="form-row toggle-row">
        <button type="button" class="toggle-switch" class:on aria-pressed={on} aria-label={t(title)} {disabled} onclick={toggle}>
          <span class="toggle-knob"></span>
        </button>
      </div>
      {@render extra?.()}
      <p class="dav-description"><strong>{t('settings.aiPrivacyLabel')}</strong> {t(statement)}</p>
    </div>
  </section>
{/snippet}

{#snippet calendarPicker()}
  <div class="form-row">
    <label class="form-label" for="calendar-suggest-target">{t('calendarSuggest.calendar')}</label>
    <Select id="calendar-suggest-target" value={calendarTarget} options={calendarTargetOptions} placeholder={t('calendarSuggest.chooseCalendar')} onchange={chooseCalendarTarget} />
  </div>
  {#if calendarChoosing}<p class="dav-description">{t('calendarSuggest.needsCalendar')}</p>{/if}
{/snippet}

<div class="settings-overlay" onmousedown={(e) => { backdropPressed = e.target === e.currentTarget; }} onclick={(e) => { if (backdropPressed && e.target === e.currentTarget) onClose(); }} role="presentation">
  <div class="settings-panel" bind:this={settingsPanelEl} onclick={(e) => e.stopPropagation()} onkeydown={handleSettingsKeydown} role="dialog" tabindex="-1">
    <!-- Left navigation -->
    <nav class="settings-nav">
      <h2 class="settings-nav-title">{requireAccount ? t('settings.setupAccount') : t('settings.settings')}</h2>
      {#if !requireAccount}
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'general'}
          tabindex="-1"
          onclick={() => { selectedTab = 'general'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24">
            <path fill="currentColor" d="M12.012 2.25c.734.008 1.465.093 2.182.253a.75.75 0 0 1 .582.649l.17 1.527a1.384 1.384 0 0 0 1.927 1.116l1.4-.615a.75.75 0 0 1 .85.174a9.8 9.8 0 0 1 2.205 3.792a.75.75 0 0 1-.272.825l-1.241.916a1.38 1.38 0 0 0 0 2.226l1.243.915a.75.75 0 0 1 .272.826a9.8 9.8 0 0 1-2.204 3.792a.75.75 0 0 1-.849.175l-1.406-.617a1.38 1.38 0 0 0-1.926 1.114l-.17 1.526a.75.75 0 0 1-.571.647a9.5 9.5 0 0 1-4.406 0a.75.75 0 0 1-.572-.647l-.169-1.524a1.382 1.382 0 0 0-1.925-1.11l-1.406.616a.75.75 0 0 1-.85-.175a9.8 9.8 0 0 1-2.203-3.796a.75.75 0 0 1 .272-.826l1.243-.916a1.38 1.38 0 0 0 0-2.226l-1.243-.914a.75.75 0 0 1-.272-.826a9.8 9.8 0 0 1 2.205-3.792a.75.75 0 0 1 .85-.174l1.4.615a1.387 1.387 0 0 0 1.93-1.118l.17-1.526a.75.75 0 0 1 .583-.65q1.074-.238 2.201-.252m0 1.5a9 9 0 0 0-1.354.117l-.11.977A2.886 2.886 0 0 1 6.526 7.17l-.899-.394A8.3 8.3 0 0 0 4.28 9.092l.797.587a2.88 2.88 0 0 1 .001 4.643l-.799.588c.32.842.776 1.626 1.348 2.322l.905-.397a2.882 2.882 0 0 1 4.017 2.318l.109.984c.89.15 1.799.15 2.688 0l.11-.984a2.88 2.88 0 0 1 4.018-2.322l.904.396a8.3 8.3 0 0 0 1.348-2.318l-.798-.588a2.88 2.88 0 0 1-.001-4.643l.797-.587a8.3 8.3 0 0 0-1.348-2.317l-.897.393a2.884 2.884 0 0 1-4.023-2.324l-.109-.976a9 9 0 0 0-1.334-.117M12 8.25a3.75 3.75 0 1 1 0 7.5a3.75 3.75 0 0 1 0-7.5m0 1.5a2.25 2.25 0 1 0 0 4.5a2.25 2.25 0 0 0 0-4.5"/>
          </svg>
          {t('settings.general')}
        </button>
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'mail'}
          tabindex="-1"
          onclick={() => { selectedTab = 'mail'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 7l9 6 9-6" />
          </svg>
          {t('settings.mail')}
        </button>
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'calendar'}
          tabindex="-1"
          onclick={() => { selectedTab = 'calendar'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <rect x="3" y="5" width="18" height="16" rx="2" /><path d="M3 10h18M8 3v4M16 3v4" />
          </svg>
          {t('calendar.calendarLabel')}
        </button>
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'localisation'}
          tabindex="-1"
          onclick={() => { selectedTab = 'localisation'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
          </svg>
          {t('settings.localisation')}
        </button>
      {/if}
      <button
        class="settings-nav-item"
        class:selected={selectedTab === 'accounts' && !selectedAccountId && !showAddForm}
        tabindex="-1"
        onclick={() => { selectedTab = 'accounts'; }}
      >
        <svg width="16" height="16" viewBox="0 0 24 24">
          <path fill="currentColor" d="M17.755 14a2.25 2.25 0 0 1 2.248 2.25v.575c0 .894-.32 1.759-.9 2.438c-1.57 1.833-3.957 2.738-7.103 2.738s-5.532-.905-7.098-2.74a3.75 3.75 0 0 1-.898-2.434v-.578A2.25 2.25 0 0 1 6.253 14zm0 1.5H6.252a.75.75 0 0 0-.75.75v.577c0 .535.192 1.053.54 1.46c1.253 1.469 3.22 2.214 5.957 2.214c2.739 0 4.706-.745 5.963-2.213a2.25 2.25 0 0 0 .54-1.463v-.576a.75.75 0 0 0-.748-.749M12 2.005a5 5 0 1 1 0 10a5 5 0 0 1 0-10m0 1.5a3.5 3.5 0 1 0 0 7a3.5 3.5 0 0 0 0-7"/>
        </svg>
        {t('settings.accounts')}
      </button>
      {#each accounts as account, idx (account.id)}
        <div
          class="settings-nav-account-row"
          class:selected={selectedTab === 'accounts' && selectedAccountId === account.id && !showAddForm}
        >
          <button
            class="settings-nav-account-item"
            tabindex="-1"
            onclick={() => { selectedTab = 'accounts'; selectAccount(account); }}
          >
            <span class="account-avatar-sm" style="background: {account.color}">
              {#if account.avatarUrl}
                <img class="account-avatar-sm-img" src={account.avatarUrl} alt={account.name} />
              {:else}
                {account.initials}
              {/if}
            </span>
            <div class="settings-nav-account-info">
              <span class="settings-nav-account-name">{account.name}</span>
              <span class="settings-nav-account-email">{account.email}</span>
            </div>
          </button>
          {#if accounts.length > 1}
            <div class="account-reorder">
              <button
                class="account-reorder-btn"
                tabindex="-1"
                disabled={idx === 0}
                onclick={() => moveAccount(account.id, -1)}
                data-tooltip={t('settings.moveUp')}
                data-tooltip-position="bottom-end"
                aria-label={t('settings.moveUp')}
              >
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="18 15 12 9 6 15" />
                </svg>
              </button>
              <button
                class="account-reorder-btn"
                tabindex="-1"
                disabled={idx === accounts.length - 1}
                onclick={() => moveAccount(account.id, 1)}
                data-tooltip={t('settings.moveDown')}
                data-tooltip-position="bottom-end"
                aria-label={t('settings.moveDown')}
              >
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="6 9 12 15 18 9" />
                </svg>
              </button>
            </div>
          {/if}
        </div>
      {/each}
      <button
        class="settings-nav-sub-item"
        class:selected={selectedTab === 'accounts' && showAddForm}
        tabindex="-1"
        onclick={openAddForm}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <line x1="12" y1="5" x2="12" y2="19" />
          <line x1="5" y1="12" x2="19" y2="12" />
        </svg>
        {t('settings.addAccount')}
      </button>
      {#if !requireAccount}
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'rules'}
          tabindex="-1"
          onclick={() => { selectedTab = 'rules'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M4 6h10M4 12h7M4 18h4M15 15l3 3 3-3M18 6v12" />
          </svg>
          {t('rules.title')}
        </button>
      {/if}
      {#if !requireAccount}
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'ai'}
          tabindex="-1"
          onclick={() => { selectedTab = 'ai'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24">
            <path fill="currentColor" d="M12 2a1 1 0 0 1 .94.66l1.2 3.25 3.25 1.2a1 1 0 0 1 0 1.88l-3.25 1.2-1.2 3.25a1 1 0 0 1-1.88 0l-1.2-3.25-3.25-1.2a1 1 0 0 1 0-1.88l3.25-1.2 1.2-3.25A1 1 0 0 1 12 2m6.5 11a.75.75 0 0 1 .7.49l.62 1.69 1.69.62a.75.75 0 0 1 0 1.4l-1.69.62-.62 1.69a.75.75 0 0 1-1.4 0l-.62-1.69-1.69-.62a.75.75 0 0 1 0-1.4l1.69-.62.62-1.69a.75.75 0 0 1 .7-.49"/>
          </svg>
          {t('settings.ai')}
        </button>
      {/if}
      {#if !requireAccount}
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'settings-sync'}
          tabindex="-1"
          onclick={() => { selectedTab = 'settings-sync'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M20 12a8 8 0 0 1-14.3 4.9M4 12a8 8 0 0 1 14.3-4.9"/><polyline points="19 3 19 7.5 14.5 7.5"/><polyline points="5 21 5 16.5 9.5 16.5"/>
          </svg>
          {t('settingsSync.title')}
        </button>
      {/if}
      {#if !requireAccount}
        <button
          class="settings-nav-item"
          class:selected={selectedTab === 'sync-server'}
          tabindex="-1"
          onclick={() => { selectedTab = 'sync-server'; }}
        >
          <svg width="16" height="16" viewBox="0 0 24 24">
            <path fill="currentColor" d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2m-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39"/>
          </svg>
          {t('settings.localSyncServer')}
        </button>
      {/if}
      {#if appVersion}
        <div class="settings-nav-footer">
          <img src={appLogo} alt="" width="20" height="20" />
          <span>{t('settings.version')} {appVersion}</span>
        </div>
      {/if}
    </nav>

    <!-- Right content -->
    <div class="settings-content">
      <div class="settings-content-header">
        <h3 class="settings-content-title">
          {#if selectedTab === 'general'}
            {t('settings.general')}
          {:else if selectedTab === 'mail'}
            {t('settings.mail')}
          {:else if selectedTab === 'calendar'}
            {t('calendar.calendarLabel')}
          {:else if selectedTab === 'localisation'}
            {t('settings.localisation')}
          {:else if selectedTab === 'sync-server'}
            {t('settings.localSyncServer')}
          {:else if selectedTab === 'rules'}
            {t('rules.title')}
          {:else if selectedTab === 'ai'}
            {t('settings.ai')}
          {:else if selectedTab === 'settings-sync'}
            {t('settingsSync.title')}
          {:else if showAddForm}
            {t('settings.addAccount')}
          {:else if selectedAccount}
            {selectedAccount.name}
          {:else}
            {t('settings.accounts')}
          {/if}
        </h3>
        <div class="settings-header-right">
          {#if selectedTab === 'accounts' && selectedAccount && !showAddForm}
            <button class="header-action-btn" class:header-action-success={saveSuccessLabel}
              data-tooltip="{saveSuccessLabel ?? (requireAccount ? t('settings.saveAndContinue') : t('settings.saveChanges'))} (Ctrl+S)"
              aria-label="{requireAccount ? t('settings.saveAndContinue') : t('settings.saveChanges')}"
              onclick={saveFromHeader}>
              {#if saveSuccessLabel}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="20 6 9 17 4 12"/>
                </svg>
              {:else}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/>
                  <polyline points="17 21 17 13 7 13 7 21"/>
                  <polyline points="7 3 7 8 15 8"/>
                </svg>
              {/if}
            </button>
            {#if selectedAccount && !showAddForm && accounts.length > 1}
              <button class="header-action-btn header-action-danger"
                data-tooltip="{t('settings.removeAccount')} (Ctrl+D)"
                aria-label={t('settings.removeAccount')}
                onclick={() => confirmDelete(selectedAccount!)}>
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2"/>
                </svg>
              </button>
            {/if}
          {:else if selectedTab === 'sync-server'}
            <button class="header-action-btn" class:header-action-success={saveSuccessLabel}
              data-tooltip="{saveSuccessLabel ?? t('settings.saveChanges')} (Ctrl+S)"
              aria-label={t('settings.saveChanges')}
              onclick={saveFromHeader}>
              {#if saveSuccessLabel}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="20 6 9 17 4 12"/>
                </svg>
              {:else}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/>
                  <polyline points="17 21 17 13 7 13 7 21"/>
                  <polyline points="7 3 7 8 15 8"/>
                </svg>
              {/if}
            </button>
            <button class="header-action-btn"
              data-tooltip="{davServerAddr ? t('settings.stop') : t('settings.start')} ({davServerAddr ? 'Alt+Shift+S' : 'Alt+S'})"
              aria-label={davServerAddr ? t('settings.stop') : t('settings.start')}
              onclick={toggleDavServer}>
              {#if davServerAddr}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
                  <rect x="6" y="6" width="12" height="12" rx="1.5"/>
                </svg>
              {:else}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
                  <path d="M8 5v14l11-7z"/>
                </svg>
              {/if}
            </button>
          {/if}
          <button class="close-btn" tabindex="-1" 
            onclick={onClose} 
            aria-label={requireAccount ? t('settings.cancelSetup') : t('settings.closeSettings')}
            data-tooltip={requireAccount ? t('settings.cancelSetup') : t('settings.closeSettings')}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <line x1="18" y1="6" x2="6" y2="18" />
              <line x1="6" y1="6" x2="18" y2="18" />
            </svg>
          </button>
        </div>
      </div>

      {#if pageNotice}
        <div class="settings-banner" class:notice={pageNotice.kind !== 'error'} role={pageNotice.kind === 'error' ? 'alert' : 'status'}>
          <p>{pageNotice.message}</p>
          {#if pageNotice.detail}
            <details class="settings-banner-details"><summary>{t('settings.details')}</summary><p>{pageNotice.detail}</p></details>
          {/if}
          {#if pageNotice.kind !== 'status'}
            <button class="settings-banner-dismiss" aria-label={t('common.close')} title={t('common.close')} onclick={clearPageNotices}>✕</button>
          {/if}
        </div>
      {/if}

      <div class="settings-content-body">
        {#snippet incomingFields()}
            {#if detectedProvider}
              <div class="autodiscover-note">{t('settings.providerDetected', { name: detectedProvider })}</div>
            {/if}
            {#if loginSiblings.length > 0}
              <p class="dav-description">
                {t('settings.sharedLoginWarning', { count: loginSiblings.length })}
              </p>
            {/if}
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settings.protocol')}</span>
                <div class="form-select">
                  <Select bind:value={accountForm.protocol} options={protocolOptions} onchange={onProtocolChange} />
                </div>
              </label>
              <label class="form-row">
                <span class="form-label">{t('settings.server')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.incomingServer} oninput={() => { propagateField(accountForm.incomingServer, 'incomingServer', 'smtpServer'); queueAutoDiscover(); }} placeholder={accountForm.protocol === 'imap' ? 'imap.example.com' : 'pop.example.com'} />
              </label>
              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.port')}</span>
                  <input autocomplete="off" class="form-input port-input" type="number" bind:value={accountForm.incomingPort} />
                </label>
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.security')}</span>
                  <div class="form-select">
                    <Select bind:value={accountForm.incomingSecurity} options={securityOptions} onchange={onIncomingSecurityChange} />
                  </div>
                </label>
              </div>
              {#if addressProblem(accountForm.incomingServer, accountForm.incomingPort)}
                <div class="autodiscover-note error" role="alert">{addressProblem(accountForm.incomingServer, accountForm.incomingPort)}</div>
              {/if}
              {#if accountForm.incomingSecurity === 'none'}
                <div class="autodiscover-note error" role="alert">{t('settings.unencryptedWarning')}</div>
              {/if}
              <label class="form-row">
                <span class="form-label">{t('settings.username')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.incomingUsername} oninput={() => { queueAutoDiscover(); propagateField(accountForm.incomingUsername, 'imap', 'smtpUsername', 'calDavUsername', 'cardDavUsername'); }} />
              </label>
              {#if autodiscoverState !== 'idle'}
                <div class="autodiscover-note" class:error={autodiscoverState === 'error'}>
                  {autodiscoverMessage}
                </div>
              {/if}
              <label class="form-row" style:display={googleFirst || hidesToken(accountForm.incomingPassword, accountForm.incomingServer) ? 'none' : null}>
                <span class="form-label">{t('settings.password')}</span>
                <div class="password-wrapper">
                  {#if showIncomingPassword}
                    <input autocomplete="off" class="form-input password-input" type="text" bind:value={accountForm.incomingPassword} oninput={() => propagateField(accountForm.incomingPassword, 'incomingPassword', 'smtpPassword')} />
                  {:else}
                    <input autocomplete="off" class="form-input password-input" type="password" bind:value={accountForm.incomingPassword} oninput={() => propagateField(accountForm.incomingPassword, 'incomingPassword', 'smtpPassword')} />
                  {/if}
                  <button 
                    class="password-toggle" 
                    type="button" 
                    onclick={() => showIncomingPassword = !showIncomingPassword} 
                    data-tooltip={showIncomingPassword ? t('settings.hidePassword') : t('settings.showPassword')}>
                    {#if showIncomingPassword}
                      <svg width="16" height="16" viewBox="0 0 24 24">
                        <path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/>
                      </svg>
                    {:else}
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" />
                        <circle cx="12" cy="12" r="3" />
                      </svg>
                    {/if}
                  </button>
                </div>
              </label>
              {#if gmailForm}
                {#if isGoogleToken(accountForm.incomingPassword)}
                  <div class="autodiscover-note">{t('settings.googleSignedIn')}</div>
                  <div>
                    <button class="btn btn-secondary btn-sm" onclick={useAppPasswordInstead}>{t('settings.googleUseAppPassword')}</button>
                  </div>
                {:else if googleFirst}
                  <div>
                    <button class="btn btn-primary btn-sm" onclick={signInWithGoogle} disabled={googleSigningIn}>
                      {googleSigningIn ? t('settings.googleSigningIn') : t('settings.googleSignIn')}
                    </button>
                  </div>
                  <div>
                    <button class="btn btn-secondary btn-sm" onclick={() => (appPasswordChosen = true)}>{t('settings.googleUseAppPassword')}</button>
                  </div>
                {:else}
                  {#if !googleAvailable}
                    <div class="autodiscover-note">{t('settings.googleNotInBuild')}</div>
                  {/if}
                  <div class="autodiscover-note">
                    {t('settings.gmailAppPassword')}
                    <a href={GMAIL_APP_PASSWORD_HELP} onclick={(e) => { e.preventDefault(); shellOpen(GMAIL_APP_PASSWORD_HELP).catch(() => window.open(GMAIL_APP_PASSWORD_HELP, '_blank', 'noopener,noreferrer')); }}>{t('settings.gmailAppPasswordLink')}</a>
                  </div>
                  {#if googleAvailable}
                    <div>
                      <button class="btn btn-secondary btn-sm" onclick={signInWithGoogle} disabled={googleSigningIn}>
                        {googleSigningIn ? t('settings.googleSigningIn') : t('settings.googleSignIn')}
                      </button>
                    </div>
                  {/if}
                {/if}
              {/if}
            </div>
        {/snippet}
        {#snippet outgoingFields()}
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settings.smtpServer')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.smtpServer} placeholder="smtp.example.com" />
              </label>
              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.port')}</span>
                  <input autocomplete="off" class="form-input port-input" type="number" bind:value={accountForm.smtpPort} />
                </label>
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.security')}</span>
                  <div class="form-select">
                    <Select bind:value={accountForm.smtpSecurity} options={securityOptions} onchange={onSmtpSecurityChange} />
                  </div>
                </label>
              </div>
              {#if addressProblem(accountForm.smtpServer, accountForm.smtpPort)}
                <div class="autodiscover-note error" role="alert">{addressProblem(accountForm.smtpServer, accountForm.smtpPort)}</div>
              {/if}
              {#if accountForm.smtpSecurity === 'none'}
                <div class="autodiscover-note error" role="alert">{t('settings.unencryptedWarning')}</div>
              {/if}
              <label class="form-row">
                <span class="form-label">{t('settings.username')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.smtpUsername} oninput={() => propagateField(accountForm.smtpUsername, 'smtp', 'calDavUsername', 'cardDavUsername')} />
              </label>
              <label class="form-row" style:display={googleFirst || hidesToken(accountForm.smtpPassword, accountForm.smtpServer) ? 'none' : null}>
                <span class="form-label">{t('settings.password')}</span>
                <div class="password-wrapper">
                  {#if showSmtpPassword}
                    <input autocomplete="off" class="form-input password-input" type="text" bind:value={accountForm.smtpPassword} />
                  {:else}
                    <input autocomplete="off" class="form-input password-input" type="password" bind:value={accountForm.smtpPassword} />
                  {/if}
                  <button class="password-toggle" type="button" onclick={() => showSmtpPassword = !showSmtpPassword} data-tooltip={showSmtpPassword ? t('settings.hidePassword') : t('settings.showPassword')}>
                    {#if showSmtpPassword}
                      <svg width="16" height="16" viewBox="0 0 24 24">
                        <path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/>
                      </svg>
                    {:else}
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" />
                        <circle cx="12" cy="12" r="3" />
                      </svg>
                    {/if}
                  </button>
                </div>
              </label>
            </div>
        {/snippet}
        {#snippet serverSections()}
          <section class="settings-section">
            <h4 class="section-title">{t('settings.incomingMailServer')}</h4>
            {@render incomingFields()}
          </section>
          <section class="settings-section">
            <h4 class="section-title">{t('settings.outgoingMailServer')}</h4>
            {@render outgoingFields()}
          </section>
        {/snippet}

        {#snippet sinceRow(value: string, set: (v: string) => void, label: string)}
          {@const since = parseSince(value)}
          <div class="form-row">
            <span class="form-label">{label}</span>
            <div class="regional-row">
              {#if since}
                <input autocomplete="off" class="form-input port-input" type="number" min="1" value={since.count} aria-label={label}
                  onchange={(e) => set(`${Math.max(1, Math.floor(Number(e.currentTarget.value)) || 1)} ${since.unit}`)} />
              {/if}
              <div class="form-select">
                <Select value={since?.unit ?? ''} ariaLabel={label}
                  options={[{ value: '', label: t('settings.sinceAll') }, ...SINCE_UNITS.map((u) => ({ value: u, label: t(`settings.since${u[0].toUpperCase()}${u.slice(1)}`) }))]}
                  onchange={(v) => set(v ? `${since?.count ?? 1} ${v}` : '')} />
              </div>
            </div>
          </div>
        {/snippet}
        {#snippet regionalRow(key: 'dateFormat' | 'hour12' | 'firstDay' | 'firstWeek', label: string)}
          <div class="form-row">
            <span class="form-label">{label}</span>
            <div class="regional-row">
              <div class="form-select">
                <Select
                  value={regionalOverrides()[key] ?? COMPUTER}
                  options={regionalLabels[key].options}
                  ariaLabel={label}
                  onchange={(v) => onRegionalChange(key, v)}
                />
              </div>
              <span class="storage-hint">{t('settings.computerSetting', { value: regionalLabels[key].computer })}</span>
            </div>
          </div>
        {/snippet}
        {#if selectedTab === 'general'}
          <div class="settings-tab-general">
          <!-- ── Appearance (theme + accent color) ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.appearance')}</h4>
            <div class="theme-picker">
              <button
                class="theme-option"
                class:selected={theme === 'light'}
                onclick={() => onChangeTheme('light')}
              >
                <div class="theme-preview light-preview">
                  <div class="tp-sidebar"></div>
                  <div class="tp-content">
                    <div class="tp-line"></div>
                    <div class="tp-line short"></div>
                  </div>
                </div>
                <span class="theme-label">{t('settings.light')}</span>
              </button>
              <button
                class="theme-option"
                class:selected={theme === 'dark'}
                onclick={() => onChangeTheme('dark')}
              >
                <div class="theme-preview dark-preview">
                  <div class="tp-sidebar"></div>
                  <div class="tp-content">
                    <div class="tp-line"></div>
                    <div class="tp-line short"></div>
                  </div>
                </div>
                <span class="theme-label">{t('settings.dark')}</span>
              </button>
              <button
                class="theme-option"
                class:selected={theme === 'system'}
                onclick={() => onChangeTheme('system')}
              >
                <div class="theme-preview system-preview">
                  <div class="system-half-light">
                    <div class="tp-sidebar"></div>
                    <div class="tp-content">
                      <div class="tp-line"></div>
                      <div class="tp-line short"></div>
                    </div>
                  </div>
                  <div class="system-half-dark">
                    <div class="tp-content">
                      <div class="tp-line"></div>
                      <div class="tp-line short"></div>
                    </div>
                  </div>
                </div>
                <span class="theme-label">{t('settings.system')}</span>
              </button>
            </div>

            <div class="settings-section-spacer"></div>
            
            <div class="accent-row">
              <span class="form-label">{t('settings.colorTheme')}</span>
              <button
                type="button"
                class="color-swatch-btn"
                style="background: {accentColour(accentColor)}"
                aria-label={t('settings.colorTheme')}
                aria-haspopup="true"
                aria-expanded={colorPickerOpen === 'accent'}
                onclick={(e) => openColorPicker('accent', e, 6, 'below')}
              ></button>
              {#if colorPickerOpen === 'accent'}
                <div class="color-picker-popup" style="top:{colorPickerPos.top}px;left:{colorPickerPos.left}px">
                  {#each PALETTE as hex (hex)}
                    <button
                      type="button"
                      class="color-picker-cell"
                      class:selected={accentColour(accentColor) === hex}
                      style="background: {hex}"
                      aria-label="{t('settings.colorTheme')} {hex}"
                      onclick={() => { onChangeAccentColor(hex); colorPickerOpen = null; }}
                    ></button>
                  {/each}
                </div>
              {/if}
            </div>
            <div class="form-row">
              <span class="form-label">{t('settings.font')}</span>
              <div class="form-select">
                <Select
                  value={fonts.choice}
                  options={[
                    { value: 'system', label: t('settings.fontSystem') },
                    { value: 'geist', label: 'Geist' },
                    { value: 'syne', label: t('settings.fontSyne') },
                  ]}
                  ariaLabel={t('settings.font')}
                  onchange={(v) => setFont(v as FontChoice)}
                />
              </div>
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('updates.title')}</h4>
            <div class="detail-form">
              <div class="form-row toggle-row">
                <button type="button" class="toggle-switch" class:on={updates.check} aria-pressed={updates.check}
                  aria-label={t('updates.check')} onclick={() => setCheckForUpdates(!updates.check)}>
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('updates.check')}</span>
              </div>
              <div class="form-row toggle-row">
                <button type="button" class="toggle-switch" class:on={updates.auto} aria-pressed={updates.auto}
                  aria-label={t('updates.installAutomatically')} disabled={!updates.check}
                  onclick={() => setInstallAutomatically(!updates.auto)}>
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('updates.installAutomatically')}</span>
              </div>
              <div class="form-row toggle-row">
                <button class="btn btn-secondary btn-sm" disabled={updateChecking} onclick={handleCheckForUpdate}>
                  {updateChecking ? t('updates.checking') : t('updates.checkNow')}
                </button>
                {#if updateOutcome}<span class="form-label">{updateOutcome}</span>{/if}
              </div>
            </div>
          </section>
          </div>

        {:else if selectedTab === 'mail'}
          <div class="settings-tab-general">
          <section class="settings-section">
            <h4 class="section-title">{t('settings.mail')}</h4>
            <div class="detail-form">
              {@render sinceRow(shownSince.mail, (v) => setShownSince('mail', v), t('settings.mailSince'))}
              <div class="form-row toggle-row">
                <button
                  type="button"
                  class="toggle-switch"
                  class:on={mailView.threaded}
                  aria-pressed={mailView.threaded}
                  aria-label={t('settings.threadView')}
                  onclick={() => setThreaded(!mailView.threaded)}
                >
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('settings.threadView')}</span>
              </div>
              <div class="form-row">
                <span class="form-label">{t('settings.conversationOrder')}</span>
                <div class="form-select">
                  <Select
                    value={mailView.order}
                    options={[
                      { value: 'newestFirst', label: t('settings.newestAtTop') },
                      { value: 'newestLast', label: t('settings.newestAtBottom') },
                    ]}
                    ariaLabel={t('settings.conversationOrder')}
                    onchange={(v) => setConversationOrder(v as ConversationOrder)}
                  />
                </div>
              </div>
              <div class="form-row">
                <span class="form-label">{t('sendDelay.delay')}</span>
                <div class="form-select">
                  <Select
                    value={String(sendDelay.seconds ?? 0)}
                    options={SEND_DELAY_CHOICES.map((s) => ({ value: String(s), label: s === 0 ? t('sendDelay.off') : t('sendDelay.seconds', { seconds: s }) }))}
                    ariaLabel={t('sendDelay.delay')}
                    onchange={(v) => setSendDelay(Number(v))}
                  />
                </div>
              </div>
            </div>
          </section>

          <CollapsibleSection title={t('settings.blockedTypes')} summary={t('settings.blockedTypesCount', { count: blockedTypes.list.length })}>
            {#snippet actions()}
              <button class="btn btn-secondary btn-sm" onclick={restoreBlockedTypes}>{t('settings.blockedTypesRestore')}</button>
            {/snippet}
            <div class="blocked-types">
              {#each blockedTypes.list as ext (ext)}
                <span class="blocked-type">.{ext}<button type="button" aria-label={t('common.remove')} title={t('common.remove')} onclick={() => removeBlockedType(ext)}>✕</button></span>
              {/each}
            </div>
            <div class="add-row">
              <input class="form-input" bind:value={newBlockedType} placeholder=".exe" aria-label={t('settings.blockedTypesAdd')}
                onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addBlockedType(); } }} />
              <button class="btn btn-primary btn-sm" onclick={addBlockedType} disabled={!newBlockedType.trim()}>{t('settings.blockedTypesAdd')}</button>
            </div>
          </CollapsibleSection>

          <CollapsibleSection title={t('settings.remoteImages')} summary={t('settings.remoteImagesCount', { count: remoteImages.senders.length + remoteImages.domains.length })}>
            <p class="dav-description">{t('settings.remoteImagesDesc')}</p>
            <div class="detail-form">
              {#if remoteImages.senders.length > 0 || remoteImages.domains.length > 0}
                <div class="dav-users-list">
                  {#each remoteImages.senders as sender (sender)}
                    <div class="dav-user-row">
                      <span class="dav-user-email">{sender}</span>
                      <span class="dav-user-account">{t('settings.remoteImagesSender')}</span>
                      <button class="btn btn-danger btn-sm" onclick={() => forgetSender(sender)}>{t('common.remove')}</button>
                    </div>
                  {/each}
                  {#each remoteImages.domains as domain (domain)}
                    <div class="dav-user-row">
                      <span class="dav-user-email">{domain}</span>
                      <span class="dav-user-account">{t('settings.remoteImagesDomain')}</span>
                      <button class="btn btn-danger btn-sm" onclick={() => forgetDomain(domain)}>{t('common.remove')}</button>
                    </div>
                  {/each}
                </div>
              {:else}
                <p class="dav-no-users">{t('settings.remoteImagesNone')}</p>
              {/if}
            </div>
          </CollapsibleSection>

          <!-- ── Storage (top section) ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.storage')}</h4>
            <p class="dav-description">{t('settings.storageDescription')}</p>

            {#if storageInfo}
              {@const info = storageInfo}
              {@const effectiveQuota = storageEditing
                ? storageDraftMB * 1024 * 1024
                : (info.quotaBytes ?? 0)}
              {@const total = Math.max(1, info.freeBytes + info.usedBytes)}
              {@const usedPct = (info.usedBytes / total) * 100}
              {@const reservedBytes = Math.max(0, effectiveQuota - info.usedBytes)}
              {@const reservedPct = (reservedBytes / total) * 100}
              {@const reservedEndPct = usedPct + reservedPct}
              {@const freeUnreservedBytes = Math.max(0, info.freeBytes - reservedBytes)}

              <div class="storage-layout">
                <div
                  class="storage-donut"
                  style="--used-pct: {usedPct}%; --reserved-end: {reservedEndPct}%;"
                  role="img"
                  aria-label="Storage breakdown"
                >
                  <div class="storage-donut-hole">
                    {#if info.quotaBytes != null || storageEditing}
                      <div class="storage-donut-value">{formatBytes(effectiveQuota)}</div>
                      <div class="storage-donut-label">{t('settings.storageLimit')}</div>
                    {:else}
                      <div class="storage-donut-label">{t('settings.storageNotSet')}</div>
                    {/if}
                  </div>
                </div>

                <div class="storage-legend">
                  <div class="legend-row">
                    <span class="legend-sw sw-used"></span>
                    <span>{t('settings.storageLegendUsed', { size: formatBytes(info.usedBytes) })}</span>
                  </div>
                  {#if reservedBytes > 0}
                    <div class="legend-row">
                      <span class="legend-sw sw-reserved"></span>
                      <span>{t('settings.storageLegendReserved', { size: formatBytes(reservedBytes) })}</span>
                    </div>
                  {/if}
                  <div class="legend-row">
                    <span class="legend-sw sw-free"></span>
                    <span>{t('settings.storageLegendFree', { size: formatBytes(freeUnreservedBytes) })}</span>
                  </div>
                </div>
              </div>

              {#if !storageEditing}
                <div class="storage-actions">
                  {#if info.canEnable}
                    <button class="btn btn-secondary" onclick={beginEditStorage}>
                      {info.quotaBytes != null ? t('settings.storageChange') : t('settings.storageSet')}
                    </button>
                  {:else}
                    <div class="autodiscover-note error">{t('settings.storageNotEnoughFree')}</div>
                  {/if}
                  {#if info.quotaBytes != null}
                    <button class="btn btn-danger" onclick={clearStorageQuota}>{t('settings.storageClear')}</button>
                  {/if}
                </div>
              {:else}
                <div class="detail-form">
                  <div class="storage-slider-row">
                    <input autocomplete="off"
                      class="storage-slider"
                      type="range"
                      min={bytesToMB(info.minQuotaBytes)}
                      max={bytesToMB(info.maxQuotaBytes)}
                      step="1"
                      bind:value={storageDraftMB}
                    />
                    <span class="storage-slider-readout">
                      <input autocomplete="off"
                        class="storage-readout-input"
                        type="number"
                        min={bytesToMB(info.minQuotaBytes)}
                        max={bytesToMB(info.maxQuotaBytes)}
                        step="1"
                        bind:value={storageDraftMB}
                        onblur={clampStorageDraft}
                        onkeydown={(e) => { if (e.key === 'Enter') { clampStorageDraft(); (e.currentTarget as HTMLInputElement).blur(); } }}
                      />
                      <span class="storage-readout-unit">MB</span>
                    </span>
                  </div>
                  <div class="storage-hint">
                    {t('settings.storageMaxHint', {
                      min: formatBytes(info.minQuotaBytes),
                      max: formatBytes(info.maxQuotaBytes),
                    })}
                  </div>
                  <div class="storage-actions">
                    <button class="btn btn-primary" onclick={saveStorageQuota}>{t('settings.storageSave')}</button>
                    <button class="btn" onclick={cancelEditStorage}>{t('settings.storageCancel')}</button>
                  </div>
                </div>
              {/if}
            {/if}
          </section>
          </div>

        {:else if selectedTab === 'calendar'}
          <div class="settings-tab-general">
          <section class="settings-section">
            <h4 class="section-title">{t('settings.calendarView')}</h4>
            <div class="detail-form">
              {@render regionalRow('firstDay', t('settings.firstDayOfWeek'))}
              {@render regionalRow('firstWeek', t('settings.firstWeekOfYear'))}
              {@render sinceRow(shownSince.calendar, (v) => setShownSince('calendar', v), t('settings.calendarSince'))}
              <div class="form-row toggle-row">
                <button
                  type="button"
                  class="toggle-switch"
                  class:on={regionalOverrides().showWeekNumbers}
                  aria-pressed={regionalOverrides().showWeekNumbers}
                  aria-label={t('settings.showWeekNumbers')}
                  onclick={() => setRegionalOverride('showWeekNumbers', !regionalOverrides().showWeekNumbers)}
                >
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('settings.showWeekNumbers')}</span>
              </div>
              <div class="form-row toggle-row">
                <button
                  type="button"
                  class="toggle-switch"
                  class:on={tasksInCalendar}
                  aria-pressed={tasksInCalendar}
                  aria-label={t('tasks.showInCalendar')}
                  onclick={() => onTasksInCalendarChange(!tasksInCalendar)}
                >
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('tasks.showInCalendar')}</span>
              </div>
              <div class="form-row toggle-row">
                <button type="button" class="toggle-switch" class:on={!!inviteRepliesSince} aria-pressed={!!inviteRepliesSince}
                  aria-label={t('settings.inviteReplies')} onclick={toggleInviteReplies}>
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('settings.inviteReplies')}</span>
              </div>
              <p class="dav-description">{t('settings.inviteRepliesDescription')}</p>
            </div>
          </section>
          </div>

        {:else if selectedTab === 'localisation'}
          <div class="settings-tab-general">
          <!-- ── Language Section ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.language')}</h4>
            <div class="language-picker">
              {#each Object.entries(languageNames) as [code, name] (code)}
                <button
                  class="language-option"
                  class:selected={locale === code}
                  onclick={() => onChangeLocale(code)}
                >
                  {name}
                </button>
              {/each}
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.dateAndTime')}</h4>
            <div class="detail-form">
              {@render regionalRow('dateFormat', t('settings.dateFormat'))}
              {@render regionalRow('hour12', t('settings.timeFormat'))}
            </div>
          </section>

          </div>

        {:else if selectedTab === 'sync-server'}
          <!-- ── Local Sync Server ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.server')}</h4>
            <p class="dav-description">{t('settings.serverDescription')}</p>

            <div class="dav-detail-form">
              <div class="dav-status-row">
                <span class="dav-status-badge" class:dav-running={!!davServerAddr}>
                  {davServerAddr ? t('settings.running', { addr: davServerAddr }) : t('settings.stopped')}
                </span>
              </div>

              {#if !davServerAddr}
                <label class="form-row">
                  <span class="form-label">{t('settings.bindAddress')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={davBindAddr} placeholder="127.0.0.1:5232" />
                </label>
              {/if}
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.authorizedUsers')}</h4>
            <p class="dav-description">{t('settings.authorizedUsersDesc')}</p>

            <div class="detail-form">
              {#if davUsers.length > 0 || pendingDavAdds.length > 0}
                <div class="dav-users-list">
                  {#each davUsers as [email, acctId]}
                    <div class="dav-user-row">
                      <span class="dav-user-email">{email}</span>
                      <span class="dav-user-account">{accounts.find(a => a.id === acctId)?.name ?? acctId}</span>
                      <button class="btn btn-danger btn-sm" onclick={() => handleRemoveDavUser(email)}>{t('common.remove')}</button>
                    </div>
                  {/each}
                  {#each pendingDavAdds as p (p.email)}
                    <div class="dav-user-row dav-user-pending">
                      <span class="dav-user-email">{p.email}</span>
                      <span class="dav-user-account">{accounts.find(a => a.id === p.acctId)?.name ?? p.acctId}</span>
                      <button class="btn btn-danger btn-sm" onclick={() => removePendingDavAdd(p.email)}>{t('common.remove')}</button>
                    </div>
                  {/each}
                </div>
              {:else}
                <p class="dav-no-users">{t('settings.noUsersConfigured')}</p>
              {/if}

              <div class="dav-add-user">
                <span class="form-label">{t('settings.addUser')}</span>
                <div class="dav-add-user-form">
                  <input autocomplete="off" class="form-input" type="email" bind:value={davNewEmail} placeholder="user@example.com" />
                  <div class="password-wrapper">
                    {#if showDavPassword}
                      <input autocomplete="off" class="form-input password-input" type="text" bind:value={davNewPassword} placeholder={t('settings.password')} />
                    {:else}
                      <input autocomplete="off" class="form-input password-input" type="password" bind:value={davNewPassword} placeholder={t('settings.password')} />
                    {/if}
                    <button class="password-toggle" type="button" onclick={() => showDavPassword = !showDavPassword} aria-label={showDavPassword ? t('settings.hidePassword') : t('settings.showPassword')}>
                      {#if showDavPassword}
                        <svg width="16" height="16" viewBox="0 0 24 24">
                          <path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/>
                        </svg>
                      {:else}
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" />
                          <circle cx="12" cy="12" r="3" />
                        </svg>
                      {/if}
                    </button>
                  </div>
                  <div class="form-select">
                    <Select bind:value={davNewAccountId} options={davAccountOptions} />
                  </div>
                  <button class="btn btn-primary btn-sm" onclick={handleAddDavUser} disabled={!davNewEmail || !davNewPassword || !davNewAccountId}>{t('common.add')}</button>
                </div>
              </div>
            </div>
          </section>

        {:else if selectedTab === 'settings-sync'}
          <section class="settings-section">
            <h4 class="section-title">{t('settingsSync.profiles')}</h4>
            <p class="dav-description">{t('settingsSync.description')}</p>
            <div class="detail-form">
              {#if syncProfiles.length === 0}
                <p class="dav-no-users">{t('settingsSync.noProfiles')}</p>
              {/if}
              {#each syncProfiles as p (p.id)}
                <div class="sync-profile">
                  <div class="dav-user-row">
                    <span class="dav-user-email">{p.name}</span>
                    <span class="dav-user-account">{syncStatus(p)}</span>
                    <button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={() => handleExportSyncProfile(p)}>{t('settingsSync.export')}</button>
                    <button class="btn btn-danger btn-sm" disabled={syncBusy} onclick={() => syncAction(() => forgetSyncProfile(p.id))}>{t('settingsSync.forget')}</button>
                  </div>
                  <span class="dav-description">{accounts.filter((a) => p.accountIds.includes(a.id)).map((a) => a.email).join(', ')}</span>
                  <label class="form-row">
                    <span class="form-label">{t('settingsSync.passphrase')}</span>
                    <div class="password-wrapper">
                      <input autocomplete="off" class="form-input password-input two-buttons" readonly type={p.id in shownSyncPass ? 'text' : 'password'} value={shownSyncPass[p.id] ?? ''} placeholder="••••••••" />
                      <button class="password-toggle password-copy" type="button" onclick={() => copySyncPassphrase(p)}
                        aria-label={t('settingsSync.copyPassphrase')} data-tooltip={t('settingsSync.copyPassphrase')} data-tooltip-position="bottom">{@render copyIcon()}</button>
                      <button class="password-toggle" type="button" onclick={() => toggleSyncPassphrase(p)}
                        aria-label={p.id in shownSyncPass ? t('settingsSync.hidePassphrase') : t('settingsSync.showPassphrase')}
                        data-tooltip={p.id in shownSyncPass ? t('settingsSync.hidePassphrase') : t('settingsSync.showPassphrase')} data-tooltip-position="bottom">{@render eyeIcon(p.id in shownSyncPass)}</button>
                    </div>
                  </label>
                  <label class="form-row">
                    <span class="form-label">{t('settingsSync.carrier')}</span>
                    <div class="form-select">
                      {#key syncSelectReset}
                        <Select value={p.folder ? SYNC_FOLDER : p.carrierAccountId} options={syncProfileOptions(p)} onchange={(v) => chooseSyncCarrier(p, String(v))} />
                      {/key}
                    </div>
                  </label>
                  {#if syncFree.length > 0}
                    <label class="form-row">
                      <span class="form-label">{t('settingsSync.addAccount')}</span>
                      <div class="form-select">
                        <Select value="" placeholder={t('settingsSync.addAccount')} options={syncFree.map((a) => ({ value: a.id, label: a.email }))} onchange={(v) => { if (v) void syncAction(() => addAccountToSyncProfile(p.id, String(v))); }} />
                      </div>
                    </label>
                  {/if}
                </div>
              {/each}
              {#if syncProfiles.some((p) => p.carrierAccountId || p.folder)}
                <div><button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={handleSyncNow}>{t('settingsSync.syncNow')}</button></div>
              {/if}
            </div>
          </section>

          <div class="form-row-inline">
            <button class="btn btn-primary btn-sm" disabled={syncBusy} onclick={() => openSyncDialog('create')}>{t('settingsSync.newProfile')}</button>
            <button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={() => openSyncDialog('join')}>{t('settingsSync.open')}</button>
          </div>

          <section class="settings-section sync-scope">
            {#each [['carriedTitle', 'carried'], ['notCarriedTitle', 'notCarried']] as [title, list] (title)}
              <div>
                <h4 class="section-title">{t(`settingsSync.${title}`)}</h4>
                <ul>{#each t(`settingsSync.${list}`).split('\n') as item (item)}<li>{item}</li>{/each}</ul>
              </div>
            {/each}
            <p class="dav-description">{t('settingsSync.fromServers')}</p>
          </section>

          {#snippet syncPassField(label: string, value: string, oninput: (v: string) => void)}
            <label class="form-row">
              <span class="form-label">{label}</span>
              <div class="password-wrapper">
                <input autocomplete="off" class="form-input password-input two-buttons" type={showSyncPass ? 'text' : 'password'} {value}
                  oninput={(e) => oninput((e.currentTarget as HTMLInputElement).value)} />
                <button class="password-toggle password-copy" type="button" disabled={!value} onclick={() => copySyncText(value)}
                  aria-label={t('settingsSync.copyPassphrase')} data-tooltip={t('settingsSync.copyPassphrase')} data-tooltip-position="bottom">{@render copyIcon()}</button>
                <button class="password-toggle" type="button" onclick={() => showSyncPass = !showSyncPass}
                  aria-label={showSyncPass ? t('settingsSync.hidePassphrase') : t('settingsSync.showPassphrase')}
                  data-tooltip={showSyncPass ? t('settingsSync.hidePassphrase') : t('settingsSync.showPassphrase')} data-tooltip-position="bottom">{@render eyeIcon(showSyncPass)}</button>
              </div>
            </label>
          {/snippet}

          {#if syncDialog}
          <div class="sync-dialog-overlay" role="presentation" onclick={(e) => { if (e.target === e.currentTarget && !syncBusy) syncDialog = null; }}>
          <div class="sync-dialog" role="dialog" aria-modal="true" aria-label={syncDialog === 'create' ? t('settingsSync.newProfile') : t('settingsSync.open')} tabindex="-1"
            onkeydown={(e) => { if (e.key === 'Escape' && !syncBusy) { e.stopPropagation(); syncDialog = null; } }}>
            <h4 class="section-title">{syncDialog === 'create' ? t('settingsSync.newProfile') : t('settingsSync.open')}</h4>
            {#if syncDialog === 'create'}
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settingsSync.name')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={syncNew.name} />
              </label>
              {@render syncPassField(t('settingsSync.passphrase'), syncNew.passphrase, (v) => syncNew.passphrase = v)}
              <p class="dav-description">{t('settingsSync.passphraseHint')}</p>
              <span class="form-label">{t('settingsSync.accounts')}</span>
              {#each syncFree as a (a.id)}
                <div class="form-row toggle-row">
                  <button type="button" class="toggle-switch" class:on={syncNew.accountIds.includes(a.id)} aria-pressed={syncNew.accountIds.includes(a.id)} aria-label={a.email}
                    onclick={() => {
                      const wasEmpty = syncNew.accountIds.length === 0;
                      syncNew.accountIds = syncNew.accountIds.includes(a.id) ? syncNew.accountIds.filter((x) => x !== a.id) : [...syncNew.accountIds, a.id];
                      if (wasEmpty) syncNew.carrier = a.id;
                      else if (syncNew.carrier === a.id && !syncNew.accountIds.includes(a.id)) syncNew.carrier = syncNew.accountIds[0] ?? '';
                    }}>
                    <span class="toggle-knob"></span>
                  </button>
                  <span class="form-label toggle-label">{a.email}</span>
                </div>
              {/each}
              <label class="form-row">
                <span class="form-label">{t('settingsSync.carrier')}</span>
                <div class="form-select">
                  <Select bind:value={syncNew.carrier} options={syncCarrierOptions(syncNew.accountIds)} />
                </div>
              </label>
              <div class="form-row-inline">
                <button class="btn btn-primary btn-sm" onclick={handleCreateSyncProfile}
                  disabled={syncBusy}>{t('settingsSync.create')}</button>
                <button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={() => syncDialog = null}>{t('common.cancel')}</button>
              </div>
            </div>
            {:else}
            <p class="dav-description">{t('settingsSync.openHint')}</p>
            <div class="detail-form">
              {@render syncPassField(t('settingsSync.passphrase'), syncOpenPass, (v) => syncOpenPass = v)}
              <p class="dav-description">{t('settingsSync.passphraseHint')}</p>
              <label class="form-row">
                <span class="form-label">{t('settingsSync.lookIn')}</span>
                <div class="form-select">
                  <Select bind:value={syncLookIn} placeholder={t('settingsSync.lookIn')} options={accounts.map((a) => ({ value: a.id, label: a.email }))} />
                </div>
              </label>
              <div class="form-row-inline">
                <button class="btn btn-primary btn-sm" disabled={syncBusy || !syncOpenPass || !syncLookIn} onclick={handleDiscoverSyncProfiles}>{t('settingsSync.look')}</button>
                <button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={handleImportSyncFile}>{t('settingsSync.importFile')}</button>
                <button class="btn btn-secondary btn-sm" disabled={syncBusy} onclick={() => syncDialog = null}>{t('common.cancel')}</button>
              </div>
            </div>
            {/if}
            {#if syncBusy}<div class="autodiscover-note">{t('settingsSync.working')}</div>{/if}
            {#if syncError || syncNote}<p class="sync-dialog-message" class:error={!!syncError} role={syncError ? 'alert' : 'status'}>{syncError || syncNote}</p>{/if}
          </div>
          </div>
          {:else}
          {#if syncBusy}<div class="autodiscover-note">{t('settingsSync.working')}</div>{/if}
          {/if}

        {:else if selectedTab === 'rules'}
          <!-- ── Rules: the owner's mail rules, then the sender rules learned from moves ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('rules.mailRules')}</h4>
            <p class="dav-description">{t('rules.description')}</p>
            {#if ruleError}<div class="autodiscover-note error">{ruleError}</div>{/if}
            {#if ruleNote}<div class="autodiscover-note">{ruleNote}</div>{/if}
            {#if ruleForm}
              {@const f = ruleForm}
              <div class="detail-form rule-form">
                <label class="form-row">
                  <span class="form-label">{t('rules.name')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={f.name} />
                </label>
                <div class="form-row">
                  <span class="form-label">{t('rules.account')}</span>
                  <Select bind:value={f.accountId} ariaLabel={t('rules.account')}
                    options={[{ value: '', label: t('rules.allAccounts') }, ...accounts.map((a) => ({ value: a.id, label: a.alias || a.email }))]}
                    onchange={() => { f.targetFolder = ''; }} />
                </div>
                <label class="form-row">
                  <span class="form-label">{t('rules.fromContains')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={f.fromContains} />
                </label>
                <label class="form-row">
                  <span class="form-label">{t('rules.toContains')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={f.toContains} />
                </label>
                <label class="form-row">
                  <span class="form-label">{t('rules.subjectContains')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={f.subjectContains} />
                </label>
                {#if rulesAiAvailable}
                  <label class="form-row">
                    <span class="form-label"><span class="ai-mark">AI</span> {t('rules.plainWords')}</span>
                    <input autocomplete="off" class="form-input" type="text" bind:value={f.aiCriterion} placeholder={t('rules.plainWordsPlaceholder')} />
                  </label>
                  {#if f.aiCriterion.trim()}
                    <p class="dav-description"><strong>{t('settings.aiPrivacyLabel')}</strong> {t('rules.aiStatement')}</p>
                  {/if}
                {/if}
                <div class="form-row">
                  <span class="form-label">{t('rules.action')}</span>
                  <Select bind:value={f.action} ariaLabel={t('rules.action')}
                    options={[{ value: 'move', label: t('rules.actionMove') }, { value: 'delete', label: t('rules.actionDelete') }, { value: 'junk', label: t('rules.actionJunk') }]} />
                </div>
                {#if f.action === 'move'}
                  <div class="form-row">
                    <span class="form-label">{t('rules.folder')}</span>
                    <Select bind:value={f.targetFolder} ariaLabel={t('rules.folder')} placeholder={t('rules.chooseFolder')} options={ruleFolderOptions} />
                  </div>
                  {#if !f.accountId}<p class="dav-description">{t('rules.moveEveryAccount')}</p>{/if}
                {/if}
                <label class="form-row toggle-row">
                  <input type="checkbox" bind:checked={f.markRead} />
                  <span class="form-label toggle-label">{t('rules.markRead')}</span>
                </label>
                <div class="form-actions">
                  <button class="btn btn-secondary btn-sm" onclick={() => { ruleForm = null; ruleError = ''; }}>{t('common.cancel')}</button>
                  <button class="btn btn-primary btn-sm" onclick={submitRule}>{t('common.save')}</button>
                </div>
              </div>
            {:else}
              <div class="form-actions" style="justify-content:flex-start">
                <button class="btn btn-secondary btn-sm" onclick={() => editRule(null)}>{t('rules.newRule')}</button>
              </div>
            {/if}
            {#if mailRules.length === 0}
              <p class="dav-description">{t('rules.none')}</p>
            {:else}
              {#each mailRules as r, i (r.id)}
                <div class="ai-recent-row rule-row" class:rule-off={!r.enabled}>
                  <button type="button" class="toggle-switch" class:on={r.enabled} aria-pressed={r.enabled} aria-label={t('rules.enabled')} onclick={() => toggleRule(r)}>
                    <span class="toggle-knob"></span>
                  </button>
                  <span class="ai-recent-sender">{#if r.aiCriterion}<span class="ai-mark" data-tooltip={t('rules.aiMarkTooltip')}>AI</span> {/if}{r.name || ruleSummary(r)}</span>
                  <span class="ai-recent-subject">{r.name ? ruleSummary(r) : ''}</span>
                  <span class="ai-recent-source">{accountName(r.accountId)}</span>
                  <button class="account-reorder-btn" disabled={i === 0} onclick={() => moveRule(i, -1)} aria-label={t('settings.moveUp')} data-tooltip={t('settings.moveUp')}>↑</button>
                  <button class="account-reorder-btn" disabled={i === mailRules.length - 1} onclick={() => moveRule(i, 1)} aria-label={t('settings.moveDown')} data-tooltip={t('settings.moveDown')}>↓</button>
                  <button class="btn btn-secondary btn-sm" disabled={!!r.aiCriterion && !rulesAiAvailable} data-tooltip={r.aiCriterion ? t('rules.runNowAi') : t('rules.runNowTooltip')} onclick={() => runRuleNow(r)}>{t('rules.runNow')}</button>
                  <button class="btn btn-secondary btn-sm" onclick={() => editRule(r)}>{t('rules.edit')}</button>
                  <button class="btn btn-secondary btn-sm" onclick={() => dropMailRule(r)}>{t('common.remove')}</button>
                </div>
              {/each}
            {/if}
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.senderRules')}</h4>
            <p class="dav-description">{t('rules.senderRulesDesc')}</p>
            {#if senderRules.length === 0}
              <p class="dav-description">{t('settings.senderRulesNone')}</p>
            {:else}
              {#each senderRules as r (r.id)}
                <div class="ai-recent-row">
                  <span class="ai-recent-sender">{r.sender}</span>
                  <span class="ai-recent-subject">{ruleText(r)}</span>
                  <span class="ai-recent-source">{r.accountEmail}</span>
                  <button class="btn btn-secondary btn-sm" onclick={() => dropSenderRule(r.id)}>{t('common.remove')}</button>
                </div>
              {/each}
            {/if}
          </section>

        {:else if selectedTab === 'ai'}
          <!-- ── AI / Agent ── -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.aiFeatures')}</h4>
            <p class="dav-description">{t('settings.aiFeaturesDesc')}</p>
            <div class="detail-form">
              <div class="form-row toggle-row">
                <button type="button" class="toggle-switch" class:on={aiForm.enabled} aria-pressed={aiForm.enabled} aria-label={t('settings.aiEnable')} onclick={() => aiForm.enabled = !aiForm.enabled}>
                  <span class="toggle-knob"></span>
                </button>
                <span class="form-label toggle-label">{t('settings.aiEnable')}</span>
              </div>
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.aiModelApi')}</h4>
            <p class="dav-description">{t('settings.aiModelApiDesc')}</p>
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settings.aiBaseUrl')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={aiForm.baseUrl} />
              </label>
              <label class="form-row">
                <span class="form-label">{t('settings.aiApiKey')} {#if aiHasKey && !aiKeyDirty}<span class="dav-user-account">{t('settings.aiKeyStored')}</span>{/if}</span>
                <div class="password-wrapper">
                  {#if showAiKey}
                    <input autocomplete="off" class="form-input password-input" type="text" bind:value={aiForm.apiKey} oninput={() => aiKeyDirty = true} placeholder={aiHasKey ? '••••••••' : t('settings.aiKeyPlaceholder')} />
                  {:else}
                    <input autocomplete="off" class="form-input password-input" type="password" bind:value={aiForm.apiKey} oninput={() => aiKeyDirty = true} placeholder={aiHasKey ? '••••••••' : t('settings.aiKeyPlaceholder')} />
                  {/if}
                  <button class="password-toggle" type="button" onclick={() => showAiKey = !showAiKey} aria-label={showAiKey ? t('settings.hidePassword') : t('settings.showPassword')}>
                    {#if showAiKey}
                      <svg width="16" height="16" viewBox="0 0 24 24"><path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/></svg>
                    {:else}
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" /><circle cx="12" cy="12" r="3" /></svg>
                    {/if}
                  </button>
                </div>
              </label>
              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.aiClassifyModel')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={aiForm.classifyModel} />
                </label>
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.aiDraftModel')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={aiForm.draftModel} />
                </label>
              </div>
              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.aiMaxTokens')}</span>
                  <input autocomplete="off" class="form-input port-input" type="number" bind:value={aiForm.maxTokens} />
                </label>
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.aiTemperature')}</span>
                  <input autocomplete="off" class="form-input port-input" type="number" step="0.1" min="0" max="2" bind:value={aiForm.temperature} />
                </label>
              </div>
              {#if aiTestMissing}<div class="autodiscover-note error">{aiTestMissing}</div>{/if}
              {#if aiTestError}<div class="autodiscover-note error">{t('settings.aiTestFailed')} {aiTestError}</div>{/if}
              {#if aiTestResult}<div class="autodiscover-note">{aiTestResult}</div>{/if}
              <div class="form-actions">
                <button class="btn btn-secondary btn-sm" onclick={testAiConfig} disabled={aiTesting}>{aiTesting ? t('settings.aiTesting') : t('settings.aiTest')}</button>
              </div>
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.aiDecisionApi')}</h4>
            <p class="dav-description">{t('settings.aiDecisionApiDesc')}</p>
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settings.aiBaseUrl')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={aiForm.decisionBaseUrl} />
              </label>
              <label class="form-row">
                <span class="form-label">{t('settings.aiApiKey')} {#if decisionHasKey && !decisionKeyDirty}<span class="dav-user-account">{t('settings.aiKeyStored')}</span>{/if}</span>
                <div class="password-wrapper">
                  {#if showDecisionKey}
                    <input autocomplete="off" class="form-input password-input" type="text" bind:value={aiForm.decisionApiKey} oninput={() => decisionKeyDirty = true} placeholder={decisionHasKey ? '••••••••' : t('settings.aiDecisionKeyPlaceholder')} />
                  {:else}
                    <input autocomplete="off" class="form-input password-input" type="password" bind:value={aiForm.decisionApiKey} oninput={() => decisionKeyDirty = true} placeholder={decisionHasKey ? '••••••••' : t('settings.aiDecisionKeyPlaceholder')} />
                  {/if}
                  <button class="password-toggle" type="button" onclick={() => showDecisionKey = !showDecisionKey} aria-label={showDecisionKey ? t('settings.hidePassword') : t('settings.showPassword')}>
                    {#if showDecisionKey}
                      <svg width="16" height="16" viewBox="0 0 24 24"><path fill="currentColor" d="m9.343 18.782l-1.932-.518l.787-2.939a11 11 0 0 1-3.237-1.872l-2.153 2.154l-1.414-1.414l2.153-2.154a10.96 10.96 0 0 1-2.371-5.07l1.968-.359a9.002 9.002 0 0 0 17.713 0l1.968.358a10.96 10.96 0 0 1-2.372 5.071l2.154 2.154l-1.414 1.414l-2.154-2.154a11 11 0 0 1-3.237 1.872l.788 2.94l-1.932.517l-.788-2.94a11 11 0 0 1-3.74 0z"/></svg>
                    {:else}
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" /><circle cx="12" cy="12" r="3" /></svg>
                    {/if}
                  </button>
                </div>
              </label>
              {#if decisionHasKey && !decisionKeyDirty}
                <div class="form-row-inline"><button type="button" class="btn btn-secondary btn-sm" onclick={removeDecisionKey}>{t('settings.aiRemoveKey')}</button></div>
              {/if}
              <label class="form-row">
                <span class="form-label">{t('settings.aiDecisionModel')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={aiForm.decisionModel} />
              </label>
              {#if decisionTestMissing}<div class="autodiscover-note error">{decisionTestMissing}</div>{/if}
              {#if decisionTestError}<div class="autodiscover-note error">{t('settings.aiTestFailed')} {decisionTestError}</div>{/if}
              {#if decisionTestResult}<div class="autodiscover-note">{decisionTestResult}</div>{/if}
              <div class="form-actions">
                <button class="btn btn-secondary btn-sm" onclick={testDecisionConfig} disabled={decisionTesting}>{decisionTesting ? t('settings.aiTesting') : t('settings.aiTest')}</button>
              </div>

              <p class="dav-description" style="margin-top:8px"><strong>{t('settings.aiPrivacyLabel')}</strong> {t('settings.aiPrivacyBody')}</p>
              <div class="form-actions">
                <button class="btn btn-primary btn-sm" onclick={saveAiConfig} disabled={aiSaving}>{aiSaving ? t('settings.aiSaving') : t('settings.aiSave')}</button>
              </div>
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.agentApi')}</h4>
            <p class="dav-description">{t('settings.agentApiDesc')}</p>
            <div class="detail-form">
              <div class="form-row-inline" style="align-items:flex-end">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.agentBindAddr')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={agentBindAddr} placeholder={DEFAULT_AGENT_BIND} disabled={!!agentServerAddr} />
                </label>
                <button class="btn btn-sm" class:btn-secondary={!agentServerAddr} class:btn-danger={!!agentServerAddr} onclick={toggleAgentServer} disabled={agentBusy}>
                  {agentServerAddr ? t('settings.agentStop') : t('settings.agentStart')}
                </button>
              </div>
              {#if agentServerAddr}
                <div class="autodiscover-note">{t('settings.agentRunning')} <code>http://{agentServerAddr}</code></div>
              {:else}
                <p class="dav-description">{t('settings.agentStopped')}</p>
              {/if}

              <h4 class="section-title" style="margin-top:18px">{t('settings.agentKeys')}</h4>
              <p class="dav-description">{t('settings.agentKeysDesc')}</p>

              {#if revealedKey}
                <div class="autodiscover-note">
                  <strong>{t('settings.agentKeyOnce')}</strong>
                  <div style="word-break:break-all;margin-top:4px"><code>{revealedKey}</code></div>
                  <button class="btn btn-secondary btn-sm" style="margin-top:6px" onclick={() => revealedKey = null}>{t('common.done')}</button>
                </div>
              {/if}

              <div class="form-row-inline" style="align-items:flex-end">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.agentKeyLabel')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={newKeyLabel} placeholder={t('settings.agentKeyLabelPlaceholder')} />
                </label>
                <button class="btn btn-primary btn-sm" onclick={createAgentKey} disabled={agentBusy}>{t('settings.agentKeyGenerate')}</button>
              </div>

              {#if agentKeys.length === 0}
                <p class="dav-no-users">{t('settings.agentNoKeys')}</p>
              {:else}
                {#each agentKeys as key (key.id)}
                  <div class="dav-user-row">
                    <div class="dav-user-info">
                      <span class="dav-user-email">{key.label || t('settings.agentKeyUnlabeled')}</span>
                      <span class="dav-user-account">{key.lastUsedAt ? `${t('settings.agentKeyLastUsed')} ${key.lastUsedAt}` : t('settings.agentKeyNeverUsed')}</span>
                    </div>
                    <button class="btn btn-danger btn-sm" onclick={() => removeAgentKey(key.id)} disabled={agentBusy}>{t('settings.agentKeyRevoke')}</button>
                  </div>
                {/each}
              {/if}
              <p class="dav-description" style="margin-top:8px">{t('settings.agentAccessNote')}</p>
            </div>
          </section>

          <section class="settings-section">
            <h4 class="section-title">{t('settings.aiOverview')}</h4>
            {#if aiOverview.status}
              {@const s = aiOverview.status}
              <p class="dav-description">{t('settings.aiLastRun', { time: whenText(s.ranAt), judged: s.judged, failed: s.failed })}</p>
              {#if s.lastError}
                <p class="dav-description">{t('settings.aiLastError', { time: whenText(s.lastErrorAt), error: s.lastError })}</p>
              {/if}
            {:else}
              <p class="dav-description">{t('settings.aiNoRunYet')}</p>
            {/if}
            <h4 class="section-title" style="margin-top:18px">{t('settings.aiRecentDecisions')}</h4>
            {#if aiOverview.recent.length === 0}
              <p class="dav-description">{t('settings.aiNoDecisions')}</p>
            {:else}
              <div class="ai-recent">
                {#each aiOverview.recent as d, i (i)}
                  <div class="ai-recent-row">
                    <span class="ai-recent-time">{whenText(d.classifiedAt)}</span>
                    <span class="ai-recent-sender">{d.sender}</span>
                    <span class="ai-recent-subject">{d.subject}</span>
                    <span>{actionText(d.action)}</span>
                    <span class="ai-recent-source">{sourceText(d.source, d.folder)}</span>
                    <span class="ai-recent-source">{d.model}</span>
                  </div>
                {/each}
              </div>
            {/if}
          </section>

        {:else if showAddForm}
          <!-- ── Adding an account: the address, then only what signing in needs, then the name ── -->
          <section class="settings-section">
            <div class="detail-form">
              {#if addStep === 'address'}
                <label class="form-row">
                  <span class="form-label">{t('settings.emailAddress')}</span>
                  <input use:focusOnMount autocomplete="off" class="form-input" type="email" bind:value={accountForm.email} onkeydown={(e) => e.key === 'Enter' && advanceAdd()} />
                </label>
              {:else}
                <div class="add-address">
                  <span>{accountForm.email}</span>
                  {#if addStep === 'login'}
                    <button type="button" class="link-btn" onclick={() => { addStep = 'address'; addServers = false; accountFormError = ''; }}>{t('settings.changeAddress')}</button>
                  {/if}
                </div>
                {#if addStep === 'name'}
                  <label class="form-row">
                    <span class="form-label">{t('settings.name')}</span>
                    <input use:focusOnMount autocomplete="off" class="form-input" type="text" bind:value={addName} onkeydown={(e) => e.key === 'Enter' && advanceAdd()} />
                  </label>
                {:else if !addServers && !googleFirst}
                  <label class="form-row">
                    <span class="form-label">{t('settings.password')}</span>
                    <div class="password-wrapper">
                      <input use:focusOnMount autocomplete="off" class="form-input password-input" type={showIncomingPassword ? 'text' : 'password'} bind:value={accountForm.incomingPassword}
                        oninput={() => propagateField(accountForm.incomingPassword, 'incomingPassword', 'smtpPassword')} onkeydown={(e) => e.key === 'Enter' && advanceAdd()} />
                      <button class="password-toggle" type="button" onclick={() => showIncomingPassword = !showIncomingPassword} aria-label={showIncomingPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip={showIncomingPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip-position="bottom">{@render eyeIcon(showIncomingPassword)}</button>
                    </div>
                  </label>
                  {#if gmailForm}
                    <div class="autodiscover-note">
                      {t('settings.gmailAppPassword')}
                      <a href={GMAIL_APP_PASSWORD_HELP} onclick={(e) => { e.preventDefault(); shellOpen(GMAIL_APP_PASSWORD_HELP).catch(() => window.open(GMAIL_APP_PASSWORD_HELP, '_blank', 'noopener,noreferrer')); }}>{t('settings.gmailAppPasswordLink')}</a>
                    </div>
                  {/if}
                {/if}
              {/if}
            </div>
          </section>
          {#if addStep === 'login' && addServers}
            {@render serverSections()}
          {/if}
          <section class="settings-section">
            <div class="form-actions">
              <button class="btn btn-primary" onclick={advanceAdd} disabled={addBusy || checkingServers || googleSigningIn || !accountForm.email.trim()}>
                {#if addStep === 'address'}
                  {addBusy ? t('settings.discovering') : t('common.next')}
                {:else if addStep === 'login' && googleFirst && !addServers}
                  {googleSigningIn ? t('settings.googleSigningIn') : t('settings.googleSignIn')}
                {:else}
                  {addStep === 'name' ? t('common.done') : t('common.next')}
                {/if}
              </button>
              <button class="btn btn-secondary" onclick={cancelAdd}>{requireAccount ? t('settings.cancelAndExit') : t('common.cancel')}</button>
              {#if addStep === 'login' && !addServers}
                <button type="button" class="link-btn" onclick={() => (addServers = true)}>{t('settings.serverSettings')}</button>
              {/if}
            </div>
          </section>

        {:else if selectedAccount}
          <div class="account-tabs" role="tablist" aria-label={t('settings.accounts')}>
            {#each ACCOUNT_TABS as tab (tab.id)}
              <button type="button" role="tab" class="account-tab" class:selected={accountTab === tab.id}
                aria-selected={accountTab === tab.id} tabindex={accountTab === tab.id ? 0 : -1}
                onclick={() => (accountTab = tab.id)} onkeydown={accountTabKeydown}>{t(tab.label)}</button>
            {/each}
          </div>

          {#if accountTab === 'mail'}
          {@const refused = accountFormError === t('settings.serverRejectedLogin') || accountFormError === t('settings.serverUnreachable')}
          {#key selectedAccountId}
          <CollapsibleSection title={t('settings.general')} summary={accountForm.email} initialOpen forceOpen={!!accountFormError && (!buildAccountName(accountForm) || !isLikelyEmail(accountForm.email))}>
            <div class="detail-form">
              <!-- Avatar picker -->
              <input autocomplete="off" type="file" accept={PICTURE_ACCEPT} class="acct-photo-file-input" bind:this={editPhotoInput} onchange={handleEditPhotoChange} />
              <div class="acct-photo-picker" role="group" onpaste={(e) => handleAccountPictureTransfer(e, e.clipboardData)}>
                <button type="button" class="acct-photo-avatar"
                  onclick={() => accountForm.avatarUrl ? accountForm.avatarUrl = '' : editPhotoInput?.click()}
                  data-tooltip-position="right"
                  data-tooltip={accountForm.avatarUrl ? t('common.remove') : t('settings.addPhoto')}
                  aria-label={accountForm.avatarUrl ? t('common.remove') : t('settings.addPhoto')}>
                  {#if accountForm.avatarUrl}
                    <img class="acct-photo-img" src={accountForm.avatarUrl} alt="Account avatar" />
                  {:else}
                    <span class="acct-photo-initials" style="background: {accountForm.color}">{accountForm.initials}</span>
                  {/if}
                  <span class="acct-photo-overlay">
                    {#if accountForm.avatarUrl}
                      <svg width="20" height="20" viewBox="0 0 24 24">
                        <path fill="currentColor" d="M3.28 2.22a.75.75 0 1 0-1.06 1.06l1.915 1.916A3.25 3.25 0 0 0 2 8.25v9.5A3.25 3.25 0 0 0 5.25 21h13.5a3.2 3.2 0 0 0 1.024-.165l.945.945a.75.75 0 0 0 1.061-1.06zM18.44 19.5H5.25a1.75 1.75 0 0 1-1.75-1.75v-9.5c0-.966.784-1.75 1.75-1.75h.19l3.11 3.11a4.5 4.5 0 0 0 6.34 6.34zm-8.822-8.822l4.205 4.205a3 3 0 0 1-4.206-4.206m1.628-2.615l1.54 1.541a3 3 0 0 1 2.111 2.11l1.54 1.541a4.5 4.5 0 0 0-5.192-5.192m9.255.187v9.068l1.364 1.365q.135-.446.136-.933v-9.5A3.25 3.25 0 0 0 18.75 5h-2.07l-.815-1.387a2.25 2.25 0 0 0-1.94-1.11h-3.803a2.25 2.25 0 0 0-1.917 1.073l-.55.896l1.09 1.091l.738-1.202l.065-.09a.75.75 0 0 1 .574-.268h3.803a.75.75 0 0 1 .646.37l1.032 1.757a.75.75 0 0 0 .647.37h2.5c.966 0 1.75.784 1.75 1.75" />
                      </svg>
                    {:else}
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M23 19a2 2 0 01-2 2H3a2 2 0 01-2-2V8a2 2 0 012-2h4l2-3h6l2 3h4a2 2 0 012 2z"/><circle cx="12" cy="13" r="4"/>
                      </svg>
                    {/if}
                  </span>
                </button>
              </div>

              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.firstName')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.firstName} oninput={() => accountForm.initials = initialsOf(buildAccountName(accountForm))} />
                </label>
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.lastName')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.lastName} oninput={() => accountForm.initials = initialsOf(buildAccountName(accountForm))} />
                </label>
              </div>
              <label class="form-row">
                <span class="form-label">{t('settings.alias')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.alias} placeholder={t('settings.aliasPlaceholder')} />
              </label>
              <label class="form-row">
                <span class="form-label">{t('settings.emailAddress')}</span>
                <input autocomplete="off" class="form-input" type="email" bind:value={accountForm.email} oninput={queueAutoDiscover} />
              </label>
              <div class="form-row-inline">
                <label class="form-row" style="flex:1">
                  <span class="form-label">{t('settings.initials')}</span>
                  <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.initials} maxlength="2" />
                </label>
                <div class="form-row" style="position:relative;">
                  <span class="form-label">{t('settings.color')}</span>
                  <button
                    type="button"
                    class="color-swatch-btn"
                    style="background:{accountForm.color}"
                    aria-label="{t('settings.color')}"
                    onclick={(e) => openColorPicker('edit', e)}
                  ></button>
                  {#if colorPickerOpen === 'edit'}
                    <div class="color-picker-popup" style="top:{colorPickerPos.top}px;left:{colorPickerPos.left}px">
                      {#each ACCOUNT_COLOURS as hex}
                        <button
                          type="button"
                          aria-label="{t('settings.color')} {hex}"
                          class="color-picker-cell"
                          class:selected={accountForm.color === hex}
                          style="background:{hex}"
                          onclick={() => { accountForm.color = hex; colorPickerOpen = null; }}
                        ></button>
                      {/each}
                    </div>
                  {/if}
                </div>
              </div>
              <div class="form-row">
                <span class="form-label">{t('settings.signature')}</span>
                <textarea autocomplete="off" class="form-input signature-input" bind:value={accountForm.signature} placeholder={t('settings.signaturePlaceholder')}></textarea>
              </div>
            </div>
          </CollapsibleSection>

          <CollapsibleSection title={t('settings.synchronisation')} summary={syncIntervalOptions.find((o) => o.value === accountForm.syncIntervalMinutes)?.label}>
            <div class="detail-form">
              {#if idleSupported}
                <label class="form-row toggle-row">
                  <input type="checkbox" bind:checked={accountForm.inboxPush} />
                  <span class="form-label toggle-label">{t('settings.activateInboxPush')}</span>
                </label>
              {/if}
              <label class="form-row">
                <span class="form-label">{t(idleSupported && accountForm.inboxPush ? 'settings.syncIntervalOtherFolders' : 'settings.syncInterval')}</span>
                <div class="form-select">
                  <Select bind:value={accountForm.syncIntervalMinutes} options={syncIntervalOptions} />
                </div>
              </label>
            </div>
          </CollapsibleSection>

          <!-- A section whose content is one switch shows the switch on its heading row, with no expander. -->
          <section class="settings-section switch-section">
            <div class="switch-head">
              <h4 class="section-title">{t('settings.offlineDownload')}</h4>
              <button
                type="button"
                class="toggle-switch"
                class:on={offlineDownloadEnabled}
                disabled={offlineDownloadBusy || !selectedAccount}
                aria-pressed={offlineDownloadEnabled}
                aria-label={t('settings.offlineDownload')}
                onclick={() => selectedAccountId && toggleOfflineDownload(selectedAccountId, !offlineDownloadEnabled)}
              >
                <span class="toggle-knob"></span>
              </button>
            </div>
            <p class="dav-description">{t('settings.offlineDownloadDesc')}</p>
            <div class="detail-form">
              {@render sinceRow(offlineSince, setOfflineSince, t('settings.offlineDownloadSince'))}
            </div>
          </section>

          <section class="settings-section switch-section">
            <div class="switch-head">
              <h4 class="section-title">{t('settings.mailbox')}</h4>
              <button
                type="button"
                class="toggle-switch"
                class:on={isMailboxEnabled}
                disabled={!selectedAccount}
                aria-pressed={isMailboxEnabled}
                aria-label={t('settings.isMailbox')}
                onclick={() => selectedAccountId && toggleIsMailbox(selectedAccountId, !isMailboxEnabled)}
              >
                <span class="toggle-knob"></span>
              </button>
            </div>
            <p class="dav-description">
              {t('settings.isMailboxDesc')}
              {loginSiblings.length > 0 ? t('settings.isMailboxSharedLogin', { emails: loginSiblings.join(', ') }) : t('settings.isMailboxOwnLogin')}
            </p>
          </section>

          {#if folderChoices && selectedAccount && accountForm.protocol === 'imap'}
            {@const accountId = selectedAccount.id}
          <CollapsibleSection title={t('settings.standardFolders')}>
              <div class="detail-form">
                {#each STANDARD_ROLES as role (role)}
                  <label class="form-row">
                    <span class="form-label">{t(`folders.${role}`)}</span>
                    <div class="form-select">
                      <Select
                        value={chosenFolder(role)}
                        options={standardFolderOptions(role)}
                        ariaLabel={t(`folders.${role}`)}
                        onchange={(v) => chooseStandardFolder(accountId, role, v)}
                      />
                    </div>
                  </label>
                {/each}
              </div>
          </CollapsibleSection>
          {/if}

          <CollapsibleSection title={t('settings.incomingMailServer')} summary={accountForm.incomingServer}
            forceOpen={refused || !accountForm.incomingServer.trim() || !accountForm.incomingUsername.trim() || !accountForm.incomingPassword || !!addressProblem(accountForm.incomingServer, accountForm.incomingPort)}>
            {@render incomingFields()}
          </CollapsibleSection>

          <CollapsibleSection title={t('settings.outgoingMailServer')} summary={accountForm.smtpServer}
            forceOpen={refused || !accountForm.smtpServer.trim() || !accountForm.smtpUsername.trim() || !accountForm.smtpPassword || !!addressProblem(accountForm.smtpServer, accountForm.smtpPort)}>
            {@render outgoingFields()}
          </CollapsibleSection>
          {/key}

          {:else if accountTab === 'dav'}

          {#snippet davRowHead(kind: 'cal' | 'card')}
            {@const row = kind === 'cal' ? calRow : cardRow}
            {@const url = kind === 'cal' ? accountForm.calDavUrl : accountForm.cardDavUrl}
            {@const label = t(kind === 'cal' ? 'settings.davCalendar' : 'settings.davContacts')}
            <div class="form-row toggle-row">
              <button type="button" class="toggle-switch" class:on={row.on} aria-pressed={row.on} aria-label={label}
                disabled={!row.on && !url.trim()} onclick={() => (row.on = !row.on)}>
                <span class="toggle-knob"></span>
              </button>
              <span class="form-label toggle-label">{label}</span>
              {#if row.status}
                <span class="dav-status" class:error={row.status === 'signInFailed'}>{t(DAV_STATUS[row.status])}</span>
              {/if}
              <button type="button" class="btn btn-secondary btn-sm dav-own-btn" aria-expanded={row.own} onclick={() => toggleOwnLogin(kind)}>{t('settings.davDifferentLogin')}</button>
            </div>
            {#if url.trim() && !row.own}<div class="dav-found-url">{url}</div>{/if}
          {/snippet}

          <!-- Calendar and contacts: one server login finds both -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.davServerLogin')}</h4>
            <div class="detail-form">
              <label class="form-row">
                <span class="form-label">{t('settings.davServerAddress')}</span>
                <input autocomplete="off" class="form-input" type="url" bind:value={davServer} onblur={() => findDav(false)} placeholder="https://cloud.example.com" />
              </label>
              {#if /^http:\/\//i.test(davServer.trim())}
                <div class="autodiscover-note error" role="alert">{t('settings.unencryptedWarning')}</div>
              {/if}
              <label class="form-row">
                <span class="form-label">{t('settings.username')}</span>
                <input autocomplete="off" class="form-input" type="text" bind:value={davUsername} onblur={() => findDav(false)} placeholder={accountForm.email || 'username'} />
              </label>
              <label class="form-row">
                <span class="form-label">{t('settings.password')}</span>
                <div class="password-wrapper">
                  <input autocomplete="off" class="form-input password-input" type={showLoginPassword ? 'text' : 'password'} bind:value={davPassword} onblur={() => findDav(false)} />
                  <button class="password-toggle" type="button" onclick={() => showLoginPassword = !showLoginPassword} aria-label={showLoginPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip={showLoginPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip-position="bottom">{@render eyeIcon(showLoginPassword)}</button>
                </div>
              </label>
              <div>
                <button class="btn btn-secondary btn-sm" onclick={() => findDav(true)} disabled={!davServer.trim() || davSearching}>
                  {davSearching ? t('settings.davFinding') : t('settings.davFind')}
                </button>
              </div>
              {#if davFindError}
                <div class="autodiscover-note error" role="alert">{davFindError}</div>
              {/if}
              {#if /(^|\.)gmail\.com$/i.test(accountForm.incomingServer.trim())}
                {#if isGoogleToken(accountForm.incomingPassword)}
                  <div class="autodiscover-note">{t('settings.googleSignedIn')}</div>
                  <div class="collection-assign">
                    {#each [['calendars', googleImportCalendars], ['contacts', googleImportContacts]] as [kind, on] (kind)}
                      <div class="form-row toggle-row">
                        <button type="button" class="toggle-switch" class:on={on === true} aria-pressed={on === true}
                          aria-label={t(kind === 'calendars' ? 'settings.googleImportCalendars' : 'settings.googleImportContacts')}
                          onclick={() => toggleGoogleImport(kind as 'calendars' | 'contacts')}>
                          <span class="toggle-knob"></span>
                        </button>
                        <span class="form-label toggle-label">{t(kind === 'calendars' ? 'settings.googleImportCalendars' : 'settings.googleImportContacts')}</span>
                      </div>
                    {/each}
                  </div>
                {:else if googleAvailable}
                  <div>
                    <button class="btn btn-secondary btn-sm" onclick={signInWithGoogle} disabled={googleSigningIn}>
                      {googleSigningIn ? t('settings.googleSigningIn') : t('settings.googleSignIn')}
                    </button>
                  </div>
                {/if}
              {/if}
            </div>
          </section>

          <!-- Calendar -->
          <section class="settings-section">
            <div class="detail-form">
              {@render davRowHead('cal')}
              {#if calRow.own}
                <div class="dav-own">
                  <label class="form-row">
                    <span class="form-label">{t('settings.calDavUrl')}</span>
                    <input autocomplete="off" class="form-input" type="url" bind:value={accountForm.calDavUrl} oninput={() => { calRow.on = !!accountForm.calDavUrl.trim(); calRow.status = ''; }} placeholder="https://calendar.example.com/dav/" />
                  </label>
                  <label class="form-row">
                    <span class="form-label">{t('settings.username')}</span>
                    <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.calDavUsername} placeholder={accountForm.email || 'username'} />
                  </label>
                  <label class="form-row" style:display={hidesToken(accountForm.calDavPassword, accountForm.calDavUrl) ? 'none' : null}>
                    <span class="form-label">{t('settings.password')}</span>
                    <div class="password-wrapper">
                      <input autocomplete="off" class="form-input password-input" type={showCalDavPassword ? 'text' : 'password'} bind:value={accountForm.calDavPassword} />
                      <button class="password-toggle" type="button" onclick={() => showCalDavPassword = !showCalDavPassword} aria-label={showCalDavPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip={showCalDavPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip-position="bottom">{@render eyeIcon(showCalDavPassword)}</button>
                    </div>
                  </label>
                </div>
              {/if}
              {#if calRow.on && accountForm.calDavUrl.trim()}
                <div class="collection-assign">
                  {#if serverCalendars && serverCalendars.length > 0}
                    <span class="form-label">{t('settings.calendarsToShow')}</span>
                    {#each serverCalendars as cal (cal.url)}
                      <div class="form-row toggle-row">
                        <button type="button" class="toggle-switch" class:on={cal.visible} aria-pressed={cal.visible} aria-label={cal.displayName || cal.url} onclick={() => { cal.visible = !cal.visible; }}>
                          <span class="toggle-knob"></span>
                        </button>
                        <span class="form-label toggle-label">{cal.displayName || cal.url}</span>
                      </div>
                    {/each}
                  {:else if serverCalendars}
                    <div class="autodiscover-note error" role="alert">{t('settings.noServerCalendars')}</div>
                  {:else if calendarFetch === 'error'}
                    <div class="autodiscover-note error" role="alert">{t('settings.calendarFetchFailed', { error: calendarFetchError })}</div>
                  {/if}
                  <div>
                    <button class="btn btn-secondary btn-sm" onclick={fetchServerCalendars} disabled={calendarFetch === 'loading'}>
                      {calendarFetch === 'loading' ? t('settings.findingCalendars') : serverCalendars?.length === 0 || calendarFetch === 'error' ? t('settings.tryAgain') : t('settings.findCalendars')}
                    </button>
                  </div>
                </div>
              {/if}
              {#if isMailboxEnabled && calCollections.length > 0}
                <!-- Assigning none leaves the mailbox seeing all of them, so the ticks only ever narrow. -->
                <div class="collection-assign">
                  <span class="form-label">{t('settings.mailboxCalendars')}</span>
                  {#each calCollections as col (col.url)}
                    <div class="form-row toggle-row">
                      <button type="button" class="toggle-switch" class:on={col.assigned} aria-pressed={col.assigned} aria-label={col.displayName || col.url}
                        onclick={() => selectedAccountId && toggleCollection(selectedAccountId, 'caldav', col.url, !col.assigned)}>
                        <span class="toggle-knob"></span>
                      </button>
                      <span class="form-label toggle-label">{col.displayName || col.url}</span>
                    </div>
                  {/each}
                  {#if calCollections.every((c) => !c.assigned)}
                    <div class="autodiscover-note">{t('settings.mailboxCollectionsNoneAssigned')}</div>
                  {/if}
                </div>
              {/if}
            </div>
          </section>

          <!-- Contacts -->
          <section class="settings-section">
            <div class="detail-form">
              {@render davRowHead('card')}
              {#if cardRow.own}
                <div class="dav-own">
                  <label class="form-row">
                    <span class="form-label">{t('settings.cardDavUrl')}</span>
                    <input autocomplete="off" class="form-input" type="url" bind:value={accountForm.cardDavUrl} oninput={() => { cardRow.on = !!accountForm.cardDavUrl.trim(); cardRow.status = ''; }} placeholder="https://contacts.example.com/dav/" />
                  </label>
                  <label class="form-row">
                    <span class="form-label">{t('settings.username')}</span>
                    <input autocomplete="off" class="form-input" type="text" bind:value={accountForm.cardDavUsername} placeholder={accountForm.email || 'username'} />
                  </label>
                  <label class="form-row" style:display={hidesToken(accountForm.cardDavPassword, accountForm.cardDavUrl) ? 'none' : null}>
                    <span class="form-label">{t('settings.password')}</span>
                    <div class="password-wrapper">
                      <input autocomplete="off" class="form-input password-input" type={showCardDavPassword ? 'text' : 'password'} bind:value={accountForm.cardDavPassword} />
                      <button class="password-toggle" type="button" onclick={() => showCardDavPassword = !showCardDavPassword} aria-label={showCardDavPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip={showCardDavPassword ? t('settings.hidePassword') : t('settings.showPassword')} data-tooltip-position="bottom">{@render eyeIcon(showCardDavPassword)}</button>
                    </div>
                  </label>
                </div>
              {/if}
              {#if isMailboxEnabled && cardCollections.length > 0}
                <div class="collection-assign">
                  <span class="form-label">{t('settings.mailboxAddressBooks')}</span>
                  {#each cardCollections as col (col.url)}
                    <div class="form-row toggle-row">
                      <button type="button" class="toggle-switch" class:on={col.assigned} aria-pressed={col.assigned} aria-label={col.displayName || col.url}
                        onclick={() => selectedAccountId && toggleCollection(selectedAccountId, 'carddav', col.url, !col.assigned)}>
                        <span class="toggle-knob"></span>
                      </button>
                      <span class="form-label toggle-label">{col.displayName || col.url}</span>
                    </div>
                  {/each}
                  {#if cardCollections.every((c) => !c.assigned)}
                    <div class="autodiscover-note">{t('settings.mailboxCollectionsNoneAssigned')}</div>
                  {/if}
                </div>
              {/if}
            </div>
          </section>

          {:else}
          <!-- AI features (per-account) -->
          <section class="settings-section">
            <h4 class="section-title">{t('settings.ai')}</h4>
            <p class="dav-description">{t('settings.aiAccountFeaturesDesc')}</p>
            {#if !aiForm.baseUrl.trim()}<p class="dav-description">{t('codeExpiry.needsLanguageModel')}</p>{/if}
          </section>

          {#each AI_FEATURE_ROWS as row}
            {@render aiFeature(row.labelKey, row.labelKey + 'Description', row.labelKey + 'Statement', selectedAccountAiFeatures[row.key],
              !selectedAccount || aiFeatureBusy === selectedAccountId, () => selectedAccountId && toggleAiFeature(selectedAccountId, row.key))}
          {/each}
          {@render aiFeature('codeExpiry.title', 'codeExpiry.description', 'codeExpiry.aiStatement', !!codeExpirySince,
            !selectedAccount || (!codeExpirySince && !aiForm.baseUrl.trim()), toggleCodeExpiry)}
          {@render aiFeature('calendarSuggest.title', 'calendarSuggest.description', 'calendarSuggest.aiStatement', !!calendarTarget || calendarChoosing,
            !selectedAccount || (!calendarTarget && !aiForm.baseUrl.trim()), toggleCalendarSuggest, calendarTarget || calendarChoosing ? calendarPicker : undefined)}

          {/if}


        {:else}
          <div class="empty-state">
            <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round" style="opacity: 0.3">
              <path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2" />
              <circle cx="12" cy="7" r="4" />
            </svg>
            <span>{t('settings.selectAccountToView')}</span>
          </div>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .settings-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    z-index: 200;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .settings-panel {
    width: 92%;
    max-width: 960px;
    height: 80vh;
    background: var(--bg-secondary);
    border-radius: 8px;
    box-shadow: var(--shadow-lg, 0 8px 32px rgba(0, 0, 0, 0.18));
    display: flex;
    overflow: hidden;
    outline: none;
    gap: 4px;
  }

  .dav-status {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .dav-status.error {
    color: var(--danger, #d13438);
  }

  .dav-own-btn {
    margin-left: auto;
  }

  .dav-found-url {
    font-size: 11px;
    color: var(--text-secondary);
    word-break: break-all;
  }

  .dav-own {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .account-tabs {
    display: flex;
    gap: 4px;
    margin: 0 0 12px;
    border-bottom: 1px solid var(--border-light);
  }

  .account-tab {
    padding: 8px 12px;
    font-size: 13px;
    color: var(--text-secondary);
    background: none;
    border: none;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    cursor: pointer;
  }

  .account-tab:hover {
    color: var(--text-primary);
  }

  .account-tab.selected {
    color: var(--text-primary);
    font-weight: 600;
    border-bottom-color: var(--accent);
  }

  .account-tab:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .add-address {
    display: flex;
    gap: 12px;
    align-items: baseline;
    font-size: 14px;
  }

  .link-btn {
    background: none;
    border: none;
    padding: 0;
    font-size: 12px;
    color: var(--text-secondary);
    text-decoration: underline;
    cursor: pointer;
  }

  .form-actions .link-btn {
    margin-left: auto;
  }

  /* ── Left Nav ── */
  .settings-nav {
    width: 270px;
    flex-shrink: 0;
    background: var(--bg-tertiary);
    border-right: 1px solid var(--border-light);
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow-y: auto;
  }

  .settings-nav-title {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
    border-bottom: 1px solid var(--border-light);
    margin: 0 24px;
    padding: 24px 0 16px 0;
  }

  .settings-nav-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 16px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    border-left: 4px solid transparent;
    transition: background 0.1s, color 0.1s, border-color 0.1s;
    cursor: pointer;
    text-align: left;
    outline: none;
  }

  .settings-nav-item:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-hover);
    color: var(--text-primary);
  }

  .settings-nav-item.selected {
    color: var(--text-primary);
    background: var(--bg-selected);
    border-left-color: var(--accent-text-active);
    font-weight: 600;
  }

  .settings-nav-item.selected:hover {
    color: var(--text-secondary);
  }

  /* ── Accounts sub-items (nested under Accounts) ── */
  .settings-nav-account-row {
    display: flex;
    align-items: stretch;
    border-left: 4px solid transparent;
    transition: background 0.1s, border-color 0.1s;
  }

  .settings-nav-account-row:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-hover);
  }

  .settings-nav-account-row.selected {
    background: var(--bg-selected);
    border-left-color: var(--accent-text-active);
  }

  .settings-nav-account-row.selected:hover .settings-nav-account-name {
    color: var(--text-secondary);
  }

  .settings-nav-account-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 6px 32px;
    cursor: pointer;
    text-align: left;
    outline: none;
    flex: 1;
    min-width: 0;
    background: transparent;
  }

  .account-reorder {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    padding-right: 4px;
    opacity: 0.2;
    transition: opacity 0.1s;
  }

  .settings-nav-account-row:hover .account-reorder,
  .settings-nav-account-row.selected .account-reorder {
    opacity: 1;
  }

  .account-reorder-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 3px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    padding: 0;
  }

  .account-reorder-btn:hover:not(:disabled) {
    background: var(--bg-active);
    color: var(--text-primary);
  }

  .account-reorder-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .account-avatar-sm {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 10px;
    font-weight: 600;
    color: white;
    flex-shrink: 0;
    overflow: hidden;
  }

  .account-avatar-sm-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .settings-nav-account-info {
    display: flex;
    flex-direction: column;
    gap: 1px;
    overflow: hidden;
  }

  .settings-nav-account-name {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .settings-nav-account-email {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .settings-nav-sub-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 16px 7px 32px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    border-left: 4px solid transparent;
    transition: background 0.1s, color 0.1s, border-color 0.1s;
    cursor: pointer;
    text-align: left;
    outline: none;
  }

  .settings-nav-sub-item:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-hover);
    color: var(--text-primary);
  }

  .settings-nav-sub-item.selected {
    color: var(--text-primary);
    background: var(--bg-selected);
    border-left-color: var(--accent-text-active);
    font-weight: 600;
  }

  .settings-nav-sub-item.selected:hover {
    border-left-color: var(--accent-text);
  }

  /* ── Right Content ── */
  .settings-content {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    min-width: 0;
  }

  .settings-content-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 24px;
    padding: 16px 0;
    border-bottom: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .settings-content-title {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .close-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: 6px;
    color: var(--text-secondary);
    transition: background 0.1s, color 0.1s;
  }

  .settings-header-right {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .header-action-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: 6px;
    border: none;
    background: none;
    cursor: pointer;
    color: var(--text-secondary);
    transition: background 0.1s, color 0.1s;
  }

  .header-action-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .header-action-btn.header-action-danger:hover {
    color: #d13438;
  }

  .header-action-btn.header-action-success {
    color: #20af7a;
  }

  .close-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .settings-banner {
    background: #fde7e9;
    border-bottom: 1px solid #d13438;
    color: #a4262c;
    padding: 6px 24px;
    font-size: 12px;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }
  .settings-banner.notice { background: var(--bg-secondary); border-color: var(--border-light); color: var(--text-primary); }
  .settings-banner p { margin: 0; flex: 1; min-width: 200px; }
  .settings-banner-details { flex-basis: 100%; order: 3; }
  .settings-banner-details summary { cursor: pointer; }
  .settings-banner-details p { margin-top: 4px; font-family: monospace; white-space: pre-wrap; word-break: break-word; }
  .settings-banner-dismiss {
    background: none;
    border: 1px solid currentColor;
    color: inherit;
    border-radius: 4px;
    padding: 2px 8px;
    cursor: pointer;
    font-size: 11px;
  }
  :global([data-theme="dark"]) .settings-banner:not(.notice) { background: #442726; border-color: #d13438; color: #f1bbbc; }

  .settings-content-body {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 5px 20px;
  }

  /* ── Section ── */
  .settings-section {
    padding: 20px 0;
  }

  .switch-section {
    padding: 14px 0;
  }

  .switch-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 6px;
  }

  .switch-head .section-title {
    margin: 0;
  }

  .settings-section + .settings-section,
  :global(.collapsible) + .settings-section {
    border-top: 1px solid var(--border-light);
  }

  .section-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    margin-bottom: 12px;
  }

  .settings-section-spacer {
    height: 20px;
  }

  /* ── Theme picker ── */
  .theme-picker {
    display: flex;
    gap: 12px;
  }

  .theme-option {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border-radius: 8px;
    border: 2px solid var(--border-light);
    transition: border-color 0.15s, background 0.15s;
    cursor: pointer;
  }

  .theme-option:hover {
    border-color: var(--border);
  }

  .theme-option.selected {
    border-color: var(--accent-text);
    background: var(--bg-selected);
  }

  .theme-preview {
    width: 100px;
    height: 64px;
    border-radius: 6px;
    display: flex;
    overflow: hidden;
    border: 1px solid var(--border-light);
  }

  .light-preview { background: #ffffff; }
  .light-preview .tp-sidebar { width: 24px; background: #f3f3f3; border-right: 1px solid #e0e0e0; }
  .light-preview .tp-content { flex: 1; padding: 10px 8px; display: flex; flex-direction: column; gap: 6px; }
  .light-preview .tp-line { height: 4px; border-radius: 2px; background: #e0e0e0; }
  .light-preview .tp-line.short { width: 60%; }

  .dark-preview { background: #1e1e1e; }
  .dark-preview .tp-sidebar { width: 24px; background: #252525; border-right: 1px solid #3a3a3a; }
  .dark-preview .tp-content { flex: 1; padding: 10px 8px; display: flex; flex-direction: column; gap: 6px; }
  .dark-preview .tp-line { height: 4px; border-radius: 2px; background: #3a3a3a; }
  .dark-preview .tp-line.short { width: 60%; }

  .system-preview { background: #ffffff; position: relative; overflow: hidden; }
  .system-preview .system-half-light { display: flex; width: 100%; height: 100%; position: absolute; top: 0; left: 0; clip-path: polygon(0 0, 60% 0, 40% 100%, 0 100%); background: #ffffff; }
  .system-half-light .tp-sidebar { width: 24px; background: #f3f3f3; border-right: 1px solid #e0e0e0; }
  .system-half-light .tp-content { flex: 1; padding: 10px 8px; display: flex; flex-direction: column; gap: 6px; }
  .system-half-light .tp-line { height: 4px; border-radius: 2px; background: #e0e0e0; }
  .system-half-light .tp-line.short { width: 60%; }
  .system-preview .system-half-dark { display: flex; width: 100%; height: 100%; position: absolute; top: 0; left: 0; clip-path: polygon(60% 0, 100% 0, 100% 100%, 40% 100%); background: #1e1e1e; }
  .system-half-dark .tp-content { flex: 1; padding: 10px 8px; display: flex; flex-direction: column; gap: 6px; }
  .system-half-dark .tp-line { height: 4px; border-radius: 2px; background: #3a3a3a; }
  .system-half-dark .tp-line.short { width: 60%; }

  .theme-label {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
  }

  /* ── Language picker ── */
  .language-picker {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .language-option {
    padding: 6px 16px;
    border-radius: 6px;
    border: 1px solid var(--border-light);
    background: var(--bg-tertiary);
    color: var(--text-primary);
    font-size: 13px;
    cursor: pointer;
    transition: all 0.15s;
    font-family: inherit;
  }

  .language-option:hover {
    background: var(--bg-hover);
  }

  .language-option.selected {
    border-color: var(--accent-text);
    background: var(--accent-light);
    color: var(--text-primary);
    font-weight: 600;
  }

  .settings-tab-general {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .settings-nav-footer {
    margin-top: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px 24px 12px;
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .settings-nav-footer img {
    opacity: 0.7;
  }

  /* ── Accent colour ── */
  /* Same shape as the avatar colour picker in Accounts: a swatch showing the
     current choice, which opens the palette. */
  .accent-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  /* ── Detail form ── */
  .dav-detail-form, .detail-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .add-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }

  .add-row .form-input {
    flex: 1;
    min-width: 0;
  }

  .form-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .form-row-inline {
    display: flex;
    gap: 12px;
  }

  .autodiscover-note {
    font-size: 12px;
    color: var(--text-secondary);
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
    border-radius: 4px;
    padding: 6px 10px;
  }

  .autodiscover-note.error {
    color: #b42318;
    border-color: #fecdca;
    background: #fef3f2;
  }

  .form-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: 0.3px;
  }

  .form-input {
    width: 100%;
    padding: 6px 10px;
    font-size: 13px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-secondary);
    color: var(--text-primary);
    outline: none;
    transition: border-color 0.15s;
  }

  .dav-add-user-form .form-input, .dav-detail-form .form-input,
  .dav-add-user-form .form-select {
    width: 500px;
  }

  .form-input:focus {
    border-color: var(--accent-text);
  }

  .form-input[type="number"],
  .storage-readout-input[type="number"] {
    appearance: textfield;
    -moz-appearance: textfield;
  }

  .form-input[type="number"]::-webkit-outer-spin-button,
  .form-input[type="number"]::-webkit-inner-spin-button,
  .storage-readout-input[type="number"]::-webkit-outer-spin-button,
  .storage-readout-input[type="number"]::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  /* Sizing-only wrapper around <Select>. The control brings its own border,
     background and padding, so this must not restate .form-input's chrome. */
  .form-select {
    width: 100%;
  }

  .signature-input {
    min-height: 100px;
    resize: vertical;
    font-family: inherit;
    line-height: 1.5;
  }

  .color-swatch-btn {
    width: 30px;
    height: 30px;
    border-radius: 4px;
    border: 2px solid var(--border);
    cursor: pointer;
    padding: 0;
    flex-shrink: 0;
  }
  .color-swatch-btn:hover {
    border-color: var(--text-primary);
  }

  .color-picker-popup {
    position: fixed;
    z-index: 10000;
    display: grid;
    grid-template-columns: repeat(6, 24px);
    grid-template-rows: repeat(6, 24px);
    gap: 2px;
    padding: 6px;
    background: var(--bg-secondary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 12px rgba(0,0,0,0.25);
  }

  .color-picker-cell {
    width: 24px;
    height: 24px;
    border-radius: 3px;
    border: 2px solid transparent;
    cursor: pointer;
    padding: 0;
  }
  .color-picker-cell:hover {
    border-color: var(--text-primary);
    transform: scale(1.15);
  }
  .color-picker-cell.selected {
    border-color: white;
    box-shadow: 0 0 0 1px var(--text-primary);
  }

  /* ── Password field ── */
  .password-wrapper {
    position: relative;
    display: flex;
    align-items: center;
  }

  .password-input {
    padding-right: 36px;
  }

  .password-toggle {
    position: absolute;
    right: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 4px;
    color: var(--text-tertiary);
    cursor: pointer;
    transition: background 0.1s, color 0.1s;
  }

  .dav-add-user-form .password-toggle {
    left: 470px;
  }

  .password-toggle:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .password-input.two-buttons {
    padding-right: 64px;
  }

  .password-toggle.password-copy {
    right: 34px;
  }

  .sync-dialog-overlay {
    position: fixed;
    inset: 0;
    z-index: 300;
    background: rgba(0, 0, 0, 0.3);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .sync-dialog {
    width: min(560px, 92%);
    max-height: 80vh;
    overflow-y: auto;
    padding: 20px 24px;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--shadow-lg, 0 8px 32px rgba(0, 0, 0, 0.18));
    outline: none;
  }

  /* ── Action buttons ── */
  .form-actions {
    display: flex;
    gap: 8px;
    padding-top: 4px;
  }

  .btn {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 5px 12px;
    border-radius: 4px;
    font-size: 12px;
    cursor: pointer;
    transition: background 0.1s;
    outline: none;
  }

  .btn-primary {
    background: var(--accent);
    color: var(--text-on-accent);
  }

  .dav-add-user-form .btn-primary {
    width: 50px;
    margin-top: 12px;
  }

  .btn-primary:hover {
    background: var(--accent-hover);
  }

  .btn-primary:active {
    background: var(--accent-active);
    transform: scale(0.97);
  }

  .btn-secondary {
    background: var(--bg-tertiary);
    color: var(--text-primary);
  }

  .btn-secondary:hover {
    background: var(--bg-hover);
  }

  .btn-danger {
    background: transparent;
    color: var(--danger, #d13438);
    border: 1px solid var(--danger, #d13438);
  }

  .btn-danger:hover {
    background: rgba(209, 52, 56, 0.2);
  }

  /* ── Empty state ── */
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    height: 100%;
    color: var(--text-tertiary);
    font-size: 13px;
  }

  /* ── Account Photo Picker ── */
  .acct-photo-file-input {
    display: none;
  }

  .acct-photo-picker {
    display: flex;
    align-items: center;
    gap: 14px;
    padding-bottom: 4px;
  }

  .acct-photo-avatar {
    position: relative;
    width: 56px;
    height: 56px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    border: 2px solid var(--border-light);
    transition: border-color 0.15s;
    padding: 0;
  }

  .acct-photo-avatar:hover {
    border-color: var(--accent-text);
  }

  .acct-photo-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 50%;
  }

  .acct-photo-initials {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 18px;
    font-weight: 600;
    color: white;
    border-radius: 50%;
  }

  .acct-photo-overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.45);
    color: white;
    opacity: 0;
    transition: opacity 0.15s;
    border-radius: 50%;
  }

  .acct-photo-avatar:hover .acct-photo-overlay {
    opacity: 1;
  }

  /* Storage quota section */
  .storage-layout {
    display: flex;
    align-items: center;
    gap: 20px;
    margin: 8px 0 12px 0;
  }
  .storage-donut {
    --used-pct: 0%;
    --reserved-end: 0%;
    position: relative;
    width: 120px;
    height: 120px;
    border-radius: 50%;
    background: conic-gradient(
      var(--accent) 0 var(--used-pct),
      var(--accent-light) var(--used-pct) var(--reserved-end),
      var(--border-light) var(--reserved-end) 100%
    );
    flex-shrink: 0;
  }
  .storage-donut-hole {
    position: absolute;
    inset: 18%;
    border-radius: 50%;
    background: var(--bg-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 4px;
  }
  .storage-donut-value {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }
  .storage-donut-label {
    font-size: 11px;
    color: var(--text-secondary);
    margin-top: 2px;
  }
  .storage-legend {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    color: var(--text-primary);
  }
  .legend-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .legend-sw {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    flex-shrink: 0;
  }
  .sw-used { background: var(--accent); }
  .sw-reserved { background: var(--accent-light); }
  .sw-free { background: var(--border-light); }

  .storage-slider-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .storage-slider {
    flex: 1;
    -webkit-appearance: none;
    appearance: none;
    height: 4px;
    border-radius: 2px;
    background: var(--border-light);
    outline: none;
    cursor: pointer;
  }
  .storage-slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent);
    cursor: pointer;
    border: none;
  }
  .storage-slider::-moz-range-thumb {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--accent);
    cursor: pointer;
    border: none;
  }
  .storage-slider-readout {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    min-width: 90px;
    justify-content: flex-end;
  }
  .storage-readout-input {
    width: 70px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-light);
    padding: 2px 0;
    text-align: right;
    outline: none;
    font-family: inherit;
  }
  .storage-readout-input:focus {
    border-bottom-color: var(--accent-text);
  }
  .storage-readout-unit {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .storage-actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
  .storage-hint {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 4px;
  }
  .regional-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .regional-row .form-select {
    width: 280px;
  }
  .regional-row .storage-hint {
    margin-top: 0;
  }
  .toggle-row {
    flex-direction: row;
    align-items: center;
    gap: 10px;
  }
  .toggle-label {
    cursor: default;
  }
  .toggle-switch {
    position: relative;
    width: 32px;
    height: 18px;
    border-radius: 9px;
    border: none;
    padding: 0;
    cursor: pointer;
    background: var(--border);
    flex-shrink: 0;
    transition: background 0.15s;
    outline: none;
  }
  .toggle-switch.on {
    background: var(--accent);
  }
  .toggle-switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .toggle-knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: white;
    transition: transform 0.15s;
    pointer-events: none;
  }
  .toggle-switch.on .toggle-knob {
    transform: translateX(14px);
  }

  /* DAV server section */
  .ai-recent {
    max-height: 320px;
    overflow-y: auto;
  }
  .rule-form { margin-bottom: 12px; }
  .rule-row.rule-off { opacity: 0.6; }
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
  .ai-recent-row {
    display: flex;
    gap: 10px;
    align-items: center;
    font-size: 12px;
    padding: 3px 0;
    border-bottom: 1px solid var(--border-color, rgba(128, 128, 128, 0.15));
  }
  .ai-recent-time { flex: 0 0 auto; color: var(--text-secondary); }
  .ai-recent-sender { flex: 0 1 30%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ai-recent-subject { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ai-recent-source { flex: 0 0 auto; color: var(--text-secondary); }

  .dav-description {
    font-size: 12px;
    color: var(--text-secondary);
    margin: 0 0 8px 0;
    line-height: 1.4;
  }
  /* Mailbox collection ticks — set off from the server fields above them. */
  .collection-assign {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .dav-status-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .dav-status-badge {
    font-size: 12px;
    padding: 4px 10px;
    border-radius: 4px;
    background: var(--bg-tertiary);
    color: var(--text-secondary);
  }
  .dav-status-badge.dav-running {
    background: #dff6dd;
    color: #107c10;
  }
  .btn-sm {
    padding: 4px 10px;
    font-size: 11px;
  }
  .sync-dialog-message { margin: 8px 0 0; }
  .sync-dialog-message.error { color: var(--danger); }
  /* What the sync carries and what stays: two columns of short lines. */
  .sync-scope {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 4px 24px;
    margin-top: 20px;
  }
  .sync-scope .section-title {
    margin-bottom: 4px;
  }
  .sync-scope ul {
    margin: 0;
    padding-left: 16px;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .sync-scope .dav-description {
    grid-column: 1 / -1;
    margin: 4px 0 0;
  }
  .sync-profile {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 12px;
  }
  .dav-users-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .dav-user-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    background: var(--bg-secondary);
    border-radius: 4px;
    font-size: 12px;
  }
  .dav-user-email {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dav-user-pending {
    font-style: italic;
    opacity: 0.75;
  }
  .dav-user-account {
    color: var(--text-secondary);
    font-size: 11px;
  }
  .dav-no-users {
    font-size: 12px;
    color: var(--text-tertiary);
    margin: 0;
  }
  .dav-add-user {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .dav-add-user-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .blocked-types {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 8px;
  }
  .blocked-type {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 1px 4px 1px 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    font-size: 12px;
  }
  .blocked-type button {
    padding: 0 4px;
    font-size: 10px;
    color: var(--text-secondary);
  }
</style>
