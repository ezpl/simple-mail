//! RTF body of a winmail.dat message to HTML. HTML that Outlook wrapped in RTF (\fromhtml1,
//! [MS-OXRTFEX]) is unwrapped as written; other RTF becomes plain paragraphs with bold, italic
//! and underline. Input is untrusted: text is escaped, nothing else of the RTF survives.

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
}

#[derive(Clone, Copy, Default)]
struct Group {
    /// A destination whose text is not body text (font table, picture, \* group).
    skip: bool,
    /// Inside {\*\htmltag…}: the original HTML, written out as is.
    htmltag: bool,
    /// \htmlrtf on: RTF-only text that is not part of the original HTML.
    htmlrtf: bool,
    style: Style,
    /// Characters to skip after a \uN (\ucN).
    uc: usize,
    /// The code page of the current font (\fN with a \fcharset), when it has its own.
    encoding: Option<&'static encoding_rs::Encoding>,
}

/// Content-ID prefix for the Nth \objattph placeholder; tnef.rs puts the attachment's picture there.
pub const OBJATTPH_CID: &str = "simple-mail-objattph-";

const SKIPPED: &[&str] = &[
    "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "footer",
    "headerl", "headerr", "footerl", "footerr", "listtable", "listoverridetable", "rsidtbl",
    "generator", "xmlnstbl", "mmathPr", "themedata", "colorschememapping", "latentstyles", "datastore",
];

struct Out {
    html: String,
    /// 8-bit text not yet decoded, in the document's code page.
    bytes: Vec<u8>,
    encoding: &'static encoding_rs::Encoding,
    /// The document's code page (\ansicpg).
    doc_encoding: &'static encoding_rs::Encoding,
    /// Font number to code page, from the font table.
    fonts: std::collections::HashMap<i64, &'static encoding_rs::Encoding>,
    /// The font table entry being read.
    font_def: Option<i64>,
    placeholders: usize,
    /// Plain RTF only: the style the open span carries.
    open: Option<Style>,
    from_html: bool,
}

impl Out {
    fn flush(&mut self) {
        if self.bytes.is_empty() { return; }
        let (text, _, _) = self.encoding.decode(&self.bytes);
        let text = text.into_owned();
        self.bytes.clear();
        self.push_text(&text);
    }

    fn push_byte(&mut self, b: u8, g: &Group) {
        let enc = g.encoding.unwrap_or(self.doc_encoding);
        if enc != self.encoding { self.flush(); self.encoding = enc; }
        self.bytes.push(b);
    }

    fn push_text(&mut self, text: &str) {
        if self.from_html { self.html.push_str(text) } else { self.html.push_str(&escape(text)) }
    }

    fn set_style(&mut self, style: Style) {
        if self.from_html || self.open == Some(style) { return; }
        self.flush();
        if self.open.take().is_some() { self.html.push_str("</span>"); }
        if style != Style::default() {
            let mut css = String::new();
            if style.bold { css.push_str("font-weight:bold;") }
            if style.italic { css.push_str("font-style:italic;") }
            if style.underline { css.push_str("text-decoration:underline;") }
            self.html.push_str(&format!("<span style=\"{}\">", css));
            self.open = Some(style);
        }
    }

