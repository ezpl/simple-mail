//! Outlook @-mentions: a mailto link whose text starts with "@" (Outlook on the web gives it an id
//! starting "OWAAM"). Mirrors `src/lib/mentions.ts`.

/// Lowercased addresses of the @-mention links in `html`.
pub fn mentioned(html: &str) -> Vec<String> {
    // ASCII lowercasing keeps every byte offset, so positions found in `lower` hold in `html`.
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("<a") {
        let start = pos + i;
        pos = start + 2;
        if !lower[pos..].starts_with(|c: char| c.is_ascii_whitespace()) { continue; }
        let Some(tag_end) = lower[pos..].find('>').map(|j| pos + j) else { break };
        let Some(close) = lower[tag_end..].find("</a>").map(|j| tag_end + j) else { break };
        pos = close + 4;
        let Some(href) = lower[start..tag_end].find("mailto:").map(|j| start + j + 7) else { continue };
        let addr: String = lower[href..tag_end].chars().take_while(|c| !matches!(c, '"' | '\'' | '?' | '>') && !c.is_whitespace()).collect();
        let mut text = String::new();
        let mut in_tag = false;
        for c in html[tag_end + 1..close].chars() {
            match c { '<' => in_tag = true, '>' => in_tag = false, _ if !in_tag => text.push(c), _ => {} }
        }
        let text = text.replace("&nbsp;", " ").replace("&#160;", " ");
        let text = text.trim();
        if addr.contains('@') && (text.starts_with('@') || text.starts_with("&#64;")) {
            out.push(addr);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_an_outlook_mention_and_skips_plain_mailto_links() {
        let html = r#"<p>Hi <a id="OWAAM123" href="mailto:Elin.Marsh@example.org"><span>@Elin Marsh</span></a>,
            mail <a href="mailto:ops@example.org">ops@example.org</a> or <A HREF='mailto:x@example.org'> @X</A></p>"#;
        assert_eq!(super::mentioned(html), ["elin.marsh@example.org", "x@example.org"]);
    }
}
