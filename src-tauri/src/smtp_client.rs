//! smtp_client.rs — Send emails via SMTP using lettre.
//!
//! Supports TLS, STARTTLS, and plain connections.
//! Includes a reliable outbox queue for offline / retry support.

use anyhow::{Result, Context};
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{header::ContentType, MultiPart, SinglePart, Attachment, Mailbox},
    transport::smtp::authentication::{Credentials, Mechanism, DEFAULT_MECHANISMS},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

use crate::sync_state::MailServerSettings;

/// A prepared outbound email.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboundEmail {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body_html: String,
    pub attachments: Vec<AttachmentInfo>,
    /// Local id of the message this one replies to. \Answered is set on it only
    /// once SMTP has actually accepted the reply, which may be a retry hours later.
    #[serde(default)]
    pub reply_to_email_id: Option<String>,
    /// In-Reply-To and References for a reply, filled from the original by
    /// [`with_thread_headers`]; empty for a new message.
    #[serde(default)]
    pub in_reply_to: String,
    #[serde(default)]
    pub references: String,
}

/// The email with In-Reply-To and References taken from the message it
/// replies to: the original's Message-ID, appended to its own References.
pub fn with_thread_headers(conn: &Connection, email: &OutboundEmail) -> OutboundEmail {
    let mut out = email.clone();
    let Some(original) = email.reply_to_email_id.as_deref() else { return out };
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT COALESCE(message_id, ''), COALESCE(thread_refs, '') FROM emails WHERE id = ?1",
            rusqlite::params![original],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    if let Some((mid, refs)) = row.filter(|(mid, _)| !mid.trim().is_empty()) {
        let mid = mid.trim().to_string();
        out.references = if refs.trim().is_empty() { mid.clone() } else { format!("{} {}", refs.trim(), mid) };
        out.in_reply_to = mid;
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub name: String,
    pub path: String,
}

/// Build the SMTP transport from server settings.
async fn build_transport(settings: &MailServerSettings) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
    // A Google sign-in sends an access token over XOAUTH2 instead of a password.
    let (secret, mechanisms) = if settings.smtp_password.starts_with(crate::google_oauth::TOKEN_PREFIX) {
        (crate::google_oauth::access_token_for(&settings.smtp_server, &settings.smtp_password).await?, vec![Mechanism::Xoauth2])
    } else {
        (settings.smtp_password.clone(), DEFAULT_MECHANISMS.to_vec())
    };
    let creds = Credentials::new(settings.smtp_username.clone(), secret);

    let transport = match settings.smtp_security.as_str() {
        "ssl" => {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&settings.smtp_server)
                .context("Failed to build SMTP relay")?
                .port(settings.smtp_port as u16)
                .credentials(creds)
                .authentication(mechanisms)
                .build()
        }
        "tls" => {
            // STARTTLS
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&settings.smtp_server)
                .context("Failed to build SMTP STARTTLS relay")?
                .port(settings.smtp_port as u16)
                .credentials(creds)
                .authentication(mechanisms)
                .build()
        }
        "none" => {
            // No encryption (not recommended)
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&settings.smtp_server)
                .port(settings.smtp_port as u16)
                .credentials(creds)
                .authentication(mechanisms)
                .build()
        }
        // Only an explicit "none" may send the password unencrypted.
        other => anyhow::bail!("Unsupported SMTP security mode '{}' for {}:{}", other, settings.smtp_server, settings.smtp_port),
    };

    Ok(transport)
}

