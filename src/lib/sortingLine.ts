// One muted line saying what put a message where it is: a sender rule, the AI with its
// probabilities, a rule, or a choice by hand.
import type { Email } from '$lib/types';
import { t } from '$lib/i18n/index.svelte';

const p = (x: number | null | undefined) => (x == null ? null : x.toFixed(2));

function aiFigures(e: Email): string {
  const v = e.aiVerdict;
  if (!v) return '';
  const parts = [
    p(v.pSpam) && t('sorting.spam', { p: p(v.pSpam)! }),
    p(v.pPhishing) && t('sorting.phishing', { p: p(v.pPhishing)! }),
    p(v.pPriority) && t('sorting.priority', { p: p(v.pPriority)! }),
  ].filter(Boolean);
  return parts.join(' · ');
}

const bucket = (e: Email) => ((e.isFocused ?? true) ? t('sorting.toPriority') : t('sorting.toRegular'));

export function sortingLine(e: Email): string {
  if (e.folder === 'junk') {
    if (e.senderRule?.junk === 'junk') return t('sorting.senderAlwaysJunk');
    if (e.aiVerdict?.action === 'junk' || (e.aiVerdict && !e.aiVerdict.action && e.aiVerdict.isJunk)) {
      const figures = aiFigures(e);
      return figures ? t('sorting.aiJunkWith', { figures }) : t('sorting.aiJunk');
    }
    return '';
  }
  if (e.folder !== 'inbox') return '';
  switch (e.focusSource) {
    case 'manual': return t('sorting.byHand');
    case 'sender_priority': return t('sorting.senderAlwaysPriority');
    case 'sender_regular': return t('sorting.senderAlwaysRegular');
    case 'ai_priority':
    case 'ai_regular': {
      const figures = aiFigures(e);
      return figures ? t('sorting.aiWith', { figures, bucket: bucket(e) }) : t('sorting.ai', { bucket: bucket(e) });
    }
    case 'gmail_personal': return t('sorting.ruleGmailPersonal');
    case 'gmail_category': return t('sorting.ruleGmailCategory');
    case 'no_reply': return t('sorting.ruleNoReply');
    case 'contact': return t('sorting.ruleContact');
    case 'earlier_recipient': return t('sorting.ruleEarlierRecipient');
    case 'unknown_sender': return t('sorting.ruleUnknownSender');
    default: return '';
  }
}
