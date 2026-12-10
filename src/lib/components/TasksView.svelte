<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '$lib/i18n/index.svelte';
  import { formatShortDate } from '$lib/utils';
  import { REPEATS, completed, today, type Task, type TaskList, type TaskStatus } from '$lib/tasks';
  import DatePicker from './DatePicker.svelte';
  import Select from './Select.svelte';
  import AccountHead from './AccountHead.svelte';
  import type { AccountGroup, AccountHeadActions } from '$lib/types';
  import { loadSetting, saveSetting } from '$lib/data/dataService';

  interface Props {
    lists: TaskList[];
    tasks: Task[];
    error?: string;
    /** Raised by the command bar's New task button. */
    requestNewTask?: number;
    onSave: (task: Task) => Promise<Task | void>;
    onDelete: (task: Task) => Promise<void>;
    onToggleList: (list: TaskList) => void;
    /** One header per account above its lists; empty with a single account. */
    accountGroups?: AccountGroup[];
    accountHead?: AccountHeadActions;
  }

  let { lists, tasks, error = '', requestNewTask = 0, onSave, onDelete, onToggleList, accountGroups = [], accountHead }: Props = $props();

  /** '' shows every visible list. */
  let selectedList = $state('');
  let showCompleted = $state(false);
  // Both are kept on this PC and restored when the view opens; a list that no longer exists falls back to every list.
  const SELECTED_LIST_KEY = 'tasks.selectedList';
  const SHOW_COMPLETED_KEY = 'tasks.showCompleted';
  Promise.all([loadSetting(SELECTED_LIST_KEY), loadSetting(SHOW_COMPLETED_KEY)]).then(([list, done]) => {
    selectedList = list ?? '';
    showCompleted = done === 'true';
  }).catch(() => {});
  const currentList = $derived(lists.some((l) => l.url === selectedList) ? selectedList : '');

  function selectList(url: string) {
    selectedList = url;
    saveSetting(SELECTED_LIST_KEY, url).catch(() => {});
  }

  function setShowCompleted(on: boolean) {
    showCompleted = on;
    saveSetting(SHOW_COMPLETED_KEY, String(on)).catch(() => {});
  }
  let selectedId = $state<string | null>(null);
  let draft = $state<Task | null>(null);
  let saving = $state(false);
  let saveError = $state('');

  const visibleUrls = $derived(new Set(lists.filter((l) => l.visible).map((l) => l.url)));
  const shown = $derived(tasks.filter((x) => (currentList ? x.listUrl === currentList : visibleUrls.has(x.listUrl))));
  const colourOf = (url: string) => lists.find((l) => l.url === url)?.color ?? 'var(--accent)';

  const groups = $derived.by(() => {
    const now = today();
    const open = shown.filter((x) => x.status !== 'COMPLETED');
    const byDue = (a: Task, b: Task) => a.due.localeCompare(b.due) || (a.priority || 10) - (b.priority || 10) || a.title.localeCompare(b.title);
    const out = [
      { key: 'overdue', label: t('tasks.overdue'), items: open.filter((x) => x.due && x.due < now).sort(byDue) },
      { key: 'today', label: t('tasks.today'), items: open.filter((x) => x.due === now).sort(byDue) },
      { key: 'upcoming', label: t('tasks.upcoming'), items: open.filter((x) => x.due > now).sort(byDue) },
      { key: 'none', label: t('tasks.noDueDate'), items: open.filter((x) => !x.due).sort(byDue) },
    ];
    if (showCompleted) out.push({ key: 'done', label: t('tasks.completedGroup'), items: shown.filter((x) => x.status === 'COMPLETED').sort(byDue) });
    return out.filter((g) => g.items.length > 0);
  });

  const priorityOptions = $derived([
    { value: 0, label: t('tasks.priorityNone') },
    { value: 1, label: t('tasks.priorityHigh') },
    { value: 5, label: t('tasks.priorityMedium') },
    { value: 9, label: t('tasks.priorityLow') },
  ]);
  const statusOptions = $derived([
    { value: 'NEEDS-ACTION', label: t('tasks.statusNeedsAction') },
    { value: 'IN-PROCESS', label: t('tasks.statusInProgress') },
    { value: 'COMPLETED', label: t('tasks.statusCompleted') },
  ]);
  const repeatLabels = $derived([t('tasks.repeatNone'), t('tasks.repeatDaily'), t('tasks.repeatWeekly'), t('tasks.repeatMonthly'), t('tasks.repeatYearly')]);
  const repeatOptions = $derived.by(() => {
    const base = REPEATS.map((value, i) => ({ value: value as string, label: repeatLabels[i] }));
    // A rule from another app that is not one of the simple ones stays as it is unless changed.
    if (draft?.rrule && !(REPEATS as readonly string[]).includes(draft.rrule)) base.push({ value: draft.rrule, label: t('tasks.repeatCustom') });
    return base;
  });
  // A saved task stays in its own account; a new one may go to any account's list.
  const listOptions = $derived(lists
    .filter((l) => !draft?.id || !draft.accountId || l.accountId === draft.accountId)
    .map((l) => ({ value: l.url, label: accountGroups.length ? `${l.name} (${accountGroups.find((g) => g.id === l.accountId)?.label ?? ''})` : l.name })));

  function priorityLabel(p: number): string {
    if (p >= 1 && p <= 4) return t('tasks.priorityHigh');
    if (p === 5) return t('tasks.priorityMedium');
    if (p >= 6) return t('tasks.priorityLow');
    return '';
  }

  function dueLabel(due: string): string {
    const [y, m, d] = due.split('-').map(Number);
    return formatShortDate(new Date(y, m - 1, d), y !== new Date().getFullYear());
  }

  function open(task: Task) {
    selectedId = task.id;
    draft = { ...task };
    saveError = '';
  }

  function startNew() {
    const listUrl = currentList || lists.find((l) => l.visible)?.url || lists[0]?.url;
    if (!listUrl) return;
    selectedId = null;
    draft = { id: '', listUrl, title: '', description: '', due: '', priority: 0, status: 'NEEDS-ACTION', rrule: '' };
    saveError = '';
  }

  let seenNewTask = untrack(() => requestNewTask);
  $effect(() => {
    if (requestNewTask !== seenNewTask) {
      seenNewTask = requestNewTask;
      untrack(startNew);
    }
  });

  async function save(task: Task) {
    saving = true;
    saveError = '';
    try {
      const saved = await onSave(task);
      if (saved && draft && (draft.id === task.id || !draft.id)) { draft = { ...saved }; selectedId = saved.id; }
    } catch (e) {
      saveError = t('tasks.saveFailed', { error: e instanceof Error ? e.message : String(e) });
    } finally {
      saving = false;
    }
  }

  function toggleDone(task: Task) {
    const next = task.status === 'COMPLETED' ? { ...task, status: 'NEEDS-ACTION' as TaskStatus } : completed(task);
    if (draft?.id === task.id) draft = { ...next };
    void save(next);
  }

  async function remove() {
    if (!draft?.id) { draft = null; return; }
    saving = true;
    try {
      await onDelete(draft);
      draft = null;
      selectedId = null;
    } catch (e) {
      saveError = t('tasks.saveFailed', { error: e instanceof Error ? e.message : String(e) });
    } finally {
      saving = false;
    }
  }