/// Build the full MIME [`Message`] for `email` without sending. `message_id`
/// is written verbatim (lettre adds no angle brackets), so callers must pass
/// the full RFC 5322 form `<id@domain>` — a bare id goes onto the wire as a
/// malformed header. Verbatim writing is what lets the draft-upload path
/// byte-match what IMAP envelopes report.
pub async fn build_message(
    from_email: &str,
    from_name: &str,
    email: &OutboundEmail,
    message_id: Option<&str>,
) -> Result<Message> {
    // Build the from address using Mailbox to properly handle special chars in names
    let from_addr: lettre::Address = from_email.parse().context("Invalid from email address")?;
    let from_mailbox = Mailbox::new(Some(from_name.to_string()), from_addr);

    let mut builder = Message::builder()
        .from(from_mailbox)
        .message_id(message_id.map(|s| s.to_string()))
        .user_agent(crate::identity::mail_user_agent())
        .subject(&email.subject);
    if !email.in_reply_to.is_empty() {
        builder = builder.in_reply_to(email.in_reply_to.clone());
    }
    if !email.references.is_empty() {
        builder = builder.references(email.references.clone());
    }

    for addr in &email.to {
        builder = builder.to(addr.parse().context(format!("Invalid To address: {}", addr))?);
    }

    for addr in &email.cc {
        if !addr.is_empty() {
            builder = builder.cc(addr.parse().context(format!("Invalid Cc address: {}", addr))?);
        }
    }

    for addr in &email.bcc {
        if !addr.is_empty() {
            builder = builder.bcc(addr.parse().context(format!("Invalid Bcc address: {}", addr))?);
        }
    }

    // Pasted pictures travel as inline parts: most mail apps do not show data: images.
    let (body_html, inline_images) = extract_inline_images(&email.body_html);
    let html_part = SinglePart::builder()
        .header(ContentType::TEXT_HTML)
        .body(body_html.clone());
    let related = (!inline_images.is_empty()).then(|| {
        inline_images.into_iter().fold(MultiPart::related().singlepart(html_part.clone()), |m, (cid, bytes, ct)| {
            m.singlepart(Attachment::new_inline(cid).body(bytes, ct))
        })
    });
    // Every message carries a plain-text alternative for clients that do not show HTML.
    let text_part = SinglePart::builder()
        .header(ContentType::TEXT_PLAIN)
        .body(html_to_text(&body_html));
    let alternative = match related {
        Some(related) => MultiPart::alternative().singlepart(text_part).multipart(related),
        None => MultiPart::alternative().singlepart(text_part).singlepart(html_part),
    };

    // Build the message body with optional attachments
    let message = if email.attachments.is_empty() {
        builder.multipart(alternative).context("Failed to build email message")?
    } else {
        // Multipart message with the body + attachments
        let mut multipart = MultiPart::mixed().multipart(alternative);

        for att in &email.attachments {
            let file_bytes = tokio::fs::read(&att.path)
                .await
                .context(format!("Failed to read attachment: {}", att.path))?;

            let content_type = ContentType::parse(
                &mime_guess::from_path(&att.path)
                    .first_or_octet_stream()
                    .to_string(),
            )
            .unwrap_or(ContentType::parse("application/octet-stream").unwrap());

            let attachment = Attachment::new(att.name.clone()).body(file_bytes, content_type);
            multipart = multipart.singlepart(attachment);
        }

        builder
            .multipart(multipart)
            .context("Failed to build multipart email")?
    };

    Ok(message)
}

/// The plain-text alternative of an HTML body: one line per line break or block,
/// list items marked, code kept as written, entities decoded, pictures dropped. A block drawn with
/// a top border (the line above a quoted original) becomes a line of underscores, as Outlook writes it.
pub(crate) fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    let mut skip = 0usize; // inside <style>, <script> or <head>
    let mut pre = 0usize;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        if skip == 0 {
            if pre > 0 {
                out.push_str(text);
            } else {
                // HTML whitespace collapses to one space, and none at the start of a line.
                for c in text.chars() {
                    if c.is_whitespace() {
                        if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') { out.push(' '); }
                    } else {
                        out.push(c);
                    }
                }
            }
        }
        let Some(gt) = rest[lt..].find('>') else { rest = ""; break };
        let tag = rest[lt + 1..lt + gt].trim().to_ascii_lowercase();
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        match name.as_str() {
            "style" | "script" | "head" => { if closing { skip = skip.saturating_sub(1) } else { skip += 1 } }
            "pre" => { if closing { pre = pre.saturating_sub(1) } else { pre += 1 } newline(&mut out); }
            "br" => out.push('\n'),
            "li" if !closing => { newline(&mut out); out.push_str("- "); }
            "div" if !closing && tag.contains("border-top:1px solid") => { newline(&mut out); out.push_str(&"_".repeat(32)); out.push('\n'); }
            "div" | "p" | "li" | "ul" | "ol" | "blockquote" | "tr" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => newline(&mut out),
            _ => {}
        }
    }
    if skip == 0 { out.push_str(rest); }
    let decoded = out
        .replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let mut text = decoded.lines().map(|l| l.trim_end()).collect::<Vec<_>>().join("\r\n");
    while text.contains("\r\n\r\n\r\n") { text = text.replace("\r\n\r\n\r\n", "\r\n\r\n"); }
    text.trim().to_string()
}

