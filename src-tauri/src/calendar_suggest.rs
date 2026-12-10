//! calendar_suggest.rs — An event suggested from a message by the AI service, with its tickets.
//!
//! With the setting on for the account (`ai_calendar_target:<account>` holds the chosen calendar) and a
//! language model configured, a message opened in the reading pane is read by the AI service once: does it
//! describe a meeting, trip, appointment or deadline, when, where, and which references does it label. The
//! answer is kept per message, so each message is sent once. Only mail with one of the owner's own addresses
//! in To is read, and never mail carrying a calendar invitation. A reference is kept only where the message
//! text holds both its label and its value. Nothing is created here: the reading pane offers the event, the
//! event editor saves it, and the mail and its tickets are then linked to the event in `event_mail_links`.
//! Message content, references and answers are never logged.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::ai_config;
use crate::llm_client::{ChatMessage, ChatOptions, HttpLlmClient, LlmClient};

/// Settings key: the target calendar as "account|calendar"; '' or absent when off.
pub const SETTING: &str = "ai_calendar_target";

/// The account's chosen calendar as "account|calendar", '' when suggestions are off for it.
fn target_of(conn: &Connection, account_id: &str) -> rusqlite::Result<String> {
    let key = format!("{SETTING}:{account_id}");
    Ok(conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?.unwrap_or_default())
}
/// Text characters sent per message.
const TEXT_CHARS: usize = 4000;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        -- The AI service's reading of a message, references already verified; '' when it holds no event.
        CREATE TABLE IF NOT EXISTS calendar_readings (
            email_id TEXT PRIMARY KEY,
            reading  TEXT NOT NULL
        );
        -- A mail and its tickets belonging to an event: idx is an attachment index, -1 the mail itself.
        CREATE TABLE IF NOT EXISTS event_mail_links (
            event_id   TEXT NOT NULL,
            email_id   TEXT NOT NULL,
            account_id TEXT NOT NULL,
            idx        INTEGER NOT NULL,
            PRIMARY KEY (event_id, email_id, idx)
        );
        ",
    )
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LabelledRef {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
}

/// The AI service's reading of one message.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reading {
    #[serde(default)]
    pub event: bool,
    #[serde(default)]
    pub certain: bool,
    /// meeting | trip | appointment | deadline | ticket
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    /// Local time "YYYY-MM-DDTHH:MM", or "YYYY-MM-DD" for a whole day.
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub references: Vec<LabelledRef>,
    /// A booking or ticket confirmation whose time the text leaves to its attached documents.
    #[serde(default)]
    pub in_attachment: bool,
    /// Further events in the same message, such as a journey's return leg.
    #[serde(default)]
    pub more: Vec<Reading>,
}

// ── Pure rules ──────────────────────────────────────────────

/// One of the owner's own addresses is a To recipient; Cc alone does not count.
pub fn own_in_to(to: &[String], own: &[String]) -> bool {
    to.iter().any(|t| own.iter().any(|o| !o.trim().is_empty() && t.trim().eq_ignore_ascii_case(o.trim())))
}

