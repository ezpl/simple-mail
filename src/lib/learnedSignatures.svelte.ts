// Each sender's learned signature: the run of lines their stored messages end with (see learnSignature).
// Learned from mail already on this PC and kept in its database; learned again when newer mail is stored.

import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import { learnSignature } from '$lib/quoteStrip';
import { senderSignatureInputs, storeSenderSignature } from '$lib/data/dataService';

const NONE: readonly string[] = [];
const learned = new SvelteMap<string, readonly string[]>();
const asked = new Set<string>();
/** Addresses whose first lookup has answered, or has taken longer than a body is held back for. */
const looked = new SvelteSet<string>();
const HOLD_MS = 400;

/** The tail learned for an address; nothing until it has been looked up. */
export function learnedSignature(address: string): readonly string[] {
  return learned.get(address.toLowerCase()) ?? NONE;
}

/** Whether a body from this address can render now without being written again when its
 *  learned signature arrives a moment later. */
export function signatureSettled(address: string): boolean {
  return looked.has(address.toLowerCase());
}

/** Look the address up again whenever `newest` (its newest message as seen now) changes. */
export function refreshLearnedSignature(address: string, newest: string): void {
  const key = address.toLowerCase();
  if (!key || asked.has(`${key}\n${newest}`)) return;
  asked.add(`${key}\n${newest}`);
  const settle = () => { if (!looked.has(key)) looked.add(key); };
  const hold = setTimeout(settle, HOLD_MS);
  void (async () => {
    try {
      const inputs = await senderSignatureInputs(key);
      if (!inputs) return;
      let tail: string[];
      let store: Promise<void> | null = null;
      if (inputs.cached !== null) {
        tail = JSON.parse(inputs.cached) as string[];
      } else {
        tail = learnSignature(inputs.bodies);
        store = storeSenderSignature(key, inputs.basis, JSON.stringify(tail));
      }
      const before = learned.get(key) ?? NONE;
      if (before.length !== tail.length || before.some((l, i) => l !== tail[i])) learned.set(key, tail);
      settle();
      await store;
    } catch (e) {
      console.warn('Signature not learned:', e);
    } finally {
      clearTimeout(hold);
      settle();
    }
  })();
}
