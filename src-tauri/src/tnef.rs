//! Minimal TNEF (winmail.dat, application/ms-tnef) reader following [MS-OXTNEF]: attached
//! files, the body as HTML and a meeting request as iCalendar. Input is untrusted, so every
//! length is checked against the remaining data.

const SIGNATURE: u32 = 0x223E_9F78;
const LEVEL_MESSAGE: u8 = 1;
const LEVEL_ATTACHMENT: u8 = 2;
const ATT_BODY: u32 = 0x0002_800C;
const ATT_MESSAGE_CLASS: u32 = 0x0007_8008;
const ATT_SUBJECT: u32 = 0x0001_8004;
const ATT_MSG_PROPS: u32 = 0x0006_9003;
const ATT_RECIP_TABLE: u32 = 0x0006_9004;
const PR_BODY: u16 = 0x1000;
const PR_RTF_COMPRESSED: u16 = 0x1009;
const PR_BODY_HTML: u16 = 0x1013;
const PR_INTERNET_CPID: u16 = 0x3FDE;
/// Larger RTF is not unpacked; the crate allocates the declared size up front.
const MAX_RTF_BYTES: u32 = 32 * 1024 * 1024;
/// A picture is inlined only while the body stays below this; past it, it is listed as a file.
pub(crate) const MAX_INLINED_BODY_BYTES: usize = 32 * 1024 * 1024;
const ATT_ATTACH_REND_DATA: u32 = 0x0006_9002;
const ATT_ATTACH_TITLE: u32 = 0x0001_8010;
const ATT_ATTACH_DATA: u32 = 0x0006_800F;
const ATT_ATTACHMENT: u32 = 0x0006_9005;
const PR_ATTACH_LONG_FILENAME: u16 = 0x3707;
const PR_RENDERING_POSITION: u16 = 0x370B;
const PR_ATTACH_MIME_TAG: u16 = 0x370E;
const PR_ATTACH_CONTENT_ID: u16 = 0x3712;
const MAX_ATTACHMENTS: usize = 500;
const MAX_RECIPIENTS: u32 = 1000;
const MAX_DESCRIPTION_CHARS: usize = 20_000;