fn extension(filename: &str) -> String {
    let name = filename.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn mime_base(mime: &str) -> String {
    mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// An iCalendar invitation (.ics and the like), as the reading pane judges it.
pub fn is_calendar_attachment(filename: &str, mime: &str) -> bool {
    matches!(extension(filename).as_str(), "ics" | "ical" | "ifb" | "icalendar" | "vcs")
        || matches!(mime_base(mime).as_str(), "text/calendar" | "application/ics" | "text/x-vcalendar" | "application/hbs-vcs")
}

/// A ticket or booking document: a PDF or a wallet pass.
pub fn is_ticket_attachment(filename: &str, mime: &str) -> bool {
    matches!(extension(filename).as_str(), "pdf" | "pkpass")
        || matches!(mime_base(mime).as_str(), "application/pdf" | "application/vnd.apple.pkpass")
}

/// The references the message itself labels: label and value both in the text, the value verbatim.
pub fn verified_references(refs: &[LabelledRef], text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for r in refs {
        let value = r.value.trim();
        let label = r.label.trim().to_lowercase();
        let shaped = (4..=40).contains(&value.chars().count())
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '/')
            && value.chars().any(|c| c.is_ascii_digit());
        if shaped && label.chars().count() >= 3 && lower.contains(&label) && text.contains(value) && !out.iter().any(|v| v == value) {
            out.push(value.to_string());
        }
    }
    out
}

/// A title and the references in its closing "[ A | B ]".
fn split_title(title: &str) -> (&str, Vec<String>) {
    let t = title.trim_end();
    if t.ends_with(']') {
        if let Some(open) = t.rfind('[') {
            let refs = t[open + 1..t.len() - 1].split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            return (t[..open].trim_end(), refs);
        }
    }
    (t, Vec::new())
}

pub fn references_in_title(title: &str) -> Vec<String> {
    split_title(title).1
}

/// "Title [ A ]", "Title [ A | B ]": references not already in the title are appended inside the brackets.
pub fn title_with_references(title: &str, refs: &[String]) -> String {
    let (base, mut have) = split_title(title);
    let before = have.len();
    for r in refs {
        if !r.trim().is_empty() && !have.iter().any(|h| h == r.trim()) {
            have.push(r.trim().to_string());
        }
    }
    if have.is_empty() || (have.len() == before && title.trim_end().ends_with(']')) {
        return title.to_string();
    }
    format!("{} [ {} ]", base, have.join(" | "))
}

/// A suggestion's start: a local time, or a whole day.
pub fn parse_start(s: &str) -> Option<(NaiveDateTime, bool)> {
    let s = s.trim();
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some((d.and_hms_opt(0, 0, 0)?, true));
    }
    for f in ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return Some((t, false));
        }
    }
    None
}

/// A stored event start as local time: UTC or offset values are moved to the local zone.
fn stored_start(s: &str) -> Option<NaiveDateTime> {
    if let Ok(d) = DateTime::parse_from_rfc3339(s.trim()) {
        return Some(d.with_timezone(&Local).naive_local());
    }
    NaiveDateTime::parse_from_str(s.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()
        .or_else(|| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))
}

#[derive(Debug, Clone)]
pub struct EventRow {
    pub id: String,
    pub title: String,
    pub start: NaiveDateTime,
    pub all_day: bool,
    pub place: String,
}

/// What a message is looked up by.
#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub references: Vec<String>,
    pub start: Option<(NaiveDateTime, bool)>,
    pub title: String,
    pub place: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    None,
    /// A reference the message labels is in the event's title.
    Sure(String),
    /// Same start (same day where either is a whole day) and a shared word in title or place.
    Uncertain(String),
}

fn words(s: &str) -> HashSet<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(|w| w.to_lowercase()).collect()
}

pub fn match_event(p: &Probe, events: &[EventRow]) -> Match {
    if !p.references.is_empty() {
        if let Some(e) = events.iter().find(|e| references_in_title(&e.title).iter().any(|r| p.references.contains(r))) {
            return Match::Sure(e.id.clone());
        }
    }
    let Some((start, all_day)) = p.start else { return Match::None };
    let mine = words(&format!("{} {}", p.title, p.place));
    events
        .iter()
        .find(|e| {
            let same = if all_day || e.all_day { e.start.date() == start.date() } else { e.start == start };
            same && !words(&format!("{} {}", split_title(&e.title).0, e.place)).is_disjoint(&mine)
        })
        .map(|e| Match::Uncertain(e.id.clone()))
        .unwrap_or(Match::None)
}

// ── Reading and suggesting ──────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub kind: String,
    /// The title with the references in brackets.
    pub title: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub place: String,
    pub references: Vec<String>,
    /// The target calendar, "account|calendar".
    pub calendar_key: String,
    /// 'none' | 'sure' | 'uncertain'
    pub match_kind: String,
    pub event_id: String,
    /// The message's further events.
    pub more: Vec<Suggestion>,
}

