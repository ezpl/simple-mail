//! rsvp_replies.rs — Answers to the account's own invitations, recorded on the event.
//!
//! With the setting on (`invite_replies_since` holds when it was switched on), new Inbox mail carrying an
//! iTIP REPLY sets the sender's status on an event the account organises, and the mail then moves to the
//! archive (Deleted when there is none, never further). A reply with a comment or another time stays, as
//! does flagged mail. The reply is untrusted: it can change nothing but its own sender's status. Anything
//! unknown or uncertain leaves the mail where it is.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Emitter, Manager};

use crate::{caldav_client, events, imap_client, mail_service, sync_state};

/// Settings key: the moment the setting was switched on (RFC 3339), '' or absent when off.
pub const SETTING: &str = "invite_replies_since";
/// Messages handled per run.
const BATCH_CAP: i64 = 20;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS invite_reply_seen (email_id TEXT PRIMARY KEY);")
}

/// The one answer a REPLY carries, from the sender of the mail.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub uid: String,
    pub email: String,
    pub partstat: String,
    pub sequence: u32,
    pub one_occurrence: bool,
    pub comment: bool,
    pub start: String,
    pub is_all_day: bool,
}

/// What the stored event says.
pub struct Meeting<'a> {
    pub organizer: &'a str,
    pub attendees: Vec<&'a str>,
    pub sequence: u32,
    pub start: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Leave,
    /// Record the status; `stay` keeps the mail in the Inbox.
    Record { stay: bool },
}

/// Content lines with folding removed.
fn unfold(ics: &str) -> String {
    ics.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "")
}

fn property<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.get(name.len()..)?;
    (line[..name.len()].eq_ignore_ascii_case(name) && rest.starts_with([':', ';'])).then_some(rest)
}

/// The answer in `ics`, if it is a REPLY with exactly one event and one attendee who is `from`. `body` is the
/// mail's text preview: text there is a comment too, except from Google Calendar, whose body is generated
/// and whose comment travels in the calendar part.
pub fn read_reply(ics: &str, from: &str, body: &str) -> Option<Reply> {
    let text = unfold(ics);
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let count = |l: &str| lines.iter().filter(|x| x.eq_ignore_ascii_case(l)).count();
    if !lines.iter().any(|l| l.eq_ignore_ascii_case("METHOD:REPLY")) || count("BEGIN:VEVENT") != 1 {
        return None;
    }
    if lines.iter().filter(|l| property(l, "ATTENDEE").is_some()).count() != 1 {
        return None;
    }
    let parsed = caldav_client::parse_ical_event_public(ics, "", "")?;
    let (_, email, _, partstat) = parsed.attendees.first()?.clone();
    if parsed.uid.is_empty() || !email.eq_ignore_ascii_case(from.trim()) || !["ACCEPTED", "DECLINED", "TENTATIVE"].contains(&partstat.as_str()) {
        return None;
    }
    let comment = lines.iter().any(|l| {
        let value = property(l, "COMMENT").and_then(|r| r.split_once(':')).map(|(_, v)| v);
        value.is_some_and(|v| !caldav_client::ical_unescape(v).trim().is_empty())
            || (property(l, "ATTENDEE").is_some() && l.to_ascii_uppercase().contains("X-RESPONSE-COMMENT="))
    }) || body_comment(&lines, body);
    Some(Reply {
        uid: parsed.uid,
        email,
        partstat,
        sequence: parsed.sequence,
        one_occurrence: parsed.recurrence_id.is_some(),
        comment,
        start: parsed.dtstart,
        is_all_day: parsed.is_all_day,
    })
}

fn body_comment(lines: &[&str], body: &str) -> bool {
    let generated = lines.iter().any(|l| property(l, "PRODID").is_some_and(|v| v.to_ascii_lowercase().contains("google")));
    let text = body.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}' || c == '\u{200b}');
    !generated && !text.is_empty() && !text.get(..15).is_some_and(|h| h.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
}

