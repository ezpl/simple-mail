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

/** The due date after `due` under a simple RRULE, or null when the rule is not one the app steps through. */
export function nextDue(due: string, rrule: string): string | null {
  const freq = /FREQ=(DAILY|WEEKLY|MONTHLY|YEARLY)/.exec(rrule)?.[1];
  if (!due || !freq) return null;
  const n = Number(/INTERVAL=(\d+)/.exec(rrule)?.[1] ?? 1);
  const [y, m, d] = due.split('-').map(Number);
  const next = new Date(y, m - 1, d);
  if (freq === 'DAILY') next.setDate(next.getDate() + n);
  if (freq === 'WEEKLY') next.setDate(next.getDate() + 7 * n);
  if (freq === 'MONTHLY') next.setMonth(next.getMonth() + n);
  if (freq === 'YEARLY') next.setFullYear(next.getFullYear() + n);
  return isoDay(next);
}

/** Completing a repeating task moves it to its next due date instead of closing it. */
export function completed(task: Task): Task {
  const next = nextDue(task.due, task.rrule);
  return next ? { ...task, due: next, status: 'NEEDS-ACTION' } : { ...task, status: 'COMPLETED' };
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
