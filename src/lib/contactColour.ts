// A contact's avatar colour, from the address alone so it never changes.

// Frozen: order and length decide every contact's colour; changing either recolours everyone.
export const CONTACT_PALETTE = ['#0078d4', '#498205', '#8764b8', '#ca5010', '#c50f1f', '#038387', '#6b69d6', '#bf0077', '#8e562e', '#5c7e10'] as const;

/** 32-bit FNV-1a over UTF-16 code units. */
export function fnv1a32(text: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash;
}

export function contactColourIndex(address: string): number {
  return fnv1a32(address.trim().toLowerCase()) % CONTACT_PALETTE.length;
}

export function contactColour(address: string): string {
  return CONTACT_PALETTE[contactColourIndex(address)];
}
