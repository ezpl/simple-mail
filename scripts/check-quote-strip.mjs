/**
 * check-quote-strip.mjs — bubbles hide quoted history and signatures, and "Show full message"
 * gives back the body exactly as received.
 *
 *   node scripts/check-quote-strip.mjs
 */

import { readFileSync } from 'node:fs';
import { splitBody, visibleBody, learnSignature } from '../src/lib/quoteStrip.ts';

let passed = 0, failures = 0;
const fail = (name, why) => { failures += 1; console.error(`  FAIL  ${name}: ${why}`); };
const ok = (name) => { passed += 1; console.log(`  ok    ${name}`); };
const hidden = { full: false, signature: false, quoted: false };

// NEW is written now, SIG is the signature, OLD is quoted history; whichever appear must land right.
function check(name, html, sender, learned = []) {
  const parts = splitBody(html, sender, learned);
  const shown = visibleBody(html, hidden, sender, learned);
  const problems = [];
  if (!shown.includes('NEW')) problems.push('new text hidden');
  if (shown.includes('OLD')) problems.push('quote shown');
  if (shown.includes('SIG')) problems.push('signature shown');
  if (html.includes('OLD') && !parts.quoted.includes('OLD')) problems.push('quote not offered');
  if (html.includes('SIG') && !parts.signature.includes('SIG')) problems.push('signature not offered');
  if (visibleBody(html, { full: true, signature: false, quoted: false }, sender, learned) !== html) problems.push('full message differs from the original');
  if (visibleBody(html, { full: false, signature: true, quoted: true }, sender, learned) !== html) problems.push('both toggles do not restore the original');
  if (problems.length) fail(name, problems.join('; ')); else ok(name);
}

// Shown exactly as received: nothing in it is a quote or a signature.
function keep(name, html, sender, learned = []) {
  if (visibleBody(html, hidden, sender, learned) !== html) fail(name, 'text hidden as a quote or signature');
  else ok(name);
}

