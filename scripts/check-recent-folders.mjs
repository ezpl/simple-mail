/**
 * check-recent-folders.mjs — assert the Move to menu's recent list: newest first, no repeats, five at most.
 *
 *   node scripts/check-recent-folders.mjs
 */

import { rememberFolder, parseRecentFolders } from '../src/lib/recentFolders.ts';

let failed = 0;
function check(name, actual, expected) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) { failed++; console.error(`FAIL ${name}: got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`); }
}

check('first use', rememberFolder([], 'imap:A'), ['imap:A']);
check('newest first', rememberFolder(['imap:A'], 'imap:B'), ['imap:B', 'imap:A']);
check('reuse moves to the top', rememberFolder(['imap:A', 'imap:B', 'imap:C'], 'imap:C'), ['imap:C', 'imap:A', 'imap:B']);
check('five at most', rememberFolder(['a', 'b', 'c', 'd', 'e'], 'f'), ['f', 'a', 'b', 'c', 'd']);
check('stored list', parseRecentFolders('["imap:A","inbox"]'), ['imap:A', 'inbox']);
check('nothing stored', parseRecentFolders(null), []);
check('damaged setting', parseRecentFolders('{oops'), []);

if (failed) { console.error(`${failed} failed`); process.exit(1); }
console.log('recent folders checks passed');