/// The reading's events as suggestions, the first carrying the rest; None where there is nothing to offer.
fn suggest(r: &Reading, references: &[String], calendar_key: &str, events: &[EventRow]) -> Option<Suggestion> {
    let usable = |l: &&Reading| parse_start(&l.start).is_some() && !l.title.trim().is_empty();
    let several = r.more.iter().any(|l| usable(&l));
    let legs: Vec<&Reading> = if several { std::iter::once(r).chain(&r.more).filter(usable).collect() } else { vec![r] };
    let mut out = legs.into_iter().filter_map(|l| {
        let start = parse_start(&l.start);
        let probe = Probe { references: references.to_vec(), start, title: l.title.clone(), place: l.place.clone() };
        // With several events one reference covers them all, so only an event on the leg's own day matches.
        let same_day: Vec<EventRow> = events.iter()
            .filter(|e| !several || start.is_some_and(|s| s.0.date() == e.start.date()))
            .cloned().collect();
        let (match_kind, event_id) = match match_event(&probe, &same_day) {
            Match::Sure(id) => ("sure", id),
            Match::Uncertain(id) => ("uncertain", id),
            Match::None => ("none", String::new()),
        };
        // A new event needs a start and a title; a ticket without either can only join an existing event.
        if match_kind == "none" && (start.is_none() || l.title.trim().is_empty()) {
            return None;
        }
        Some(Suggestion {
            kind: l.kind.clone(),
            title: title_with_references(l.title.trim(), references),
            start: l.start.clone(),
            end: l.end.clone(),
            all_day: start.map(|s| s.1).unwrap_or(false) || l.all_day,
            place: l.place.clone(),
            references: references.to_vec(),
            calendar_key: calendar_key.to_string(),
            match_kind: match_kind.to_string(),
            event_id,
            more: Vec::new(),
        })
    });
    let mut first = out.next()?;
    first.more = out.collect();
    Some(first)
}

const SYSTEM: &str = "\
You read one email and decide whether it confirms a meeting, trip, appointment or deadline for its recipient, \
or carries a ticket for one. Give kind (meeting, trip, appointment, deadline or ticket), a short title (what \
and where, for example \"Train Oslo - Stockholm\" or \"Hotel Example, Oslo\"), start and end as local time \
\"YYYY-MM-DDTHH:MM\" or a date \"YYYY-MM-DD\" with all_day true for a stay or a whole day, and the place. Transport \
is one event for each leg, from its departure to its arrival: an outbound and a return journey are two events, \
never one that spans the days between. Only a stay (hotel, rental and the like) spans days, from check-in to \
check-out. Give the first event in the fields themselves and every further one in more, each with the same \
kind, title, start, end, all_day and place. Use the email's date to complete a date given without a year. List as references \
only booking, reservation, confirmation or order numbers the email labels, each with its label and value \
copied exactly as written. Leave out anything the email does not state: use \"\" or []. Set event false for \
newsletters, offers, receipts without a date and anything else. Set certain false when unsure. Set \
in_attachment true only when the email is clearly a booking, reservation or ticket confirmation and the date \
and time are not in its text but said to be in an attached document. Respond with \
ONLY a JSON object: {\"event\":true,\"certain\":true,\"kind\":\"trip\",\"title\":\"\",\"start\":\"\",\"end\":\"\",\
\"all_day\":false,\"place\":\"\",\"references\":[{\"label\":\"\",\"value\":\"\"}],\"in_attachment\":false,\"more\":[]}";

async fn read(client: &HttpLlmClient, model: &str, date: &str, from: &str, subject: &str, text: &str, limit: usize) -> Result<Reading, String> {
    let body: String = text.chars().take(limit).collect();
    let user = format!("Date: {date}\nFrom: {from}\nSubject: {subject}\n\n{body}");
    let opts = ChatOptions { model: model.to_string(), max_tokens: 1024, temperature: 0.0, json: true };
    let raw = client.complete(&[ChatMessage::system(SYSTEM), ChatMessage::user(user)], &opts).await?;
    let s = raw.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    serde_json::from_str(s).map_err(|_| "The AI service's answer could not be read.".to_string())
}