fn newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
}

/// Swap each base64 `src="data:image/…"` in the body for a `cid:` reference and
/// return the decoded pictures with their content ids and types.
fn extract_inline_images(html: &str) -> (String, Vec<(String, Vec<u8>, ContentType)>) {
    use base64::Engine;
    const NEEDLE: &str = "src=\"data:image/";
    let mut out = String::with_capacity(html.len());
    let mut images = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(NEEDLE) {
        let start = i + "src=\"".len();
        let Some(len) = rest[start..].find('"') else { break };
        let uri = &rest[start..start + len];
        let parsed = uri["data:".len()..].split_once(',').and_then(|(meta, data)| {
            let mime = meta.strip_suffix(";base64")?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
            Some((bytes, ContentType::parse(mime).ok()?))
        });
        out.push_str(&rest[..start]);
        match parsed {
            Some((bytes, ct)) => {
                let cid = format!("{}@simple-mail", uuid::Uuid::new_v4());
                out.push_str("cid:");
                out.push_str(&cid);
                images.push((cid, bytes, ct));
            }
            None => out.push_str(uri),
        }
        rest = &rest[start + len..];
    }
    out.push_str(rest);
    (out, images)
}

/// Parse a composer recipient string ("Name <a@b>; c@d, e@f") into entries
/// lettre can consume, dropping anything that doesn't parse as an address —
/// drafts legitimately hold half-typed recipients that must not fail an
/// upload. Semicolons always separate; commas separate only outside
/// "Last, First <email>" display names.
pub fn parse_recipient_list(raw: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for seg in raw.split(';') {
        if seg.contains('<') && seg.contains('>') {
            parts.push(seg.trim().to_string());
        } else {
            parts.extend(seg.split(',').map(|s| s.trim().to_string()));
        }
    }
    parts
        .into_iter()
        .filter(|s| !s.is_empty() && s.parse::<Mailbox>().is_ok())
        .collect()
}

/// Send an email directly via SMTP. Returns the raw RFC 822 message bytes on success.
/// If `message_id` is Some, it overrides lettre's auto-generated Message-ID so the same
/// value is stamped on every retry (enables post-crash reconciliation via IMAP SEARCH).
pub async fn send_email(
    settings: &MailServerSettings,
    from_email: &str,
    from_name: &str,
    email: &OutboundEmail,
    message_id: Option<&str>,
) -> Result<Vec<u8>> {
    let transport = build_transport(settings).await?;
    let message = build_message(from_email, from_name, email, message_id).await?;
    let raw = message.formatted();

    // Bounded, and loud on both ends. The transport connects lazily inside
    // send(), so the timeout covers connect + TLS + AUTH + submission. Without
    // it, a server that accepts TCP but withholds its banner (typical when a
    // per-user connection cap is hit) hangs this future forever — the send
    // spinner never resolves and nothing is ever logged.
    log::info!(
        "SMTP: sending via {}:{} ({})",
        settings.smtp_server, settings.smtp_port, settings.smtp_security
    );
    tokio::time::timeout(std::time::Duration::from_secs(60), transport.send(message))
        .await
        .map_err(|_| anyhow::anyhow!("SMTP timed out after 60s (server or connection-limit stall)"))?
        .context("SMTP send failed")?;
    log::info!("SMTP: message accepted by {}", settings.smtp_server);

    Ok(raw)
}

/// A reaction to the message `in_reply_to`: the emoji as plain text, marked
/// `Content-Disposition: reaction` (RFC 9078) when `rfc`, beside Gmail's
/// `text/vnd.google.email-reaction+json` part when `gmail`. A client that knows
/// neither shows the emoji as the body.
#[allow(clippy::too_many_arguments)]
pub fn build_reaction(
    from_email: &str,
    from_name: &str,
    to: &[String],
    subject: &str,
    in_reply_to: &str,
    references: &str,
    message_id: &str,
    emoji: &str,
    rfc: bool,
    gmail: bool,
) -> Result<Message> {
    let from_addr: lettre::Address = from_email.parse().context("Invalid from email address")?;
    let mut builder = Message::builder()
        .from(Mailbox::new(Some(from_name.to_string()), from_addr))
        .message_id(Some(message_id.to_string()))
        .user_agent(crate::identity::mail_user_agent())
        .subject(subject)
        .in_reply_to(in_reply_to.to_string())
        .references(references.to_string());
    for addr in to {
        builder = builder.to(addr.parse().context(format!("Invalid To address: {}", addr))?);
    }
    let mut text = SinglePart::builder().header(ContentType::TEXT_PLAIN);
    if rfc {
        text = text.header(ReactionDisposition);
    }
    let text = text.body(emoji.to_string());
    let message = if gmail {
        let json = SinglePart::builder()
            .header(ContentType::parse("text/vnd.google.email-reaction+json; charset=utf-8").map_err(|e| anyhow::anyhow!("{e}"))?)
            .body(serde_json::json!({ "emoji": emoji, "version": 1 }).to_string());
        builder.multipart(MultiPart::alternative().singlepart(text).singlepart(json))
    } else {
        builder.singlepart(text)
    };
    message.context("Failed to build reaction")
}