const PSETID_APPOINTMENT: [u8; 16] = [0x02, 0x20, 0x06, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const PSETID_MEETING: [u8; 16] = [0x90, 0xDA, 0xD8, 0x6E, 0x0B, 0x45, 0x1B, 0x10, 0x98, 0xDA, 0x00, 0xAA, 0x00, 0x3F, 0x13, 0x05];

pub const MIME_TYPE: &str = "application/ms-tnef";

/// Starts the stored body of a message whose winmail.dat was converted, so the reading pane says so.
pub const CONVERTED_MARK: &str = "<!--simple-mail:winmail-converted-->";

/// Name of the iCalendar file made from a meeting request, which the invitation card reads.
pub const MEETING_FILENAME: &str = "meeting.ics";

#[derive(Debug, PartialEq)]
pub struct TnefFile {
    pub filename: String,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub struct TnefError;

/// What a winmail.dat holds: its files, and its body as HTML when it has one.
/// Pictures the body shows are in the HTML, not in `files`.
#[derive(Debug, PartialEq, Default)]
pub struct TnefMessage {
    pub files: Vec<TnefFile>,
    pub html: Option<String>,
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], TnefError> {
        let end = self.pos.checked_add(n).ok_or(TnefError)?;
        let s = self.buf.get(self.pos..end).ok_or(TnefError)?;
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, TnefError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, TnefError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, TnefError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn done(&self) -> bool {
        self.pos >= self.buf.len()
    }
}

#[derive(Default)]
struct Attachment {
    title: String,
    long: Option<String>,
    data: Option<Vec<u8>>,
    mime: Option<String>,
    cid: Option<String>,
    /// PR_RENDERING_POSITION; u32::MAX means not placed in the text.
    position: Option<u32>,
}

impl Attachment {
    fn read_props(&mut self, block: &[u8]) -> Result<(), TnefError> {
        props(block, |p| match (p.id, p.base) {
            (PR_ATTACH_LONG_FILENAME, 0x001E | 0x001F) if self.long.is_none() => self.long = p.text(),
            (PR_ATTACH_MIME_TAG, 0x001E | 0x001F) => self.mime = p.text(),
            (PR_ATTACH_CONTENT_ID, 0x001E | 0x001F) => self.cid = p.text().map(|c| c.trim_matches(['<', '>']).to_string()),
            (PR_RENDERING_POSITION, 0x0003) => self.position = p.u32(),
            _ => {}
        }).map(|_| ())
    }

    fn filename(&self) -> String {
        self.long.clone().filter(|n| !n.trim().is_empty())
            .or(Some(self.title.clone()).filter(|n| !n.trim().is_empty()))
            .unwrap_or_else(|| "attachment".to_string())
    }

    /// The image's type, when the attachment is a picture.
    fn image_type(&self) -> Option<String> {
        let mime = self.mime.clone().filter(|m| m.contains('/'))
            .unwrap_or_else(|| mime_guess::from_path(self.filename()).first_or_octet_stream().essence_str().to_string());
        mime.to_ascii_lowercase().starts_with("image/").then_some(mime)
    }
}

/// Decode a winmail.dat body into its attached files and body. Attachments
/// without data (embedded messages, OLE objects) are skipped.
pub fn decode(input: &[u8]) -> Result<TnefMessage, TnefError> {
    let mut r = Reader { buf: input, pos: 0 };
    if r.u32()? != SIGNATURE {
        return Err(TnefError);
    }
    r.u16()?; // legacy key
    let mut atts: Vec<Attachment> = Vec::new();
    let mut body = Body::default();
    let mut meeting = Meeting::default();
    while !r.done() {
        let level = r.u8()?;
        let id = r.u32()?;
        let len = r.u32()? as usize;
        let data = r.take(len)?;
        r.u16()?; // checksum
        if level == LEVEL_MESSAGE {
            match id {
                ATT_BODY => body.plain = Some(decode_8bit(data)),
                ATT_MESSAGE_CLASS => meeting.class = decode_8bit(data),
                ATT_SUBJECT => { meeting.subject.get_or_insert_with(|| decode_8bit(data)); }
                // A malformed property block only costs what it holds.
                ATT_MSG_PROPS => { let _ = body.read_props(data); let _ = meeting.read_props(data); }
                ATT_RECIP_TABLE => { let _ = meeting.read_recipients(data); }
                _ => {}
            }
            continue;
        }
        if level != LEVEL_ATTACHMENT {
            continue;
        }
        if id == ATT_ATTACH_REND_DATA {
            if atts.len() >= MAX_ATTACHMENTS {
                return Err(TnefError);
            }
            atts.push(Attachment::default());
            continue;
        }
        let Some(current) = atts.last_mut() else { continue };
        match id {
            ATT_ATTACH_TITLE => current.title = decode_8bit(data),
            ATT_ATTACH_DATA => current.data = Some(data.to_vec()),
            // A malformed property block only costs the long name and placement.
            ATT_ATTACHMENT => { let _ = current.read_props(data); }
            _ => {}
        }
    }
    let plain = body.plain.clone().filter(|p| !p.trim().is_empty());
    let mut html = body.html();
    // The agenda is the message body; the event takes it as plain text.
    meeting.description = plain
        .or_else(|| html.as_deref().map(|h| crate::imap_client::decode_entities(&crate::smtp_client::html_to_text(h))))
        .map(|d| d.replace("\r\n", "\n").trim().chars().take(MAX_DESCRIPTION_CHARS).collect::<String>())
        .filter(|d| !d.is_empty());
    let mut files = Vec::new();
    // \objattph placeholders follow the attachments placed in the text, in order.
    let mut placed = 0usize;
    for a in atts {
        let Some(data) = a.data.as_ref() else { continue };
        let mut shown = false;
        // The placeholder is matched with its closing quote, so placeholder 1 never matches inside 10.
        let at_placeholder = a.position.is_some_and(|p| p != u32::MAX).then(|| {
            placed += 1;
            format!("cid:{}{}\"", crate::rtf::OBJATTPH_CID, placed - 1)
        });
        if let (Some(h), Some(mime)) = (html.as_mut(), a.image_type()) {
            use base64::Engine;
            let uri = format!("data:{};base64,{}", mime, base64::engine::general_purpose::STANDARD.encode(data));
            let targets = a.cid.iter().map(|c| (format!("cid:{c}"), uri.clone()))
                .chain(at_placeholder.map(|t| (t, format!("{uri}\""))));
            for (target, with) in targets {
                let grown = h.matches(&target).count().saturating_mul(with.len());
                if grown > 0 && h.len().saturating_add(grown) <= MAX_INLINED_BODY_BYTES {
                    *h = h.replace(&target, &with);
                    shown = true;
                }
            }
        }
        if !shown {
            files.push(TnefFile { filename: a.filename(), data: a.data.unwrap_or_default() });
        }
    }
    if let Some(h) = html.as_mut() {
        *h = crate::rtf::drop_unfilled_placeholders(h);
    }
    if let Some(ics) = meeting.to_ics() {
        files.push(TnefFile { filename: MEETING_FILENAME.to_string(), data: ics.into_bytes() });
    }
    Ok(TnefMessage { files, html })
}

/// The body properties of the message, as found.
#[derive(Default)]
struct Body {
    html: Option<Vec<u8>>,
    rtf: Option<Vec<u8>>,
    plain: Option<String>,
    cpid: Option<u32>,
}

impl Body {
    fn read_props(&mut self, block: &[u8]) -> Result<(), TnefError> {
        props(block, |p| match (p.id, p.base) {
            (PR_BODY_HTML, 0x0102 | 0x001E) => self.html = Some(p.value.to_vec()),
            (PR_BODY_HTML, 0x001F) => self.html = Some(decode_utf16(p.value).into_bytes()),
            (PR_RTF_COMPRESSED, 0x0102) => self.rtf = Some(p.value.to_vec()),
            (PR_BODY, 0x001E) => self.plain = Some(decode_8bit(p.value)),
            (PR_BODY, 0x001F) => self.plain = Some(decode_utf16(p.value)),
            (PR_INTERNET_CPID, 0x0003) => self.cpid = p.u32(),
            _ => {}
        }).map(|_| ())
    }

    /// HTML first, then the RTF converted, then plain text; None when there is no body.
    fn html(self) -> Option<String> {
        if let Some(bytes) = self.html.filter(|b| !b.is_empty()) {
            // 8-bit HTML in the message's code page, else the one it declares, else Windows Western.
            let enc = if std::str::from_utf8(&bytes).is_ok() {
                encoding_rs::UTF_8
            } else {
                self.cpid.and_then(|cp| u16::try_from(cp).ok()).and_then(crate::rtf::encoding_for)
                    .or_else(|| meta_charset(&bytes))
                    .filter(|e| *e != encoding_rs::UTF_8)
                    .unwrap_or(encoding_rs::WINDOWS_1252)
            };
            return Some(enc.decode(&bytes).0.trim_end_matches('\0').to_string());
        }
        if let Some(html) = self.rtf.as_deref().and_then(decompress_rtf).and_then(|r| crate::rtf::to_html(&r)) {
            return Some(html);
        }
        self.plain.filter(|t| !t.trim().is_empty()).map(|t| {
            let t = t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            format!("<pre style=\"white-space: pre-wrap; font-family: inherit;\">{}</pre>", t)
        })
    }
}

/// The charset an HTML document names in its head.
fn meta_charset(html: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let head = String::from_utf8_lossy(&html[..html.len().min(2048)]).to_ascii_lowercase();
    let at = head.find("charset=")? + 8;
    let label: String = head[at..].trim_start_matches(['"', '\'']).chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')).collect();
    encoding_rs::Encoding::for_label(label.as_bytes())
}

/// What a meeting request, cancellation or answer carries, as found.
#[derive(Default)]
struct Meeting {
    class: String,
    subject: Option<String>,
    start: Option<u64>,
    end: Option<u64>,
    location: Option<String>,
    description: Option<String>,
    goid: Option<Vec<u8>>,
    clean_goid: Option<Vec<u8>>,
    sequence: Option<u32>,
    organiser: (Option<String>, Option<String>),
    sender: (Option<String>, Option<String>),
    stamp: Option<u64>,
    attendees: Vec<(String, String, bool)>,
}

impl Meeting {
    fn read_props(&mut self, block: &[u8]) -> Result<(), TnefError> {
        props(block, |p| {
            let ft = || p.u64().filter(|_| p.base == 0x0040);
            match (p.named, p.id, p.base) {
                (Some((PSETID_APPOINTMENT, 0x820D)), ..) => self.start = ft(),
                (Some((PSETID_APPOINTMENT, 0x820E)), ..) => self.end = ft(),
                (Some((PSETID_APPOINTMENT, 0x8208)), ..) => self.location = p.text().or(self.location.take()),
                (Some((PSETID_APPOINTMENT, 0x8201)), _, 0x0003) => self.sequence = p.u32(),
                // PidLidWhere, and PidLidLocation, which Outlook sets on the appointment.
                (Some((PSETID_MEETING, 0x0002)), ..) | (Some((PSETID_APPOINTMENT, 0x8208)), ..) if self.location.is_none() => self.location = p.text(),
                (Some((PSETID_MEETING, 0x0003)), _, 0x0102) => self.goid = Some(p.value.to_vec()),
                (Some((PSETID_MEETING, 0x0023)), _, 0x0102) => self.clean_goid = Some(p.value.to_vec()),
                (Some(_), ..) => {}
                (None, 0x001A, _) => { if let Some(c) = p.text() { self.class = c } }
                (None, 0x0037, _) => { if let Some(s) = p.text() { self.subject = Some(s) } }
                (None, 0x0060, _) if self.start.is_none() => self.start = ft(),
                (None, 0x0061, _) if self.end.is_none() => self.end = ft(),
                (None, 0x0039, _) => self.stamp = ft(),
                (None, 0x0042, _) => self.organiser.0 = p.text(),
                (None, 0x0065 | 0x5D02, _) => self.organiser.1 = p.text().filter(|a| a.contains('@')).or(self.organiser.1.take()),
                (None, 0x0C1A, _) => self.sender.0 = p.text(),
                (None, 0x0C1F | 0x5D01, _) => self.sender.1 = p.text().filter(|a| a.contains('@')).or(self.sender.1.take()),
                _ => {}
            }
        }).map(|_| ())
    }

    /// attRecipTable: a row count, then one property block per recipient.
    fn read_recipients(&mut self, table: &[u8]) -> Result<(), TnefError> {
        let mut r = Reader { buf: table, pos: 0 };
        let rows = r.u32()?.min(MAX_RECIPIENTS);
        for _ in 0..rows {
            let (mut name, mut email, mut smtp, mut optional) = (String::new(), None, None, false);
            let used = props(&table[r.pos..], |p| match (p.id, p.base) {
                (0x3001, _) => name = p.text().unwrap_or_default(),
                (0x3003, _) => email = p.text().filter(|a| a.contains('@')),
                (0x39FE, _) => smtp = p.text(),
                (0x0C15, 0x0003) => optional = p.u32() == Some(2),
                _ => {}
            })?;
            r.take(used)?;
            if let Some(addr) = smtp.or(email) {
                self.attendees.push((name, addr, optional));
            }
        }
        Ok(())
    }

    /// The iTIP method and, for an answer, the participation status, from the message class.
    fn method(&self) -> Option<(&'static str, Option<&'static str>)> {
        let c = self.class.to_ascii_lowercase();
        if c.contains("meeting.request") || c.contains("mtgreq") {
            Some(("REQUEST", None))
        } else if c.contains("meeting.canceled") || c.contains("mtgcncl") {
            Some(("CANCEL", None))
        } else if c.contains("resp.pos") || c.contains("mtgrespp") {
            Some(("REPLY", Some("ACCEPTED")))
        } else if c.contains("resp.neg") || c.contains("mtgrespn") {
            Some(("REPLY", Some("DECLINED")))
        } else if c.contains("resp.tent") || c.contains("mtgrespa") {
            Some(("REPLY", Some("TENTATIVE")))
        } else {
            None
        }
    }

    /// The meeting as an iCalendar VEVENT, as a text/calendar part would carry it; None when this is no meeting.
    fn to_ics(&self) -> Option<String> {
        let (method, partstat) = self.method()?;
        let uid = uid_from_goid(self.clean_goid.as_deref().or(self.goid.as_deref())?)?;
        let start = filetime_utc(self.start?)?;
        let end = self.end.and_then(filetime_utc).unwrap_or_else(|| start.clone());
        let stamp = self.stamp.and_then(filetime_utc).unwrap_or_else(|| start.clone());
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_string(), "PRODID:-//simple-mail//winmail.dat//EN".into(), "VERSION:2.0".into(),
            format!("METHOD:{method}"), "BEGIN:VEVENT".into(), format!("UID:{}", ics_text(&uid)),
            format!("DTSTAMP:{stamp}"), format!("DTSTART:{start}"), format!("DTEND:{end}"),
            format!("SEQUENCE:{}", self.sequence.unwrap_or(0)),
        ];
        if let Some(s) = self.subject.as_deref().filter(|s| !s.is_empty()) { lines.push(format!("SUMMARY:{}", ics_text(s))) }
        if let Some(l) = self.location.as_deref().filter(|l| !l.is_empty()) { lines.push(format!("LOCATION:{}", ics_text(l))) }
        if let Some(d) = self.description.as_deref() { lines.push(format!("DESCRIPTION:{}", ics_text(d))) }
        // A request or cancellation comes from the organiser; an answer from the attendee.
        let (from_name, from_addr) = (self.organiser.0.clone().or(self.sender.0.clone()), self.organiser.1.clone().or(self.sender.1.clone()));
        match (partstat, from_addr) {
            (None, Some(addr)) => lines.push(format!("ORGANIZER{}:mailto:{addr}", cn(from_name.as_deref()))),
            (Some(ps), Some(addr)) => lines.push(format!("ATTENDEE;PARTSTAT={ps}{}:mailto:{addr}", cn(from_name.as_deref()))),
            _ => {}
        }
        if partstat.is_none() {
            for (name, addr, optional) in &self.attendees {
                let role = if *optional { "OPT-PARTICIPANT" } else { "REQ-PARTICIPANT" };
                lines.push(format!("ATTENDEE;ROLE={role};PARTSTAT=NEEDS-ACTION;RSVP=TRUE{}:mailto:{addr}", cn(Some(name))));
            }
        }
        if method == "CANCEL" { lines.push("STATUS:CANCELLED".into()) }
        lines.extend(["END:VEVENT".to_string(), "END:VCALENDAR".into(), String::new()]);
        Some(lines.join("\r\n"))
    }
}

fn cn(name: Option<&str>) -> String {
    match name.map(|n| n.replace(['"', '\r', '\n'], "")).filter(|n| !n.trim().is_empty()) {
        Some(n) => format!(";CN=\"{n}\""),
        None => String::new(),
    }
}

fn ics_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace(['\r', '\n'], "\\n")
}