/// A body as plain text with its letter case, which booking references need.
fn plain_text(body: &str) -> String {
    let text = crate::imap_client::decode_entities(&crate::smtp_client::html_to_text(body));
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Messages being read now, so a message opened twice is sent once.
fn in_flight() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

struct Message {
    date: String,
    from: String,
    subject: String,
    text: String,
}

/// The message to read, or None where no suggestion applies: setting off, no language model, not addressed
/// to the owner in To, a calendar invitation attached, already linked to an event, or no body yet.
fn eligible(conn: &Connection, account_id: &str, email_id: &str) -> Result<Option<(String, Message)>, String> {
    let target = target_of(conn, account_id).map_err(|e| e.to_string())?;
    if target.is_empty() {
        return Ok(None);
    }
    let cfg = ai_config::load_ai_config(conn).map_err(|e| e.to_string())?;
    if !cfg.enabled || !cfg.has_language_model() {
        return Ok(None);
    }
    let own: Vec<String> = conn.prepare("SELECT email FROM accounts").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()).map_err(|e| e.to_string())?;
    let to: Vec<String> = conn.prepare("SELECT email FROM email_recipients WHERE email_id = ?1 AND type = 'to'")
        .and_then(|mut s| s.query_map([email_id], |r| r.get(0))?.collect()).map_err(|e| e.to_string())?;
    if !own_in_to(&to, &own) {
        return Ok(None);
    }
    let attachments: Vec<(String, String)> = conn.prepare("SELECT filename, mime_type FROM email_attachments WHERE email_id = ?1")
        .and_then(|mut s| s.query_map([email_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).map_err(|e| e.to_string())?;
    if attachments.iter().any(|(f, m)| is_calendar_attachment(f, m)) {
        return Ok(None);
    }
    let linked: bool = conn.query_row("SELECT 1 FROM event_mail_links WHERE email_id = ?1 LIMIT 1", [email_id], |_| Ok(true)).optional().map_err(|e| e.to_string())?.unwrap_or(false);
    if linked {
        return Ok(None);
    }
    let row: Option<(String, String, String, String)> = conn.query_row(
        "SELECT date, from_email, subject, body FROM emails WHERE id = ?1", [email_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).optional().map_err(|e| e.to_string())?;
    let Some((date, from, subject, body)) = row else { return Ok(None) };
    let text = plain_text(&body);
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some((target, Message { date, from, subject, text })))
}

fn cached(conn: &Connection, email_id: &str) -> Result<Option<Option<Reading>>, String> {
    let v: Option<String> = conn.query_row("SELECT reading FROM calendar_readings WHERE email_id = ?1", [email_id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    Ok(v.map(|s| serde_json::from_str(&s).ok()))
}

fn events(conn: &Connection) -> Vec<EventRow> {
    let Ok(mut stmt) = conn.prepare("SELECT id, title, start, is_all_day, COALESCE(location, '') FROM calendar_events") else { return Vec::new() };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?))) else {
        return Vec::new();
    };
    rows.filter_map(|r| r.ok())
        .filter_map(|(id, title, start, all_day, place)| Some(EventRow { id, title, start: stored_start(&start)?, all_day: all_day != 0, place }))
        .collect()
}

/// The suggestion for an opened message, reading it with the AI service the first time.
/// `documents` fetches the text of the message's PDFs; it is called only for a confirmation that needs them.
pub async fn suggestion<F>(db: &Arc<Mutex<Connection>>, account_id: &str, email_id: &str, documents: impl FnOnce() -> F) -> Result<Option<Suggestion>, String>
where
    F: std::future::Future<Output = Vec<(String, String)>>,
{
    let (target, msg, known, cfg) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let Some((target, msg)) = eligible(&conn, account_id, email_id)? else { return Ok(None) };
        (target, msg, cached(&conn, email_id)?, ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?)
    };
    let reading = match known {
        Some(r) => r,
        None => {
            let pause_key = format!("calendar:{email_id}");
            if crate::llm_client::failed_lately(&pause_key) {
                return Ok(None);
            }
            if !in_flight().lock().map_err(|e| e.to_string())?.insert(email_id.to_string()) {
                return Ok(None);
            }
            let client = HttpLlmClient::new(&cfg.base_url, &cfg.api_key);
            let mut full = format!("{}\n{}", msg.subject, msg.text);
            let got = match client {
                Ok(c) => match read(&c, &cfg.classify_model, &msg.date, &msg.from, &msg.subject, &msg.text, TEXT_CHARS).await {
                    Ok(first) if first.in_attachment && parse_start(&first.start).is_none() => {
                        let mut text: String = msg.text.chars().take(PART_CHARS).collect();
                        let found = documents().await;
                        for (name, content) in &found {
                            text.push_str(&document_part(name, content));
                        }
                        if found.is_empty() {
                            Ok(first)
                        } else {
                            full = format!("{}\n{}", msg.subject, text);
                            read(&c, &cfg.classify_model, &msg.date, &msg.from, &msg.subject, &text, ALL_CHARS).await
                        }
                    }
                    other => other,
                },
                Err(e) => Err(e),
            };
            in_flight().lock().map_err(|e| e.to_string())?.remove(email_id);
            // A failed request is not kept, so the message is tried again when next opened.
            // It is then left alone for a while, so a failing service is not asked on every opening.
            let mut r = got.inspect_err(|_| {
                crate::llm_client::note_failure(&pause_key);
                log::info!("calendar suggestion: no answer for {}", email_id);
            })?;
            let refs = verified_references(&r.references, &full);
            r.references.retain(|x| refs.contains(&x.value.trim().to_string()));
            // A ticket unsure of its time is kept by its verified references alone: it can only join an event.
            if !r.certain && r.kind == "ticket" && !refs.is_empty() {
                (r.certain, r.start, r.end) = (true, String::new(), String::new());
                r.more.clear();
            }
            let keep = r.event && r.certain;
            let conn = db.lock().map_err(|e| e.to_string())?;
            let stored = if keep { serde_json::to_string(&r).map_err(|e| e.to_string())? } else { String::new() };
            conn.execute("INSERT OR REPLACE INTO calendar_readings (email_id, reading) VALUES (?1, ?2)", params![email_id, stored]).map_err(|e| e.to_string())?;
            log::info!("calendar suggestion: read {}, event {}, {} reference(s)", email_id, keep, refs.len());
            keep.then_some(r)
        }
    };
    let Some(r) = reading else { return Ok(None) };
    let references: Vec<String> = r.references.iter().map(|x| x.value.trim().to_string()).collect();
    let found = events(&*db.lock().map_err(|e| e.to_string())?);
    Ok(suggest(&r, &references, &target, &found))
}