    fn markup(&mut self, style: Style, plain: &str, html: &str) {
        self.set_style(style);
        self.flush();
        self.html.push_str(if self.from_html { html } else { plain });
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The HTML for an RTF document, or None when it is not RTF.
pub fn to_html(rtf: &[u8]) -> Option<String> {
    if !rtf.starts_with(b"{\\rtf") { return None; }
    let head = &rtf[..rtf.len().min(512)];
    let from_html = head.windows(10).any(|w| w == b"\\fromhtml1");
    let mut out = Out { html: String::new(), bytes: Vec::new(), encoding: encoding_rs::WINDOWS_1252,
        doc_encoding: encoding_rs::WINDOWS_1252, fonts: Default::default(), font_def: None, placeholders: 0, open: None, from_html };
    let mut stack: Vec<Group> = Vec::new();
    let mut cur = Group { uc: 1, ..Group::default() };
    // Characters still to skip after a \uN.
    let mut skip_chars = 0usize;
    // The group just opened, before its first control word.
    let mut group_start = false;
    let mut i = 0;
    let n = rtf.len();

    let writes = |g: &Group, from_html: bool| -> bool {
        if from_html { g.htmltag || (!g.skip && !g.htmlrtf) } else { !g.skip }
    };

    while i < n {
        let c = rtf[i];
        match c {
            b'{' => {
                if stack.len() > 1000 { return None; }
                stack.push(cur);
                group_start = true;
                skip_chars = 0;
                i += 1;
            }
            b'}' => {
                cur = stack.pop().unwrap_or_default();
                group_start = false;
                skip_chars = 0;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= n { break; }
                let d = rtf[i];
                if d.is_ascii_alphabetic() {
                    let start = i;
                    while i < n && rtf[i].is_ascii_alphabetic() { i += 1; }
                    let word = std::str::from_utf8(&rtf[start..i]).unwrap_or("");
                    let num_start = i;
                    if i < n && rtf[i] == b'-' { i += 1; }
                    while i < n && rtf[i].is_ascii_digit() { i += 1; }
                    let param: Option<i64> = std::str::from_utf8(&rtf[num_start..i]).ok().and_then(|s| s.parse().ok());
                    if i < n && rtf[i] == b' ' { i += 1; }
                    let first = std::mem::replace(&mut group_start, false);
                    control(word, param, first, &mut cur, &mut out, &mut skip_chars, writes);
                } else {
                    i += 1;
                    match d {
                        b'\'' => {
                            let hex = rtf.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                            i += 2;
                            if let Some(b) = hex {
                                if skip_chars > 0 { skip_chars -= 1; } else if writes(&cur, from_html) { out.set_style(cur.style); out.push_byte(b, &cur); }
                            }
                        }
                        b'*' => cur.skip = true,
                        b'~' if writes(&cur, from_html) => out.markup(cur.style, "&nbsp;", "\u{a0}"),
                        b'\\' | b'{' | b'}' if writes(&cur, from_html) => {
                            if skip_chars > 0 { skip_chars -= 1 } else { out.set_style(cur.style); out.push_byte(d, &cur) }
                        }
                        b'\r' | b'\n' if writes(&cur, from_html) => out.markup(cur.style, "<br>", "\r\n"),
                        _ => {}
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                if skip_chars > 0 { skip_chars -= 1; i += 1; continue; }
                group_start = false;
                if writes(&cur, from_html) {
                    out.set_style(cur.style);
                    out.push_byte(c, &cur);
                }
                i += 1;
            }
        }
    }
    out.set_style(Style::default());
    out.flush();
    Some(if from_html { out.html } else { format!("<div>{}</div>", out.html) })
}

#[allow(clippy::too_many_arguments)]
fn control(word: &str, param: Option<i64>, first: bool, cur: &mut Group, out: &mut Out, skip_chars: &mut usize,
           writes: impl Fn(&Group, bool) -> bool) {
    let on = param.is_none_or(|p| p != 0);
    match word {
        "htmltag" if first || cur.skip => { cur.htmltag = true; cur.skip = false; }
        "htmlrtf" => cur.htmlrtf = on,
        "ansicpg" => {
            if let Some(enc) = param.and_then(|p| u16::try_from(p).ok()).and_then(codepage::to_encoding) { out.doc_encoding = enc; }
        }
        "f" if cur.skip => out.font_def = param,
        "fcharset" => {
            if let (Some(f), Some(enc)) = (out.font_def, param.and_then(codepage::for_charset)) { out.fonts.insert(f, enc); }
        }
        "f" => cur.encoding = param.and_then(|f| out.fonts.get(&f).copied()),
        "objattph" if !out.from_html && writes(cur, false) => {
            let img = format!("<img src=\"cid:{}{}\" alt=\"\">", OBJATTPH_CID, out.placeholders);
            out.placeholders += 1;
            out.markup(cur.style, &img, "");
        }
        "uc" => cur.uc = param.unwrap_or(1).clamp(0, 10) as usize,
        "u" => {
            if let Some(p) = param {
                let code = if p < 0 { p + 65536 } else { p } as u32;
                if writes(cur, out.from_html) {
                    out.set_style(cur.style);
                    out.flush();
                    if let Some(ch) = char::from_u32(code) { out.push_text(&ch.to_string()); }
                }
                *skip_chars = cur.uc;
            }
        }
        "par" | "sect" | "line" if writes(cur, out.from_html) => out.markup(cur.style, "<br>", "\r\n"),
        "tab" if writes(cur, out.from_html) => out.markup(cur.style, "&emsp;", "\t"),
        "b" => cur.style.bold = on,
        "i" => cur.style.italic = on,
        "ul" => cur.style.underline = on,
        "ulnone" => cur.style.underline = false,
        "plain" => cur.style = Style::default(),
        w if first && SKIPPED.contains(&w) => cur.skip = true,
        _ => {}
    }
}

/// The HTML with every \objattph placeholder no picture was put in removed.
pub fn drop_unfilled_placeholders(html: &str) -> String {
    let lead = format!("<img src=\"cid:{OBJATTPH_CID}");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(&lead) {
        out.push_str(&rest[..at]);
        rest = rest[at..].find('>').map_or("", |end| &rest[at + end + 1..]);
    }
    out.push_str(rest);
    out
}

/// The encoding for a Windows code page, as RTF names it in \ansicpg and MAPI in PR_INTERNET_CPID.
pub fn encoding_for(cp: u16) -> Option<&'static encoding_rs::Encoding> {
    codepage::to_encoding(cp)
}

mod codepage {
    pub fn to_encoding(cp: u16) -> Option<&'static encoding_rs::Encoding> {
        use encoding_rs::*;
        Some(match cp {
            65001 => UTF_8,
            874 => WINDOWS_874,
            932 => SHIFT_JIS,
            936 => GBK,
            949 => EUC_KR,
            950 => BIG5,
            1250 => WINDOWS_1250,
            1251 => WINDOWS_1251,
            1252 => WINDOWS_1252,
            1253 => WINDOWS_1253,
            1254 => WINDOWS_1254,
            1255 => WINDOWS_1255,
            1256 => WINDOWS_1256,
            1257 => WINDOWS_1257,
            1258 => WINDOWS_1258,
            // ISO-8859-1 and US-ASCII are read as their superset, as browsers do.
            20127 | 28591 => WINDOWS_1252,
            20866 => KOI8_R,
            21866 => KOI8_U,
            28592 => ISO_8859_2,
            28593 => ISO_8859_3,
            28594 => ISO_8859_4,
            28595 => ISO_8859_5,
            28596 => ISO_8859_6,
            28597 => ISO_8859_7,
            28598 => ISO_8859_8,
            28599 => WINDOWS_1254,
            28603 => ISO_8859_13,
            28605 => ISO_8859_15,
            50220..=50222 => ISO_2022_JP,
            51932 => EUC_JP,
            51949 => EUC_KR,
            54936 => GB18030,
            _ => return None,
        })
    }

    /// The code page of an RTF \fcharset; ANSI, default and symbol fonts keep the document's.
    pub fn for_charset(charset: i64) -> Option<&'static encoding_rs::Encoding> {
        to_encoding(match charset {
            128 => 932,
            129 => 949,
            134 => 936,
            136 => 950,
            161 => 1253,
            162 => 1254,
            163 => 1258,
            177 => 1255,
            178 => 1256,
            186 => 1257,
            204 => 1251,
            222 => 874,
            238 => 1250,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_encapsulated_html() {
        let rtf = br#"{\rtf1\ansi\ansicpg1252\fromhtml1 \deff0{\fonttbl{\f0\fswiss Arial;}}
{\*\htmltag19 <html>}{\*\htmltag50 <body>}\htmlrtf {\htmlrtf0 Hello \'e5 world\htmlrtf }\htmlrtf0 {\*\htmltag58 </body>}}"#;
        let html = to_html(rtf).unwrap();
        assert!(html.contains("<html><body>"), "{html}");
        assert!(html.contains("Hello å world"), "{html}");
        assert!(!html.contains("Arial"), "{html}");
    }

    #[test]
    fn plain_rtf_is_escaped_and_styled() {
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Calibri;}}\f0 Dear <team>,\par {\b Note} done\u8364?}";
        let html = to_html(rtf).unwrap();
        assert!(html.contains("Dear &lt;team&gt;,<br>"), "{html}");
        assert!(html.contains("<span style=\"font-weight:bold;\">Note</span>"), "{html}");
        assert!(html.contains("done€"), "{html}");
        assert!(!html.contains("Calibri"), "{html}");
        assert!(to_html(b"not rtf").is_none());
    }

    #[test]
    fn eight_bit_and_unicode_letters_are_decoded() {
        // \'xx in the document code page, \uN with its \ucN fallback skipped, and a Cyrillic font's own code page.
        let rtf = br"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Calibri;}{\f1\fcharset204 Arial Cyr;}}\f0 \'f8\'e5\'c6 \uc1\u248\'3f\u230\'3f {\f1 \'e4\'e0}}";
        let html = to_html(rtf).unwrap();
        assert!(html.contains("øåÆ øæ да"), "{html}");
    }
}