fn instant(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// Whether `reply` may set its sender's status on `meeting`, and whether the mail stays.
pub fn assess(reply: &Reply, meeting: &Meeting, own: &[String]) -> Verdict {
    let organised_here = own.iter().any(|a| a.eq_ignore_ascii_case(meeting.organizer));
    let invited = meeting.attendees.iter().any(|a| a.eq_ignore_ascii_case(&reply.email));
    if !organised_here || !invited || reply.one_occurrence || reply.sequence < meeting.sequence {
        return Verdict::Leave;
    }
    // Another start than the meeting's reads as a proposed time; an unreadable one does too.
    let moved = !reply.is_all_day
        && !reply.start.is_empty()
        && (instant(&reply.start).is_none() || instant(&reply.start) != instant(meeting.start));
    Verdict::Record { stay: reply.comment || moved }
}

/// Fold a content line at 75 octets.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out
}

/// `ics` with `email`'s PARTSTAT set on the series' own VEVENT, every other line as it was.
/// None when the attendee is not on it. The bool says whether anything changed.
pub fn set_partstat(ics: &str, email: &str, partstat: &str) -> Option<(String, bool)> {
    // Logical lines, each with the raw text it came from.
    let mut lines: Vec<(String, String)> = Vec::new();
    for raw in ics.lines() {
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some((logical, kept))) => {
                logical.push_str(rest);
                kept.push_str("\r\n");
                kept.push_str(raw);
            }
            _ => lines.push((raw.to_string(), raw.to_string())),
        }
    }
    let mut overrides = Vec::new();
    let mut begin = None;
    for (i, (l, _)) in lines.iter().enumerate() {
        if l == "BEGIN:VEVENT" {
            begin = Some(i);
        } else if l == "END:VEVENT" {
            if let Some(b) = begin.take() {
                if lines[b..i].iter().any(|(l, _)| property(l, "RECURRENCE-ID").is_some()) {
                    overrides.push(b..i);
                }
            }
        }
    }
    let mut found = false;
    let mut changed = false;
    let mut in_event = false;
    let mut out = String::new();
    for (i, (line, raw)) in lines.iter().enumerate() {
        match line.as_str() {
            "BEGIN:VEVENT" => in_event = true,
            "END:VEVENT" => in_event = false,
            _ => {}
        }
        let lower = line.to_ascii_lowercase();
        let own_line = in_event
            && !overrides.iter().any(|r| r.contains(&i))
            && property(line, "ATTENDEE").is_some()
            && lower.rsplit_once("mailto:").is_some_and(|(_, a)| a.trim() == email.to_ascii_lowercase());
        if !own_line {
            out.push_str(raw);
            out.push_str("\r\n");
            continue;
        }
        found = true;
        let new = match lower.find(";partstat=") {
            Some(at) => {
                let value = at + ";partstat=".len();
                let end = value + line[value..].find([';', ':'])?;
                format!("{}{}{}", &line[..value], partstat, &line[end..])
            }
            None => format!("{};PARTSTAT={}{}", &line[..8], partstat, &line[8..]),
        };
        if new == *line {
            out.push_str(raw);
        } else {
            changed = true;
            out.push_str(&fold(&new));
        }
        out.push_str("\r\n");
    }
    found.then_some((out, changed))
}

fn enabled_since(conn: &Connection) -> Option<DateTime<Utc>> {
    let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = ?1", [SETTING], |r| r.get(0)).optional().ok().flatten();
    instant(v.as_deref().unwrap_or(""))
}

struct Candidate {
    id: String,
    attachment: usize,
    from: String,
    preview: String,
}

