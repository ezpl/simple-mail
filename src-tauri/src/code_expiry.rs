//! code_expiry.rs — One-time code mail moved to Deleted when its code expires.
//!
//! With the setting on for the account (`ai_code_expiry_since:<account>` holds when) and a language model
//! configured, new Inbox mail dated after that moment is read by the AI service once: is it a one-time
//! or sign-in code, and what lifetime does it state? The expiry, counted from the message date, is stored
//! and survives a restart. While the app is open, a message whose expiry has passed moves to Deleted,
//! never further, unless it has left the Inbox, been flagged or replied to. A message moved back by hand
//! is never moved again. No stated lifetime or an uncertain answer leaves the message alone.
//! Codes and message content are never logged.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::ai_config;
use crate::llm_client::{ChatMessage, ChatOptions, HttpLlmClient, LlmClient};
use crate::{events, mail_service};

/// Settings key, followed by ":<account>": when the account switched it on (RFC 3339), '' or absent when off.
pub const SETTING: &str = "ai_code_expiry_since";
/// A stated lifetime longer than this is not a one-time code's.
const MAX_LIFETIME_HOURS: i64 = 24;
/// Messages read per run.
const BATCH_CAP: i64 = 20;
/// Text characters sent per message.
const TEXT_CHARS: usize = 1500;
/// How often expired codes are looked for while the app is open.
pub const SWEEP_SECONDS: u64 = 60;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        -- state: 'pending' (expires_at set, waiting) | 'none' (not a code, no lifetime, or uncertain)
        --        | 'moved' (moved to Deleted) | 'kept' (left the Inbox, flagged or replied before expiry).
        CREATE TABLE IF NOT EXISTS code_expiry (
            email_id   TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            expires_at TEXT NOT NULL DEFAULT '',
            state      TEXT NOT NULL
        );
        ",
    )
}

/// The AI service's reading of one message.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reading {
    #[serde(default)]
    pub one_time_code: bool,
    #[serde(default)]
    pub certain: bool,
    /// The lifetime the message states, in minutes.
    #[serde(default)]
    pub lifetime_minutes: Option<f64>,
    /// An absolute expiry the message states, RFC 3339 with offset.
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// When the code expires, counted from the message date; None leaves the message alone. A lifetime that is
/// not positive, longer than a day, or an absolute time before the message or more than a day after it, is
/// treated as unreadable.
pub fn expiry(r: &Reading, message_date: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if !r.one_time_code || !r.certain {
        return None;
    }
    let limit = message_date + Duration::hours(MAX_LIFETIME_HOURS);
    if let Some(m) = r.lifetime_minutes {
        if m > 0.0 && m <= (MAX_LIFETIME_HOURS * 60) as f64 {
            return Some(message_date + Duration::seconds((m * 60.0).round() as i64));
        }
        return None;
    }
    let at = DateTime::parse_from_rfc3339(r.expires_at.as_deref()?.trim()).ok()?.with_timezone(&Utc);
    (at > message_date && at <= limit).then_some(at)
}

/// What a stored expiry means now for a message in `folder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Wait,
    Move,
    /// It left the Inbox, or was flagged or replied to: never moved.
    Keep,
}

pub fn due(now: DateTime<Utc>, expires_at: DateTime<Utc>, folder: &str, flagged: bool, replied: bool) -> Due {
    if folder != "inbox" || flagged || replied {
        Due::Keep
    } else if now >= expires_at {
        Due::Move
    } else {
        Due::Wait
    }
}

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// When the account switched the setting on, if it is on. Its mail goes to the AI service only then.
fn enabled_since(conn: &Connection, account_id: &str) -> Option<DateTime<Utc>> {
    let key = format!("{SETTING}:{account_id}");
    let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten();
    parse_date(v.as_deref().unwrap_or(""))
}

struct Candidate {
    id: String,
    date: DateTime<Utc>,
    from: String,
    subject: String,
    text: String,
}

