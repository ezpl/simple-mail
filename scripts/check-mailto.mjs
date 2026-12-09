/**
 * check-mailto.mjs — a mailto: link (RFC 6068) fills the right fields of a new message.
 *
 *   node scripts/check-mailto.mjs
 */

import { parseMailto } from '../src/lib/mailto.ts';

let failures = 0;
function check(name, url, want) {
  const got = parseMailto(url);
  const wrong = Object.entries(want).filter(([k, v]) => got[k] !== v).map(([k, v]) => `${k}: ${JSON.stringify(got[k])} != ${JSON.stringify(v)}`);
  if (wrong.length === 0) console.log(`  ok    ${name}`);
  else { failures += 1; console.error(`  FAIL  ${name}\n        ${wrong.join('; ')}`); }
}

check('several addresses, headers in any case, encoded values', 'mailto:a@example.org,b%40example.org?CC=c@example.org&subject=Hello%20there%2C%20%C3%A6%C3%B8%C3%A5&BODY=Line%201%0D%0ALine+2', {
  to: 'a@example.org; b@example.org', cc: 'c@example.org', bcc: '', subject: 'Hello there, æøå', body: 'Line 1<br>Line+2', showCc: true,
});
check('to= header joins the address part', 'mailto:?to=x@example.org&to=y@example.org&bcc=z@example.org', {
  to: 'x@example.org; y@example.org', bcc: 'z@example.org', showBcc: true,
});
check('body is text, not markup', 'mailto:a@example.org?body=%3Cb%3Ehi%3C%2Fb%3E', { body: '&lt;b&gt;hi&lt;/b&gt;' });

console.log(failures === 0 ? '\nall mailto checks passed' : `\n${failures} mailto check(s) failed`);
process.exit(failures === 0 ? 0 : 1);