/// Unflagged Inbox mail of the account with a calendar attachment, dated after `since`, not yet handled.
fn candidates(conn: &Connection, account_id: &str, since: DateTime<Utc>) -> Result<Vec<Candidate>, String> {
    let view = crate::login::view_of(conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();
    let sql = format!(
        "SELECT emails.id, a.idx, emails.from_email, emails.date, COALESCE(emails.auth_results, ''), emails.preview FROM emails
         JOIN email_attachments a ON a.email_id = emails.id
         WHERE emails.account_id = ?1 AND emails.folder = 'inbox' AND emails.is_starred = 0 AND emails.is_pinned = 0
           AND (a.mime_type IN ('text/calendar', 'application/ics') OR lower(a.filename) LIKE '%.ics')
           AND NOT EXISTS (SELECT 1 FROM invite_reply_seen s WHERE s.email_id = emails.id){}
         ORDER BY emails.date DESC LIMIT ?2",
        crate::login::mailbox_clause(view.mailbox.as_deref(), 3),
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut p: Vec<&dyn rusqlite::ToSql> = vec![&login_id, &BATCH_CAP];
    if let Some(addr) = view.mailbox.as_ref() {
        p.push(addr);
    }
    let rows = stmt
        .query_map(p.as_slice(), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows
        .filter_map(|r| r.ok())
        .filter(|(_, _, _, date, auth, _)| {
            let auth = auth.to_ascii_lowercase();
            instant(date).is_some_and(|d| d >= since) && !["spf=fail", "dkim=fail", "dmarc=fail"].iter().any(|f| auth.contains(f))
        })
        .map(|(id, idx, from, _, _, preview)| Candidate { id, attachment: idx.max(0) as usize, from, preview })
        .collect())
}

fn mark_seen(db: &Arc<Mutex<Connection>>, id: &str) {
    if let Ok(conn) = db.lock() {
        conn.execute("INSERT OR IGNORE INTO invite_reply_seen (email_id) VALUES (?1)", [id]).ok();
    }
}

fn stored_status(conn: &Connection, event_id: &str, email: &str) -> Option<String> {
    conn.query_row(
        "SELECT COALESCE(partstat, '') FROM event_attendees WHERE event_id = ?1 AND lower(email) = lower(?2)",
        params![event_id, email],
        |r| r.get(0),
    )
    .ok()
}

struct Target {
    login: String,
    event_id: String,
    calendar_id: String,
    stay: bool,
}

/// The event the reply answers, or None when the mail is to be left.
fn find_target(conn: &Connection, account_id: &str, reply: &Reply) -> Result<Option<Target>, String> {
    let view = crate::login::view_of(conn, account_id).map_err(|e| e.to_string())?;
    let own: Vec<String> = conn
        .query_row("SELECT email, COALESCE(alias, '') FROM accounts WHERE id = ?1", [account_id], |r| {
            Ok(vec![r.get::<_, String>(0)?, r.get::<_, String>(1)?])
        })
        .map_err(|e| e.to_string())?;
    let Some(event) = crate::query_events(conn, &view).into_iter().find(|e| e.uid.as_deref() == Some(reply.uid.as_str())) else {
        return Ok(None);
    };
    let sequence: i64 = conn.query_row("SELECT sequence FROM calendar_events WHERE id = ?1", [&event.id], |r| r.get(0)).unwrap_or(0);
    let meeting = Meeting {
        organizer: event.organizer.as_ref().map(|o| o.email.as_str()).unwrap_or(""),
        attendees: event.attendees.iter().flatten().map(|a| a.email.as_str()).collect(),
        sequence: sequence.max(0) as u32,
        start: &event.start,
    };
    Ok(match assess(reply, &meeting, &own) {
        Verdict::Leave => None,
        Verdict::Record { stay } => Some(Target { login: view.login.as_str().to_string(), event_id: event.id.clone(), calendar_id: event.calendar_id.clone(), stay }),
    })
}

/// Set the status on the server's copy, when the event has one, then locally; true only once read back.
async fn record(db: &Arc<Mutex<Connection>>, target: &Target, reply: &Reply) -> Result<bool, String> {
    let server = target.calendar_id.starts_with("http://") || target.calendar_id.starts_with("https://");
    let mut etag = None;
    let mut url = String::new();
    if server {
        let dav = {
            let conn = db.lock().map_err(|e| e.to_string())?;
            let login = crate::login::resolve(&conn, &target.login).map_err(|e| e.to_string())?;
            url = conn
                .query_row("SELECT resource_url FROM caldav_resource_state WHERE account_id = ?1 AND event_id = ?2", params![target.login, target.event_id], |r| r.get(0))
                .unwrap_or_default();
            sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())?
        };
        let Some(dav) = dav else { return Ok(false) };
        if !url.starts_with("http") {
            return Ok(false);
        }
        let err = |e: anyhow::Error| format!("{e:#}");
        let (ics, found_etag) = caldav_client::get_ical(&url, &dav.username, &dav.password).await.map_err(err)?;
        let Some((new, changed)) = set_partstat(&ics, &reply.email, &reply.partstat) else { return Ok(false) };
        if changed {
            caldav_client::put_ical_if_match(&url, &dav.username, &dav.password, new, &found_etag).await.map_err(err)?;
            let (back, new_etag) = caldav_client::get_ical(&url, &dav.username, &dav.password).await.map_err(err)?;
            if !matches!(set_partstat(&back, &reply.email, &reply.partstat), Some((_, false))) {
                return Ok(false);
            }
            etag = Some(new_etag);
        }
    }
    let conn = db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE event_attendees SET partstat = ?3 WHERE event_id = ?1 AND lower(email) = lower(?2)",
        params![target.event_id, reply.email, reply.partstat],
    )
    .map_err(|e| e.to_string())?;
    if let Some(etag) = etag {
        conn.execute("UPDATE caldav_resource_state SET etag = ?3 WHERE account_id = ?1 AND resource_url = ?2", params![target.login, url, etag]).ok();
    }
    Ok(stored_status(&conn, &target.event_id, &reply.email).as_deref() == Some(reply.partstat.as_str()))
}