const cases = {
  gmail: '<div dir="ltr">NEW text<br><div class="gmail_signature" data-smartmail="gmail_signature">SIG name</div></div><br><div class="gmail_quote"><div class="gmail_attr">On Mon, 2 Mar 2026 at 10:00, Bob &lt;bob@example.org&gt; wrote:<br></div><blockquote class="gmail_quote">OLD text</blockquote></div>',
  outlook: '<div>NEW text</div><div id="Signature"><p>SIG name</p></div><hr style="display:inline-block;width:98%" tabindex="-1"><div id="divRplyFwdMsg" dir="ltr"><b>From:</b> Bob<br><b>Sent:</b> Monday<br></div><div>OLD text</div>',
  outlookNorwegian: '<p>NEW text</p><p>-- <br>SIG name</p><p><b>Fra:</b> Bob &lt;bob@example.org&gt;<br><b>Sendt:</b> mandag 2. mars 2026<br><b>Til:</b> Me</p><p>OLD text</p>',
  apple: '<div>NEW text</div><div>-- </div><div>SIG name</div><div><br><blockquote type="cite"><div>On 2 Mar 2026, at 10:00, Bob wrote:</div><div>OLD text</div></blockquote></div>',
  thunderbird: '<p>NEW text</p><div class="moz-signature">SIG name</div><div class="moz-cite-prefix">Bob skrev 02.03.2026 10:00:</div><blockquote type="cite">OLD text</blockquote>',
  plain: '<pre>NEW text\n\n-- \nSIG name\n\nOn Mon, 2 Mar 2026, Bob wrote:\n&gt; OLD text\n</pre>',
  yahoo: '<div>NEW text</div><div id="yahoo_quoted_123" class="yahoo_quoted"><div>OLD text</div></div>',
  // The owner's report: an Outlook desktop reply to a meeting invitation.
  outlookAppointment: '<html><head><style>p.MsoNormal{margin:0cm;}</style></head><body lang="NO-BOK"><div class="WordSection1">'
    + '<p class="MsoNormal">Hei,<o:p></o:p></p><p class="MsoNormal"><o:p>&nbsp;</o:p></p>'
    + '<p class="MsoNormal">NEW Jeg kan dessverre ikke komme.<o:p></o:p></p><p class="MsoNormal">Har du noe\nforslag til gave?<o:p></o:p></p>'
    + '<p class="MsoNormal"><o:p>&nbsp;</o:p></p>'
    + '<p class="MsoNormal"><span style="mso-fareast-language:NO-BOK">Vennlig hilsen / Best regards<o:p></o:p></span></p>'
    + '<p class="MsoNormal"><b><span>SIG Kari Nordmann<o:p></o:p></span></b></p><p class="MsoNormal">Seniorrådgiver<o:p></o:p></p>'
    + '<p class="MsoNormal">Eksempel AS<o:p></o:p></p><p class="MsoNormal">Tlf: +47 22 33 44 55<o:p></o:p></p>'
    + '<p class="MsoNormal"><a href="mailto:kari@example.no">kari@example.no</a><o:p></o:p></p>'
    + '<p class="MsoNormal"><img width="120" height="40" src="cid:image001.png@01DA0000"><o:p></o:p></p>'
    + '<p class="MsoNormal"><o:p>&nbsp;</o:p></p>'
    + '<p class="MsoNormal">-----Opprinnelig avtale-----<br><b>Fra:</b> Ola Nordmann &lt;ola@example.no&gt; <br><b>Sendt:</b> mandag 7. desember 2026 09:12<br>'
    + '<b>Til:</b> Kari Nordmann<br><b>Emne:</b> Julelunsj<br><b>Når:</b> fredag 18. desember 2026 11:30-13:00 (UTC+01:00)<br><b>Hvor:</b> Microsoft Teams-møte<o:p></o:p></p>'
    + '<p class="MsoNormal">OLD _______________________________________________<o:p></o:p></p><p class="MsoNormal">Microsoft Teams-møte<o:p></o:p></p>'
    + '</div></body></html>',
  // The owner's second report: a signature that starts with the sender's name and has no sign-off.
  nameSignature: ['<div><p>NEW Her er tilbudet. Vi tar en prat neste uke, og si ifra dersom du har spørsmål til noe.</p><p>&nbsp;</p>'
    + '<p><!--SIG-->Glenn R. Larsen</p><p>Autorisert rådgiver bedriftsmarked</p><p>(Skade/person/personal/pensjon)</p><p>Mobil 402 22 243</p>'
    + '<p><img src="cid:logo"></p><p>Odal Sparebank</p><p>Sentrumsvegen 22, 2120 Sagstua</p>'
    + '<p><a href="https://www.odal-sparebank.no">www.odal-sparebank.no</a> <a href="#">LinkedIn</a> <a href="#">Facebook</a> <a href="#">Instagram</a></p></div>',
  'Glenn R. Larsen (Odal Sparebank)'],
  firstNameSignature: ['<p>NEW Sees i morgen.</p><p><!--SIG-->Glenn</p><p>Odal Sparebank</p><p>Mobil 402 22 243</p>', 'Larsen, Glenn'],
  contactBlock: '<div>NEW Det passer fint.</div><div><br></div><div><!--SIG-->Mobil +47 402 22 243</div><div>post@example.no</div><div>www.example.no</div>',
  bannerAbove: '<p>[EXTERNAL] This email originated from outside of the organization.</p><p>NEW text</p><p><b>From:</b> Bob<br><b>Sent:</b> Monday</p><p>OLD text</p>',
  bannerInQuote: '<p>NEW text</p><div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0cm 0cm 0cm"><p><b>Fra:</b> Bob<br><b>Sendt:</b> mandag<br><b>Til:</b> Meg</p></div><p>EKSTERN: Denne e-posten kommer fra utenfor organisasjonen.</p><p>OLD text</p>',
  sentFromPhone: '<div>NEW text</div><div><br></div><div><!--SIG-->Sendt fra min iPhone</div>',
  outlookMobile: '<div>NEW text</div><div><!--SIG-->Get Outlook for iOS</div><hr><div><b>From:</b> Bob<br><b>Sent:</b> Monday</div><div>OLD text</div>',
  teamsFooter: '<p>NEW text</p><p><!--SIG-->________________________________________________________________________________</p><p>Microsoft Teams meeting</p><p>Join on your computer or mobile app</p><p>Click here to join the meeting</p>',
  wrappedWrote: '<pre>NEW text\n\nOn Mon, 2 Mar 2026 at 10:00, Bob Example\n&lt;bob@example.org&gt; wrote:\nOLD text\n</pre>',
  plainText: 'NEW text\n\nMvh\nSIG Bob\n\n-----Original Message-----\nFrom: Bob\nSent: Monday\nOLD text',
  // Patterns after Mailgun Talon (Apache-2.0) and GitHub's email_reply_parser (MIT).
  appleForward: '<div>NEW text</div><div>Begin forwarded message:</div><div><b>From:</b> Bob</div><div>OLD text</div>',
  appleForwardNorwegian: 'NEW text\n\nStart på videresendt melding:\n\nOLD text',
  androidWrote: '<p>NEW text</p><p>---- Bob wrote ----</p><p>OLD text</p>',
  dateAddress: '<p>NEW text</p><p>2026-03-02 10:00 GMT+01:00 Bob &lt;bob@example.org&gt;:</p><p>OLD text</p>',
  headerWithoutFrom: '<p>NEW text</p><p><b>Sent:</b> Monday<br><b>To:</b> Me<br><b>Subject:</b> Lunch</p><p>OLD text</p>',
  headerWithoutFromNorwegian: '<p>NEW text</p><p><b>Emne:</b> Lunsj<br><b>Dato:</b> mandag</p><p>OLD text</p>',
  underscoreSignature: '<p>NEW text</p><p>__</p><p>SIG Bob</p>',
  dashName: '<p>NEW text</p><p>-SIG Bob</p>',
  // The written name differs from the display name: the address's local part, or the name's initials.
  writtenNameFromAddress: ['<p>NEW Sees i morgen.</p><p><!--SIG-->Espen</p><p>Mobil 402 22 243</p>', { name: 'E. Laget (Firma)', email: 'espen.laget@example.no' }],
  writtenInitials: ['<p>NEW Fint.</p><p><!--SIG-->GRL</p>', { name: 'Glenn R. Larsen', email: 'post@example.no' }],
  thanksThenName: ['<p>NEW Takk!</p><p><!--SIG-->Espen</p>', { name: 'Laget', email: 'espen@example.no' }],
};