/// `Content-Disposition: reaction`, which lettre's own header type refuses.
#[derive(Clone)]
struct ReactionDisposition;

impl lettre::message::header::Header for ReactionDisposition {
    fn name() -> lettre::message::header::HeaderName {
        lettre::message::header::HeaderName::new_from_ascii_str("Content-Disposition")
    }
    fn parse(_: &str) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self)
    }
    fn display(&self) -> lettre::message::header::HeaderValue {
        lettre::message::header::HeaderValue::new(Self::name(), "reaction".into())
    }
}

/// Send an already formatted message, so a retry and the Sent copy are the same bytes.
pub async fn send_raw(settings: &MailServerSettings, from_email: &str, to: &[String], raw: &[u8]) -> Result<()> {
    let from: lettre::Address = from_email.parse().context("Invalid from email address")?;
    let to = to.iter().map(|a| a.parse::<lettre::Address>().with_context(|| format!("Invalid To address: {}", a)))
        .collect::<Result<Vec<_>>>()?;
    let envelope = lettre::address::Envelope::new(Some(from), to).context("Invalid envelope")?;
    let transport = build_transport(settings).await?;
    tokio::time::timeout(std::time::Duration::from_secs(60), transport.send_raw(&envelope, raw))
        .await
        .map_err(|_| anyhow::anyhow!("SMTP timed out after 60s (server or connection-limit stall)"))?
        .context("SMTP send failed")?;
    Ok(())
}

/// Send an iTIP reply (an RSVP) to a meeting organiser.
///
/// The `method=REPLY` parameter is what makes this an RSVP rather than a note:
/// it is the part Outlook and Google read to move the attendee out of
/// "No response". A plain reply email, however politely worded, does not.
pub async fn send_invitation_reply(
    settings: &MailServerSettings,
    from_email: &str,
    from_name: &str,
    organizer: &str,
    subject: &str,
    html_body: &str,
    ics_data: &str,
    message_id: &str,
    in_reply_to: &str,
) -> Result<Vec<u8>> {
    send_calendar_message(settings, from_email, from_name, &[organizer.to_string()], subject, html_body, ics_data, "REPLY", Some((message_id, in_reply_to))).await
}

async fn send_calendar_message(
    settings: &MailServerSettings,
    from_email: &str,
    from_name: &str,
    to_addresses: &[String],
    subject: &str,
    html_body: &str,
    ics_data: &str,
    method: &str,
    // A Message-ID and In-Reply-To of the caller's, for a message it keeps a copy of.
    ids: Option<(&str, &str)>,
) -> Result<Vec<u8>> {
    let transport = build_transport(settings).await?;
    let from_addr: lettre::Address = from_email.parse().context("Invalid from email address")?;
    let from_mailbox = Mailbox::new(Some(from_name.to_string()), from_addr);

    let mut builder = Message::builder()
        .from(from_mailbox)
        .user_agent(crate::identity::mail_user_agent())
        .subject(subject);

    for addr in to_addresses {
        builder = builder.to(addr.parse().context(format!("Invalid To address: {}", addr))?);
    }
    if let Some((message_id, in_reply_to)) = ids {
        builder = builder.message_id(Some(message_id.to_string()));
        if !in_reply_to.is_empty() {
            builder = builder.in_reply_to(in_reply_to.to_string()).references(in_reply_to.to_string());
        }
    }

    let html_part = SinglePart::builder()
        .header(ContentType::TEXT_HTML)
        .body(html_body.to_string());

    let cal_part = SinglePart::builder()
        .header(ContentType::parse(&format!("text/calendar; method={}; charset=UTF-8", method)).unwrap())
        .body(ics_data.to_string());

    let message = builder
        .multipart(MultiPart::mixed().singlepart(html_part).singlepart(cal_part))
        .context("Failed to build calendar email")?;

    log::info!("SMTP: sending calendar {} to {} recipient(s)", method, to_addresses.len());
    // Bounded like the main send path: a server that accepts TCP but withholds
    // its banner would otherwise hang this future forever, and an RSVP that
    // never returns reads as an app that has frozen.
    let raw = message.formatted();
    tokio::time::timeout(std::time::Duration::from_secs(60), transport.send(message))
        .await
        .map_err(|_| anyhow::anyhow!("SMTP timed out after 60s (server or connection-limit stall)"))?
        .context("SMTP calendar send failed")?;
    Ok(raw)
}

