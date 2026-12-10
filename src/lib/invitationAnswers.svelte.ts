// The answers given in this app, with when: the calendar keeps an answer but not its date, and a
// declined meeting leaves it.
import { loadSetting, saveSetting } from '$lib/data/dataService';

export interface InvitationAnswer { status: string; at: string; sequence: number }

const SETTING = 'invite.answers';
let answers = $state<Record<string, InvitationAnswer>>({});

export const loadAnswers = () => loadSetting(SETTING).then((v) => { if (v) answers = JSON.parse(v); }).catch(() => {});
export const answerTo = (accountId: string, uid: string): InvitationAnswer | undefined => answers[`${accountId}|${uid}`];

export function rememberAnswer(accountId: string, uid: string, status: string, sequence: number) {
  answers = { ...answers, [`${accountId}|${uid}`]: { status: status.toUpperCase(), at: new Date().toISOString(), sequence } };
  saveSetting(SETTING, JSON.stringify(answers)).catch(() => {});
}
