//! Meeting invitations by mail (iMIP): who is told what after a save or a delete, the message
//! itself, and the send. Only meetings the user organises come here.

use std::collections::HashSet;

use anyhow::{Context, Result};
use lettre::message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart};
use serde::{Deserialize, Serialize};

use crate::caldav_client::ParsedEvent;
use crate::sync_state::MailServerSettings;

/// Texts in the app's language, from the translation files; `{title}` and `{organizer}` are
/// filled in here. `when` is the start and end already formatted, with the time zone named.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InvitationTexts {
    pub subject_new: String,
    pub subject_update: String,
    pub subject_cancel: String,
    pub heading_new: String,
    pub heading_update: String,
    pub heading_cancel: String,
    pub when_label: String,
    pub where_label: String,
    pub when: String,
}

impl InvitationTexts {
    /// English texts for a save that came without any (an agent's save), times in the event's zone.
    pub fn english(event: &ParsedEvent) -> Self {
        InvitationTexts {
            subject_new: "Invitation: {title}".into(),
            subject_update: "Updated invitation: {title}".into(),
            subject_cancel: "Cancelled: {title}".into(),
            heading_new: "{organizer} invites you to this meeting.".into(),
            heading_update: "{organizer} has changed this meeting.".into(),
            heading_cancel: "{organizer} has cancelled this meeting.".into(),
            when_label: "When".into(),
            where_label: "Where".into(),
            when: plain_when(event),
        }
    }
}

/// "2026-12-03 10:00 – 11:00 (Europe/Oslo)" in the computer's zone.
fn plain_when(event: &ParsedEvent) -> String {
    let zone = crate::ical_zone::system_zone().unwrap_or_else(|| "UTC".into());
    let tz = crate::ical_zone::resolve(&zone).unwrap_or(chrono_tz::UTC);
    let s = crate::ical_zone::local_time(&event.dtstart, tz);
    let e = crate::ical_zone::local_time(&event.dtend, tz);
    match (s, e) {
        (Some(s), _) if event.is_all_day => match crate::caldav_client::all_day_dates(event, Some(tz)) {
            Some((first, end)) if end - first > chrono::Duration::days(1) => format!("{first} – {}", end - chrono::Duration::days(1)),
            _ => s.format("%Y-%m-%d").to_string(),
        },
        (Some(s), Some(e)) if s.date() != e.date() => format!("{} – {} ({})", s.format("%Y-%m-%d %H:%M"), e.format("%Y-%m-%d %H:%M"), zone),
        (Some(s), Some(e)) => format!("{} – {} ({})", s.format("%Y-%m-%d %H:%M"), e.format("%H:%M"), zone),
        _ => String::new(),
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Invitation, Update, Cancel }

/// What attendees see of a meeting, compared between the saved and the new version.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub location: Option<String>,
    pub meeting_url: Option<String>,
    pub description: Option<String>,
    pub rrule: Option<String>,
    pub exdates: Vec<String>,
    /// (name, email) of every attendee.
    pub attendees: Vec<(String, String)>,
}

/// An instant in one spelling, so "…T09:00:00.000Z", "…T09:00:00Z" and a floating local reading of
/// the same moment (as a CalDAV sync stores it, and the form sends back in UTC) compare equal.
fn canon_time(s: &str) -> String {
    use chrono::TimeZone;
    let s = s.trim();
    let utc = chrono::DateTime::parse_from_rfc3339(s).map(|d| d.with_timezone(&chrono::Utc)).ok().or_else(|| {
        let floating = chrono::NaiveDateTime::parse_from_str(s.split('.').next().unwrap_or(s), "%Y-%m-%dT%H:%M:%S").ok()?;
        chrono::Local.from_local_datetime(&floating).earliest().map(|d| d.with_timezone(&chrono::Utc))
    });
    utc.map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_else(|| s.to_string())
}

impl Snapshot {
    pub fn of(event: &ParsedEvent, meeting_url: Option<&str>) -> Self {
        let blank = |o: Option<&str>| o.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        // An all-day meeting compares by the dates it is written with, whichever spelling the row holds.
        let (start, end) = match event.is_all_day.then(|| crate::caldav_client::all_day_dates(event, None)).flatten() {
            Some((s, e)) => (s.to_string(), e.to_string()),
            None => (canon_time(&event.dtstart), canon_time(&event.dtend)),
        };
        Snapshot {
            title: event.summary.trim().to_string(),
            start,
            end,
            all_day: event.is_all_day,
            location: blank(event.location.as_deref()),
            meeting_url: blank(meeting_url),
            description: blank(event.description.as_deref()),
            rrule: blank(event.rrule.as_deref()),
            exdates: event.exdates.clone().unwrap_or_default(),
            attendees: event.attendees.iter().map(|(n, e, _, _)| (n.clone(), e.clone())).collect(),
        }
    }
}