// ── Outbox queue for reliable offline sending ───────────

/// Where a queued message's attachments are spooled: `<storage>/outbox/<queue id>/`.
pub fn spool_dir(storage_dir: &std::path::Path, outbox_id: &str) -> std::path::PathBuf {
    storage_dir.join("outbox").join(outbox_id)
}

/// Drop a queued message's spooled attachments. Called once the row is
/// resolved (sent, or returned to Drafts with the files embedded).
pub fn remove_spool(storage_dir: &std::path::Path, outbox_id: &str) {
    let dir = spool_dir(storage_dir, outbox_id);
    if dir.exists() {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            log::warn!("outbox: could not remove spool {}: {}", dir.display(), e);
        }
    }
}

/// Copy the composer's attachments into the queue's own spool and return the
/// email with its attachment paths pointing there.
///
/// The composer hands us paths wherever the user picked the files -- a
/// Downloads folder, a network mount of another machine. A queued message can
/// wait hours for a retry, and by then that mount may be asleep or the file
/// moved; reading it at retry time would fail the send for a reason that has
/// nothing to do with mail. Copying now makes the queue self-contained. A file
/// that cannot be read NOW is a real error and is reported before queueing.
fn spool_attachments(
    storage_dir: &std::path::Path,
    outbox_id: &str,
    email: &OutboundEmail,
) -> Result<OutboundEmail> {
    if email.attachments.is_empty() {
        return Ok(email.clone());
    }
    let dir = spool_dir(storage_dir, outbox_id);
    std::fs::create_dir_all(&dir).context("Failed to create outbox spool")?;

    let mut spooled = Vec::with_capacity(email.attachments.len());
    for (i, att) in email.attachments.iter().enumerate() {
        // Index prefix: two attachments may share a display name.
        let safe_name: String = att.name.chars()
            .map(|c| if c == '/' || c == '\\' || c == '\0' { '_' } else { c })
            .collect();
        let dest = dir.join(format!("{:03}-{}", i, safe_name));
        std::fs::copy(&att.path, &dest)
            .with_context(|| format!("Failed to read attachment: {}", att.name))?;
        spooled.push(AttachmentInfo {
            name: att.name.clone(),
            path: dest.to_string_lossy().into_owned(),
        });
    }
    Ok(OutboundEmail { attachments: spooled, ..email.clone() })
}

/// Queue an email for sending. Returns (outbox_id, message_id).
/// The Message-ID takes its domain from `from_email` and is stored as `<uuid@domain>`, the form
/// [`build_message`] sends verbatim; a bare `uuid@domain` is a malformed header.
pub fn queue_email(
    conn: &Connection,
    storage_dir: &std::path::Path,
    account_id: &str,
    email: &OutboundEmail,
    from_email: &str,
) -> Result<(String, String, OutboundEmail)> {
    let id = uuid::Uuid::new_v4().to_string();
    let domain = from_email.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let message_id = format!("<{}@{}>", uuid::Uuid::new_v4(), domain);
    let now = chrono::Utc::now().to_rfc3339();

    let email = with_thread_headers(conn, &spool_attachments(storage_dir, &id, email)?);

    conn.execute(
        "INSERT INTO outbox_queue (id, account_id, to_addrs, cc_addrs, bcc_addrs, subject, body_html, attachments, created_at, status, message_id, reply_to_email_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', ?10, ?11)",
        rusqlite::params![
            id,
            account_id,
            serde_json::to_string(&email.to)?,
            serde_json::to_string(&email.cc)?,
            serde_json::to_string(&email.bcc)?,
            email.subject,
            email.body_html,
            serde_json::to_string(&email.attachments)?,
            now,
            message_id,
            email.reply_to_email_id,
        ],
    )?;

    Ok((id, message_id, email))
}

