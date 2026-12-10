//! sorting.rs — Priority/Regular sorting of Inbox mail, the sender rules learned from the owner's
//! corrections, the corrections log the decision model's sender history is counted from, and the
//! record of the last AI run.
//!
//! Every `account_id` here is the login id, as in `emails`.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Sources whose Inbox mail goes to Priority; every other source means Regular.
const PRIORITY_SOURCES: &str = "('sender_priority','ai_priority','gmail_personal','contact','earlier_recipient')";

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        -- One rule per sender and login. priority: 'priority' | 'regular' | '' (no rule);
        -- junk: 'junk' | 'not_junk' | ''. sender is lower-cased.
        CREATE TABLE IF NOT EXISTS sender_rules (
            id         TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            sender     TEXT NOT NULL,
            priority   TEXT NOT NULL DEFAULT '',
            junk       TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL DEFAULT '',
            UNIQUE (account_id, sender)
        );

        -- Each correction: kind 'priority' | 'regular' | 'junk' | 'not_junk'.
        CREATE TABLE IF NOT EXISTS sender_corrections (
            id         TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            sender     TEXT NOT NULL,
            kind       TEXT NOT NULL,
            at         TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_sender_corrections_sender ON sender_corrections(account_id, sender);

        -- The latest classification run, and the latest error of any run.
        CREATE TABLE IF NOT EXISTS ai_run_status (
            id            INTEGER PRIMARY KEY CHECK (id = 1),
            ran_at        TEXT NOT NULL DEFAULT '',
            account_id    TEXT NOT NULL DEFAULT '',
            judged        INTEGER NOT NULL DEFAULT 0,
            failed        INTEGER NOT NULL DEFAULT 0,
            last_error    TEXT NOT NULL DEFAULT '',
            last_error_at TEXT NOT NULL DEFAULT ''
        );
        ",
    )?;
    // What decided a message's Priority value; '' until the next sweep.
    conn.execute("ALTER TABLE emails ADD COLUMN focus_source TEXT NOT NULL DEFAULT ''", []).ok();
    // Decision-model probabilities (NULL when not asked or from the language model) and the action taken:
    // 'junk' | 'priority' | 'regular' | 'none' (left to the rules).
    conn.execute("ALTER TABLE email_ai_classification ADD COLUMN p_spam REAL", []).ok();
    conn.execute("ALTER TABLE email_ai_classification ADD COLUMN p_phishing REAL", []).ok();
    conn.execute("ALTER TABLE email_ai_classification ADD COLUMN p_priority REAL", []).ok();
    conn.execute("ALTER TABLE email_ai_classification ADD COLUMN action TEXT NOT NULL DEFAULT ''", []).ok();
    Ok(())
}