</script>

<div class="tasks-view">
  <nav class="tasks-nav">
    <h2 class="tasks-nav-title">{t('tasks.title')}</h2>
    <button class="tasks-nav-item" class:selected={currentList === ''} tabindex="-1" onclick={() => selectList('')}>{t('tasks.allTasks')}</button>
    {#if lists.length > 0}
      <span class="tasks-nav-heading">{t('tasks.listsShown')}</span>
    {/if}
    {#each lists as list, i (list.accountId + list.url)}
      {#if accountGroups.length && list.accountId !== lists[i - 1]?.accountId}
        {@const group = accountGroups.find((g) => g.id === list.accountId)}
        {#if group}<AccountHead {group} actions={accountHead} />{/if}
      {/if}
      {#if !accountGroups.length || !accountHead?.collapsed(list.accountId ?? '')}
      <div class="tasks-nav-list sidebar-row" class:selected={currentList === list.url}>
        <button type="button" class="toggle-switch" class:on={list.visible} style="--toggle-color: {list.color}" aria-pressed={list.visible}
          aria-label={t('calendar.toggle', { name: list.name })} onclick={() => onToggleList(list)}><span class="toggle-knob"></span></button>
        <button class="tasks-nav-item" class:hidden-list={!list.visible} tabindex="-1" onclick={() => selectList(list.url)}>{list.name}</button>
      </div>
      {/if}
    {/each}
    {#if lists.length === 0}
      <p class="tasks-note">{t('tasks.noLists')}</p>
    {/if}
    <div class="tasks-nav-options">
      <label class="tasks-option"><input type="checkbox" checked={showCompleted} onchange={(e) => setShowCompleted((e.currentTarget as HTMLInputElement).checked)} /> {t('tasks.showCompleted')}</label>    </div>
  </nav>

  <section class="tasks-list-pane">
    {#if error}<div class="tasks-error" role="alert">{error}</div>{/if}
    <div class="tasks-scroll">
      {#each groups as g (g.key)}
        <div class="tasks-group">
          <div class="tasks-group-label" class:overdue={g.key === 'overdue'}>{g.label}</div>
          {#each g.items as task (task.id)}
            <div class="task-row" class:selected={selectedId === task.id} class:done={task.status === 'COMPLETED'}>
              <button class="task-check" style="--dot: {colourOf(task.listUrl)}" aria-pressed={task.status === 'COMPLETED'}
                aria-label={task.status === 'COMPLETED' ? t('tasks.markNotComplete') : t('tasks.markComplete')}
                data-tooltip={task.status === 'COMPLETED' ? t('tasks.markNotComplete') : t('tasks.markComplete')}
                onclick={() => toggleDone(task)}>
                {#if task.status === 'COMPLETED'}
                  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
                {/if}
              </button>
              <button class="task-main" onclick={() => open(task)}>
                <span class="task-title">{task.title || '—'}</span>
                <span class="task-meta">
                  {#if task.status === 'IN-PROCESS'}<span>{t('tasks.statusInProgress')}</span>{/if}
                  {#if task.due}<span>{dueLabel(task.due)}</span>{/if}
                  {#if task.rrule}<span>{t('tasks.repeats')}</span>{/if}
                  {#if priorityLabel(task.priority)}<span class="task-priority" data-priority={task.priority <= 4 ? 'high' : task.priority === 5 ? 'medium' : 'low'}>{priorityLabel(task.priority)}</span>{/if}
                </span>
              </button>
            </div>
          {/each}
        </div>
      {:else}
        <p class="tasks-note tasks-empty">{t('tasks.empty')}</p>
      {/each}
    </div>
  </section>

  <section class="tasks-detail">
    {#if draft}
      <div class="tasks-form">
        <label class="form-row">
          <span class="form-label">{t('tasks.titleLabel')}</span>
          <input class="form-input" type="text" bind:value={draft.title} />
        </label>
        <label class="form-row">
          <span class="form-label">{t('tasks.description')}</span>
          <textarea class="form-input" rows="5" bind:value={draft.description}></textarea>
        </label>
        <div class="form-row">
          <span class="form-label">{t('tasks.due')}</span>
          <DatePicker bind:value={draft.due} placeholder={t('tasks.noDueDate')} optional />
        </div>
        <div class="form-row">
          <span class="form-label">{t('tasks.priority')}</span>
          <Select bind:value={draft.priority} options={priorityOptions} />
        </div>
        <div class="form-row">
          <span class="form-label">{t('tasks.status')}</span>
          <Select bind:value={draft.status} options={statusOptions} />
        </div>
        <div class="form-row">
          <span class="form-label">{t('tasks.repeat')}</span>
          <Select bind:value={draft.rrule} options={repeatOptions} />
        </div>
        {#if !draft.id}
          <div class="form-row">
            <span class="form-label">{t('tasks.list')}</span>
            <Select bind:value={draft.listUrl} options={listOptions} />
          </div>
        {/if}
        {#if saveError}<div class="tasks-error" role="alert">{saveError}</div>{/if}
        <div class="tasks-actions">
          <button class="btn btn-primary" disabled={saving || !draft.title.trim()} onclick={() => draft && save({ ...draft, title: draft.title.trim() })}>{t('common.save')}</button>
          <button class="btn btn-danger" disabled={saving} onclick={remove}>{draft.id ? t('common.delete') : t('common.cancel')}</button>
        </div>
      </div>
    {:else}
      <p class="tasks-note tasks-empty">{t('tasks.selectTask')}</p>
    {/if}
  </section>
</div>

<style>
  .tasks-view {
    display: flex;
    flex: 1;
    overflow: hidden;
    background-color: var(--bg-primary);
    gap: 4px;
  }
  .tasks-view button { outline: none; }

  .tasks-nav {
    width: 15%;
    min-width: 225px;
    max-width: 275px;
    flex-shrink: 0;
    background: var(--bg-secondary);
    display: flex;
    flex-direction: column;
    border-radius: 4px;
    gap: 2px;
    overflow-y: auto;
  }
  .tasks-nav-title {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
    padding: 8px 24px;
  }
  .tasks-nav-heading {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-tertiary);
    padding: 12px 16px 4px;
  }
  .tasks-nav-item {
    padding: 9px 16px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    text-align: left;
    border-left: 4px solid transparent;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tasks-nav-item:hover { background: var(--bg-hover); border-left-color: var(--border-hover); }
  .tasks-nav-item.selected {
    color: var(--text-primary);
    background: var(--bg-selected);
    font-weight: 600;
  }
  .tasks-nav-list .tasks-nav-item { flex: 1; min-width: 0; padding: 0; border: 0; background: none; font: inherit; color: inherit; }
  .tasks-nav-list .tasks-nav-item.hidden-list { color: var(--text-tertiary); }
  /* The same switch as the calendar filter in CalendarView, in the list's colour. */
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
  .toggle-switch.on { background: var(--toggle-color, var(--accent)); }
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
  .toggle-switch.on .toggle-knob { transform: translateX(14px); }
  .tasks-nav-options {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--border-light);
  }
  .tasks-option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }
  .tasks-option input { margin-top: 2px; accent-color: var(--accent); }

  .tasks-list-pane {
    width: 32%;
    min-width: 300px;
    max-width: 520px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    overflow: hidden;
    background-color: var(--bg-secondary);
    border-radius: 4px;
  }
  .tasks-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 8px;
  }
  .tasks-group-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-text);
    padding: 6px 16px;
    border-bottom: 1px solid var(--border-light);
  }
  .tasks-group-label.overdue { color: var(--danger); }
  .task-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px 12px 8px 16px;
    border-left: 4px solid transparent;
  }
  .task-row:hover { background: var(--bg-hover); }
  .task-row.selected { background: var(--bg-selected); border-left-color: var(--accent-text); }
  .task-check {
    width: 18px;
    height: 18px;
    margin-top: 1px;
    flex-shrink: 0;
    border-radius: 50%;
    border: 2px solid var(--dot);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-on-accent);
  }
  .task-row.done .task-check { background: var(--dot); }
  .task-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: left;
  }
  .task-title {
    font-size: 13px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task-row.done .task-title { color: var(--text-tertiary); text-decoration: line-through; }
  .task-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 11px;
    color: var(--text-secondary);
  }
  .task-priority[data-priority='high'] { color: var(--danger); font-weight: 600; }

  .tasks-detail {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    background: var(--bg-secondary);
    border-radius: 4px;
    padding: 16px 20px;
  }
  .tasks-form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 560px;
  }
  .form-row { display: flex; flex-direction: column; gap: 3px; }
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
    font-family: inherit;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-primary);
    color: var(--text-primary);
    outline: none;
    resize: vertical;
  }
  .form-input:focus { border-color: var(--accent-text); }
  .tasks-actions { display: flex; gap: 8px; }
  .btn {
    padding: 5px 12px;
    border-radius: 4px;
    font-size: 12px;
  }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn-primary { background: var(--accent); color: var(--text-on-accent); }
  .btn-primary:not(:disabled):hover { background: var(--accent-hover); }
  .btn-danger { color: var(--danger); border: 1px solid var(--danger); }
  .tasks-note {
    font-size: 12px;
    color: var(--text-tertiary);
    padding: 8px 16px;
  }
  .tasks-empty { padding: 24px 16px; text-align: center; }
  .tasks-error {
    margin: 0 12px;
    font-size: 12px;
    color: var(--danger);
  }
</style>