/// The message as RFC 822 bytes, without sending it; the tests read what would be sent.
#[cfg(test)]
pub async fn render_message(
    from_email: &str,
    from_name: &str,
    email: &OutboundEmail,
    message_id: Option<&str>,
) -> Result<Vec<u8>> {
    Ok(build_message(from_email, from_name, email, message_id).await?.formatted())
}

/// Reconcile outbox rows stuck in 'sending' status — typically because the app
/// crashed / was suspended between SMTP submission and the status update.
///
/// For each such row we search the IMAP Sent folder for the stored Message-ID:
/// - found  → the message did go out, mark 'sent'
/// - missed → flip back to 'pending' so the next flush_outbox retries it
///
/// A row without a persisted message_id (legacy, pre-migration) is also flipped
/// back to 'pending' — safe default since Message-ID is what makes upstream
/// servers dedupe in the event of a double-submit.
pub async fn reconcile_sending(
    db: Arc<Mutex<Connection>>,
    account_id: &str,
    settings: &MailServerSettings,
) -> Result<()> {
    let rows: Vec<(String, String)> = {
        let conn = db.lock().map_err(|e| anyhow::anyhow!("db lock poisoned: {}", e))?;
        let mut stmt = conn.prepare(
            "SELECT id, message_id FROM outbox_queue WHERE account_id = ?1 AND status = 'sending'"
        )?;
        let out: Vec<(String, String)> = stmt.query_map(rusqlite::params![account_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .filter_map(|r| r.ok())
        .collect();
        out
    };

    if rows.is_empty() {
        return Ok(());
    }

    let set_status = |id: &str, status: &str| {
        if let Ok(conn) = db.lock() {
            let _ = conn.execute(
                "UPDATE outbox_queue SET status = ?2 WHERE id = ?1",
                rusqlite::params![id, status],
            );
        }
    };

    let mut session = match crate::imap_client::connect(settings).await {
        Ok(s) => s,
        Err(e) => {
            log::warn!("reconcile_sending: IMAP connect failed ({}), leaving rows as-is", e);
            return Ok(());
        }
    };

    let remote_folders = crate::imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
    let sent_folder = remote_folders
        .iter()
        .find(|(_, mapped)| mapped == "sent")
        .map(|(name, _)| name.clone());

    if let Some(folder) = sent_folder {
        if let Err(e) = session.select(&folder).await {
            log::warn!("reconcile_sending: SELECT '{}' failed: {}", folder, e);
            let _ = session.logout().await;
            return Ok(());
        }
        for (id, message_id) in &rows {
            if message_id.is_empty() {
                set_status(id, "pending");
                continue;
            }
            let query = format!("HEADER Message-ID \"{}\"", message_id);
            let found = match session.search(&query).await {
                Ok(uids) => !uids.is_empty(),
                Err(e) => {
                    log::warn!("reconcile_sending: SEARCH failed for {}: {}", message_id, e);
                    continue;
                }
            };
            let new_status = if found { "sent" } else { "pending" };
            set_status(id, new_status);
            log::info!("reconcile_sending: row {} message_id={} → {}", id, message_id, new_status);
        }
    } else {
        for (id, _) in &rows {
            set_status(id, "pending");
        }
    }
    let _ = session.logout().await;
    Ok(())
}

/// Test SMTP connection with the given settings. Returns Ok(()) if successful.
pub async fn test_connection(settings: &MailServerSettings) -> Result<()> {
    let transport = build_transport(settings).await?;
    match transport.test_connection().await {
        Ok(_) => Ok(()),
        // 535 and 534 are the replies for refused credentials (RFC 4954); the
        // bare reply text does not say the connection itself worked.
        Err(e) if e.status().is_some_and(|c| matches!(c.to_string().as_str(), "535" | "534")) => anyhow::bail!(
            "SMTP server {}:{} rejected the credentials for '{}' ({}). The connection itself \
             succeeded, so this is an authentication failure, not a connection failure.",
            settings.smtp_server, settings.smtp_port, settings.smtp_username, e
        ),
        Err(e) => Err(e).context("SMTP connection test failed"),
    }
}

#[cfg(test)]
mod send_tests {
    use super::*;

    fn local_settings() -> MailServerSettings {
        MailServerSettings {
            protocol: "imap".into(),
            incoming_server: "localhost".into(),
            incoming_port: 143,
            incoming_username: "cortexist@example.test".into(),
            incoming_password: "pw".into(),
            incoming_security: "none".into(),
            smtp_server: "127.0.0.1".into(),
            smtp_port: 2525,
            smtp_username: "cortexist@example.test".into(),
            smtp_password: "pw".into(),
            smtp_security: "none".into(),
            sync_interval_minutes: 5,
            folder_roles: Default::default(),
            inbox_push: true,
            idle_supported: false,
        }
    }

    /// Mailbox send-as over a shared login: SMTP AUTH user is the login
    /// (cortexist@) while From is the mailbox address (alias.person@).
    /// Requires a local debug SMTP server on 127.0.0.1:2525 — run explicitly:
    /// `cargo test --lib send_tests -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn send_as_alias_over_local_smtp() {
        let email = OutboundEmail {
            to: vec!["recipient@example.test".into()],
            cc: vec![],
            bcc: vec![],
            subject: "send-as test".into(),
            body_html: "<p>hello</p>".into(),
            attachments: vec![],
            reply_to_email_id: None,
            in_reply_to: String::new(),
            references: String::new(),
        };
        let raw = send_email(
            &local_settings(),
            "alias.person@example.test",
            "Alias Person",
            &email,
            Some("<test-msgid-123@example.test>"),
        )
        .await
        .expect("send through local SMTP should succeed");
        assert!(!raw.is_empty());
    }

    #[tokio::test]
    async fn reply_carries_in_reply_to_and_references() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE emails (id TEXT, message_id TEXT, thread_refs TEXT);
             INSERT INTO emails VALUES ('orig', '<b@example.test>', '<a@example.test>');",
        ).unwrap();
        let reply = OutboundEmail {
            to: vec!["bob@example.test".into()], cc: vec![], bcc: vec![],
            subject: "Re: Plan".into(), body_html: "<p>ok</p>".into(), attachments: vec![],
            reply_to_email_id: Some("orig".into()), in_reply_to: String::new(), references: String::new(),
        };
        let reply = with_thread_headers(&conn, &reply);
        let raw = render_message("me@example.test", "Me", &reply, Some("<c@example.test>")).await.unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("In-Reply-To: <b@example.test>\r\n"), "{text}");
        assert!(text.contains("References: <a@example.test> <b@example.test>\r\n"), "{text}");
    }

    #[tokio::test]
    async fn pasted_picture_is_sent_as_an_inline_part() {
        let email = OutboundEmail {
            to: vec!["bob@example.test".into()], cc: vec![], bcc: vec![],
            subject: "Picture".into(), body_html: "<p>see <img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"\"></p>".into(), attachments: vec![],
            reply_to_email_id: None, in_reply_to: String::new(), references: String::new(),
        };
        let raw = render_message("me@example.test", "Me", &email, None).await.unwrap();
        let text = String::from_utf8_lossy(&raw);
        let cid = text.split("cid:").nth(1).and_then(|s| s.split('"').next()).unwrap_or_else(|| panic!("no cid reference in {text}"));
        assert!(text.contains("multipart/related"), "{text}");
        assert!(text.contains(&format!("Content-ID: <{cid}>")), "{text}");
        assert!(!text.contains("data:image"), "{text}");
    }

    #[tokio::test]
    async fn unknown_security_mode_is_refused() {
        for mode in ["", "plain", "starttls"] {
            let settings = MailServerSettings { smtp_security: mode.into(), ..local_settings() };
            assert!(build_transport(&settings).await.is_err(), "{mode:?} must not fall back to plaintext");
        }
    }

    #[test]
    fn sent_reactions_are_read_back_in_each_format() {
        for (rfc, gmail) in [(true, false), (false, true), (true, true)] {
            let raw = build_reaction("me@example.test", "Me", &["you@example.test".into()], "Re: hi", "<a@x>", "<a@x>", "<r@x>", "👍", rfc, gmail)
                .unwrap()
                .formatted();
            assert_eq!(crate::imap_client::extract_reaction(&String::from_utf8_lossy(&raw)), "👍", "rfc={rfc} gmail={gmail}");
        }
    }
}