// Gmail's forward separator in the app's languages plus Norwegian and Swedish, with text above it.
const forwards = [
  'Forwarded message', 'Videresendt melding', 'Weitergeleitete Nachricht', 'Message transféré', 'Mensaje reenviado',
  'Messaggio inoltrato', '転送されたメッセージ', '전달된 메시지', '转发的邮件', '轉寄的郵件', 'Vidarebefordrat meddelande',
  'Reply Message', 'Antwort Nachricht',
];
forwards.forEach((f) => { cases[`forward ${f}`] = `<div>NEW text</div><div>---------- ${f} ---------<br>OLD text</div>`; });

// Outlook separator lines, message and appointment, in the app's languages plus Norwegian, Danish and Swedish.
const separators = [
  '-----Original Message-----', '-----Original Appointment-----', '-----Opprinnelig melding-----', '-----Opprinnelig avtale-----',
  '-----Oprindelig meddelelse-----', '-----Oprindelig aftale-----', '-----Ursprungligt meddelande-----', '-----Ursprunglig avtalad tid-----',
  '-----Ursprüngliche Nachricht-----', '-----Ursprünglicher Termin-----', "-----Message d'origine-----", "-----Rendez-vous d'origine-----",
  '-----Mensaje original-----', '-----Cita original-----', '-----Messaggio originale-----', '-----Appuntamento originale-----',
  '-----元のメッセージ-----', '-----元の予定-----', '-----원본 메시지-----', '-----원래 약속-----', '-----原始邮件-----', '-----原始約會-----',
  '---- Original Message ----',
];
separators.forEach((sep, i) => { cases[`separator ${sep}`] = `<p>NEW text</p><p>${sep}<br>OLD text</p>`; });