/// The meeting's UID: the one an iCalendar sender gave, which Outlook keeps inside the
/// global object id, or else the id itself in hex, as Exchange writes it.
fn uid_from_goid(goid: &[u8]) -> Option<String> {
    const VCAL: &[u8] = b"vCal-Uid\x01\0\0\0";
    if goid.is_empty() { return None; }
    if let Some(rest) = goid.get(40..).filter(|r| r.starts_with(VCAL)) {
        let uid: Vec<u8> = rest[VCAL.len()..].iter().copied().take_while(|&b| b != 0).collect();
        if let Ok(uid) = String::from_utf8(uid) { if !uid.is_empty() { return Some(uid) } }
    }
    // The occurrence date (bytes 16..20) is cleared, so every occurrence shares the series UID.
    let mut clean = goid.to_vec();
    if let Some(d) = clean.get_mut(16..20) { d.fill(0) }
    Some(clean.iter().map(|b| format!("{b:02X}")).collect())
}

/// A FILETIME (100 ns since 1601-01-01 UTC) as an iCalendar UTC date-time.
fn filetime_utc(ft: u64) -> Option<String> {
    const EPOCH_DIFF_SECS: i64 = 11_644_473_600;
    let secs = i64::try_from(ft / 10_000_000).ok()? - EPOCH_DIFF_SECS;
    let t = chrono::DateTime::from_timestamp(secs, 0)?;
    Some(t.format("%Y%m%dT%H%M%SZ").to_string())
}