/// Inbox messages of the account dated after `since`, not yet read, not flagged or replied.
fn candidates(conn: &Connection, account_id: &str, since: DateTime<Utc>) -> Result<Vec<Candidate>, String> {
    let view = crate::login::view_of(conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();
    let sql = format!(
        "SELECT id, date, from_email, subject, COALESCE(preview, ''), COALESCE(body, '') FROM emails
         WHERE account_id = ?1 AND folder = 'inbox' AND is_starred = 0 AND is_replied = 0
           AND NOT EXISTS (SELECT 1 FROM code_expiry c WHERE c.email_id = emails.id){}
         ORDER BY date DESC LIMIT ?2",
        crate::login::mailbox_clause(view.mailbox.as_deref(), 3),
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut p: Vec<&dyn rusqlite::ToSql> = vec![&login_id, &BATCH_CAP];
    if let Some(addr) = view.mailbox.as_ref() {
        p.push(addr);
    }
    let rows = stmt
        .query_map(p.as_slice(), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (id, date, from, subject, preview, body) = row.map_err(|e| e.to_string())?;
        let Some(date) = parse_date(&date) else { continue };
        if date < since {
            continue;
        }
        let body = crate::search_text::build(&body);
        let text: String = if body.is_empty() { preview } else { body }.chars().take(TEXT_CHARS).collect();
        out.push(Candidate { id, date, from, subject, text });
    }
    Ok(out)
}

const SYSTEM: &str = "\
You read one email and decide whether it delivers a one-time code: a sign-in, verification, confirmation or \
two-factor code meant to be typed in once. Then give the code's lifetime only if the email states it: \
lifetime_minutes for a duration (\"expires in 10 minutes\" is 10), or expires_at for an absolute time as \
RFC 3339 with its UTC offset. Do not guess a lifetime the email does not state: use null. Set certain to \
false when unsure. Never repeat the code. Respond with ONLY a JSON object: \
{\"one_time_code\":true,\"certain\":true,\"lifetime_minutes\":10,\"expires_at\":null}";

async fn read(client: &HttpLlmClient, model: &str, c: &Candidate) -> Option<Reading> {
    let user = format!("Date: {}\nFrom: {}\nSubject: {}\n\n{}", c.date.to_rfc3339(), c.from, c.subject, c.text);
    let opts = ChatOptions { model: model.to_string(), max_tokens: 64, temperature: 0.0, json: true };
    let raw = client.complete(&[ChatMessage::system(SYSTEM), ChatMessage::user(user)], &opts).await.ok()?;
    let s = raw.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    serde_json::from_str(s).ok()
}

/// Read the account's new Inbox mail and store each expiry. Called after each sync, after the mail rules.
/// Returns how many codes with an expiry were found.
pub async fn judge_new_mail(db: &Arc<Mutex<Connection>>, app: &AppHandle, account_id: &str) -> Result<usize, String> {
    let (cfg, list) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let Some(since) = enabled_since(&conn, account_id) else { return Ok(0) };
        let cfg = ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?;
        if !cfg.enabled || !cfg.has_language_model() {
            return Ok(0);
        }
        (cfg.clone(), candidates(&conn, account_id, since)?)
    };
    if list.is_empty() {
        return Ok(0);
    }
    let client = HttpLlmClient::new(&cfg.base_url, &cfg.api_key)?;
    let mut found = 0;
    for c in &list {
        // A failed request leaves the message unread, tried again on a sync after a pause.
        let pause_key = format!("code:{}", c.id);
        if crate::llm_client::failed_lately(&pause_key) {
            continue;
        }
        let Some(reading) = read(&client, &cfg.classify_model, c).await else {
            crate::llm_client::note_failure(&pause_key);
            continue;
        };
        let at = expiry(&reading, c.date);
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO code_expiry (email_id, account_id, expires_at, state) VALUES (?1, ?2, ?3, ?4)",
            params![c.id, account_id, at.map(|d| d.to_rfc3339()).unwrap_or_default(), if at.is_some() { "pending" } else { "none" }],
        )
        .map_err(|e| e.to_string())?;
        found += at.is_some() as usize;
    }
    log::info!("code expiry [{}]: read {} message(s), {} with an expiry", account_id, list.len(), found);
    // A code already expired when first read moves at once.
    sweep(db, app);
    Ok(found)
}