/// Records which source decides each non-manual Inbox message, first match winning: sender rule, AI
/// verdict, Gmail's own signals, then the sender heuristic. Returns the messages whose Priority value
/// changed, with the new value.
pub fn sort_inbox(conn: &Connection, login_id: &str) -> rusqlite::Result<Vec<(String, bool)>> {
    const SCOPE: &str = "account_id = ?1 AND folder = 'inbox' AND is_focused_manual = 0";
    conn.execute(
        &format!(
            "UPDATE emails SET focus_source = CASE
               WHEN EXISTS (SELECT 1 FROM sender_rules r WHERE r.account_id = emails.account_id
                              AND r.sender = lower(emails.from_email) AND r.priority = 'priority') THEN 'sender_priority'
               WHEN EXISTS (SELECT 1 FROM sender_rules r WHERE r.account_id = emails.account_id
                              AND r.sender = lower(emails.from_email) AND r.priority = 'regular') THEN 'sender_regular'
               WHEN EXISTS (SELECT 1 FROM email_ai_classification c
                              WHERE c.email_id = emails.id AND c.action = 'priority') THEN 'ai_priority'
               WHEN EXISTS (SELECT 1 FROM email_ai_classification c
                              WHERE c.email_id = emails.id AND c.action = 'regular') THEN 'ai_regular'
               WHEN EXISTS (SELECT 1 FROM email_labels el WHERE el.email_id = emails.id
                              AND el.label IN ('CATEGORY_PERSONAL', '\\Important')) THEN 'gmail_personal'
               WHEN EXISTS (SELECT 1 FROM email_labels el WHERE el.email_id = emails.id
                              AND el.label IN ('CATEGORY_PROMOTIONS','CATEGORY_SOCIAL','CATEGORY_UPDATES','CATEGORY_FORUMS'))
                 THEN 'gmail_category'
               WHEN lower(from_email) GLOB 'noreply*' OR lower(from_email) GLOB 'no-reply*'
                 OR lower(from_email) GLOB 'no_reply*' OR lower(from_email) GLOB 'donotreply*'
                 OR lower(from_email) GLOB 'do-not-reply*' OR lower(from_email) GLOB '*+noreply*' THEN 'no_reply'
               WHEN EXISTS (SELECT 1 FROM contacts c WHERE c.account_id = emails.account_id
                              AND lower(c.email) = lower(emails.from_email)) THEN 'contact'
               WHEN EXISTS (SELECT 1 FROM contact_emails ce JOIN contacts c ON ce.contact_id = c.id
                              WHERE c.account_id = emails.account_id AND lower(ce.address) = lower(emails.from_email)) THEN 'contact'
               WHEN EXISTS (SELECT 1 FROM email_recipients er JOIN emails sent ON er.email_id = sent.id
                              WHERE sent.account_id = emails.account_id AND lower(er.email) = lower(emails.from_email))
                 THEN 'earlier_recipient'
               ELSE 'unknown_sender'
             END
             WHERE {SCOPE}"
        ),
        params![login_id],
    )?;
    let value = format!("(focus_source IN {PRIORITY_SOURCES})");
    let changed = {
        let mut stmt = conn.prepare(&format!("SELECT id, {value} FROM emails WHERE {SCOPE} AND is_focused != {value}"))?;
        let rows = stmt.query_map(params![login_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    conn.execute(&format!("UPDATE emails SET is_focused = {value} WHERE {SCOPE} AND is_focused != {value}"), params![login_id])?;
    Ok(changed)
}

/// A sender's two decisions; an empty string is no decision.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleValues {
    pub priority: String,
    pub junk: String,
}

/// Every rule of a login, by lower-cased sender.
pub fn rules_for_login(conn: &Connection, login_id: &str) -> rusqlite::Result<HashMap<String, RuleValues>> {
    let mut stmt = conn.prepare("SELECT sender, priority, junk FROM sender_rules WHERE account_id = ?1")?;
    let rows = stmt.query_map(params![login_id], |r| {
        Ok((r.get::<_, String>(0)?, RuleValues { priority: r.get(1)?, junk: r.get(2)? }))
    })?;
    rows.collect()
}

fn rule_of(conn: &Connection, login_id: &str, sender: &str) -> rusqlite::Result<Option<RuleValues>> {
    conn.query_row(
        "SELECT priority, junk FROM sender_rules WHERE account_id = ?1 AND sender = ?2",
        params![login_id, sender],
        |r| Ok(RuleValues { priority: r.get(0)?, junk: r.get(1)? }),
    )
    .optional()
}

/// What one recorded choice changed for one sender, enough to put it back.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceUndo {
    pub sender: String,
    pub previous: Option<RuleValues>,
    pub correction_id: String,
}

/// Write `choice` ('priority' | 'regular' | 'junk' | 'not_junk') as the rule for each sender and log it
/// as a correction.
pub fn record_choice(conn: &Connection, login_id: &str, senders: &[String], choice: &str) -> Result<Vec<ChoiceUndo>, String> {
    let column = match choice {
        "priority" | "regular" => "priority",
        "junk" | "not_junk" => "junk",
        _ => return Err(format!("unknown sender choice: {choice}")),
    };
    let now = chrono::Utc::now().to_rfc3339();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for sender in senders {
        let sender = sender.trim().to_lowercase();
        if sender.is_empty() || !seen.insert(sender.clone()) {
            continue;
        }
        let previous = rule_of(conn, login_id, &sender).map_err(|e| e.to_string())?;
        // `column` is one of two fixed names.
        conn.execute(
            &format!(
                "INSERT INTO sender_rules (id, account_id, sender, {column}, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id, sender) DO UPDATE SET {column} = excluded.{column}, updated_at = excluded.updated_at"
            ),
            params![uuid::Uuid::new_v4().to_string(), login_id, sender, choice, now],
        )
        .map_err(|e| e.to_string())?;
        let correction_id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO sender_corrections (id, account_id, sender, kind, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![correction_id, login_id, sender, choice, now],
        )
        .map_err(|e| e.to_string())?;
        out.push(ChoiceUndo { sender, previous, correction_id });
    }
    Ok(out)
}

/// Put back the rules and drop the corrections a recorded choice wrote.
pub fn undo_choice(conn: &Connection, login_id: &str, undo: &[ChoiceUndo]) -> Result<(), String> {
    for u in undo {
        conn.execute("DELETE FROM sender_corrections WHERE id = ?1", params![u.correction_id]).map_err(|e| e.to_string())?;
        match &u.previous {
            None => conn.execute(
                "DELETE FROM sender_rules WHERE account_id = ?1 AND sender = ?2",
                params![login_id, u.sender],
            ),
            Some(p) => conn.execute(
                "UPDATE sender_rules SET priority = ?3, junk = ?4 WHERE account_id = ?1 AND sender = ?2",
                params![login_id, u.sender, p.priority, p.junk],
            ),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A sender rule as Settings lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderRule {
    pub id: String,
    pub account_email: String,
    pub sender: String,
    pub priority: String,
    pub junk: String,
}

pub fn list_rules(conn: &Connection) -> rusqlite::Result<Vec<SenderRule>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, COALESCE((SELECT a.email FROM accounts a WHERE a.id = r.account_id), ''), r.sender, r.priority, r.junk
         FROM sender_rules r WHERE r.priority != '' OR r.junk != '' ORDER BY r.sender",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SenderRule { id: r.get(0)?, account_email: r.get(1)?, sender: r.get(2)?, priority: r.get(3)?, junk: r.get(4)? })
    })?;
    rows.collect()
}

pub fn remove_rule(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sender_rules WHERE id = ?1", params![id]).map(|_| ())
}

/// The owner's local history with a sender: counts only, never content.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SenderHistory {
    pub sender_is_in_contacts: bool,
    pub earlier_messages_received: i64,
    pub earlier_messages_replied_to: i64,
    pub times_moved_to_priority_by_recipient: i64,
    pub times_moved_to_regular_by_recipient: i64,
    pub times_marked_junk_by_recipient: i64,
    pub times_marked_not_junk_by_recipient: i64,
}