/// The folder handled replies go to: the server's archive, else its Deleted, else none.
async fn destination(db: &Arc<Mutex<Connection>>, account_id: &str) -> Option<&'static str> {
    let settings = {
        let conn = db.lock().ok()?;
        let login = crate::login::resolve(&conn, account_id).ok()?;
        sync_state::load_mail_settings(&conn, &login).ok()??
    };
    let mut session = imap_client::connect(&settings).await.ok()?;
    let folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.ok();
    let _ = session.logout().await;
    let folders = folders?;
    ["archive", "deleted"].into_iter().find(|role| folders.iter().any(|(_, local)| local == role))
}

/// Record the account's new replies. Called after each sync, before the mail rules.
pub async fn run_on_new_mail(db: &Arc<Mutex<Connection>>, app: &AppHandle, account_id: &str) -> Result<usize, String> {
    let list = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let Some(since) = enabled_since(&conn) else { return Ok(0) };
        candidates(&conn, account_id, since)?
    };
    let state = app.state::<crate::AppState>();
    let mut moved = 0;
    for c in list {
        // A failed request leaves the message unhandled, to be tried on the next sync.
        let Ok((_, bytes)) = crate::load_attachment_bytes(&state, account_id, &c.id, c.attachment).await else { continue };
        let Some(reply) = read_reply(&String::from_utf8_lossy(&bytes), &c.from, &c.preview) else {
            mark_seen(db, &c.id);
            continue;
        };
        let target = find_target(&*db.lock().map_err(|e| e.to_string())?, account_id, &reply)?;
        let Some(target) = target else {
            mark_seen(db, &c.id);
            continue;
        };
        match record(db, &target, &reply).await {
            Ok(true) => {}
            Ok(false) => {
                mark_seen(db, &c.id);
                continue;
            }
            Err(e) => {
                log::error!("invitation replies [{}]: status not recorded for {}: {}", account_id, c.id, e);
                continue;
            }
        }
        let _ = app.emit(
            "calendar:attendee-status",
            serde_json::json!({ "eventId": target.event_id, "email": reply.email, "status": reply.partstat }),
        );
        if target.stay {
            mark_seen(db, &c.id);
            continue;
        }
        let Some(folder) = destination(db, account_id).await else { continue };
        // Seen first, so a message brought back by hand is never moved again.
        mark_seen(db, &c.id);
        match mail_service::move_email(db, app, state.next_seq(), account_id, &c.id, folder) {
            Ok(()) => {
                moved += 1;
                events::emit_email_auto_moved(app, account_id, &c.id, "invite_reply");
            }
            Err(e) => log::error!("invitation replies [{}]: move failed for {}: {}", account_id, c.id, e),
        }
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ics(extra: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:u1\r\nSEQUENCE:2\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:guest@example.com\r\nDTSTART:20261203T090000Z\r\n{extra}END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    fn meeting<'a>() -> Meeting<'a> {
        Meeting { organizer: "me@example.com", attendees: vec!["guest@example.com"], sequence: 2, start: "2026-12-03T09:00:00.000Z" }
    }

    #[test]
    fn a_reply_speaks_only_for_its_sender_on_an_own_meeting() {
        let own = ["me@example.com".to_string()];
        assert_eq!(read_reply(&ics(""), "other@example.com", ""), None, "sender is not the attendee");
        assert_eq!(read_reply(&ics("ATTENDEE;PARTSTAT=DECLINED:mailto:x@example.com\r\n"), "guest@example.com", ""), None, "two attendees");
        assert_eq!(read_reply(&ics("").replace("REPLY", "REQUEST"), "guest@example.com", ""), None);
        let reply = read_reply(&ics(""), "Guest@example.com", "").unwrap();
        assert_eq!(assess(&reply, &meeting(), &["else@example.com".into()]), Verdict::Leave, "organised by someone else");
        assert_eq!(assess(&reply, &Meeting { attendees: vec![], ..meeting() }, &own), Verdict::Leave, "not invited");
        assert_eq!(assess(&reply, &Meeting { sequence: 3, ..meeting() }, &own), Verdict::Leave, "outdated");
    }

    #[test]
    fn a_comment_or_another_time_keeps_the_mail() {
        let own = ["me@example.com".to_string()];
        let verdict = |extra: &str, m: Meeting| assess(&read_reply(&ics(extra), "guest@example.com", "").unwrap(), &m, &own);
        assert_eq!(verdict("", meeting()), Verdict::Record { stay: false });
        assert_eq!(verdict("COMMENT:Running late\r\n", meeting()), Verdict::Record { stay: true });
        assert_eq!(verdict("COMMENT:\\n\r\n", meeting()), Verdict::Record { stay: false }, "empty comment");
        assert_eq!(verdict("", Meeting { start: "2026-12-03T10:00:00Z", ..meeting() }), Verdict::Record { stay: true });
        let with_body = |extra: &str, body: &str| assess(&read_reply(&ics(extra), "guest@example.com", body).unwrap(), &meeting(), &own);
        assert_eq!(with_body("", "Running late"), Verdict::Record { stay: true }, "comment in the mail body");
        assert_eq!(with_body("", " \u{a0}"), Verdict::Record { stay: false }, "blank body");
        assert_eq!(with_body("PRODID:-//Google Inc//Google Calendar 70.9054//EN\r\n", "Guest has accepted this invitation."), Verdict::Record { stay: false }, "generated body");
    }

    #[test]
    fn only_the_senders_status_changes() {
        let server = "BEGIN:VEVENT\r\nATTENDEE;CN=A;PARTSTAT=NEEDS-ACTION:mailto:a@example.com\r\n\
                      ATTENDEE;CN=Guest:mailto:gue\r\n st@example.com\r\nEND:VEVENT\r\n";
        let (new, changed) = set_partstat(server, "guest@example.com", "DECLINED").unwrap();
        assert!(changed);
        assert!(new.contains("ATTENDEE;PARTSTAT=DECLINED;CN=Guest:mailto:guest@example.com"));
        assert!(new.contains("CN=A;PARTSTAT=NEEDS-ACTION:mailto:a@example.com"));
        assert!(!set_partstat(&new, "guest@example.com", "DECLINED").unwrap().1);
        assert_eq!(set_partstat(server, "x@example.com", "DECLINED"), None);
    }
}
