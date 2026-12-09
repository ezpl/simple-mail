//! Reminders on starred messages, keyed by Message-ID so a reminder follows its message through a move
//! and reaches every PC through the settings sync. Messages without a Message-ID use their local id.

use crate::AppState;
use rusqlite::{params, Connection};
use serde::Serialize;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS star_reminders (
            message_id TEXT PRIMARY KEY,
            due_at     TEXT NOT NULL
        );",
    )
}

/// A reminder with the message it belongs to, where a local copy exists.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StarReminder {
    pub message_id: String,
    /// RFC 3339, UTC.
    pub due_at: String,
    pub email_id: Option<String>,
    /// The login whose mailbox holds the message.
    pub login_id: Option<String>,
    pub subject: Option<String>,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub is_starred: bool,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<StarReminder>> {
    let mut stmt = conn.prepare(
        "SELECT r.message_id, r.due_at, e.id, e.account_id, e.subject, e.from_name, e.from_email, COALESCE(e.is_starred, 0)
         FROM star_reminders r
         LEFT JOIN emails e ON e.id = (
             SELECT id FROM emails WHERE message_id = r.message_id OR id = r.message_id ORDER BY is_starred DESC LIMIT 1)
         ORDER BY r.due_at",
    )?;
    let out = stmt
        .query_map([], |r| {
            Ok(StarReminder {
                message_id: r.get(0)?,
                due_at: r.get(1)?,
                email_id: r.get(2)?,
                login_id: r.get(3)?,
                subject: r.get(4)?,
                from_name: r.get(5)?,
                from_email: r.get(6)?,
                is_starred: r.get::<_, i64>(7)? != 0,
            })
        })?
        .collect();
    out
}

/// Set or, with `None`, remove the reminder for a message.
pub fn set(conn: &Connection, message_id: &str, due_at: Option<&str>) -> rusqlite::Result<()> {
    match due_at {
        Some(due) => conn.execute(
            "INSERT INTO star_reminders (message_id, due_at) VALUES (?1, ?2)
             ON CONFLICT(message_id) DO UPDATE SET due_at = ?2",
            params![message_id, due],
        )?,
        None => conn.execute("DELETE FROM star_reminders WHERE message_id = ?1", [message_id])?,
    };
    Ok(())
}

/// The reminder keys of these messages: each one's Message-ID, or its id where it has none.
pub fn keys_of(conn: &Connection, email_ids: &[String]) -> Vec<String> {
    email_ids
        .iter()
        .map(|id| {
            conn.query_row("SELECT message_id FROM emails WHERE id = ?1 AND message_id <> ''", [id], |r| r.get(0))
                .unwrap_or_else(|_| id.clone())
        })
        .collect()
}

#[tauri::command]
pub fn star_reminders_list(state: tauri::State<'_, AppState>) -> Result<Vec<StarReminder>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn star_reminder_set(state: tauri::State<'_, AppState>, message_id: String, due_at: Option<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set(&conn, &message_id, due_at.as_deref()).map_err(|e| e.to_string())
}
