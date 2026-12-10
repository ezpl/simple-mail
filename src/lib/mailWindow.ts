// What a separate mail window shows, and opening one.

import { invoke } from '@tauri-apps/api/core';
import type { ComposeMode, Email } from './types';

export type MailWindowRequest =
  | { kind: 'message'; accountId: string; email: Email; signature: string; ownAddresses: string[]; hasTrash: boolean; copies?: { accountId: string; id: string; hasTrash: boolean }[] }
  | { kind: 'eml'; accountId: string; path: string; signature: string }
  | { kind: 'compose'; accountId: string; mode: ComposeMode; mailto: string | null; signature: string };

export function openMailWindow(request: MailWindowRequest): void {
  invoke('open_mail_window', { request }).catch((err) => console.error('open_mail_window failed:', err));
}

/** The mailto: link or .eml path the app was started with, if any. */
export function launchMailArg(): Promise<string | null> {
  return invoke<string | null>('launch_mail_arg');
}

/** A mailto: link or an .eml path handed to the app at launch, in a window of its own. */
export function openMailArg(arg: string, accountId: string, signature: string): void {
  if (/^mailto:/i.test(arg)) openMailWindow({ kind: 'compose', accountId, mode: 'new', mailto: arg, signature });
  else openMailWindow({ kind: 'eml', accountId, path: arg, signature });
}