/// Who gets which message, and whether the change raises SEQUENCE.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub invite: Vec<(String, String)>,
    pub update: Vec<(String, String)>,
    pub cancel: Vec<(String, String)>,
    pub bump: bool,
    /// Start, end or recurrence changed, so earlier answers are void.
    pub moved: bool,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.invite.is_empty() && self.update.is_empty() && self.cancel.is_empty()
    }

    /// A moved meeting asks every attendee again; any other change keeps their answers,
    /// as Outlook clears tallied responses only on a significant change (MS-OXOCAL 3.1.4.7.3.2).
    pub fn reset_answers(&self, attendees: &mut [(String, String, String, String)]) {
        if self.moved {
            for a in attendees { a.3 = "NEEDS-ACTION".into(); }
        }
    }
}

/// New attendees get an invitation, the others an update when anything they see changed,
/// removed ones a cancellation. A change to the reminder or the colour is not in a snapshot.
pub fn plan(prev: Option<&Snapshot>, now: &Snapshot) -> Plan {
    let Some(p) = prev else {
        return Plan { invite: now.attendees.clone(), ..Plan::default() };
    };
    let key = |a: &(String, String)| a.1.trim().to_lowercase();
    let had: HashSet<String> = p.attendees.iter().map(key).collect();
    let has: HashSet<String> = now.attendees.iter().map(key).collect();
    let invite: Vec<_> = now.attendees.iter().filter(|a| !had.contains(&key(a))).cloned().collect();
    let kept: Vec<_> = now.attendees.iter().filter(|a| had.contains(&key(a))).cloned().collect();
    let cancel: Vec<_> = p.attendees.iter().filter(|a| !has.contains(&key(a))).cloned().collect();
    let time = p.start != now.start || p.end != now.end || p.all_day != now.all_day;
    let place = p.location != now.location || p.meeting_url != now.meeting_url;
    let recurrence = p.rrule != now.rrule || p.exdates != now.exdates;
    let bump = time || place || recurrence || !invite.is_empty() || !cancel.is_empty();
    let seen = bump || p.title != now.title || p.description != now.description;
    Plan { invite, update: if seen { kept } else { Vec::new() }, cancel, bump, moved: time || p.rrule != now.rrule }
}

/// Why nothing was sent, decided before anything goes out.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    InvalidAddress(String),
    LineBreak(String),
}

fn has_break(s: &str) -> bool {
    s.contains('\r') || s.contains('\n')
}

/// No name, address or title may carry a line break (a header injection), and the organiser must be
/// a valid address; either refuses the whole send. Returns the recipients whose address is invalid,
/// who are left out while the others are sent to.
pub fn check(title: &str, organizer: &(String, String), recipients: &[(String, String)]) -> Result<Vec<(String, String)>, Refusal> {
    if has_break(title) { return Err(Refusal::LineBreak(title.replace(['\r', '\n'], " "))); }
    for (name, email) in std::iter::once(organizer).chain(recipients) {
        if has_break(name) || has_break(email) {
            return Err(Refusal::LineBreak(format!("{} {}", name, email).replace(['\r', '\n'], " ")));
        }
    }
    if !valid(&organizer.1) { return Err(Refusal::InvalidAddress(organizer.1.trim().to_string())); }
    Ok(recipients.iter().filter(|a| !valid(&a.1)).cloned().collect())
}

fn valid(email: &str) -> bool {
    email.trim().parse::<lettre::Address>().is_ok()
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn mailbox(name: &str, email: &str) -> Result<Mailbox> {
    let addr: lettre::Address = email.trim().parse().with_context(|| format!("Invalid address: {}", email))?;
    Ok(Mailbox::new(Some(name.trim().to_string()).filter(|n| !n.is_empty()), addr))
}

/// A message ready to send: its recipients and the formatted bytes.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub kind: Kind,
    pub to: Vec<(String, String)>,
    pub raw: Vec<u8>,
}

