/**
 * check-quote-strip.mjs — bubbles hide quoted history and signatures, and "Show full message"
 * gives back the body exactly as received.
 *
 *   node scripts/check-quote-strip.mjs
 */

import { splitBody, visibleBody } from '../src/lib/quoteStrip.ts';

// NEW is written now, SIG is the signature, OLD is quoted history.
const cases = {
  gmail: '<div dir="ltr">NEW text<br><div class="gmail_signature" data-smartmail="gmail_signature">SIG name</div></div><br><div class="gmail_quote"><div class="gmail_attr">On Mon, 2 Mar 2026 at 10:00, Bob &lt;bob@example.org&gt; wrote:<br></div><blockquote class="gmail_quote">OLD text</blockquote></div>',
  outlook: '<div>NEW text</div><div id="Signature"><p>SIG name</p></div><hr style="display:inline-block;width:98%" tabindex="-1"><div id="divRplyFwdMsg" dir="ltr"><b>From:</b> Bob<br><b>Sent:</b> Monday<br></div><div>OLD text</div>',
  outlookNorwegian: '<p>NEW text</p><p>-- <br>SIG name</p><p><b>Fra:</b> Bob &lt;bob@example.org&gt;<br><b>Sendt:</b> mandag 2. mars 2026<br><b>Til:</b> Me</p><p>OLD text</p>',
  apple: '<div>NEW text</div><div>-- </div><div>SIG name</div><div><br><blockquote type="cite"><div>On 2 Mar 2026, at 10:00, Bob wrote:</div><div>OLD text</div></blockquote></div>',
  thunderbird: '<p>NEW text</p><div class="moz-signature">SIG name</div><div class="moz-cite-prefix">Bob skrev 02.03.2026 10:00:</div><blockquote type="cite">OLD text</blockquote>',
  plain: '<pre>NEW text\n\n-- \nSIG name\n\nOn Mon, 2 Mar 2026, Bob wrote:\n&gt; OLD text\n</pre>',
};

let failures = 0;
const fail = (name, why) => { failures += 1; console.error(`  FAIL  ${name}: ${why}`); };

for (const [name, html] of Object.entries(cases)) {
  const parts = splitBody(html);
  const shown = visibleBody(html, { full: false, signature: false, quoted: false });
  const problems = [];
  if (!shown.includes('NEW')) problems.push('new text hidden');
  if (shown.includes('OLD')) problems.push('quote shown');
  if (shown.includes('SIG')) problems.push('signature shown');
  if (!parts.quoted.includes('OLD')) problems.push('quote not offered');
  if (!parts.signature.includes('SIG')) problems.push('signature not offered');
  if (visibleBody(html, { full: true, signature: false, quoted: false }) !== html) problems.push('full message differs from the original');
  if (visibleBody(html, { full: false, signature: true, quoted: true }) !== html) problems.push('both toggles do not restore the original');
  if (problems.length) fail(name, problems.join('; ')); else console.log(`  ok    ${name}`);
}

// A forward with nothing written above the quote keeps it.
const forward = '<div class="gmail_quote">---------- Forwarded message ---------<br>OLD text</div>';
if (visibleBody(forward, { full: false, signature: false, quoted: false }) !== forward) fail('forward', 'quote-only message emptied');
else console.log('  ok    forward');

// An indent is the writer's own text; the CSS in a document's head is not writing above a quote.
const kept = {
  indent: '<div dir="ltr">NEW text<blockquote style="margin:0 0 0 40px;border:none;padding:0px">NEW indented</blockquote>NEW after</div>',
  forwardDocument: '<html><head><style>P {margin-top:0;margin-bottom:0;}</style></head><body><hr><div id="divRplyFwdMsg"><b>From:</b> Bob<br><b>Sent:</b> Monday</div><div>OLD text</div></body></html>',
};
for (const [name, html] of Object.entries(kept)) {
  if (visibleBody(html, { full: false, signature: false, quoted: false }) !== html) fail(name, 'text hidden as a quote');
  else console.log(`  ok    ${name}`);
}

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nall quote and signature checks passed');