// Header blocks without a separator: From and one more header line.
const headers = [
  ['From', 'Sent'], ['Fra', 'Sendt'], ['Från', 'Skickat'], ['Von', 'Gesendet'], ['De', 'Envoyé'], ['De', 'Enviado'],
  ['Da', 'Inviato'], ['差出人', '送信日時'], ['보낸 사람', '보낸 날짜'], ['发件人', '发送时间'], ['寄件者', '寄件日期'],
];
for (const [from, sent] of headers) cases[`header ${from}/${sent}`] = `<p>NEW text</p><p><b>${from}:</b> Bob<br><b>${sent}:</b> 2026-03-02 10:00</p><p>OLD text</p>`;

// The app's own reply and forward, in each app language, as replyBody.ts buildQuotedBody writes it
// (labels read from the language files): a top-bordered header block, a blank line, the original.
for (const lang of ['en', 'de', 'es', 'fr', 'it', 'ja', 'ko', 'zh-CN', 'zh-TW']) {
  const c = JSON.parse(readFileSync(new URL(`../src/lib/i18n/${lang}.json`, import.meta.url), 'utf8')).compose;
  const line = (label, value) => `<b>${label}:</b> ${value}<br>`;
  cases[`own reply ${lang}`] = '<div>NEW text</div><br><br><div class="quote-block"><div style="border:none; border-top:1px solid #e1e1e1; padding:3pt 0 0 0;">'
    + line(c.quoteFrom, 'Ann &lt;ann@example.org&gt;') + line(c.quoteSent, 'Monday 2 March 2026 10:00')
    + line(c.quoteTo, 'Bob &lt;bob@example.org&gt;') + line(c.quoteCc, 'Cy &lt;cy@example.org&gt;')
    + `<b>${c.quoteSubject}:</b> Lunch</div><br><div>OLD text</div></div>`;
}

// "On … wrote:" lines.
const wrote = [
  'On Mon, 2 Mar 2026 at 10:00, Bob wrote:', 'man. 2. mar. 2026 kl. 10:00 skrev Bob &lt;bob@example.org&gt;:', 'Den 2. mars 2026 skrev Bob følgende:',
  'Am 02.03.2026 um 10:00 schrieb Bob:', 'Le 2 mars 2026 à 10:00, Bob a écrit :', 'El 2 mar 2026, a las 10:00, Bob escribió:',
  'Il giorno 2 mar 2026, alle ore 10:00, Bob ha scritto:', '2026/03/02 10:00、Bob &lt;bob@example.org&gt;のメール:',
  '2026년 3월 2일 (월) 오전 10:00, Bob &lt;bob@example.org&gt;님이 작성:', 'Bob &lt;bob@example.org&gt; 于2026年3月2日周一 10:00写道：',
];
wrote.forEach((line, i) => { cases[`wrote ${i + 1}`] = `<div>NEW text</div><div>${line}</div><div>OLD text</div>`; });

// Sign-offs, each folding from the phrase on.
const closings = [
  'Vennlig hilsen', 'Med vennlig hilsen', 'Mvh', 'Hilsen', 'Best regards', 'Kind regards,', 'Regards', 'Mit freundlichen Grüßen',
  'Cordialement', 'Saludos', 'Cordiali saluti', 'Med venlig hilsen', 'Vänliga hälsningar', 'Mvh Bob',
];
closings.forEach((c) => { cases[`closing ${c}`] = `<p>NEW text</p><p>${c}</p><p>SIG Bob</p><p>Example AS</p>`; });

for (const [name, value] of Object.entries(cases)) {
  const [html, sender] = Array.isArray(value) ? value : [value, undefined];
  check(name, html, sender);
}

