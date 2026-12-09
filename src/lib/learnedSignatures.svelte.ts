// Each sender's learned signature: the run of lines their stored messages end with (see learnSignature).
// Learned from mail already on this PC and kept in its database; learned again when newer mail is stored.

import { SvelteMap } from 'svelte/reactivity';
import { learnSignature } from '$lib/quoteStrip';
import { senderSignatureInputs, storeSenderSignature } from '$lib/data/dataService';

const NONE: readonly string[] = [];
const learned = new SvelteMap<string, readonly string[]>();
const asked = new Set<string>();

/** The tail learned for an address; nothing until it has been looked up. */
export function learnedSignature(address: string): readonly string[] {
  return learned.get(address.toLowerCase()) ?? NONE;
}

/** Look the address up again whenever `newest` (its newest message as seen now) changes. */
export function refreshLearnedSignature(address: string, newest: string): void {
  const key = address.toLowerCase();
  if (!key || asked.has(`${key}\n${newest}`)) return;
  asked.add(`${key}\n${newest}`);
  void (async () => {
    try {
      const inputs = await senderSignatureInputs(key);
      if (!inputs) return;
      let tail: string[];
      if (inputs.cached !== null) {
        tail = JSON.parse(inputs.cached) as string[];
      } else {
        tail = learnSignature(inputs.bodies);
        await storeSenderSignature(key, inputs.basis, JSON.stringify(tail));
      }
      const before = learned.get(key) ?? NONE;
      if (before.length !== tail.length || before.some((l, i) => l !== tail[i])) learned.set(key, tail);
    } catch (e) {
      console.warn('Signature not learned:', e);
    }
  })();
}