/// Text characters per message and per PDF, and in all, for the manual command.
const PART_CHARS: usize = 3000;
const ALL_CHARS: usize = 16000;

fn document_part(name: &str, content: &str) -> String {
    let content: String = content.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(PART_CHARS).collect();
    format!("\n--- Attachment {name} ---\n{content}\n")
}

/// One selected message as the manual command reads it: its fields and the text of its PDFs.
pub struct Source {
    pub date: String,
    pub from: String,
    pub subject: String,
    pub body: String,
    pub documents: Vec<(String, String)>,
}

/// The events of the selected messages, asked for by hand: no recipient rule, nothing cached and
/// nothing created. The error says why there is none.
pub async fn from_messages(db: &Arc<Mutex<Connection>>, account_id: &str, sources: &[Source]) -> Result<Suggestion, String> {
    let (target, cfg) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let target = target_of(&conn, account_id).map_err(|e| e.to_string())?;
        (target, ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?)
    };
    if !cfg.enabled || !cfg.has_language_model() {
        return Err("Set up a language model under Settings, AI, first.".to_string());
    }
    let Some(first) = sources.first() else { return Err("No message is selected.".to_string()) };
    let mut text = String::new();
    for (i, s) in sources.iter().enumerate() {
        let body: String = plain_text(&s.body).chars().take(PART_CHARS).collect();
        text.push_str(&format!("--- Message {} ---\nDate: {}\nFrom: {}\nSubject: {}\n{}\n", i + 1, s.date, s.from, s.subject, body));
        for (name, content) in &s.documents {
            text.push_str(&document_part(name, content));
        }
    }
    let text: String = text.chars().take(ALL_CHARS).collect();
    let client = HttpLlmClient::new(&cfg.base_url, &cfg.api_key)?;
    let subject = format!("{} (several messages and documents may follow; an event they repeat is given once)", first.subject);
    let r = read(&client, &cfg.classify_model, &first.date, &first.from, &subject, &text, ALL_CHARS).await?;
    if !r.event {
        return Err("The AI service found no event in the selection.".to_string());
    }
    let references = verified_references(&r.references, &text);
    let found = events(&*db.lock().map_err(|e| e.to_string())?);
    suggest(&r, &references, &target, &found).ok_or_else(|| "The AI service found no date or no name for an event in the selection.".to_string())
}