pub fn sender_history(conn: &Connection, login_id: &str, sender: &str, email_id: &str) -> rusqlite::Result<SenderHistory> {
    let sender = sender.trim().to_lowercase();
    let sender_is_in_contacts: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM contacts c WHERE c.account_id = ?1 AND lower(c.email) = ?2)
             OR EXISTS (SELECT 1 FROM contact_emails ce JOIN contacts c ON ce.contact_id = c.id
                        WHERE c.account_id = ?1 AND lower(ce.address) = ?2)",
        params![login_id, sender],
        |r| r.get(0),
    )?;
    let (received, replied): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(is_replied), 0) FROM emails
         WHERE account_id = ?1 AND lower(from_email) = ?2 AND id != ?3
           AND folder NOT IN ('sent', 'drafts', 'outbox')
           AND date < COALESCE((SELECT date FROM emails WHERE id = ?3), '9999')",
        params![login_id, sender, email_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut h = SenderHistory {
        sender_is_in_contacts,
        earlier_messages_received: received,
        earlier_messages_replied_to: replied,
        ..Default::default()
    };
    let mut stmt = conn.prepare(
        "SELECT kind, COUNT(*) FROM sender_corrections WHERE account_id = ?1 AND sender = ?2 GROUP BY kind",
    )?;
    for row in stmt.query_map(params![login_id, sender], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (kind, n) = row?;
        match kind.as_str() {
            "priority" => h.times_moved_to_priority_by_recipient = n,
            "regular" => h.times_moved_to_regular_by_recipient = n,
            "junk" => h.times_marked_junk_by_recipient = n,
            "not_junk" => h.times_marked_not_junk_by_recipient = n,
            _ => {}
        }
    }
    Ok(h)
}

