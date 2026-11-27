/**
 * check-contact-colour.mjs — a contact's colour must never move for a given address.
 *
 *   node scripts/check-contact-colour.mjs
 */

import { contactColour, contactColourIndex } from '../src/lib/contactColour.ts';

// Expected values computed outside this code base with a reference FNV-1a.
const cases = [
  ['alice@example.org', 1, '#498205'],
  ['  Alice@Example.ORG ', 1, '#498205'],
  ['bob@example.com', 5, '#038387'],
  ['ola.nordmann@example.no', 9, '#5c7e10'],
];

let failures = 0;
for (const [address, index, colour] of cases) {
  const gotIndex = contactColourIndex(address);
  const gotColour = contactColour(address);
  if (gotIndex === index && gotColour === colour) console.log(`  ok    ${JSON.stringify(address)} → ${index}`);
  else { failures += 1; console.error(`  FAIL  ${JSON.stringify(address)}: index ${gotIndex}, colour ${gotColour}; expected ${index}, ${colour}`); }
}

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nall contact colour checks passed');
