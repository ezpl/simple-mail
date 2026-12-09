/**
 * check-auth-verdict.mjs — the reading pane warns on failed authentication, marks a sender nothing
 * vouches for, and stays quiet when the receiving server reported nothing.
 *
 *   node scripts/check-auth-verdict.mjs
 */

import { authVerdict } from '../src/lib/authVerdict.ts';

const cases = [
  ['spf=pass dkim=pass dmarc=pass', ''],
  ['spf=pass dkim=none dmarc=none', ''],
  ['spf=none dkim=pass dmarc=none', ''],
  ['spf=softfail dkim=pass dmarc=pass', 'warning'],
  ['spf=pass dkim=pass dmarc=fail', 'warning'],
  ['spf=permerror', 'warning'],
  ['spf=none dkim=none dmarc=none', 'unverified'],
  ['spf=neutral dkim=temperror', 'unverified'],
  ['dmarc=none', 'unverified'],
  ['', ''],
];

let failures = 0;
for (const [summary, want] of cases) {
  const got = authVerdict(summary);
  if (got !== want) { failures += 1; console.error(`  FAIL  "${summary}": ${got || '(nothing)'} instead of ${want || '(nothing)'}`); }
  else console.log(`  ok    "${summary}" → ${want || '(nothing)'}`);
}
console.log(`${cases.length - failures}/${cases.length} passed`);
process.exit(failures ? 1 : 0);