/// [MS-OXRTFCP] decompression, after the header checks the crate would otherwise panic or over-allocate on.
fn decompress_rtf(data: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (comp, raw) = (word(0)?, word(4)?);
    if data.len() < 16 || comp as usize + 4 != data.len() || raw > MAX_RTF_BYTES {
        return None;
    }
    if word(8)? == 0x414C_454D && 16 + raw as usize > data.len() {
        return None;
    }
    let text = compressed_rtf::decompress_rtf(data).ok()?;
    // The crate widens each byte to a char; narrowed back, they are the RTF's own bytes.
    Some(text.chars().map(|c| c as u32 as u8).collect())
}

/// One value of a MAPI property block. Named properties carry their property set and numeric name.
struct Prop<'a> {
    id: u16,
    named: Option<([u8; 16], u32)>,
    base: u16,
    value: &'a [u8],
}

impl Prop<'_> {
    fn text(&self) -> Option<String> {
        match self.base {
            0x001E => Some(decode_8bit(self.value)),
            0x001F => Some(decode_utf16(self.value)),
            _ => None,
        }
    }
    fn u32(&self) -> Option<u32> {
        self.value.get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&self) -> Option<u64> {
        self.value.get(..8).map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
    }
}

/// Each value of a MAPI property block; returns the bytes the block took.
fn props(block: &[u8], mut each: impl FnMut(Prop)) -> Result<usize, TnefError> {
    let mut r = Reader { buf: block, pos: 0 };
    let count = r.u32()?;
    for _ in 0..count {
        let ptype = r.u16()?;
        let id = r.u16()?;
        let mut named = None;
        if id >= 0x8000 {
            let guid: [u8; 16] = r.take(16)?.try_into().map_err(|_| TnefError)?;
            if r.u32()? == 0 {
                named = Some((guid, r.u32()?));
            } else {
                let n = r.u32()? as usize;
                r.take(pad4(n)?)?;
            }
        }
        let multi = ptype & 0x1000 != 0;
        let base = ptype & !0x1000;
        let values = if multi || matches!(base, 0x001E | 0x001F | 0x0102 | 0x000D) { r.u32()? } else { 1 };
        for _ in 0..values {
            let value = match base {
                0x0001 | 0x0002 | 0x0003 | 0x0004 | 0x000A | 0x000B => r.take(4)?,
                0x0005 | 0x0006 | 0x0007 | 0x0014 | 0x0040 => r.take(8)?,
                0x0048 => r.take(16)?,
                0x001E | 0x001F | 0x0102 | 0x000D => {
                    let n = r.u32()? as usize;
                    let v = r.take(n)?;
                    r.take(pad4(n)? - n)?;
                    v
                }
                _ => return Err(TnefError),
            };
            each(Prop { id, named, base, value });
        }
    }
    Ok(r.pos)
}