/// Record a classification run with something to judge: its counts, and its error if it had one.
pub fn record_run(conn: &Connection, account_id: &str, judged: usize, failed: usize, error: Option<&str>) {
    let now = chrono::Utc::now().to_rfc3339();
    // One sentence: the first line, cut at 200 characters.
    let error = error.map(|e| e.lines().next().unwrap_or("").chars().take(200).collect::<String>());
    conn.execute(
        "INSERT INTO ai_run_status (id, ran_at, account_id, judged, failed, last_error, last_error_at)
         VALUES (1, ?1, ?2, ?3, ?4, COALESCE(?5, ''), CASE WHEN ?5 IS NULL THEN '' ELSE ?1 END)
         ON CONFLICT(id) DO UPDATE SET ran_at = ?1, account_id = ?2, judged = ?3, failed = ?4,
           last_error = COALESCE(?5, last_error),
           last_error_at = CASE WHEN ?5 IS NULL THEN last_error_at ELSE ?1 END",
        params![now, account_id, judged as i64, failed as i64, error],
    )
    .ok();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStatus {
    pub ran_at: String,
    pub account_email: String,
    pub judged: i64,
    pub failed: i64,
    pub last_error: String,
    pub last_error_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentDecision {
    pub classified_at: String,
    pub sender: String,
    pub subject: String,
    /// 'junk' | 'priority' | 'regular' | 'none'.
    pub action: String,
    /// What decides the message now: a focus source, 'manual', or '' when it is not in the Inbox.
    pub source: String,
    pub folder: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiOverview {
    pub status: Option<RunStatus>,
    pub recent: Vec<RecentDecision>,
}

pub fn overview(conn: &Connection) -> rusqlite::Result<AiOverview> {
    let status = conn
        .query_row(
            "SELECT s.ran_at, COALESCE((SELECT a.email FROM accounts a WHERE a.id = s.account_id), ''),
                    s.judged, s.failed, s.last_error, s.last_error_at
             FROM ai_run_status s WHERE s.id = 1",
            [],
            |r| Ok(RunStatus {
                ran_at: r.get(0)?, account_email: r.get(1)?, judged: r.get(2)?, failed: r.get(3)?,
                last_error: r.get(4)?, last_error_at: r.get(5)?,
            }),
        )
        .optional()?;
    let mut stmt = conn.prepare(
        "SELECT c.classified_at, e.from_email, e.subject,
                COALESCE(NULLIF(c.action, ''), CASE WHEN c.is_junk = 1 THEN 'junk' WHEN c.is_priority = 1 THEN 'priority' ELSE 'none' END),
                CASE WHEN e.folder != 'inbox' THEN '' WHEN e.is_focused_manual = 1 THEN 'manual' ELSE e.focus_source END,
                e.folder, c.model
         FROM email_ai_classification c JOIN emails e ON e.id = c.email_id
         ORDER BY c.classified_at DESC, c.seq DESC LIMIT 50",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(RecentDecision {
            classified_at: r.get(0)?, sender: r.get(1)?, subject: crate::imap_client::decode_mime_header(&r.get::<_, String>(2)?),
            action: r.get(3)?, source: r.get(4)?, folder: r.get(5)?, model: r.get(6)?,
        })
    })?;
    Ok(AiOverview { status, recent: rows.collect::<rusqlite::Result<Vec<_>>>()? })
}
