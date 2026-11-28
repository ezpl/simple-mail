//! Tasks (VTODO) from CalDAV task lists: discovery with the calendars, delta sync by etag, and writes back to the server.
//! A saved task rewrites only the properties the app shows, so the rest of the server's copy survives.

use crate::caldav_client::{self, ical_text, ical_unescape};
use crate::{login, sync_state, AppState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_lists (
            account_id TEXT NOT NULL,
            url        TEXT NOT NULL,
            name       TEXT NOT NULL DEFAULT '',
            color      TEXT NOT NULL DEFAULT '#0078d4',
            visible    INTEGER NOT NULL DEFAULT 1,
            ctag       TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (account_id, url),
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS tasks (
            id           TEXT PRIMARY KEY,
            account_id   TEXT NOT NULL,
            list_url     TEXT NOT NULL,
            resource_url TEXT NOT NULL DEFAULT '',
            etag         TEXT NOT NULL DEFAULT '',
            uid          TEXT NOT NULL,
            title        TEXT NOT NULL DEFAULT '',
            description  TEXT NOT NULL DEFAULT '',
            due          TEXT NOT NULL DEFAULT '',
            priority     INTEGER NOT NULL DEFAULT 0,
            status       TEXT NOT NULL DEFAULT 'NEEDS-ACTION',
            rrule        TEXT NOT NULL DEFAULT '',
            raw          TEXT NOT NULL DEFAULT '',
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );",
    )
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskList {
    url: String,
    name: String,
    color: String,
    visible: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    #[serde(default)]
    pub id: String,
    pub list_url: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// `yyyy-MM-dd`, or empty for no due date.
    #[serde(default)]
    pub due: String,
    /// iCalendar PRIORITY: 0 none, 1 high … 9 low.
    #[serde(default)]
    pub priority: i32,
    /// NEEDS-ACTION, IN-PROCESS or COMPLETED.
    pub status: String,
    /// RRULE value, or empty.
    #[serde(default)]
    pub rrule: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskData {
    lists: Vec<TaskList>,
    tasks: Vec<Task>,
}

const MANAGED: &[&str] = &["SUMMARY", "DESCRIPTION", "DUE", "PRIORITY", "STATUS", "COMPLETED", "PERCENT-COMPLETE", "RRULE", "DTSTAMP", "LAST-MODIFIED"];

/// A DUE value as a local date: UTC times move to this computer's day, other times keep their own.
fn due_date(value: &str) -> String {
    let v = value.trim();
    if v.len() < 8 {
        return String::new();
    }
    if v.ends_with('Z') {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%SZ") {
            return t.and_utc().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string();
        }
    }
    format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8])
}

/// The first VTODO in a resource.
pub fn parse_todo(data: &str) -> Option<(String, Task)> {
    let calendar = ical::IcalParser::new(data.as_bytes()).flatten().next()?;
    let todo = calendar.todos.into_iter().next()?;
    let mut uid = String::new();
    let mut t = Task { status: "NEEDS-ACTION".into(), ..Default::default() };
    for p in todo.properties {
        let value = p.value.unwrap_or_default();
        match p.name.to_ascii_uppercase().as_str() {
            "UID" => uid = value,
            "SUMMARY" => t.title = ical_unescape(&value),
            "DESCRIPTION" => t.description = ical_unescape(&value),
            "DUE" => t.due = due_date(&value),
            "PRIORITY" => t.priority = value.trim().parse().unwrap_or(0),
            "STATUS" => t.status = value.trim().to_ascii_uppercase(),
            "RRULE" => t.rrule = value,
            _ => {}
        }
    }
    (!uid.is_empty()).then_some((uid, t))
}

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

/// `kept_due` is the DUE line left in place; a repeat takes its DTSTART from it, from the new DUE otherwise.
fn task_props(t: &Task, with_due: bool, kept_due: Option<&str>, now: &str) -> Vec<String> {
    let mut v = vec![format!("DTSTAMP:{now}"), format!("LAST-MODIFIED:{now}"), format!("SUMMARY:{}", ical_text(&t.title))];
    if !t.description.is_empty() {
        v.push(format!("DESCRIPTION:{}", ical_text(&t.description)));
    }
    if with_due && t.due.len() == 10 {
        v.push(format!("DUE;VALUE=DATE:{}", t.due.replace('-', "")));
        if !t.rrule.is_empty() {
            v.push(format!("DTSTART;VALUE=DATE:{}", t.due.replace('-', "")));
        }
    } else if let (Some(due), false) = (kept_due, t.rrule.is_empty()) {
        v.push(format!("DTSTART{}", &due[3..]));
    }
    if t.priority > 0 {
        v.push(format!("PRIORITY:{}", t.priority.min(9)));
    }
    let status = match t.status.as_str() {
        "IN-PROCESS" | "COMPLETED" => t.status.as_str(),
        _ => "NEEDS-ACTION",
    };
    v.push(format!("STATUS:{status}"));
    if status == "COMPLETED" {
        v.push(format!("COMPLETED:{now}"));
        v.push("PERCENT-COMPLETE:100".into());
    }
    if !t.rrule.is_empty() {
        v.push(format!("RRULE:{}", t.rrule.replace(['\r', '\n'], "")));
    }
    v
}

