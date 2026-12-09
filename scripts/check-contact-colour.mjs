/**
 * check-contact-colour.mjs — a contact's colour must never move for a given address, colleagues share a
 * tone, and white initials stay readable on every colour.
 *
 *   node scripts/check-contact-colour.mjs
 */

import { contactColour, contactShade } from '../src/lib/contactColour.ts';

let failures = 0;
const check = (name, good, detail = '') => {
  if (good) console.log(`  ok    ${name}`);
  else { failures += 1; console.error(`  FAIL  ${name} ${detail}`); }
};

// Pinned: changing any of these recolours everyone.
const pinned = [
  ['alice@example.org', '#85475e'],
  ['  Alice@Example.ORG ', '#85475e'],
  ['ola.nordmann@nav.no', '#6e3e37'],
  ['jane@mail.acme.co.uk', '#054a5e'],
  ['espen@gmail.com', '#61295f'],
];
for (const [address, colour] of pinned) {
  const got = contactColour(address);
  check(`${JSON.stringify(address)} → ${colour}`, got === colour, `got ${got}`);
}

// Same organisation, related hue: subdomains and two-level suffixes fold into one domain.
const hueGap = (a, b) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
for (const [a, b] of [['ola@nav.no', 'kari@ansatt.nav.no'], ['anne@oslo.kommune.no', 'per@bym.oslo.kommune.no'], ['john@acme.co.uk', 'jane@mail.acme.co.uk']]) {
  const gap = hueGap(contactShade(a).h, contactShade(b).h);
  check(`${a} and ${b} share a tone`, gap <= 24, `hue gap ${gap}`);
}

// White initials: at least 4.5:1 on every colour, read back from the #rrggbb actually used.
const lin = (h) => [1, 3, 5].map((i) => { const v = parseInt(h.slice(i, i + 2), 16) / 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
const contrast = (h) => { const [r, g, b] = lin(h); return 1.05 / (0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05); };
let worst = Infinity;
for (let i = 0; i < 5000; i++) {
  worst = Math.min(worst, contrast(contactColour(`user${i}@org${i % 400}.example`)), contrast(contactColour(`p${i}@gmail.com`)));
}
check(`white initials at least 4.5:1 (worst ${worst.toFixed(2)})`, worst >= 4.5);

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nall contact colour checks passed');
