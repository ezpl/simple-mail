import { invoke } from '@tauri-apps/api/core';

export type TaskStatus = 'NEEDS-ACTION' | 'IN-PROCESS' | 'COMPLETED';

export interface TaskList {
  url: string;
  name: string;
  color: string;
  visible: boolean;
  /** The owning account, set where several accounts are shown together. */
  accountId?: string;
}

export interface Task {
  /** '' for a task not saved yet. */
  id: string;
  listUrl: string;
  title: string;
  description: string;
  /** yyyy-MM-dd, or '' for no due date. */
  due: string;
  /** iCalendar PRIORITY: 0 none, 1 high, 5 medium, 9 low. */
  priority: number;
  status: TaskStatus;
  /** RRULE value, or ''. */
  rrule: string;
  accountId?: string;
}

export interface TaskData {
  lists: TaskList[];
  tasks: Task[];
}

function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

const EMPTY: TaskData = { lists: [], tasks: [] };

export async function getTasks(accountId: string): Promise<TaskData> {
  if (!inTauri()) return EMPTY;
  return invoke<TaskData>('get_tasks', { accountId });
}

export async function syncTasks(accountId: string): Promise<TaskData> {
  if (!inTauri()) return EMPTY;
  return invoke<TaskData>('sync_tasks', { accountId });
}

export function saveTask(accountId: string, task: Task): Promise<Task> {
  return invoke<Task>('save_task', { accountId, task });
}

export function deleteTask(accountId: string, taskId: string): Promise<void> {
  return invoke('delete_task', { accountId, taskId });
}

export function setTaskListVisible(accountId: string, url: string, visible: boolean): Promise<void> {
  return invoke('set_task_list_visible', { accountId, url, visible });
}

export const REPEATS = ['', 'FREQ=DAILY', 'FREQ=WEEKLY', 'FREQ=MONTHLY', 'FREQ=YEARLY'] as const;

function isoDay(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export function today(): string {
  return isoDay(new Date());
}

const ruleParts = (rrule: string) =>
  Object.fromEntries(rrule.toUpperCase().split(';').map((p) => p.split('=')).filter(([k, v]) => k && v)) as Record<string, string>;

/** The due date after `due` under an RRULE, or null when the series has ended or the rule is not one the app
 *  steps through (any BY part other than a weekly day list). */
export function nextDue(due: string, rrule: string): string | null {
  const r = ruleParts(rrule);
  if (!due || !['DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY'].includes(r.FREQ)) return null;
  if (Object.keys(r).some((k) => k.startsWith('BY') && !(k === 'BYDAY' && r.FREQ === 'WEEKLY'))) return null;
  const n = Math.max(1, Number(r.INTERVAL ?? 1) || 1);
  const [y, m, d] = due.split('-').map(Number);
  let next = new Date(y, m - 1, d);
  if (r.FREQ === 'DAILY') next.setDate(d + n);
  if (r.FREQ === 'WEEKLY') {
    const days = (r.BYDAY ?? '').split(',').map((t) => ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'].indexOf(t.slice(-2))).filter((x) => x >= 0);
    // A day list steps to the next listed day, jumping the skipped weeks of an interval after Sunday.
    if (!days.length) next.setDate(d + 7 * n);
    else do { next.setDate(next.getDate() + (next.getDay() === 0 ? 7 * (n - 1) + 1 : 1)); } while (!days.includes(next.getDay()));
  }
  // A month too short for the day falls on its last day.
  const months = r.FREQ === 'MONTHLY' ? n : r.FREQ === 'YEARLY' ? 12 * n : 0;
  if (months) next = new Date(y, m - 1 + months, Math.min(d, new Date(y, m + months, 0).getDate()));
  if (r.UNTIL && isoDay(next).replace(/-/g, '') > r.UNTIL.slice(0, 8)) return null;
  return isoDay(next);
}

/** Completing a repeating task moves it to its next due date instead of closing it; a COUNT counts down,
 *  since the next DTSTART is the new due date. */
export function completed(task: Task): Task {
  const next = nextDue(task.due, task.rrule);
  const count = Number(ruleParts(task.rrule).COUNT ?? 0);
  if (!next || count === 1) return { ...task, status: 'COMPLETED' };
  const rrule = count ? task.rrule.replace(/COUNT=\d+/i, `COUNT=${count - 1}`) : task.rrule;
  return { ...task, due: next, rrule, status: 'NEEDS-ACTION' };
}

const SHOW_IN_CALENDAR = 'tasks.showInCalendar';

export async function loadShowInCalendar(): Promise<boolean> {
  if (!inTauri()) return false;
  return (await invoke<string | null>('get_setting', { key: SHOW_IN_CALENDAR })) === '1';
}

export function saveShowInCalendar(on: boolean): Promise<void> {
  if (!inTauri()) return Promise.resolve();
  return invoke('set_setting', { key: SHOW_IN_CALENDAR, value: on ? '1' : '0' });
}