// A tail no rule recognises, learned from the sender's earlier messages.
const tail = '<p>Ha en fin dag!</p><p>Team Nord · Byggavdelingen</p>';
const earlier = ['<p>Møtet er flyttet.</p>', '<p>Jeg sender tegningene i morgen.</p><p>Si ifra om noe mangler.</p>', '<p>Rommet er booket.</p>']
  .map((b) => `${b}${tail}<p>Fra: Bob<br>Sendt: mandag</p><p>OLD quoted ${b}</p>`);
const expected = ['Ha en fin dag!', 'Team Nord · Byggavdelingen'];
const learnedOk = (name, got, want) => {
  if (JSON.stringify(got) === JSON.stringify(want)) ok(name); else fail(name, `learned ${JSON.stringify(got)}`);
};
learnedOk('learned from three', learnSignature(earlier), expected);
learnedOk('learned from two', learnSignature(earlier.slice(0, 2)), expected);
learnedOk('not learned when only two of four share it', learnSignature([...earlier.slice(0, 2), '<p>A</p><p>B</p>', '<p>C</p><p>D</p>']), []);
learnedOk('one plain line not learned', learnSignature(['<p>A</p><p>Ha en fin dag!</p>', '<p>B</p><p>Ha en fin dag!</p>', '<p>C</p><p>Ha en fin dag!</p>']), []);
learnedOk('leading thank-you not learned', learnSignature(['<p>A</p><p>Takk!</p><p>Team Nord</p><p>Bygg</p>', '<p>B</p><p>Takk!</p><p>Team Nord</p><p>Bygg</p>']), ['Team Nord', 'Bygg']);
check('learned signature', `<p>NEW Kan vi ta det på fredag?</p><!--SIG-->${tail}`, 'Bob', expected);
keep('learned signature alone', tail, 'Bob', expected);

// A forward with nothing written above the quote keeps it, a gateway banner above it included.
keep('forward', '<div class="gmail_quote">---------- Forwarded message ---------<br>OLD text</div>');
keep('forward under a banner', '<p>[EXTERNAL] This email originated from outside of the organization.</p><p><b>From:</b> Bob<br><b>Sent:</b> Monday</p><p>OLD text</p>');
// An indent is the writer's own text; the CSS in a document's head is not writing above a quote.
keep('indent', '<div dir="ltr">NEW text<blockquote style="margin:0 0 0 40px;border:none;padding:0px">NEW indented</blockquote>NEW after</div>');
keep('forwardDocument', '<html><head><style>P {margin-top:0;margin-bottom:0;}</style></head><body><hr><div id="divRplyFwdMsg"><b>From:</b> Bob<br><b>Sent:</b> Monday</div><div>OLD text</div></body></html>');
// A sign-off followed by real prose is not a signature, and one with nothing above it leaves nothing to show.
keep('closing then prose', '<p>NEW text</p><p>Hilsen</p><p>NEW Forresten, jeg glemte å nevne at møtet er flyttet til torsdag fordi rommet var opptatt den dagen og vi trenger projektoren.</p>');
keep('closing only', '<p>Mvh</p><p>Bob</p>');
keep('best of luck', '<p>NEW text</p><p>Best of luck with the launch</p>');
keep('event details', '<p>NEW text</p><p>Date: Friday</p><p>Where: Office</p>');
keep('name then prose', '<p>NEW text</p><p>Glenn</p><p>NEW Kan du ta med kaffe? Det er tomt her.</p>', 'Glenn R. Larsen');
keep('name only', '<p>Glenn R. Larsen</p><p>Mobil 402 22 243</p>', 'Glenn R. Larsen');
// One-line thank-yous stay, and so do header-like lines with no subject.
keep('thanks', '<p>Thanks</p>', { name: 'Bob Example', email: 'bob@example.org' });
keep('takk', '<p>Takk!</p>', { name: 'Espen Laget', email: 'espen@example.no' }, ['Takk!']);
keep('date and to without subject', '<p>NEW text</p><p>Date: Friday</p><p>To: everyone</p>');
keep('forward without text above', '<div>---------- Videresendt melding ---------<br>OLD text</div>');

console.log(`\n${passed} passed, ${failures} failed`);
if (failures > 0) process.exit(1);