fn pad4(n: usize) -> Result<usize, TnefError> {
    n.checked_add(3).map(|v| v & !3).ok_or(TnefError)
}

fn trim_nul(s: String) -> String {
    s.trim_end_matches('\0').to_string()
}

/// 8-bit strings carry the sender's code page, which is not tracked here:
/// UTF-8 when valid, otherwise Latin-1.
fn decode_8bit(b: &[u8]) -> String {
    let s = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    };
    trim_nul(s)
}

fn decode_utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    trim_nul(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attr(out: &mut Vec<u8>, level: u8, id: u32, data: &[u8]) {
        out.push(level);
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        let sum = data.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
        out.extend_from_slice(&sum.to_le_bytes());
    }

    fn sample() -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(&SIGNATURE.to_le_bytes());
        t.extend_from_slice(&0x1234u16.to_le_bytes());
        attr(&mut t, 1, 0x0008_9006, b"\x01\0\0\0"); // attTnefVersion, message level
        attr(&mut t, 2, ATT_ATTACH_REND_DATA, &[0u8; 14]);
        attr(&mut t, 2, ATT_ATTACH_TITLE, b"QUARTE~1.TXT\0");
        attr(&mut t, 2, ATT_ATTACH_DATA, b"hello winmail");
        // Property block: one fixed property, then the UTF-16 long filename.
        let name: Vec<u8> = "Quarterly report å.txt\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut props = Vec::new();
        props.extend_from_slice(&2u32.to_le_bytes());
        props.extend_from_slice(&0x0003u16.to_le_bytes());
        props.extend_from_slice(&0x0E21u16.to_le_bytes());
        props.extend_from_slice(&7u32.to_le_bytes());
        props.extend_from_slice(&0x001Fu16.to_le_bytes());
        props.extend_from_slice(&PR_ATTACH_LONG_FILENAME.to_le_bytes());
        props.extend_from_slice(&1u32.to_le_bytes());
        props.extend_from_slice(&(name.len() as u32).to_le_bytes());
        props.extend_from_slice(&name);
        props.resize(props.len() + (4 - name.len() % 4) % 4, 0);
        attr(&mut t, 2, ATT_ATTACHMENT, &props);
        t
    }

    #[test]
    fn decodes_long_name_and_bytes() {
        let files = decode(&sample()).unwrap().files;
        assert_eq!(files, vec![TnefFile { filename: "Quarterly report å.txt".into(), data: b"hello winmail".to_vec() }]);
    }

    #[test]
    fn malformed_input_is_an_error() {
        let full = sample();
        // No truncation may panic; one inside the last attribute must error.
        for cut in 0..full.len() {
            let _ = decode(&full[..cut]);
        }
        assert_eq!(decode(&full[..full.len() - 1]), Err(TnefError));
        let mut bad_len = full.clone();
        bad_len[11..15].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&bad_len), Err(TnefError));
        assert_eq!(decode(b"not tnef at all"), Err(TnefError));
    }

    /// sample() with an RTF body, as Outlook sends a rich-text message.
    fn with_rtf_body() -> Vec<u8> {
        let rtf = compressed_rtf::compress_rtf(r"{\rtf1\ansi Quarterly {\b figures}\par attached}").unwrap();
        let mut props = Vec::new();
        props.extend_from_slice(&1u32.to_le_bytes());
        props.extend_from_slice(&0x0102u16.to_le_bytes());
        props.extend_from_slice(&PR_RTF_COMPRESSED.to_le_bytes());
        props.extend_from_slice(&1u32.to_le_bytes());
        props.extend_from_slice(&(rtf.len() as u32).to_le_bytes());
        props.extend_from_slice(&rtf);
        props.resize(props.len() + (4 - rtf.len() % 4) % 4, 0);
        let mut t = sample();
        let mut tail = t.split_off(6);
        attr(&mut t, LEVEL_MESSAGE, ATT_MSG_PROPS, &props);
        t.append(&mut tail);
        t
    }

    fn mail_with(winmail: &[u8]) -> String {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(winmail);
        [
            "From: a@example.com", "To: b@example.com", "Subject: Report", "MIME-Version: 1.0",
            "Content-Type: multipart/mixed; boundary=\"b\"", "",
            "--b", "Content-Type: text/plain", "", "Quarterly figures attached",
            "--b", "Content-Type: application/ms-tnef; name=\"winmail.dat\"", "Content-Transfer-Encoding: base64",
            "Content-Disposition: attachment; filename=\"winmail.dat\"", "", &b64, "--b--", "",
        ].join("\r\n")
    }

    #[test]
    fn converted_message_shows_rtf_body_and_files() {
        let raw = mail_with(&with_rtf_body());
        let body = crate::imap_client::extract_html_body(&raw);
        assert!(body.starts_with(CONVERTED_MARK), "{body}");
        assert!(body.contains("<span style=\"font-weight:bold;\">figures</span>"), "{body}");
        let files: Vec<_> = crate::imap_client::extract_attachment_meta(&raw).into_iter().map(|a| (a.filename, a.mime_type)).collect();
        assert_eq!(files, vec![("Quarterly report å.txt".to_string(), "text/plain".to_string())]);
    }

    #[test]
    fn undecodable_winmail_stays_an_attachment_without_mark() {
        let raw = mail_with(b"not tnef at all");
        assert!(!crate::imap_client::extract_html_body(&raw).contains(CONVERTED_MARK));
        let names: Vec<_> = crate::imap_client::extract_attachment_meta(&raw).into_iter().map(|a| a.filename).collect();
        assert_eq!(names, vec!["winmail.dat".to_string()]);
    }

    /// One MAPI property, as a block of its own holds it.
    fn prop(out: &mut Vec<u8>, ptype: u16, id: u16, named: Option<([u8; 16], u32)>, value: &[u8]) {
        out.extend_from_slice(&ptype.to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
        if let Some((guid, lid)) = named {
            out.extend_from_slice(&guid);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&lid.to_le_bytes());
        }
        if matches!(ptype, 0x001E | 0x001F | 0x0102) {
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&(value.len() as u32).to_le_bytes());
            out.extend_from_slice(value);
            out.resize(out.len() + (4 - value.len() % 4) % 4, 0);
        } else {
            out.extend_from_slice(value);
        }
    }

    fn block(props: &[(u16, u16, Option<([u8; 16], u32)>, Vec<u8>)]) -> Vec<u8> {
        let mut b = (props.len() as u32).to_le_bytes().to_vec();
        for (t, id, named, v) in props { prop(&mut b, *t, *id, *named, v) }
        b
    }

    fn tnef(message: &[(u32, Vec<u8>)], attachments: &[Vec<(u32, Vec<u8>)>]) -> Vec<u8> {
        let mut t = SIGNATURE.to_le_bytes().to_vec();
        t.extend_from_slice(&0x1234u16.to_le_bytes());
        for (id, data) in message { attr(&mut t, LEVEL_MESSAGE, *id, data) }
        for a in attachments {
            attr(&mut t, LEVEL_ATTACHMENT, ATT_ATTACH_REND_DATA, &[0u8; 14]);
            for (id, data) in a { attr(&mut t, LEVEL_ATTACHMENT, *id, data) }
        }
        t
    }

    fn utf16(s: &str) -> Vec<u8> {
        format!("{s}\0").encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    #[test]
    fn latin1_html_body_keeps_norwegian_letters() {
        // Outlook names ISO-8859-1 as code page 28591; a body without one names it in its head.
        let html = b"<html><head><meta http-equiv=Content-Type content=\"text/html; charset=iso-8859-1\"></head>p\xe5 \xf8ya \xc6\xd8\xc5</html>".to_vec();
        for cpid in [Some(28591u32), None] {
            let mut p = vec![(0x0102, PR_BODY_HTML, None, html.clone())];
            if let Some(cp) = cpid { p.push((0x0003, PR_INTERNET_CPID, None, cp.to_le_bytes().to_vec())) }
            let body = decode(&tnef(&[(ATT_MSG_PROPS, block(&p))], &[])).unwrap().html.unwrap();
            assert!(body.contains("på øya ÆØÅ"), "{cpid:?}: {body}");
        }
    }

    #[test]
    fn meeting_request_becomes_an_invitation() {
        let ft = |secs_since_1970: u64| ((secs_since_1970 + 11_644_473_600) * 10_000_000).to_le_bytes().to_vec();
        let mut goid = vec![0x04, 0x00, 0x00, 0x00, 0x82, 0x00, 0xE0, 0x00, 0x74, 0xC5, 0xB7, 0x10, 0x1A, 0x82, 0xE0, 0x08];
        goid.extend_from_slice(&[0x07, 0xEA, 0x0B, 0x1C]); // occurrence date, cleared in the UID
        goid.extend_from_slice(&[0xAB; 20]);
        let props = block(&[
            (0x001F, 0x0037, None, utf16("Planning meeting")),
            (0x001F, 0x0042, None, utf16("Ola Organiser")),
            (0x001F, 0x0065, None, utf16("ola@example.com")),
            (0x0040, 0x820D, Some((PSETID_APPOINTMENT, 0x820D)), ft(1_798_538_400)), // 2026-12-29 10:00 UTC
            (0x0040, 0x820E, Some((PSETID_APPOINTMENT, 0x820E)), ft(1_798_542_000)),
            (0x001F, 0x8208, Some((PSETID_APPOINTMENT, 0x8208)), utf16("Room 1; floor 2")),
            (0x0003, 0x8201, Some((PSETID_APPOINTMENT, 0x8201)), 3u32.to_le_bytes().to_vec()),
            (0x0102, 0x8003, Some((PSETID_MEETING, 0x0003)), goid),
        ]);
        let mut recips = 1u32.to_le_bytes().to_vec();
        recips.extend(block(&[(0x001F, 0x3001, None, utf16("Kari")), (0x001F, 0x39FE, None, utf16("kari@example.com"))]));
        let winmail = tnef(&[(ATT_MESSAGE_CLASS, b"IPM.Microsoft Schedule.MtgReq\0".to_vec()), (ATT_MSG_PROPS, props), (ATT_RECIP_TABLE, recips)], &[]);
        let meta = crate::imap_client::extract_attachment_meta(&mail_with(&winmail));
        let ics = meta.iter().find(|a| a.filename == MEETING_FILENAME).expect("an invitation is listed");
        assert_eq!(ics.mime_type, "text/calendar");
        let text = String::from_utf8(decode(&winmail).unwrap().files.pop().unwrap().data).unwrap();
        assert!(text.contains("METHOD:REQUEST\r\n"), "{text}");
        assert!(text.contains("UID:040000008200E00074C5B7101A82E00800000000ABABABAB"), "{text}");
        assert!(text.contains("SEQUENCE:3\r\n") && text.contains("LOCATION:Room 1\\; floor 2\r\n"), "{text}");
        assert!(text.contains("ORGANIZER;CN=\"Ola Organiser\":mailto:ola@example.com"), "{text}");
        assert!(text.contains(":mailto:kari@example.com"), "{text}");
        let event = crate::caldav_client::parse_ical_event_public(&text, "", "").expect("the invitation card reads it");
        assert_eq!((event.summary.as_str(), event.dtstart.as_str(), event.dtend.as_str()),
                   ("Planning meeting", "2026-12-29T10:00:00Z", "2026-12-29T11:00:00Z"));
    }

    #[test]
    fn picture_in_the_text_shows_inline_and_is_not_listed() {
        let html = block(&[(0x0102, PR_BODY_HTML, None, b"<p>See <img src=\"cid:pic1@x\"></p>".to_vec())]);
        let picture = vec![
            (ATT_ATTACH_TITLE, b"image001.png\0".to_vec()),
            (ATT_ATTACH_DATA, b"\x89PNG fake".to_vec()),
            (ATT_ATTACHMENT, block(&[(0x001E, PR_ATTACH_CONTENT_ID, None, b"pic1@x\0".to_vec())])),
        ];
        let other = vec![(ATT_ATTACH_TITLE, b"notes.txt\0".to_vec()), (ATT_ATTACH_DATA, b"text".to_vec())];
        let msg = decode(&tnef(&[(ATT_MSG_PROPS, html)], &[picture, other])).unwrap();
        let body = msg.html.unwrap();
        assert!(body.contains("<img src=\"data:image/png;base64,iVBORyBmYWtl\">"), "{body}");
        assert_eq!(msg.files.iter().map(|f| f.filename.as_str()).collect::<Vec<_>>(), vec!["notes.txt"]);
    }
}