/// The message for `to`: multipart/mixed holding an alternative of plain text, HTML and the
/// text/calendar part, then the same data attached as invite.ics. `event.attendees` is what the
/// calendar data lists.
pub fn compose(kind: Kind, event: &ParsedEvent, meeting_url: Option<&str>, texts: &InvitationTexts,
               organizer: &(String, String), to: &[(String, String)]) -> Result<Outgoing> {
    let method = if kind == Kind::Cancel { "CANCEL" } else { "REQUEST" };
    let ics = crate::caldav_client::build_imip(event, method);
    let (subject, heading) = match kind {
        Kind::Invitation => (&texts.subject_new, &texts.heading_new),
        Kind::Update => (&texts.subject_update, &texts.heading_update),
        Kind::Cancel => (&texts.subject_cancel, &texts.heading_cancel),
    };
    let fill = |s: &str| s.replace("{title}", &event.summary).replace("{organizer}", &organizer.0);
    let subject = fill(subject);
    let heading = fill(heading);
    let place = [event.location.as_deref(), meeting_url].into_iter().flatten()
        .map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>();

    let mut plain = format!("{}\r\n\r\n{}\r\n{}: {}\r\n", heading, event.summary, texts.when_label, texts.when);
    let mut html = format!(
        "<p>{}</p>\r\n<p><strong>{}</strong></p>\r\n<p>{}: {}</p>\r\n",
        html_escape(&heading), html_escape(&event.summary), html_escape(&texts.when_label), html_escape(&texts.when)
    );
    if !place.is_empty() {
        plain.push_str(&format!("{}: {}\r\n", texts.where_label, place.join(" · ")));
        html.push_str(&format!("<p>{}: {}</p>\r\n", html_escape(&texts.where_label), html_escape(&place.join(" · "))));
    }
    if let Some(desc) = event.description.as_deref().filter(|d| !d.trim().is_empty()) {
        plain.push_str(&format!("\r\n{}\r\n", desc));
        html.push_str(&format!("<p>{}</p>\r\n", html_escape(desc).replace('\n', "<br>")));
    }

    let domain = organizer.1.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let mut builder = lettre::Message::builder()
        .from(mailbox(&organizer.0, &organizer.1)?)
        .message_id(Some(format!("<{}@{}>", uuid::Uuid::new_v4(), domain)))
        .user_agent(crate::identity::mail_user_agent())
        .subject(subject);
    for (name, email) in to {
        builder = builder.to(mailbox(name, email)?);
    }
    let calendar_type = ContentType::parse(&format!("text/calendar; method={}; charset=UTF-8", method))?;
    let alternative = MultiPart::alternative()
        .singlepart(SinglePart::builder().header(ContentType::TEXT_PLAIN).body(plain))
        .singlepart(SinglePart::builder().header(ContentType::TEXT_HTML).body(html))
        .singlepart(SinglePart::builder().header(calendar_type).body(ics.clone()));
    let attachment = Attachment::new("invite.ics".to_string())
        .body(ics, ContentType::parse(&format!("application/ics; method={}", method))?);
    let message = builder
        .multipart(MultiPart::mixed().multipart(alternative).singlepart(attachment))
        .context("Failed to build invitation message")?;
    Ok(Outgoing { kind, to: to.to_vec(), raw: message.formatted() })
}

/// The messages a plan needs, and the recipients left out for an invalid address.
#[derive(Debug)]
pub struct Prepared {
    pub msgs: Vec<Outgoing>,
    pub invalid: Vec<(String, String)>,
}

/// Every message a plan needs, or the refusal that stops all of them. An invalid recipient address
/// leaves out that recipient only; it is reported for an invitation or update, and not for a
/// cancellation, which is where a corrected address ends up.
pub fn prepare(event: &ParsedEvent, meeting_url: Option<&str>, plan: &Plan, texts: &InvitationTexts,
               organizer: &(String, String)) -> Result<Result<Prepared, Refusal>> {
    let everyone: Vec<_> = plan.invite.iter().chain(&plan.update).chain(&plan.cancel).cloned().collect();
    if let Err(r) = check(&event.summary, organizer, &everyone) {
        return Ok(Err(r));
    }
    let invalid = plan.invite.iter().chain(&plan.update).filter(|a| !valid(&a.1)).cloned().collect();
    let keep = |list: &[(String, String)]| list.iter().filter(|a| valid(&a.1)).cloned().collect::<Vec<_>>();
    let plan = Plan { invite: keep(&plan.invite), update: keep(&plan.update), cancel: keep(&plan.cancel), bump: plan.bump, moved: plan.moved };
    let mut out = Vec::new();
    if !plan.invite.is_empty() {
        out.push(compose(Kind::Invitation, event, meeting_url, texts, organizer, &plan.invite)?);
    }
    if !plan.update.is_empty() {
        out.push(compose(Kind::Update, event, meeting_url, texts, organizer, &plan.update)?);
    }
    if !plan.cancel.is_empty() {
        let mut cancelled = event.clone();
        let removed: HashSet<String> = plan.cancel.iter().map(|a| a.1.to_lowercase()).collect();
        cancelled.attendees.retain(|a| removed.contains(&a.1.to_lowercase()));
        if cancelled.attendees.is_empty() {
            cancelled.attendees = plan.cancel.iter().map(|(n, e)| (n.clone(), e.clone(), "required".into(), "NEEDS-ACTION".into())).collect();
        }
        out.push(compose(Kind::Cancel, &cancelled, meeting_url, texts, organizer, &plan.cancel)?);
    }
    Ok(Ok(Prepared { msgs: out, invalid }))
}

