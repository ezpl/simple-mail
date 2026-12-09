// Splits a message body into what was written now, its trailing signature and the quoted history.
// String-based like the rest of the body pipeline; a guess, so the reader can always see the original.
// The body is read as lines of text, each remembering where it starts in the HTML; every cut falls
// on such a start, so the three parts joined give back the body exactly.

export interface BodyParts { main: string; signature: string; quoted: string }

// Containers that only ever hold quoted history. A bare blockquote is an indent the writer typed.
const QUOTE_MARKERS: RegExp[] = [
  /<blockquote\b[^>]*\b(?:type\s*=\s*["']?cite\b|class\s*=\s*["'][^"']*quote)/i,
  /<div\b[^>]*\bclass\s*=\s*["'][^"']*\b(?:gmail_quote|yahoo_quoted|moz-cite-prefix)\b/i,
  /<(?:hr\b[^>]*>\s*)?<div\b[^>]*\bid\s*=\s*["']?divRplyFwdMsg\b/i,
];

const SIGNATURE_MARKERS: RegExp[] = [
  /<div\b[^>]*\b(?:class|data-smartmail)\s*=\s*["'][^"']*\bgmail_signature\b/i,
  /<div\b[^>]*\bclass\s*=\s*["'][^"']*\bmoz-signature\b/i,
  /<div\b[^>]*\bid\s*=\s*["']?(?:Signature|ms-outlook-mobile-signature)\b/i,
];

// ---- Lines -------------------------------------------------------------------------------------

interface Line {
  text: string;
  /** Where a cut before this line falls in the HTML. */
  at: number;
  /** Where the line's own text starts. */
  textAt: number;
  /** An empty line or paragraph comes before it. */
  blankBefore: boolean;
}

const BLOCK_TAGS = new Set(
  'p div br hr li ul ol dl dt dd tr td th table tbody thead tfoot blockquote pre h1 h2 h3 h4 h5 h6 section article header footer center address'.split(' '),
);
const SKIPPED_TAGS = new Set(['head', 'style', 'script', 'title']);
const TOKEN = /<!--[\s\S]*?-->|<![^>]*>|<\?[^>]*>|<(\/?)([a-zA-Z][\w:-]*)\b[^>]*>|\n|[^<\n]+|</g;
const ENTITIES: Record<string, string> = {
  nbsp: ' ', amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", ndash: '–', mdash: '—', hellip: '…',
  aelig: 'æ', oslash: 'ø', aring: 'å', auml: 'ä', ouml: 'ö', uuml: 'ü', szlig: 'ß', eacute: 'é',
  egrave: 'è', ecirc: 'ê', agrave: 'à', aacute: 'á', acirc: 'â', ccedil: 'ç', ntilde: 'ñ',
  oacute: 'ó', ograve: 'ò', iacute: 'í', uacute: 'ú', ugrave: 'ù',
};

function decode(s: string): string {
  return s.replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (_, e: string) => {
    if (e[0] === '#') {
      const n = e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      try { return String.fromCodePoint(n); } catch { return ' '; }
    }
    return ENTITIES[e.toLowerCase()] ?? ' ';
  });
}
const tidy = (s: string) => s.replace(/[\s ​-‍﻿]+/g, ' ').trim();

function toLines(html: string): Line[] {
  const lines: Line[] = [];
  const lower = html.toLowerCase();
  // A body with no markup at all is plain text, where a newline ends a line as it does inside <pre>.
  const plain = !/<\/?(?:p|div|br|span|html|body|table|pre|a|b|i|font|img)\b[^>]*>/i.test(html);
  let cur = '', started = false, at = 0, textAt = 0, pre = 0;
  // Since the last line: end of the last closing block tag, first opening block tag, line breaks,
  // and whether an opened block closed again with nothing in it.
  let gapClose = -1, gapOpen = -1, breaks = 0, openInGap = false, blank = false;

  const flush = () => {
    if (started) {
      lines.push({ text: tidy(decode(cur)), at, textAt, blankBefore: blank });
      gapClose = gapOpen = -1; breaks = 0; openInGap = false; blank = false;
    }
    cur = ''; started = false;
  };

  TOKEN.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = TOKEN.exec(html))) {
    const tok = m[0], i = m.index;
    if (m[2] !== undefined) {
      const name = m[2].toLowerCase(), closing = m[1] === '/';
      if (!closing && SKIPPED_TAGS.has(name) && !tok.endsWith('/>')) {
        const end = lower.indexOf(`</${name}`, TOKEN.lastIndex);
        const gt = end < 0 ? -1 : html.indexOf('>', end);
        TOKEN.lastIndex = gt < 0 ? html.length : gt + 1;
        continue;
      }
      if (name === 'pre') pre = Math.max(0, pre + (closing ? -1 : 1));
      if (!BLOCK_TAGS.has(name)) continue;
      flush();
      if (name === 'br') { breaks += 1; if (breaks >= 2) blank = true; }
      if (closing) {
        if (openInGap) blank = true;
        gapClose = TOKEN.lastIndex; gapOpen = -1;
      } else {
        if (name !== 'br' && name !== 'hr') openInGap = true;
        if (gapOpen < 0) gapOpen = i;
      }
    } else if (tok === '\n') {
      if (pre > 0 || plain) {
        flush();
        breaks += 1; if (breaks >= 2) blank = true;
        gapClose = TOKEN.lastIndex; gapOpen = -1;
      } else cur += ' ';
    } else if (/^<[!?]/.test(tok)) {
      continue;
    } else {
      if (!started && tidy(decode(tok))) {
        started = true; textAt = i;
        at = gapClose >= 0 ? gapClose : gapOpen >= 0 ? gapOpen : i;
      }
      cur += tok;
    }
  }
  flush();
  return lines;
}

// ---- What a line is ----------------------------------------------------------------------------

// Outlook's "-----Original Message-----" and its siblings, in any language and with any dashes.
const SEPARATOR = /^[-_=]{2,}\s*([^-_=].{0,60}?)\s*[-_=]{2,}$/;
const SEPARATOR_WORDS = /original|opprinnel|oprindel|ursprüng|ursprung|origine|元のメッセージ|元の予定|原始|원본|원래/i;

const FROM_LABELS = new Set(['from', 'fra', 'från', 'von', 'de', 'da', '差出人', '보낸 사람', '发件人', '寄件者', '寄件人']);
const HEADER_LABELS = new Set([
  ...FROM_LABELS,
  'sent', 'to', 'cc', 'bcc', 'subject', 'date', 'when', 'where',
  'sendt', 'til', 'kopi', 'blindkopi', 'emne', 'dato', 'når', 'hvor', 'hvornår', 'sted',
  'skickat', 'till', 'kopia', 'ämne', 'datum', 'när', 'var', 'plats',
  'gesendet', 'an', 'betreff', 'wann', 'wo', 'ort',
  'envoyé', 'à', 'a', 'objet', 'quand', 'où', 'emplacement',
  'enviado', 'para', 'asunto', 'fecha', 'cuándo', 'dónde', 'ubicación',
  'inviato', 'oggetto', 'data', 'quando', 'dove', 'luogo',
  '送信日時', '宛先', '件名', '日時', '場所',
  '보낸 날짜', '받는 사람', '참조', '제목', '날짜', '시간', '위치',
  '发送时间', '收件人', '抄送', '主题', '时间', '地点', '位置', '日期',
  '寄件日期', '收件者', '副本', '主旨', '時間', '地點',
]);
function headerLabel(text: string): string | null {
  const m = /^([^:：]{1,20}?)\s*[:：]/.exec(text);
  const label = m?.[1].toLowerCase();
  return label && HEADER_LABELS.has(label) ? label : null;
}

// The "On … wrote:" line that Gmail, Apple Mail and Thunderbird put above a quote.
const WROTE = /(?:\bwrote|\b(?:skrev|schrieb)\b.{0,200}|a écrit|escribió|ha scritto|のメール|書きました|작성|写道|寫道)\s*[:：]\s*$/iu;
const WROTE_OPENER = /^(?:On|Den|Am|Le|El|Il|Op)\b/;
const isWrote = (text: string) => text.length <= 400 && /[\d@]/.test(text) && WROTE.test(text);

// A gateway's warning put above a message ("[EXTERNAL] …"); never the writer's own text.
const BANNER = /^[[(]?\s*(?:external|ekstern|extern|externe|externo|esterno|caution|warning|advarsel|varning|achtung|attention|外部|외부)\b|outside (?:of )?(?:your|the) organi[sz]ation|utenfor (?:din |vår )?(?:organisasjon|virksomhet)|uden for (?:din |vores )?organisation|utanför (?:din |vår )?organisation|außerhalb (?:Ihrer|der) Organisation|extérieur de (?:votre|l')organisation|fuera de (?:su|la) organización|esterno all'organizzazione/i;
const isBanner = (text: string) => text.length <= 400 && BANNER.test(text);

// Sign-off phrases that open a signature, matched at the start of a line.
const CLOSING = new RegExp(
  '^(?:' + [
    'med vennlig hilsen', 'vennlig hilsen', 'med vennleg helsing', 'vennleg helsing', 'beste hilsen', 'mange hilsener',
    'hilsener', 'hilsen', 'helsing', 'mvh', 'vh',
    'med venlig hilsen', 'venlig hilsen', 'bedste hilsner', 'mange hilsner', 'kærlig hilsen', 'hilsner',
    'med vänliga hälsningar', 'vänliga hälsningar', 'bästa hälsningar', 'hälsningar', 'vänligen',
    'best regards', 'kind regards', 'warm regards', 'warmest regards', 'many thanks', 'best wishes',
    'yours sincerely', 'yours faithfully', 'sincerely', 'regards', 'cheers', 'best',
    'mit freundlichen grüßen', 'mit freundlichen grüssen', 'freundliche grüße', 'freundliche grüsse',
    'viele grüße', 'viele grüsse', 'beste grüße', 'beste grüsse', 'liebe grüße', 'herzliche grüße',
    'grüße', 'grüsse', 'gruß', 'gruss', 'mfg', 'lg', 'vg',
    'bien cordialement', 'cordialement', 'bien à vous', 'meilleures salutations', 'salutations',
    'saludos cordiales', 'un cordial saludo', 'un saludo', 'saludos', 'atentamente',
    'cordiali saluti', 'distinti saluti', 'un saluto', 'saluti', 'cordialmente',
    'よろしくお願いいたします', 'よろしくお願いします', '敬具',
    '드림',
    '此致敬礼', '此致敬禮', '此致', '祝好',
  ].join('|') + ')(?=$|[\\s,，.。!！:：;/–—-])',
  'iu',
);
// The phrase alone, with a name, or with a second phrase ("Vennlig hilsen / Best regards").
function isClosing(text: string): boolean {
  const m = CLOSING.exec(text);
  if (!m || text.length > 60) return false;
  const rest = text.slice(m[0].length).replace(/^[\s,，.。!！:：;/–—-]+/, '');
  if (!rest || CLOSING.test(rest)) return true;
  const words = rest.split(' ');
  return words.length <= 4 && !/^\p{Ll}/u.test(rest);
}

const SENT_FROM = /^(?:sent from|sendt fra|skickat från|von meinem|gesendet von|envoyé de|enviado desde|inviato da|get outlook for|hent outlook for|få outlook för|obtenir outlook pour|obtener outlook para|scarica outlook per|outlook für \w+ beziehen|iphone ?から送信|从我的|從我的|.{0,20}에서 보냄)/i;
const TEAMS = /^microsoft teams[- ](?:meeting|møte|møde|möte|besprechung|réunion|reunión|riunione|会議|모임|会议|會議)/i;

const DISCLAIMER = /confidential|konfidensiell|fortrolig|konfidentiell|vertraulich|confidentiel|confidencial|riservat|intended recipient|taushetsplikt|disclaimer|ansvarsfraskrivelse/i;
const words = (text: string) => text.split(' ').length;
// A sentence: a word of two or more letters ended by . ! or ? ("Glenn R. Larsen" is not one).
const isSentence = (text: string) => /\p{L}{2,}[.!?](?:\s|$)/u.test(text) && !/^(?:www\.|https?:)/i.test(text);
// Phone, e-mail, web, postal address or social links.
const isContact = (text: string) =>
  /^(?:[\p{L}.]{1,12}\.?:?\s*)?\+?[\d\s().\/-]{6,}$/u.test(text)
  || /\S@\S+\.\S/.test(text)
  || /(?:^|\s)(?:www\.|https?:\/\/)|\.(?:com|no|net|org|se|dk|de|io)(?:\/\S*)?$/i.test(text)
  || /\b\d{4,5} \p{Lu}\p{L}+/u.test(text)
  || /^(?:(?:linkedin|facebook|instagram|twitter|x|youtube|tiktok)\s*[|·•,]?\s*)+$/i.test(text);
// Signature material: contact details or a short line that is not a sentence.
const isSignatureLine = (text: string) =>
  isContact(text) || DISCLAIMER.test(text) || (words(text) <= 10 && text.length <= 80 && !isSentence(text));
// After a sign-off, anything but a long line of prose.
const isAfterClosing = (text: string) => DISCLAIMER.test(text) || words(text) <= 15;

const MAX_SIGNATURE_LINES = 25;
function tailIs(lines: Line[], from: number, test: (text: string) => boolean): boolean {
  return lines.length - from <= MAX_SIGNATURE_LINES && lines.slice(from).every((l) => test(l.text));
}

// "Glenn R. Larsen (Odal Sparebank)" is written "Glenn R. Larsen" or "Glenn"; "Larsen, Glenn" is turned round.
function nameForms(sender: string | undefined): Set<string> {
  const forms = new Set<string>();
  let name = tidy((sender ?? '').replace(/\([^)]*\)|\[[^\]]*\]|["']/g, ' ')).toLowerCase();
  if (!name || name.includes('@')) return forms;
  const comma = /^([^,]+),\s*(.+)$/.exec(name);
  if (comma) name = `${comma[2]} ${comma[1]}`;
  forms.add(name);
  const first = name.split(' ')[0];
  if (first.length >= 2) forms.add(first);
  return forms;
}

// ---- Cutting -----------------------------------------------------------------------------------

function earliest(html: string, patterns: RegExp[]): number {
  let at = -1;
  for (const p of patterns) {
    const m = p.exec(html);
    if (m && (at < 0 || m.index < at)) at = m.index;
  }
  return at;
}

function quoteStart(lines: Line[]): number {
  for (let i = 0; i < lines.length; i++) {
    const text = lines[i].text;
    const sep = SEPARATOR.exec(text);
    if (sep && SEPARATOR_WORDS.test(sep[1])) return lines[i].at;
    if (isWrote(text)) return lines[i].at;
    if (WROTE_OPENER.test(text) && i + 1 < lines.length && !isWrote(lines[i + 1].text)
      && isWrote(`${text} ${lines[i + 1].text}`)) return lines[i].at;
    if (text.startsWith('>')) return lines[i].at;
    // Outlook's header block without a separator line: two or more header lines, one of them "From".
    let j = i, from = false;
    for (; j < lines.length; j++) {
      const label = headerLabel(lines[j].text);
      if (!label) break;
      from ||= FROM_LABELS.has(label);
    }
    if (j - i >= 2 && from) return lines[i].at;
  }
  return -1;
}

function signatureStart(html: string, lines: Line[], sender: string | undefined): number[] {
  const starts: number[] = [];
  const marker = earliest(html, SIGNATURE_MARKERS);
  if (marker >= 0) starts.push(marker);
  const names = nameForms(sender);
  for (let i = lines.length - 1; i >= 0; i--) {
    const text = lines[i].text;
    if (text === '--') { starts.push(lines[i].at); break; }
  }
  for (let i = 0; i < lines.length; i++) {
    const text = lines[i].text;
    if (isClosing(text) && tailIs(lines, i + 1, isAfterClosing)) starts.push(lines[i].at);
    else if (SENT_FROM.test(text) && tailIs(lines, i + 1, isSignatureLine)) starts.push(lines[i].at);
    else if (TEAMS.test(text) && tailIs(lines, i + 1, isAfterClosing)) {
      starts.push(i > 0 && /^_{10,}$/.test(lines[i - 1].text) ? lines[i - 1].at : lines[i].at);
    } else if (names.has(text.toLowerCase().replace(/[.,]$/, '')) && tailIs(lines, i + 1, isSignatureLine)) starts.push(lines[i].at);
    else if (lines[i].blankBefore && tailIs(lines, i, isContact)) starts.push(lines[i].at);
  }
  return starts;
}

export function splitBody(html: string, sender?: string): BodyParts {
  const lines = toLines(html);
  // A cut needs the writer's own words above it, or a forward with nothing above its quote would show empty.
  const hasReply = (cut: number) => lines.some((l) => l.textAt < cut && !isBanner(l.text) && /[\p{L}\p{N}]/u.test(l.text));

  let main = html, quoted = '', signature = '';
  const q = [earliest(html, QUOTE_MARKERS), quoteStart(lines)].filter((c) => c >= 0 && hasReply(c));
  if (q.length) {
    const cut = Math.min(...q);
    quoted = html.slice(cut); main = html.slice(0, cut);
  }

  const kept = lines.filter((l) => l.textAt < main.length);
  const s = signatureStart(main, kept, sender).filter((c) => c < main.length && hasReply(c));
  if (s.length) {
    const cut = Math.min(...s);
    signature = main.slice(cut); main = main.slice(0, cut);
  }
  return { main, signature, quoted };
}

export interface ShowParts { full: boolean; signature: boolean; quoted: boolean }

/** The body to render: the original as received when `full`, otherwise the shown parts. */
export function visibleBody(html: string, show: ShowParts, sender?: string): string {
  if (show.full) return html;
  const parts = splitBody(html, sender);
  return parts.main + (show.signature ? parts.signature : '') + (show.quoted ? parts.quoted : '');
}
