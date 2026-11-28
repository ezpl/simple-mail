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
}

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
    let mut out = Out { html: String::new(), bytes: Vec::new(), encoding: encoding_rs::WINDOWS_1252, open: None, from_html };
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
                                if skip_chars > 0 { skip_chars -= 1; } else if writes(&cur, from_html) { out.set_style(cur.style); out.bytes.push(b); }
                            }
                        }
                        b'*' => cur.skip = true,
                        b'~' if writes(&cur, from_html) => out.markup(cur.style, "&nbsp;", "\u{a0}"),
                        b'\\' | b'{' | b'}' if writes(&cur, from_html) => {
                            if skip_chars > 0 { skip_chars -= 1 } else { out.set_style(cur.style); out.bytes.push(d) }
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
                    out.bytes.push(c);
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
            if let Some(enc) = param.and_then(|p| codepage::to_encoding(p as u16)) { out.encoding = enc; }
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
}