/// The server's copy with the shown properties replaced, or a new resource when there is none.
/// A DUE whose day did not change keeps its own form, time and zone included.
pub fn build_todo(raw: &str, uid: &str, t: &Task, now: &str) -> String {
    if raw.trim().is_empty() {
        let mut lines = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//Simple Mail//Tasks//EN".into(), "BEGIN:VTODO".into(), format!("UID:{}", ical_text(uid))];
        lines.extend(task_props(t, true, None, now));
        lines.extend(["END:VTODO".to_string(), "END:VCALENDAR".into()]);
        return lines.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n") + "\r\n";
    }
    let keep_due = parse_todo(raw).is_some_and(|(_, old)| old.due == t.due && !t.due.is_empty());
    let writes_dtstart = !t.rrule.is_empty() && !t.due.is_empty();
    let mut unfolded: Vec<String> = Vec::new();
    for line in raw.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (line.starts_with([' ', '\t']), unfolded.last_mut()) {
            (true, Some(last)) => last.push_str(&line[1..]),
            _ => unfolded.push(line.to_string()),
        }
    }
    let kept_due = keep_due.then(|| unfolded.iter().find(|l| l.to_ascii_uppercase().starts_with("DUE")).cloned()).flatten();
    let mut out = Vec::new();
    let (mut in_todo, mut depth, mut done) = (false, 0, false);
    for line in unfolded {
        let upper = line.to_ascii_uppercase();
        if !done && upper == "BEGIN:VTODO" {
            in_todo = true;
        } else if in_todo && upper.starts_with("BEGIN:") {
            depth += 1;
        } else if in_todo && depth > 0 && upper.starts_with("END:") {
            depth -= 1;
        } else if in_todo && upper == "END:VTODO" {
            out.extend(task_props(t, !keep_due, kept_due.as_deref(), now));
            in_todo = false;
            done = true;
        } else if in_todo && depth == 0 {
            let name = upper.split([':', ';']).next().unwrap_or("");
            if (MANAGED.contains(&name) || (name == "DTSTART" && writes_dtstart)) && !(name == "DUE" && keep_due) {
                continue;
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    out.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n") + "\r\n"
}

fn s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn login_of(state: &AppState, account_id: &str) -> Result<(String, Option<sync_state::DavSettings>), String> {
    let conn = state.db.lock().map_err(s)?;
    let lg = login::resolve(&conn, account_id).map_err(s)?;
    let dav = sync_state::load_caldav_settings(&conn, &lg).map_err(s)?.filter(|d| !d.url.is_empty());
    Ok((lg.to_string(), dav))
}

fn load(conn: &Connection, login: &str) -> Result<TaskData, String> {
    let mut stmt = conn.prepare("SELECT url, name, color, visible FROM task_lists WHERE account_id = ?1 ORDER BY name").map_err(s)?;
    let lists = stmt
        .query_map([login], |r| Ok(TaskList { url: r.get(0)?, name: r.get(1)?, color: r.get(2)?, visible: r.get::<_, i64>(3)? != 0 }))
        .map_err(s)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(s)?;
    let mut stmt = conn
        .prepare("SELECT id, list_url, title, description, due, priority, status, rrule FROM tasks WHERE account_id = ?1")
        .map_err(s)?;
    let tasks = stmt
        .query_map([login], |r| {
            Ok(Task {
                id: r.get(0)?, list_url: r.get(1)?, title: r.get(2)?, description: r.get(3)?,
                due: r.get(4)?, priority: r.get(5)?, status: r.get(6)?, rrule: r.get(7)?,
            })
        })
        .map_err(s)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(s)?;
    Ok(TaskData { lists, tasks })
}

#[tauri::command]
pub fn get_tasks(state: tauri::State<'_, AppState>, account_id: String) -> Result<TaskData, String> {
    let conn = state.db.lock().map_err(s)?;
    let lg = login::resolve(&conn, &account_id).map_err(s)?;
    load(&conn, lg.as_str())
}

#[tauri::command]
pub fn set_task_list_visible(state: tauri::State<'_, AppState>, account_id: String, url: String, visible: bool) -> Result<(), String> {
    let conn = state.db.lock().map_err(s)?;
    let lg = login::resolve(&conn, &account_id).map_err(s)?;
    conn.execute("UPDATE task_lists SET visible = ?3 WHERE account_id = ?1 AND url = ?2", params![lg.as_str(), url, visible as i64]).map_err(s)?;
    Ok(())
}

/// Find the task lists among the account's CalDAV collections and bring their tasks up to date.
#[tauri::command]
pub async fn sync_tasks(state: tauri::State<'_, AppState>, account_id: String) -> Result<TaskData, String> {
    let (lg, dav) = login_of(&state, &account_id)?;
    let Some(dav) = dav else {
        let conn = state.db.lock().map_err(s)?;
        return load(&conn, &lg);
    };
    let (_, cals, _) = caldav_client::discover_calendars(&dav.url, &dav.username, &dav.password).await.map_err(|e| format!("{e:#}"))?;
    let lists: Vec<_> = cals.into_iter().filter(|c| c.holds("VTODO")).collect();

    let known_ctags: HashMap<String, String> = {
        let conn = state.db.lock().map_err(s)?;
        let urls: Vec<&str> = lists.iter().map(|l| l.url.as_str()).collect();
        let mut stmt = conn.prepare("SELECT url, ctag FROM task_lists WHERE account_id = ?1").map_err(s)?;
        let known: Vec<(String, String)> = stmt.query_map([&lg], |r| Ok((r.get(0)?, r.get(1)?))).map_err(s)?.filter_map(|r| r.ok()).collect();
        for (url, _) in known.iter().filter(|(u, _)| !urls.contains(&u.as_str())) {
            conn.execute("DELETE FROM tasks WHERE account_id = ?1 AND list_url = ?2", params![lg, url]).map_err(s)?;
            conn.execute("DELETE FROM task_lists WHERE account_id = ?1 AND url = ?2", params![lg, url]).map_err(s)?;
        }
        for l in &lists {
            conn.execute(
                "INSERT INTO task_lists (account_id, url, name, color) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account_id, url) DO UPDATE SET name = excluded.name, color = excluded.color",
                params![lg, l.url, l.display_name, l.color],
            )
            .map_err(s)?;
        }
        known.into_iter().collect()
    };

    for l in &lists {
        if known_ctags.get(&l.url).is_some_and(|c| !c.is_empty() && *c == l.ctag) {
            continue;
        }
        let server = caldav_client::report_etags(&l.url, &dav.username, &dav.password, "VTODO").await.map_err(|e| format!("{e:#}"))?;
        let local: HashMap<String, String> = {
            let conn = state.db.lock().map_err(s)?;
            let mut stmt = conn.prepare("SELECT resource_url, etag FROM tasks WHERE account_id = ?1 AND list_url = ?2 AND resource_url != ''").map_err(s)?;
            let rows = stmt.query_map(params![lg, l.url], |r| Ok((r.get(0)?, r.get(1)?))).map_err(s)?.filter_map(|r| r.ok()).collect();
            rows
        };
        let fetch: Vec<String> = server.iter().filter(|(u, e)| local.get(u) != Some(e)).map(|(u, _)| u.clone()).collect();
        let fetched = if fetch.is_empty() {
            Vec::new()
        } else {
            caldav_client::multiget_raw(&l.url, &dav.username, &dav.password, &fetch).await.map_err(|e| format!("{e:#}"))?
        };
        let conn = state.db.lock().map_err(s)?;
        for (url, _) in local.iter().filter(|(u, _)| !server.iter().any(|(su, _)| su == *u)) {
            conn.execute("DELETE FROM tasks WHERE account_id = ?1 AND resource_url = ?2", params![lg, url]).map_err(s)?;
        }
        for (url, etag, data) in fetched {
            let Some((uid, t)) = parse_todo(&data) else { continue };
            let id: String = conn
                .query_row("SELECT id FROM tasks WHERE account_id = ?1 AND resource_url = ?2", params![lg, url], |r| r.get(0))
                .optional()
                .map_err(s)?
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            conn.execute(
                "INSERT OR REPLACE INTO tasks (id, account_id, list_url, resource_url, etag, uid, title, description, due, priority, status, rrule, raw)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![id, lg, l.url, url, etag, uid, t.title, t.description, t.due, t.priority, t.status, t.rrule, data],
            )
            .map_err(s)?;
        }
        conn.execute("UPDATE task_lists SET ctag = ?3 WHERE account_id = ?1 AND url = ?2", params![lg, l.url, l.ctag]).map_err(s)?;
    }
    let conn = state.db.lock().map_err(s)?;
    load(&conn, &lg)
}

/// Create or change a task and write it to its list on the server. Returns the task as stored.
#[tauri::command]
pub async fn save_task(state: tauri::State<'_, AppState>, account_id: String, task: Task) -> Result<Task, String> {
    let (lg, dav) = login_of(&state, &account_id)?;
    let dav = dav.ok_or("the account has no CalDAV server")?;
    let existing: Option<(String, String, String)> = {
        let conn = state.db.lock().map_err(s)?;
        conn.query_row("SELECT uid, resource_url, raw FROM tasks WHERE id = ?1 AND account_id = ?2", params![task.id, lg], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(s)?
    };
    let (uid, resource_url, raw) = existing.unwrap_or_else(|| {
        let uid = uuid::Uuid::new_v4().to_string();
        let url = format!("{}/{}.ics", task.list_url.trim_end_matches('/'), uid);
        (uid, url, String::new())
    });
    let now = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let ical = build_todo(&raw, &uid, &task, &now);
    let etag = caldav_client::put_ical(&resource_url, &dav.username, &dav.password, ical.clone()).await.map_err(|e| format!("{e:#}"))?;
    let id = if task.id.is_empty() { uuid::Uuid::new_v4().to_string() } else { task.id.clone() };
    let conn = state.db.lock().map_err(s)?;
    conn.execute(
        "INSERT OR REPLACE INTO tasks (id, account_id, list_url, resource_url, etag, uid, title, description, due, priority, status, rrule, raw)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![id, lg, task.list_url, resource_url, etag, uid, task.title, task.description, task.due, task.priority, task.status, task.rrule, ical],
    )
    .map_err(s)?;
    Ok(Task { id, ..task })
}

#[tauri::command]
pub async fn delete_task(state: tauri::State<'_, AppState>, account_id: String, task_id: String) -> Result<(), String> {
    let (lg, dav) = login_of(&state, &account_id)?;
    let resource: Option<(String, String)> = {
        let conn = state.db.lock().map_err(s)?;
        conn.query_row("SELECT resource_url, etag FROM tasks WHERE id = ?1 AND account_id = ?2", params![task_id, lg], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(s)?
    };
    if let (Some((url, etag)), Some(dav)) = (resource, dav) {
        caldav_client::delete_event(&url, &dav.username, &dav.password, &etag).await.map_err(|e| format!("{e:#}"))?;
    }
    let conn = state.db.lock().map_err(s)?;
    conn.execute("DELETE FROM tasks WHERE id = ?1 AND account_id = ?2", params![task_id, lg]).map_err(s)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_keeps_the_properties_the_app_does_not_show() {
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:abc\r\nSUMMARY:Old\r\nCATEGORIES:Home\r\nDUE;TZID=Europe/Oslo:20261201T170000\r\nSTATUS:NEEDS-ACTION\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nEND:VALARM\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let (_, mut t) = parse_todo(raw).unwrap();
        assert_eq!(t.due, "2026-12-01");
        t.title = "New".into();
        t.status = "COMPLETED".into();
        let out = build_todo(raw, "abc", &t, "20261128T010000Z");
        assert!(out.contains("CATEGORIES:Home") && out.contains("DESCRIPTION:Reminder"), "{out}");
        assert!(out.contains("DUE;TZID=Europe/Oslo:20261201T170000"), "an unchanged day keeps its time: {out}");
        assert!(out.contains("SUMMARY:New") && !out.contains("SUMMARY:Old"));
        let (uid, back) = parse_todo(&out).unwrap();
        assert_eq!((uid.as_str(), back.status.as_str(), back.title.as_str()), ("abc", "COMPLETED", "New"));
        assert!(!out.contains("DTSTART"), "no repeat, no DTSTART: {out}");
        t.rrule = "FREQ=WEEKLY".into();
        let out = build_todo(raw, "abc", &t, "20261128T010000Z");
        assert!(out.contains("RRULE:FREQ=WEEKLY") && out.contains("DTSTART;TZID=Europe/Oslo:20261201T170000"), "a repeat takes DTSTART in the kept DUE form: {out}");
        t.due = "2026-12-05".into();
        let out = build_todo(raw, "abc", &t, "20261128T010000Z");
        assert!(out.contains("DTSTART;VALUE=DATE:20261205") && out.contains("DUE;VALUE=DATE:20261205"), "{out}");
        let out = build_todo("", "abc", &t, "20261128T010000Z");
        assert!(out.contains("RRULE:FREQ=WEEKLY") && out.contains("DTSTART;VALUE=DATE:20261205"), "{out}");
    }
}