/// Move every message whose code has expired. Runs every minute while the app is open.
pub fn sweep(db: &Arc<Mutex<Connection>>, app: &AppHandle) {
    let now = Utc::now();
    let rows: Vec<(String, String, String, String, bool, bool)> = {
        let Ok(conn) = db.lock() else { return };
        let Ok(mut stmt) = conn.prepare(
            "SELECT c.email_id, c.account_id, c.expires_at, e.folder, e.is_starred, e.is_replied
             FROM code_expiry c JOIN emails e ON e.id = c.email_id WHERE c.state = 'pending'",
        ) else { return };
        let Ok(rows) = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? != 0, r.get::<_, i64>(5)? != 0))) else {
            return;
        };
        rows.filter_map(|r| r.ok()).filter(|r: &(String, String, String, String, bool, bool)| enabled_since(&conn, &r.1).is_some()).collect()
    };
    let state = app.state::<crate::AppState>();
    for (id, account, expires_at, folder, flagged, replied) in rows {
        let Some(at) = parse_date(&expires_at) else { continue };
        let next = match due(now, at, &folder, flagged, replied) {
            Due::Wait => continue,
            Due::Keep => "kept",
            Due::Move => "moved",
        };
        // The state is written first, so a message is moved at most once whatever happens next.
        if let Ok(conn) = db.lock() {
            conn.execute("UPDATE code_expiry SET state = ?2 WHERE email_id = ?1", params![id, next]).ok();
        }
        if next == "moved" {
            match mail_service::move_email(db, app, state.next_seq(), &account, &id, "deleted") {
                Ok(()) => events::emit_email_auto_moved(app, &account, &id, "ai_code"),
                Err(e) => log::error!("code expiry [{}]: move failed for {}: {}", account, id, e),
            }
        }
    }
}

/// Start the minute-by-minute sweep; it stops with the app.
pub fn start(db: Arc<Mutex<Connection>>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(SWEEP_SECONDS)).await;
            sweep(&db, &app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        parse_date(s).unwrap()
    }

    fn code(minutes: Option<f64>, expires_at: Option<&str>) -> Reading {
        Reading { one_time_code: true, certain: true, lifetime_minutes: minutes, expires_at: expires_at.map(str::to_string) }
    }

    #[test]
    fn mail_is_read_only_for_an_account_that_switched_it_on() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO settings VALUES ('ai_code_expiry_since:a', '2026-12-10T10:00:00Z'), ('ai_code_expiry_since', '2026-12-10T10:00:00Z');",
        )
        .unwrap();
        assert!(enabled_since(&conn, "a").is_some());
        assert!(enabled_since(&conn, "b").is_none());
    }

    #[test]
    fn expiry_counts_from_the_message_date() {
        let sent = at("2026-12-10T10:00:00Z");
        assert_eq!(expiry(&code(Some(10.0), None), sent), Some(at("2026-12-10T10:10:00Z")));
        assert_eq!(expiry(&code(None, Some("2026-12-10T11:30:00+01:00")), sent), Some(at("2026-12-10T10:30:00Z")));
    }

    #[test]
    fn no_stated_lifetime_or_doubt_leaves_the_message() {
        let sent = at("2026-12-10T10:00:00Z");
        assert_eq!(expiry(&code(None, None), sent), None, "no stated lifetime");
        assert_eq!(expiry(&Reading { certain: false, ..code(Some(10.0), None) }, sent), None, "uncertain");
        assert_eq!(expiry(&Reading { one_time_code: false, ..code(Some(10.0), None) }, sent), None, "not a code");
        assert_eq!(expiry(&code(Some(0.0), None), sent), None);
        assert_eq!(expiry(&code(Some(60.0 * 24.0 * 30.0), None), sent), None, "a month is no code lifetime");
        assert_eq!(expiry(&code(None, Some("2026-12-10T09:00:00Z")), sent), None, "before the message");
        assert_eq!(expiry(&code(None, Some("2026-12-10 10:10")), sent), None, "no offset");
    }

    #[test]
    fn only_an_untouched_inbox_message_moves_and_only_after_expiry() {
        let exp = at("2026-12-10T10:10:00Z");
        assert_eq!(due(at("2026-12-10T10:09:59Z"), exp, "inbox", false, false), Due::Wait);
        assert_eq!(due(exp, exp, "inbox", false, false), Due::Move);
        assert_eq!(due(exp, exp, "inbox", true, false), Due::Keep, "flagged");
        assert_eq!(due(exp, exp, "inbox", false, true), Due::Keep, "replied");
        assert_eq!(due(exp, exp, "imap:Work", false, false), Due::Keep, "moved by hand");
    }
}