/// The cause of a failed send, as a code the app translates and the server's own words.
pub fn classify(e: &anyhow::Error) -> (String, String) {
    let detail = e.chain().last().map(|c| c.to_string()).unwrap_or_default();
    if let Some(smtp) = e.chain().find_map(|c| c.downcast_ref::<lettre::transport::smtp::Error>()) {
        if smtp.is_permanent() || smtp.is_transient() {
            return ("rejected".into(), smtp.to_string());
        }
        return ("unreachable".into(), smtp.to_string());
    }
    if e.to_string().contains("timed out") {
        return ("unreachable".into(), detail);
    }
    ("failed".into(), detail)
}

/// The result of one save, delete or retry, as the app shows it.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub invited: Vec<String>,
    pub updated: Vec<String>,
    pub cancelled: Vec<String>,
    /// Names (or addresses) of the attendees who were not reached.
    pub failed: Vec<String>,
    /// Those of `failed` whose message is kept and sent again with the outbox.
    pub retrying: Vec<String>,
    /// (code, detail): invalidAddress, lineBreak, notConfigured, unreachable, rejected, failed.
    pub error: Option<(String, String)>,
}

fn label(a: &(String, String)) -> String {
    if a.0.trim().is_empty() { a.1.clone() } else { a.0.clone() }
}

impl Report {
    pub fn refused(r: &Refusal, everyone: &[(String, String)]) -> Self {
        let error = match r {
            Refusal::InvalidAddress(a) => ("invalidAddress".to_string(), a.clone()),
            Refusal::LineBreak(a) => ("lineBreak".to_string(), a.clone()),
        };
        Report { failed: everyone.iter().map(label).collect(), error: Some(error), ..Report::default() }
    }

    /// The recipients left out for an invalid address, added to this report.
    pub fn add_invalid(&mut self, invalid: &[(String, String)]) {
        if let Some(first) = invalid.first() {
            self.failed.extend(invalid.iter().map(label));
            self.error = Some(("invalidAddress".into(), first.1.trim().to_string()));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.invited.is_empty() && self.updated.is_empty() && self.cancelled.is_empty() && self.failed.is_empty() && self.error.is_none()
    }
}

/// What one delivery did with one message: who got it, and who is to be tried again.
#[derive(Debug)]
pub struct Delivery {
    pub msg: Outgoing,
    pub delivered: Vec<(String, String)>,
    pub pending: Vec<(String, String)>,
}

/// A refusal of the recipient. A 53x reply refuses the sign-in (RFC 4954), so the message stays pending for a retry.
fn permanent(e: &anyhow::Error) -> bool {
    use lettre::transport::smtp::response::Category;
    e.chain()
        .find_map(|c| c.downcast_ref::<lettre::transport::smtp::Error>())
        .is_some_and(|s| s.is_permanent() && !s.status().is_some_and(|code| code.category == Category::Unspecified3))
}

/// Send each message to each recipient on an envelope of its own, so one refused address keeps
/// nobody else from getting it. A recipient refused for good is reported; any other failure is pending.
pub async fn deliver(settings: Option<&MailServerSettings>, from_email: &str, outgoing: Vec<Outgoing>) -> (Report, Vec<Delivery>) {
    let mut report = Report::default();
    let mut out = Vec::new();
    for msg in outgoing {
        let mut delivered = Vec::new();
        let mut pending = Vec::new();
        for a in &msg.to {
            let result = match settings {
                Some(s) => crate::smtp_client::send_raw(s, from_email, &[a.1.trim().to_string()], &msg.raw).await,
                None => Err(anyhow::anyhow!("no outgoing mail server")),
            };
            match result {
                Ok(()) => {
                    match msg.kind {
                        Kind::Invitation => report.invited.push(label(a)),
                        Kind::Update => report.updated.push(label(a)),
                        Kind::Cancel => report.cancelled.push(label(a)),
                    }
                    delivered.push(a.clone());
                }
                Err(e) => {
                    log::warn!("Meeting {:?} not sent to one recipient: {:#}", msg.kind, e);
                    report.failed.push(label(a));
                    if !permanent(&e) {
                        report.retrying.push(label(a));
                        pending.push(a.clone());
                    }
                    report.error = Some(if settings.is_none() { ("notConfigured".into(), String::new()) } else { classify(&e) });
                }
            }
        }
        out.push(Delivery { msg, delivered, pending });
    }
    (report, out)
}

// Delivery record: undelivered recipients are kept in `invitation_outbox` and retried with the outbox;
// a later message about the same meeting replaces it for its recipients, so nobody gets an outdated one.

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self { Kind::Invitation => "invitation", Kind::Update => "update", Kind::Cancel => "cancel" }
    }
    pub fn parse(s: &str) -> Option<Kind> {
        match s { "invitation" => Some(Kind::Invitation), "update" => Some(Kind::Update), "cancel" => Some(Kind::Cancel), _ => None }
    }
}