/// Link the mail and its tickets to an event. Returns the event's title with the message's references
/// appended; the caller saves the event when it changed.
pub fn link(conn: &Connection, event_id: &str, account_id: &str, email_id: &str, title: &str) -> Result<String, String> {
    let tickets: Vec<(i64, String, String)> = conn.prepare("SELECT idx, filename, mime_type FROM email_attachments WHERE email_id = ?1")
        .and_then(|mut s| s.query_map([email_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()).map_err(|e| e.to_string())?;
    let mut idxs = vec![-1i64];
    idxs.extend(tickets.iter().filter(|(_, f, m)| is_ticket_attachment(f, m)).map(|t| t.0));
    for i in &idxs {
        conn.execute("INSERT OR IGNORE INTO event_mail_links (event_id, email_id, account_id, idx) VALUES (?1, ?2, ?3, ?4)", params![event_id, email_id, account_id, i])
            .map_err(|e| e.to_string())?;
    }
    let refs: Vec<String> = cached(conn, email_id)?.flatten().map(|r| r.references.into_iter().map(|x| x.value.trim().to_string()).collect()).unwrap_or_default();
    log::info!("calendar suggestion: linked {} to event {} with {} ticket(s)", email_id, event_id, idxs.len() - 1);
    Ok(title_with_references(title, &refs))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedAttachment {
    pub index: i64,
    pub filename: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedMail {
    pub email_id: String,
    pub account_id: String,
    pub subject: String,
    pub from: String,
    pub date: String,
    pub attachments: Vec<LinkedAttachment>,
}

/// The mail and tickets linked to an event, oldest first; mail deleted since is left out.
pub fn linked_mail(conn: &Connection, event_id: &str) -> Result<Vec<LinkedMail>, String> {
    let mut stmt = conn.prepare(
        "SELECT l.email_id, l.account_id, e.subject, CASE WHEN e.from_name = '' THEN e.from_email ELSE e.from_name END, e.date,
                l.idx, COALESCE(a.filename, '')
         FROM event_mail_links l JOIN emails e ON e.id = l.email_id
         LEFT JOIN email_attachments a ON a.email_id = l.email_id AND a.idx = l.idx
         WHERE l.event_id = ?1 ORDER BY e.date, l.idx",
    ).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([event_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, String>(6)?)))
        .map_err(|e| e.to_string())?;
    let mut out: Vec<LinkedMail> = Vec::new();
    for row in rows {
        let (email_id, account_id, subject, from, date, idx, filename) = row.map_err(|e| e.to_string())?;
        if out.last().map(|m| m.email_id != email_id).unwrap_or(true) {
            out.push(LinkedMail { email_id, account_id, subject, from, date, attachments: Vec::new() });
        }
        if idx >= 0 && !filename.is_empty() {
            out.last_mut().unwrap().attachments.push(LinkedAttachment { index: idx, filename });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, title: &str, start: &str, place: &str) -> EventRow {
        let (start, all_day) = parse_start(start).unwrap();
        EventRow { id: id.into(), title: title.into(), start, all_day, place: place.into() }
    }

    #[test]
    fn only_an_own_address_in_to_counts() {
        let own = vec!["owner@example.org".to_string()];
        assert!(own_in_to(&["Owner@Example.org".into()], &own));
        assert!(!own_in_to(&["list@example.org".into()], &own), "a list or someone else");
        assert!(!own_in_to(&[], &own), "Cc only leaves To without the owner");
    }

    #[test]
    fn an_invitation_is_recognised_and_a_ticket_is_not_one() {
        assert!(is_calendar_attachment("invite.ics", "application/octet-stream"));
        assert!(is_calendar_attachment("x", "text/calendar; method=REQUEST"));
        assert!(!is_calendar_attachment("ticket.pdf", "application/pdf"));
        assert!(is_ticket_attachment("Ticket.PDF", "application/octet-stream"));
        assert!(is_ticket_attachment("boarding.pkpass", ""));
    }

    #[test]
    fn a_reference_needs_its_label_and_its_exact_value_in_the_text() {
        let text = "Your trip is confirmed. Booking reference: QX7RT2. Seat 31.";
        let r = |label: &str, value: &str| LabelledRef { label: label.into(), value: value.into() };
        assert_eq!(verified_references(&[r("Booking reference", "QX7RT2")], text), vec!["QX7RT2"]);
        assert!(verified_references(&[r("Booking reference", "QX7RT3")], text).is_empty(), "value not in the text");
        assert!(verified_references(&[r("Order number", "QX7RT2")], text).is_empty(), "label not in the text");
        assert!(verified_references(&[r("Booking reference", "qx7rt2")], text).is_empty(), "not verbatim");
        assert!(verified_references(&[r("Seat", "31")], text).is_empty(), "too short to be a reference");
    }

    #[test]
    fn references_go_in_brackets_and_later_ones_are_appended() {
        assert_eq!(title_with_references("Train", &["AB12CD".into()]), "Train [ AB12CD ]");
        assert_eq!(title_with_references("Train", &["AB12CD".into(), "XY34ZW".into()]), "Train [ AB12CD | XY34ZW ]");
        assert_eq!(title_with_references("Train [ AB12CD ]", &["XY34ZW".into()]), "Train [ AB12CD | XY34ZW ]");
        assert_eq!(title_with_references("Train [ AB12CD ]", &["AB12CD".into()]), "Train [ AB12CD ]");
        assert_eq!(title_with_references("Train", &[]), "Train");
    }

    #[test]
    fn a_shared_reference_is_sure_a_shared_time_and_word_uncertain() {
        let events = vec![
            event("e1", "Train North [ AB12CD ]", "2027-02-04T07:16", "Central Station"),
            event("e2", "Hotel Harbour", "2027-03-01", "Harbour Street"),
        ];
        let probe = |refs: &[&str], start: &str, title: &str| Probe {
            references: refs.iter().map(|s| s.to_string()).collect(),
            start: parse_start(start),
            title: title.into(),
            place: String::new(),
        };
        assert_eq!(match_event(&probe(&["AB12CD"], "", "Ticket"), &events), Match::Sure("e1".into()));
        assert_eq!(match_event(&probe(&[], "2027-02-04T07:16", "Train North"), &events), Match::Uncertain("e1".into()));
        assert_eq!(match_event(&probe(&["ZZ99ZZ"], "2027-03-01T15:00", "Harbour hotel stay"), &events), Match::Uncertain("e2".into()));
        assert_eq!(match_event(&probe(&[], "2027-02-04T08:00", "Train North"), &events), Match::None, "another time");
        assert_eq!(match_event(&probe(&[], "2027-02-04T07:16", "Dentist"), &events), Match::None, "nothing in common");
    }

    #[test]
    fn suggestions_are_on_only_for_an_account_with_its_own_calendar() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO settings VALUES ('ai_calendar_target:a', 'a|cal'), ('ai_calendar_target', 'a|cal');",
        )
        .unwrap();
        assert_eq!(target_of(&conn, "a").unwrap(), "a|cal");
        assert_eq!(target_of(&conn, "b").unwrap(), "");
    }
}