/// One kept message and the recipients it has not reached.
#[derive(Debug, Clone)]
pub struct Queued {
    pub id: String,
    pub event_id: String,
    pub title: String,
    pub kind: Kind,
    pub from_email: String,
    pub pending: Vec<(String, String)>,
    pub raw: Vec<u8>,
    /// A copy is already in Sent.
    pub copied: bool,
}

/// Keep `raw` for the recipients in `pending`; nothing is kept when there are none.
#[allow(clippy::too_many_arguments)]
pub fn queue(conn: &rusqlite::Connection, account_id: &str, event_id: &str, title: &str, from_email: &str,
             kind: Kind, pending: &[(String, String)], raw: &[u8], copied: bool) -> Result<()> {
    if pending.is_empty() { return Ok(()); }
    conn.execute(
        "INSERT INTO invitation_outbox (id, account_id, event_id, title, kind, from_email, pending, raw, copied)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        rusqlite::params![uuid::Uuid::new_v4().to_string(), account_id, event_id, title, kind.as_str(), from_email,
                          serde_json::to_string(pending)?, raw, copied as i32],
    )?;
    Ok(())
}

/// Every kept message of the account, oldest first.
pub fn queued(conn: &rusqlite::Connection, account_id: &str) -> Vec<Queued> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, event_id, title, kind, from_email, pending, raw, copied FROM invitation_outbox
         WHERE account_id = ?1 ORDER BY created_at, rowid",
    ) else { return Vec::new() };
    let rows = stmt.query_map(rusqlite::params![account_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
            r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Vec<u8>>(6)?, r.get::<_, i32>(7)?))
    });
    let Ok(rows) = rows else { return Vec::new() };
    rows.filter_map(|r| r.ok()).filter_map(|(id, event_id, title, kind, from_email, pending, raw, copied)| {
        Some(Queued { id, event_id, title, kind: Kind::parse(&kind)?, from_email,
                      pending: serde_json::from_str(&pending).ok()?, raw, copied: copied != 0 })
    }).collect()
}

/// Record who a kept message still has to reach; one with nobody left is removed.
pub fn set_pending(conn: &rusqlite::Connection, id: &str, pending: &[(String, String)], copied: bool) -> Result<()> {
    if pending.is_empty() {
        conn.execute("DELETE FROM invitation_outbox WHERE id = ?1", rusqlite::params![id])?;
    } else {
        conn.execute("UPDATE invitation_outbox SET pending = ?2, copied = ?3 WHERE id = ?1",
                     rusqlite::params![id, serde_json::to_string(pending)?, copied as i32])?;
    }
    Ok(())
}

/// A newer message about `event_id` goes to `recipients`: they are taken off every older kept one.
pub fn supersede(conn: &rusqlite::Connection, account_id: &str, event_id: &str, recipients: &[(String, String)]) -> Result<()> {
    let newer: HashSet<String> = recipients.iter().map(|a| a.1.trim().to_lowercase()).collect();
    for q in queued(conn, account_id).into_iter().filter(|q| q.event_id == event_id) {
        let left: Vec<_> = q.pending.iter().filter(|a| !newer.contains(&a.1.trim().to_lowercase())).cloned().collect();
        if left.len() != q.pending.len() { set_pending(conn, &q.id, &left, q.copied)?; }
    }
    Ok(())
}

/// Remove every kept invitation and update whose meeting is gone. A cancellation stays: it is kept
/// after its meeting has been removed.
pub fn drop_orphans(conn: &rusqlite::Connection, account_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM invitation_outbox WHERE account_id = ?1 AND kind <> 'cancel'
         AND event_id NOT IN (SELECT id FROM calendar_events)",
        rusqlite::params![account_id],
    )?;
    Ok(())
}
