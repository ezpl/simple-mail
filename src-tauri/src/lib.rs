mod chrome;
mod dav_discovery;
mod db;
mod file_clipboard;
mod login;
mod sync_state;
mod crypto;
mod identity;
mod imap_client;
mod smtp_client;
mod caldav_client;
mod carddav_client;
mod contact_photo;
mod autodiscover;
mod google_oauth;
pub mod dav_server;
mod offline_download;
mod inbox_idle;
mod warm_imap;
mod events;
mod ai_config;
mod ai_service;
mod agent_mcp;
mod llm_client;
mod decision_client;
mod reply_policy;
mod mail_service;
mod search_text;
mod mentions;
mod bench;
mod regional;
mod ical_zone;
pub mod invitations;
mod rtf;
mod tnef;
mod mail_window;
mod settings_sync;
mod settings_sync_local;
mod tasks;
mod star_reminders;
mod sorting;
mod mail_rules;
mod code_expiry;
mod rsvp_replies;
mod calendar_suggest;

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::path::PathBuf;
use log::LevelFilter;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::Manager;
use tauri::Emitter;

// ── Serde models (match the TypeScript types) ───────────

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub name: String,
    pub email: String,
    pub initials: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContactEmailEntry {
    pub email: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContactPhoneEntry {
    pub number: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub subtypes: Vec<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContactAddressEntry {
    #[serde(default)]
    pub street: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub postal_code: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FullContact {
    pub id: String,
    pub name: String,
    /// Primary email — mirrors `emails[default]` for compatibility with Contact-typed consumers.
    #[serde(default)]
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub middle_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(default)]
    pub emails: Vec<ContactEmailEntry>,
    #[serde(default)]
    pub phones: Vec<ContactPhoneEntry>,
    #[serde(default)]
    pub addresses: Vec<ContactAddressEntry>,
    pub initials: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birthday: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub is_favorite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(default)]
    pub is_read_only: bool,
    /// The address book holding the contact; '' for one kept only on this computer.
    #[serde(default)]
    pub book: String,
}

/// An address book of a login, as the Contacts view lists it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AddressBook {
    url: String,
    name: String,
    read_only: bool,
}

/// The address books an account shows.
#[tauri::command]
fn list_address_books(state: tauri::State<'_, AppState>, account_id: String) -> Result<Vec<AddressBook>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let view = login::view_of(&conn, &account_id).map_err(|e| e.to_string())?;
    let sql = format!(
        "SELECT collection_url, display_name, read_only FROM carddav_collection_state WHERE account_id = ?1{} ORDER BY display_name",
        login::collection_clause(&view, "carddav", "collection_url", 2),
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let books = stmt
        .query_map(view.collection_params().as_slice(), |r| Ok(AddressBook { url: r.get(0)?, name: r.get(1)?, read_only: r.get::<_, i32>(2)? != 0 }))
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    Ok(books)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentEntry {
    pub index: i64,
    pub filename: String,
    pub mime_type: String,
    pub size: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Email {
    pub id: String,
    pub from: Contact,
    pub to: Vec<Contact>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cc: Vec<Contact>,
    pub subject: String,
    pub preview: String,
    pub body: String,
    /// Lowercased, HTML-stripped body text for free-text search. Sent in place
    /// of `body` by `query_emails`, so search covers every message while the
    /// HTML itself stays in SQLite until the message is opened.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub search_text: String,
    /// Lowercased addresses of the Outlook @-mentions in the stored body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    pub date: String,
    pub is_read: bool,
    pub is_starred: bool,
    /// The flag is marked complete; `is_starred` is the flag itself.
    #[serde(default)]
    pub is_completed: bool,
    pub is_pinned: bool,
    pub is_focused: bool,
    pub is_replied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replied_at: Option<String>,
    pub has_attachment: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentEntry>,
    pub folder: String,
    /// User folders (Gmail labels) that hold a copy besides `folder`; the message is listed there too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub label_folders: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reply_to: String,
    /// A reply cannot reach anyone: a model said so with very high confidence,
    /// or, with no model verdict, the reply address is a no-reply pattern
    /// (reply_policy.rs). The UI disables Reply / Reply All.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_reply: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message_id: String,
    /// `<id>` of the message this one answers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub in_reply_to: String,
    /// References header: space-separated `<id>` tokens, oldest first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub references: String,
    /// Microsoft Thread-Index header (base64); its first 22 bytes name the conversation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread_index: String,
    /// The message names a List-Unsubscribe target (RFC 2369).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_unsubscribe: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub auth_results: String,
    /// Display-side labels (currently Gmail X-GM-LABELS minus internal markers).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Composer state for locally saved drafts (`save_draft`), round-tripped
    /// verbatim so the frontend can reopen the draft with Bcc/attachments intact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_data: Option<serde_json::Value>,
    /// What decided the Priority value: 'manual', a sender rule, the AI or a rule (sorting.rs); '' until sorted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus_source: String,
    /// The stored AI verdict, if the message was judged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_verdict: Option<AiVerdictView>,
    /// The sender's rule, if one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_rule: Option<sorting::RuleValues>,
    /// Moved here automatically: 'rule', 'ai_rule' (a rule in plain words) or 'ai_code' (an expired one-time code).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub auto_moved: String,
    /// Reactions received on this message; the reaction mails themselves are not listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub emoji: String,
    pub name: String,
    pub email: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AiVerdictView {
    /// 'junk' | 'priority' | 'regular' | 'none' | '' (judged before actions were recorded).
    pub action: String,
    pub is_junk: bool,
    pub is_priority: bool,
    pub p_spam: Option<f64>,
    pub p_phishing: Option<f64>,
    pub p_priority: Option<f64>,
    pub model: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub is_favorite: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent_id: String,
    #[serde(default = "default_true")]
    pub selectable: bool,
}

fn default_true() -> bool { true }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EventAttendee {
    pub name: String,
    pub email: String,
    pub initials: String,
    pub color: String,
    pub role: String, // "required" or "optional"
    /// The attendee's answer as an iCalendar PARTSTAT ("ACCEPTED", "NEEDS-ACTION", …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AttendeeParam {
    pub name: String,
    pub email: String,
    pub initials: String,
    pub color: String,
    pub role: String,
    /// PARTSTAT; absent means NEEDS-ACTION.
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecurrenceParam {
    pub freq: String,              // "daily" | "weekly" | "monthly" | "yearly"
    pub interval: u32,
    pub end_date: Option<String>,  // "2026-12-31"
    pub by_day: Option<String>,    // monthly-by-weekday: e.g. "3TU", "-1MO"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exdates: Option<Vec<String>>, // exception dates (deleted single occurrences)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub is_all_day: bool,
    pub calendar_id: String,
    pub calendar_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendees: Option<Vec<EventAttendee>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<RecurrenceParam>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_online_meeting: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meeting_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert_minutes: Option<i32>,
    /// Who organised the event, when it came with an ORGANIZER.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organizer: Option<EventAttendee>,
    /// The iCalendar UID, when it differs from `id` or is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// The organiser's IANA time zone, which the times of a recurring meeting follow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_tzid: Option<String>,
    /// Occurrences of the series a server changed: original date, changed start, end, title and place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CalendarCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub visible: bool,
    pub group: String, // "my" or "other"
    /// The server's default calendar, where meeting requests are filed.
    #[serde(default)]
    pub is_default: bool,
    /// The server refuses new or changed events.
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub email: String,
    pub initials: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// The login this account is a view onto. The frontend groups its sync
    /// loops by this so accounts sharing credentials fetch once, not once each.
    pub login_id: String,
    /// Whether this account filters to mail addressed to `email`.
    pub is_mailbox: bool,
    pub folders: Vec<Folder>,
    pub emails: Vec<Email>,
    pub calendar_events: Vec<CalendarEvent>,
    pub calendar_categories: Vec<CalendarCategory>,
    pub contacts: Vec<FullContact>,
}

// ── App state ───────────────────────────────────────────

pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub dav_handle: Mutex<Option<dav_server::DavServerHandle>>,
    /// Handle for the running MCP agent server (None when stopped). Mirrors
    /// `dav_handle`.
    pub mcp_handle: Mutex<Option<agent_mcp::McpServerHandle>>,
    /// Directory where the SQLite DB file lives. Used by the storage-quota
    /// feature to query free disk space on the same volume.
    pub storage_dir: std::path::PathBuf,
    /// Cancellation tokens for the per-account offline-download workers.
    /// Presence of a key ⇒ a worker is running.
    pub offline_workers: Mutex<std::collections::HashMap<String, tokio_util::sync::CancellationToken>>,
    /// Monotonic sequence number tagged onto every push event. The frontend
    /// stores the last seen seq per (entity, field) and drops echoes that
    /// arrive out of order — e.g. quick star → unstar where the IMAP round
    /// trips complete in reverse.
    pub event_seq: AtomicU64,
    /// Logins with a sync pass in flight. Two accounts sharing a login must
    /// not fetch the same mailbox twice; presence of a key ⇒ a pass is running.
    /// Mirrors the `offline_workers` pattern.
    pub syncing_logins: Mutex<std::collections::HashSet<String>>,
    /// Cancellation tokens for the per-login Inbox IDLE watchers (see inbox_idle).
    pub inbox_watchers: Mutex<std::collections::HashMap<String, tokio_util::sync::CancellationToken>>,
    /// Accounts whose stuck 'sending' rows were reconciled in this process; only the first flush may do it.
    pub reconciled_outboxes: Mutex<std::collections::HashSet<String>>,
}

impl AppState {
    pub fn next_seq(&self) -> u64 {
        self.event_seq.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// Marks a login as syncing for as long as it is held, and clears it on drop
/// so an early return or a `?` can't leave the login wedged.
struct SyncGuard<'a> {
    set: &'a Mutex<std::collections::HashSet<String>>,
    login_id: String,
}

impl<'a> SyncGuard<'a> {
    /// `None` when a pass over this login is already running.
    fn acquire(set: &'a Mutex<std::collections::HashSet<String>>, login_id: &str) -> Option<Self> {
        let mut guard = set.lock().ok()?;
        if !guard.insert(login_id.to_string()) {
            return None;
        }
        Some(SyncGuard { set, login_id: login_id.to_string() })
    }
}

impl Drop for SyncGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.set.lock() {
            guard.remove(&self.login_id);
        }
    }
}

// ── Helpers ─────────────────────────────────────────────

/// Prepend `https://` if the URL has no scheme, so users can omit it.
fn normalize_url(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("https://{}", url)
    }
}

// ── Tauri commands ──────────────────────────────────────

#[tauri::command]
fn get_all_accounts(state: tauri::State<'_, AppState>) -> Result<Vec<Account>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare("SELECT id, name, email, initials, color, avatar_url, alias FROM accounts ORDER BY position, rowid")
        .map_err(|e| e.to_string())?;

    let accounts: Vec<Account> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .filter_map(|(id, name, email, initials, color, avatar_url, alias_raw)| {
            let alias = alias_raw.filter(|s| !s.is_empty());
            // Each account is a view onto its login: same data underneath,
            // narrowed to this address when it is a mailbox.
            let view = login::view_of(&conn, &id)
                .map_err(|e| log::error!("account {} has no resolvable login: {}", id, e))
                .ok()?;
            let folders = query_folders(&conn, &view.login);
            let emails = query_emails(&conn, &view);
            let calendar_events = query_events(&conn, &view);
            let calendar_categories = query_cal_categories(&conn, &view);
            let contacts = query_contacts(&conn, &view);

            Some(Account {
                id,
                name,
                email,
                initials,
                color,
                avatar_url,
                alias,
                login_id: view.login.to_string(),
                is_mailbox: view.mailbox.is_some(),
                folders,
                emails,
                calendar_events,
                calendar_categories,
                contacts,
            })
        })
        .collect();

    Ok(accounts)
}

/// Which window controls this environment expects the app to draw. Asked once
/// at start-up: nothing here changes while the window is open.
#[tauri::command]
fn window_chrome() -> chrome::WindowChrome {
    chrome::detect()
}

/// Regional format: locale name, week rules, short date and time patterns.
/// Asked once at start-up.
#[tauri::command]
fn regional_settings() -> regional::Regional {
    regional::detect()
}

/// The Windows user's display name, to fill in the first account's name.
#[tauri::command]
fn user_display_name() -> String {
    regional::user_display_name()
}

#[tauri::command]
fn get_setting(state: tauri::State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let result = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            rusqlite::params![key],
            |row| row.get::<_, String>(0),
        )
        .ok();
    Ok(result)
}

#[tauri::command]
fn set_setting(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![key, value],
        )
        .map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_settings_kv_changed(&app, &key, &value, seq);
    Ok(())
}

// ── AI config + per-account AI features ─────────────────

/// Safe projection of the global AI config sent to the frontend — never
/// includes the API key, only whether one is stored (`hasKey`).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AiConfigView {
    enabled: bool,
    base_url: String,
    has_key: bool,
    classify_model: String,
    draft_model: String,
    max_tokens: i32,
    temperature: f64,
    decision_base_url: String,
    has_decision_key: bool,
    decision_model: String,
}

#[tauri::command]
fn get_ai_config(state: tauri::State<'_, AppState>) -> Result<AiConfigView, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let cfg = ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?;
    Ok(AiConfigView {
        enabled: cfg.enabled,
        base_url: cfg.base_url,
        has_key: !cfg.api_key.is_empty(),
        classify_model: cfg.classify_model,
        draft_model: cfg.draft_model,
        max_tokens: cfg.max_tokens,
        temperature: cfg.temperature,
        has_decision_key: !cfg.decision_api_key.is_empty(),
        decision_base_url: cfg.decision_base_url,
        decision_model: cfg.decision_model,
    })
}

#[tauri::command]
fn set_ai_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    config: ai_config::AiConfig,
) -> Result<(), String> {
    let (has_key, has_decision_key) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        ai_config::save_ai_config(&conn, &config).map_err(|e| e.to_string())?;
        let stored = ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?;
        (!stored.api_key.is_empty(), !stored.decision_api_key.is_empty())
    };
    let seq = state.next_seq();
    events::emit_settings_ai_config_changed(&app, events::SettingsAiConfigChangedEvent {
        enabled: config.enabled,
        base_url: config.base_url.clone(),
        has_key,
        classify_model: config.classify_model.clone(),
        draft_model: config.draft_model.clone(),
        max_tokens: config.max_tokens,
        temperature: config.temperature,
        decision_base_url: config.decision_base_url.clone(),
        has_decision_key,
        decision_model: config.decision_model.clone(),
        seq,
    });
    Ok(())
}

/// Forget the decision model's key, which turns the decision model off.
#[tauri::command]
fn remove_decision_key(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let cfg = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("UPDATE ai_config SET decision_api_key_enc = '' WHERE id = 1", []).map_err(|e| e.to_string())?;
        ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?
    };
    let seq = state.next_seq();
    events::emit_settings_ai_config_changed(&app, events::SettingsAiConfigChangedEvent {
        enabled: cfg.enabled,
        has_key: !cfg.api_key.is_empty(),
        base_url: cfg.base_url,
        classify_model: cfg.classify_model,
        draft_model: cfg.draft_model,
        max_tokens: cfg.max_tokens,
        temperature: cfg.temperature,
        decision_base_url: cfg.decision_base_url,
        has_decision_key: false,
        decision_model: cfg.decision_model,
        seq,
    });
    Ok(())
}

/// Send a tiny prompt to verify the configured endpoint is reachable and returns a completion. A masked (empty)
/// key falls back to the stored one only while the host is unchanged.
#[tauri::command]
async fn test_ai_config(
    state: tauri::State<'_, AppState>,
    config: ai_config::AiConfig,
) -> Result<String, String> {
    let mut cfg = config;
    if cfg.api_key.is_empty() {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        cfg.api_key = ai_config::stored_keys_for(&conn, &cfg).map_err(|e| e.to_string())?.0;
    }
    let client = llm_client::HttpLlmClient::new(&cfg.base_url, &cfg.api_key)?;
    let messages = [
        llm_client::ChatMessage::system("You are a connectivity test. Reply with the single word: ok"),
        llm_client::ChatMessage::user("ping"),
    ];
    let opts = llm_client::ChatOptions {
        model: cfg.classify_model.clone(),
        max_tokens: 8,
        temperature: 0.0,
        json: false,
    };
    let reply = client.chat(&messages, &opts).await?;
    Ok(reply.trim().to_string())
}

/// Ask the decision model one trivial question to verify the endpoint answers
/// the `/systemone` protocol. Returns a one-line description of the answer. A
/// masked (empty) key falls back to the stored one, as in `test_ai_config`.
#[tauri::command]
async fn test_decision_config(
    state: tauri::State<'_, AppState>,
    config: ai_config::AiConfig,
) -> Result<String, String> {
    let mut cfg = config;
    if cfg.decision_api_key.is_empty() {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        cfg.decision_api_key = ai_config::stored_keys_for(&conn, &cfg).map_err(|e| e.to_string())?.1;
    }
    let client = decision_client::DecisionClient::new(cfg.decision_url(), &cfg.decision_api_key, &cfg.decision_model)?;
    let questions = std::collections::HashMap::from([(
        "greeting".to_string(),
        decision_client::Question::noul("Is `text` a greeting?", "A greeting.", "Not a greeting."),
    )]);
    let p = client.ask_nouls(&serde_json::json!({ "text": "Hello there!" }), &questions).await?;
    Ok(format!("P(greeting) = {:.2}", p.get("greeting").copied().unwrap_or_default()))
}

#[tauri::command]
fn get_account_ai_features(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<ai_config::AccountAiFeatures, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    ai_config::load_account_features(&conn, &account_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_account_ai_features(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    features: ai_config::AccountAiFeatures,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        ai_config::save_account_features(&conn, &account_id, &features).map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_settings_ai_features_changed(&app, events::SettingsAiFeaturesChangedEvent {
        account_id: account_id.clone(),
        junk_filter: features.junk_filter,
        priority_detect: features.priority_detect,
        external_access: features.external_access,
        reply_detect: features.reply_detect,
        seq,
    });
    Ok(())
}

/// Generate an AI reply draft for an email and emit `mail:draft-generated`, which opens a composer.
/// Awaited, so the caller can show errors and a loading state.
#[tauri::command]
async fn ai_draft_reply(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    instructions: Option<String>,
) -> Result<(), String> {
    let db = state.db.clone();
    ai_service::draft_reply(&db, &app, &account_id, &email_id, instructions).await.map(|_| ())
}

// ── Storage quota ───────────────────────────────────────
//
// App-wide: an optional quota caps total body bytes stored in the one SQLite
// DB. Without one, offline download runs until the disk floor.

const STORAGE_QUOTA_MIN_BYTES: u64 = 100 * 1024 * 1024; // 100 MB
const STORAGE_USED_OVERHEAD_NUM: u64 = 12; // pad body-byte sum by 20% to
const STORAGE_USED_OVERHEAD_DEN: u64 = 10; // approximate SQLite page overhead

fn offline_download_key(account_id: &str) -> String {
    format!("offline_download_{}", account_id)
}

/// Returns disk-free / total / current-app-usage / configured-quota, plus the
/// min/max bounds the UI should enforce on the quota slider. `maxQuotaBytes`
/// is `floor(freeBytes / 2)`. `canEnable` is true iff max >= min, i.e. at
/// least 200 MB free.
#[tauri::command]
fn get_storage_info(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    use fs4::available_space;

    let free_bytes = available_space(&state.storage_dir)
        .map_err(|e| format!("failed to read free disk space: {e}"))?;

    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let used_raw: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(octet_length(body)), 0) FROM emails",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let used_bytes = (used_raw.max(0) as u64)
        .saturating_mul(STORAGE_USED_OVERHEAD_NUM)
        / STORAGE_USED_OVERHEAD_DEN;

    let quota_bytes: Option<u64> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'storage_quota_bytes'",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .and_then(|s| s.parse::<u64>().ok());

    let max_quota_bytes = free_bytes / 2;
    let can_enable = max_quota_bytes >= STORAGE_QUOTA_MIN_BYTES;

    Ok(serde_json::json!({
        "freeBytes": free_bytes,
        "usedBytes": used_bytes,
        "quotaBytes": quota_bytes,
        "minQuotaBytes": STORAGE_QUOTA_MIN_BYTES,
        "maxQuotaBytes": max_quota_bytes,
        "canEnable": can_enable,
    }))
}

/// Set the app-wide storage quota in bytes. Pass 0 to clear it; offline
/// downloads then run without a limit.
///
/// Validation (when `bytes > 0`):
///   - `bytes >= STORAGE_QUOTA_MIN_BYTES` (100 MB)
///   - `bytes <= free_space / 2` re-read at call time (don't trust the UI)
#[tauri::command]
fn set_storage_quota(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    bytes: u64,
) -> Result<(), String> {
    use fs4::available_space;

    if bytes == 0 {
        {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM settings WHERE key = 'storage_quota_bytes'", [])
                .map_err(|e| e.to_string())?;
        }
        let seq = state.next_seq();
        events::emit_settings_storage_quota_changed(&app, None, seq);
        return Ok(());
    }

    if bytes < STORAGE_QUOTA_MIN_BYTES {
        return Err(format!(
            "Storage limit must be at least {} MB.",
            STORAGE_QUOTA_MIN_BYTES / 1024 / 1024
        ));
    }
    let free_bytes = available_space(&state.storage_dir)
        .map_err(|e| format!("failed to read free disk space: {e}"))?;
    let max_allowed = free_bytes / 2;
    if bytes > max_allowed {
        return Err(format!(
            "Storage limit may not exceed 50% of free disk space ({} MB available).",
            max_allowed / 1024 / 1024
        ));
    }

    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('storage_quota_bytes', ?1)",
            rusqlite::params![bytes.to_string()],
        )
        .map_err(|e| e.to_string())?;
    }

    let seq = state.next_seq();
    events::emit_settings_storage_quota_changed(&app, Some(bytes), seq);

    // A quota increase may revive workers that had previously paused or
    // exited because the old cap was hit. Respawn any enabled-but-inactive
    // accounts.
    restart_enabled_offline_workers(app, &state);
    Ok(())
}

/// Quick status snapshot for the per-account offline-download feature. Used
/// by the Mail view to decide whether free-text search is complete or only
/// covers subject/sender. Rows whose body is still `''` are pending; rows
/// marked `' '` (our missing-sentinel) and any non-empty body count as done.
#[tauri::command]
fn get_offline_download_status(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;

    let enabled: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            rusqlite::params![offline_download_key(&account_id)],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .map(|v| v == "1")
        .unwrap_or(false);

    // Counted per LOGIN, matching what the worker actually downloads: the body
    // cache is shared by every account on the login. Passing the account id
    // would report 0/0 for a mailbox account, whose mail is keyed to the login.
    let login_id = login::resolve(&conn, &account_id)
        .map(|l| l.as_str().to_string())
        .unwrap_or_else(|_| account_id.clone());

    // Only mail inside the download range counts.
    let since = offline_download::cutoff(&conn, &login_id).unwrap_or_default();
    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM emails WHERE account_id = ?1 AND date >= ?2",
            rusqlite::params![login_id, since],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let pending: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM emails WHERE account_id = ?1 AND body = '' AND date >= ?2",
            rusqlite::params![login_id, since],
            |row| row.get(0),
        )
        .unwrap_or(0);

    Ok(serde_json::json!({
        "enabled": enabled,
        "totalCount": total,
        "pendingCount": pending,
    }))
}

#[tauri::command]
fn get_account_offline_download(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<bool, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            rusqlite::params![offline_download_key(&account_id)],
            |row| row.get(0),
        )
        .ok();
    Ok(matches!(v.as_deref(), Some("1")))
}

/// Enable or disable offline download for one account. The
/// worker is spawned/cancelled synchronously with the setting change so the
/// UI can trust the state at rest.
#[tauri::command]
fn set_account_offline_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    enabled: bool,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![
                offline_download_key(&account_id),
                if enabled { "1" } else { "0" }
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    if enabled {
        start_offline_worker(app.clone(), &state, &account_id);
    } else {
        stop_offline_worker(&state, &account_id);
    }
    let seq = state.next_seq();
    events::emit_settings_offline_download_changed(&app, &account_id, enabled, seq);
    Ok(())
}

// ── Offline-download worker lifecycle ───────────────────

/// Spawn (or respawn) the worker for `account_id`'s **login**. If one is
/// already running for that login, cancel it first so a stale token doesn't
/// outlive the new worker.
///
/// The worker map is keyed by login id: bodies are cached once per login, so
/// two mailbox accounts sharing credentials must share ONE worker. Keying by
/// account spawned two loops downloading the same mailbox concurrently — twice
/// the traffic, and enough simultaneous IMAP connections to trip providers'
/// per-user connection caps (which then stalls everything else, including the
/// post-send Sent-folder append).
fn start_offline_worker(
    app: tauri::AppHandle,
    state: &tauri::State<'_, AppState>,
    account_id: &str,
) {
    let login_id = {
        let Ok(conn) = state.db.lock() else { return };
        match login::resolve(&conn, account_id) {
            Ok(l) => l.as_str().to_string(),
            // Pre-migration or unknown account: fall back to the id itself.
            Err(_) => account_id.to_string(),
        }
    };
    let token = tokio_util::sync::CancellationToken::new();
    {
        let mut workers = match state.offline_workers.lock() {
            Ok(w) => w,
            Err(_) => return,
        };
        if let Some(old) = workers.remove(&login_id) {
            old.cancel();
        }
        workers.insert(login_id.clone(), token.clone());
    }
    offline_download::spawn_worker(
        app,
        state.db.clone(),
        state.storage_dir.clone(),
        login_id,
        token,
    );
}

/// Stop the login's worker — but only when no *other* account on the same
/// login still has offline download enabled; the worker serves all of them.
fn stop_offline_worker(state: &tauri::State<'_, AppState>, account_id: &str) {
    let login_id = {
        let Ok(conn) = state.db.lock() else { return };
        let login_id = match login::resolve(&conn, account_id) {
            Ok(l) => l.as_str().to_string(),
            Err(_) => account_id.to_string(),
        };
        let lg = login::LoginId::new_unchecked(login_id.clone());
        let siblings = login::accounts_on(&conn, &lg).unwrap_or_default();
        let another_enabled = siblings.iter().filter(|id| id.as_str() != account_id).any(|id| {
            conn.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                rusqlite::params![offline_download_key(id)],
                |row| row.get::<_, String>(0),
            )
            .map(|v| v == "1")
            .unwrap_or(false)
        });
        if another_enabled {
            log::info!(
                "offline worker for login {} kept alive: another account on this login still has offline download enabled",
                login_id
            );
            return;
        }
        login_id
    };
    let Ok(mut workers) = state.offline_workers.lock() else { return };
    if let Some(tok) = workers.remove(&login_id) {
        tok.cancel();
    }
}

/// Respawn workers for every account whose `offline_download_*` setting is
/// "1". Called after a quota change, since quota increases may revive a
/// worker that previously paused at the old cap.
fn restart_enabled_offline_workers(app: tauri::AppHandle, state: &tauri::State<'_, AppState>) {
    let ids = {
        let Ok(conn) = state.db.lock() else { return };
        let mut stmt = match conn.prepare(
            "SELECT SUBSTR(key, LENGTH('offline_download_') + 1) FROM settings
               WHERE key LIKE 'offline_download_%' AND value = '1'",
        ) {
            Ok(s) => s,
            Err(_) => return,
        };
        let rows = stmt.query_map([], |row| row.get::<_, String>(0));
        match rows {
            Ok(r) => r.flatten().collect::<Vec<_>>(),
            Err(_) => return,
        }
    };
    for id in ids {
        start_offline_worker(app.clone(), state, &id);
    }
}

/// Startup-time resume: read enabled accounts from the DB and spawn workers
/// for them. Unlike `restart_enabled_offline_workers` this doesn't use
/// `AppState` (it hasn't been managed yet by the time setup hooks run — we
/// take the same ingredients directly).
fn resume_offline_workers(
    app: tauri::AppHandle,
    db: Arc<Mutex<Connection>>,
    storage_dir: std::path::PathBuf,
) {
    let Ok(conn) = db.lock() else { return };

    let ids: Vec<String> = {
        let Ok(mut stmt) = conn.prepare(
            "SELECT SUBSTR(key, LENGTH('offline_download_') + 1) FROM settings
               WHERE key LIKE 'offline_download_%' AND value = '1'",
        ) else { return };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else { return };
        rows.flatten().collect()
    };
    // Toggles are per account, workers are per LOGIN (shared body cache). Two
    // mailboxes sharing credentials must resume ONE worker, not two racing
    // loops over the same server mailbox.
    let ids: Vec<String> = {
        let mut seen = std::collections::HashSet::new();
        ids.into_iter()
            .map(|id| match login::resolve(&conn, &id) {
                Ok(l) => l.as_str().to_string(),
                Err(_) => id,
            })
            .filter(|login_id| seen.insert(login_id.clone()))
            .collect()
    };
    drop(conn);

    // The workers we spawn here need a cancellation token that we should
    // also register in AppState once it's available. Since setup runs before
    // `app.manage(...)`, the simplest ordering is: manage AppState first,
    // then call this function with access to AppState. To keep the call site
    // simple we look it up via State<'_, AppState>.
    let state = match app.try_state::<AppState>() {
        Some(s) => s,
        None => {
            log::warn!("resume_offline_workers: AppState not yet managed");
            return;
        }
    };
    for id in ids {
        let token = tokio_util::sync::CancellationToken::new();
        if let Ok(mut workers) = state.offline_workers.lock() {
            workers.insert(id.clone(), token.clone());
        }
        offline_download::spawn_worker(
            app.clone(),
            db.clone(),
            storage_dir.clone(),
            id,
            token,
        );
    }
}

/// Hydrate a single Account row by id (folders + emails + calendar +
/// contacts). Mirrors the per-row work `get_all_accounts` does.
fn load_account(conn: &Connection, id: &str) -> Option<Account> {
    conn.query_row(
        "SELECT id, name, email, initials, color, avatar_url, alias FROM accounts WHERE id = ?1",
        rusqlite::params![id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        },
    )
    .ok()
    .and_then(|(id, name, email, initials, color, avatar_url, alias_raw)| {
        let view = login::view_of(conn, &id).ok()?;
        Some(Account {
            id: id.clone(),
            name,
            email,
            initials,
            color,
            avatar_url,
            alias: alias_raw.filter(|s| !s.is_empty()),
            login_id: view.login.to_string(),
            is_mailbox: view.mailbox.is_some(),
            folders: query_folders(conn, &view.login),
            emails: query_emails(conn, &view),
            calendar_events: query_events(conn, &view),
            calendar_categories: query_cal_categories(conn, &view),
            contacts: query_contacts(conn, &view),
        })
    })
}

fn load_dav_users(conn: &Connection) -> Vec<(String, String)> {
    let Ok(mut stmt) = conn.prepare("SELECT email, account_id FROM dav_server_users ORDER BY email") else {
        return Vec::new();
    };
    stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
}

#[tauri::command]
fn update_account(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    email: String,
    initials: String,
    color: String,
    avatar_url: Option<String>,
    alias: Option<String>,
) -> Result<(), String> {
    let account = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE accounts SET name=?2, email=?3, initials=?4, color=?5, avatar_url=?6, alias=?7 WHERE id=?1",
            rusqlite::params![id, name, email, initials, color, avatar_url, alias.unwrap_or_default()],
        )
        .map_err(|e| e.to_string())?;
        load_account(&conn, &id)
    };
    if let Some(account) = account {
        let seq = state.next_seq();
        events::emit_settings_account_upserted(&app, events::SettingsAccountUpsertedEvent {
            requested_id: id,
            account,
            seq,
        });
    }
    Ok(())
}

/// Turn an account's mailbox filter on or off.
///
/// Cheap by construction: the filter is applied when mail is *read*, so this
/// writes one flag — nothing re-syncs and no data is re-partitioned.
///
/// It does change what this account's **siblings** show, though. Mail that no
/// mailbox on the login claims appears in all of them (so nothing silently
/// vanishes), and this account claiming an address takes that mail out of the
/// others' fail-open set. So the echo fans out to every account on the login;
/// echoing only the toggled one would leave the siblings rendering stale lists.
#[tauri::command]
fn set_account_is_mailbox(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    is_mailbox: bool,
) -> Result<(), String> {
    let affected = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE accounts SET is_mailbox = ?2 WHERE id = ?1",
            rusqlite::params![account_id, is_mailbox as i32],
        )
        .map_err(|e| e.to_string())?;

        let lg = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let siblings = login::accounts_on(&conn, &lg).map_err(|e| e.to_string())?;
        siblings.iter().filter_map(|id| load_account(&conn, id)).collect::<Vec<_>>()
    };

    for account in affected {
        let seq = state.next_seq();
        events::emit_settings_account_upserted(&app, events::SettingsAccountUpsertedEvent {
            requested_id: account.id.clone(),
            account,
            seq,
        });
    }
    Ok(())
}

/// One assignable CalDAV/CardDAV collection on an account's login.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AssignableCollection {
    pub url: String,
    pub display_name: String,
    /// Whether this mailbox is scoped to it. When an account has assigned
    /// nothing, everything reads as unassigned and it sees them all.
    pub assigned: bool,
}

/// Every collection on the account's login, flagged with whether this account
/// is scoped to it. Unfiltered on purpose — you can't assign what you can't see.
#[tauri::command]
fn get_account_collections(
    state: tauri::State<'_, AppState>,
    account_id: String,
    kind: String,
) -> Result<Vec<AssignableCollection>, String> {
    if kind != "caldav" && kind != "carddav" {
        return Err(format!("unknown collection kind '{}'", kind));
    }
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let lg = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;

    let table = if kind == "caldav" { "caldav_collection_state" } else { "carddav_collection_state" };
    let sql = format!(
        "SELECT cs.collection_url, cs.display_name,
                EXISTS (SELECT 1 FROM account_collections ac
                        WHERE ac.account_id = ?2 AND ac.kind = ?3
                          AND ac.collection_url = cs.collection_url)
         FROM {} cs WHERE cs.account_id = ?1 ORDER BY cs.rowid",
        table
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![lg.as_str(), account_id, kind], |row| {
            Ok(AssignableCollection {
                url: row.get(0)?,
                display_name: row.get(1)?,
                assigned: row.get::<_, i32>(2)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Scope a mailbox to a collection, or unscope it.
///
/// Assignment is per **account**, not per login — that is the whole point, and
/// it's why `account_collections.account_id` is a real account id rather than a
/// login id like most `account_id` columns.
#[tauri::command]
fn set_account_collection(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    kind: String,
    collection_url: String,
    assigned: bool,
) -> Result<(), String> {
    if kind != "caldav" && kind != "carddav" {
        return Err(format!("unknown collection kind '{}'", kind));
    }
    let account = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        if assigned {
            conn.execute(
                "INSERT OR IGNORE INTO account_collections (account_id, kind, collection_url)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![account_id, kind, collection_url],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "DELETE FROM account_collections
                 WHERE account_id = ?1 AND kind = ?2 AND collection_url = ?3",
                rusqlite::params![account_id, kind, collection_url],
            )
            .map_err(|e| e.to_string())?;
        }
        load_account(&conn, &account_id)
    };

    if let Some(account) = account {
        let seq = state.next_seq();
        events::emit_settings_account_upserted(&app, events::SettingsAccountUpsertedEvent {
            requested_id: account_id,
            account,
            seq,
        });
    }
    Ok(())
}

/// The other accounts sharing this account's login, so the UI can warn that
/// credentials are shared before an edit writes through to all of them.
#[tauri::command]
fn get_login_siblings(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let lg = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
    let ids = login::accounts_on(&conn, &lg).map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for id in ids.iter().filter(|i| **i != account_id) {
        if let Ok(email) = conn.query_row(
            "SELECT email FROM accounts WHERE id = ?1",
            rusqlite::params![id],
            |r| r.get::<_, String>(0),
        ) {
            out.push(email);
        }
    }
    Ok(out)
}

#[tauri::command]
fn add_account(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    email: String,
    initials: String,
    color: String,
    avatar_url: Option<String>,
    alias: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let next_position: i64 = conn
        .query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM accounts", [], |r| r.get(0))
        .unwrap_or(1);

    // A new account starts on a private login of its own, id-matched to the
    // account so the data it syncs keys to the same value either way. If the
    // user later enters credentials that match an existing login,
    // `save_mail_settings` merges it in and drops this one.
    conn.execute(
        "INSERT OR IGNORE INTO logins (id, created_at) VALUES (?1, datetime('now'))",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;

    conn.execute(
        "INSERT INTO accounts (id, name, email, initials, color, avatar_url, alias, position, login_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?1)",
        rusqlite::params![id, name, email, initials, color, avatar_url, alias.unwrap_or_default(), next_position],
    )
    .map_err(|e| e.to_string())?;

    insert_login_defaults(&conn, &id)?;

    let account = load_account(&conn, &id);
    drop(conn);
    if let Some(account) = account {
        let seq = state.next_seq();
        events::emit_settings_account_upserted(&app, events::SettingsAccountUpsertedEvent {
            requested_id: id,
            account,
            seq,
        });
    }
    Ok(())
}

/// The default folders and the one local calendar a new login starts with.
pub(crate) fn insert_login_defaults(conn: &Connection, login_id: &str) -> Result<(), String> {
    let default_folders = vec![
        ("inbox", "Inbox", "inbox", 1),
        ("sent", "Sent Items", "sent", 1),
        ("drafts", "Drafts", "drafts", 0),
        ("archive", "Archive", "archive", 0),
        ("deleted", "Deleted Items", "trash", 0),
        ("junk", "Junk Email", "junk", 0),
    ];
    for (fid, fname, ficon, ffav) in default_folders {
        conn.execute(
            "INSERT INTO folders (id, account_id, name, icon, is_favorite) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![fid, login_id, fname, ficon, ffav],
        )
        .map_err(|e| e.to_string())?;
    }

    // One local calendar until CalDAV supplies the server's own.
    db::insert_local_calendar(conn, login_id).map_err(|e| e.to_string())?;
    Ok(())
}

/// Remove an account (a *view*). Its login's data only goes with it when no
/// other account is still a view onto that login — otherwise the siblings
/// would lose the mail they share.
#[tauri::command]
fn delete_account(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    {
        let mut conn = state.db.lock().map_err(|e| e.to_string())?;
        let settings = login::resolve(&conn, &id).ok().and_then(|lg| sync_state::load_mail_settings(&conn, &lg).ok().flatten());
        remove_account_rows(&mut conn, &id)?;
        if let Some(s) = settings {
            warm_imap::close(&s);
        }
    }
    let seq = state.next_seq();
    events::emit_settings_account_removed(&app, &id, seq);
    Ok(())
}

pub(crate) fn remove_account_rows(conn: &mut Connection, id: &str) -> Result<(), String> {
    {
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let lg = login::resolve(&tx, &id).map_err(|e| e.to_string())?;
        let heir = login::heir_for(&tx, &lg, &id).map_err(|e| e.to_string())?;

        match heir {
            // Siblings remain — their data must survive.
            Some(heir) => {
                // If this account anchors the login, hand the data over BEFORE
                // deleting its row. Foreign keys are ON app-wide, so the
                // cascade from `accounts` would otherwise take every email on
                // the login with it — and any row left pointing at a deleted
                // account would fail the FK check on the next sync insert.
                // After repointing, nothing login-scoped references this id and
                // the cascade can only reach account-scoped rows, which is
                // exactly what should go.
                if lg.as_str() == id {
                    login::repoint(&tx, &lg, &login::LoginId::new_unchecked(heir.clone()))
                        .map_err(|e| e.to_string())?;
                    log::info!("login {} re-anchored on {} before removing {}", lg, heir, id);
                }
                tx.execute("DELETE FROM accounts WHERE id = ?1", rusqlite::params![id])
                    .map_err(|e| e.to_string())?;
            }
            // Last account on the login — the data goes with it. login.id == id
            // here, so the cascade reaches every login-scoped table for us.
            None => {
                tx.execute("DELETE FROM logins WHERE id = ?1", rusqlite::params![lg.as_str()]).ok();
                tx.execute("DELETE FROM accounts WHERE id = ?1", rusqlite::params![id])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Persist a new ordering for accounts. `ordered_ids` is the full list of
/// account ids in the desired display order; positions are written as 1..N.
#[tauri::command]
fn set_account_positions(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    ordered_ids: Vec<String>,
) -> Result<(), String> {
    {
        let mut conn = state.db.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for (idx, id) in ordered_ids.iter().enumerate() {
            tx.execute(
                "UPDATE accounts SET position = ?1 WHERE id = ?2",
                rusqlite::params![(idx as i64) + 1, id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_settings_accounts_reordered(&app, ordered_ids, seq);
    Ok(())
}

#[tauri::command]
fn update_email_read(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    is_read: bool,
) -> Result<(), String> {
    update_email_flag(app, &state, account_id, email_id, is_read, async_imap::types::Flag::Seen, "is_read", "read", None)
}

#[tauri::command]
fn update_email_starred(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    is_starred: bool,
) -> Result<(), String> {
    update_email_flag(app, &state, account_id, email_id, is_starred, async_imap::types::Flag::Flagged, "is_starred", "starred", None)
}

/// The flag state the server reports, written so a re-sync never loses or flips it: \Flagged flags and clears a
/// completion, $Completed completes, and a completion the server cannot hold (no keywords) stays as stored.
fn sync_flag_state(conn: &Connection, email_id: &str, flagged: bool, completed: bool) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE emails SET is_starred = ?2, is_completed = CASE WHEN ?2 THEN 0 WHEN ?3 THEN 1 ELSE is_completed END WHERE id = ?1",
        rusqlite::params![email_id, flagged, completed],
    )
}

/// The flag of one message, as in Outlook: 'none', 'flagged' (\Flagged, the Gmail star) or 'completed' ($Completed
/// where the server takes keywords, else kept here). The row changes at once; a refusal on the server puts it back,
/// and the echoes carry the state that holds.
#[tauri::command]
fn set_email_flag_state(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    flag_state: String,
) -> Result<(), String> {
    let (flagged, completed) = (flag_state == "flagged", flag_state == "completed");
    let write = |conn: &Connection, id: &str, f: bool, c: bool| {
        conn.execute("UPDATE emails SET is_starred = ?2, is_completed = ?3 WHERE id = ?1", rusqlite::params![id, f, c])
    };
    let (prev, uid_folder, settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let prev: (bool, bool) = conn
            .query_row("SELECT is_starred, is_completed FROM emails WHERE id = ?1", [&email_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?;
        write(&conn, &email_id, flagged, completed).map_err(|e| e.to_string())?;
        let uid_folder: Option<(u32, String)> = conn
            .query_row("SELECT uid, folder FROM imap_uid_map WHERE email_id = ?1", [&email_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        (prev, uid_folder, settings)
    };
    let seq = state.next_seq();
    let db_arc = state.db.clone();
    tauri::async_runtime::spawn(async move {
        let (mut f, mut c) = (flagged, completed);
        if let (Some((uid, folder)), Some(settings)) = (uid_folder, settings) {
            if let Err(e) = imap_client::store_flag_state(&settings, &folder, uid, flagged, completed).await {
                log::error!("IMAP flag state failed for UID {}: {}", uid, e);
                (f, c) = prev;
                if let Ok(conn) = db_arc.lock() {
                    let _ = write(&conn, &email_id, f, c);
                }
            }
        }
        events::emit_email_flag_changed(&app, &account_id, &email_id, "completed", c, seq);
        events::emit_email_flag_changed(&app, &account_id, &email_id, "starred", f, seq);
    });
    Ok(())
}

#[tauri::command]
fn update_email_replied(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    is_replied: bool,
) -> Result<(), String> {
    // A rollback restores the earlier replied_at, so "Replied 3 days ago" survives a refused flag.
    let prev_replied_at: Option<String> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT replied_at FROM emails WHERE id = ?1", rusqlite::params![email_id], |row| row.get(0))
            .ok()
            .flatten()
    };
    let now = is_replied.then(|| chrono::Utc::now().to_rfc3339());
    let replied_at = Some((now, prev_replied_at));
    update_email_flag(app, &state, account_id, email_id, is_replied, async_imap::types::Flag::Answered, "is_replied", "replied", replied_at)
}

/// One flag of one message: the local row at once, then the server in the background. A refusal on the server puts
/// the row back and the echo carries the value that holds. `replied_at` is (value now, value on rollback).
#[allow(clippy::too_many_arguments)]
fn update_email_flag(
    app: tauri::AppHandle,
    state: &AppState,
    account_id: String,
    email_id: String,
    on: bool,
    flag: async_imap::types::Flag<'static>,
    column: &'static str,
    field: &'static str,
    replied_at: Option<(Option<String>, Option<String>)>,
) -> Result<(), String> {
    let write = move |conn: &Connection, id: &str, value: bool, at: Option<&Option<String>>| match at {
        Some(at) => conn.execute(
            &format!("UPDATE emails SET {column} = ?2, replied_at = ?3 WHERE id = ?1"),
            rusqlite::params![id, value as i32, at],
        ),
        None => conn.execute(&format!("UPDATE emails SET {column} = ?2 WHERE id = ?1"), rusqlite::params![id, value as i32]),
    };
    let (uid, folder, settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        write(&conn, &email_id, on, replied_at.as_ref().map(|(now, _)| now)).map_err(|e| e.to_string())?;
        let uid_folder: Option<(u32, String)> = conn.query_row(
            "SELECT m.uid, m.folder FROM imap_uid_map m WHERE m.email_id = ?1",
            rusqlite::params![email_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).ok();
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        (uid_folder.as_ref().map(|(u, _)| *u), uid_folder.map(|(_, f)| f), settings)
    };

    // The seq is stamped now so the echo carries it however long the server takes.
    let seq = state.next_seq();
    let db_arc = state.db.clone();
    tauri::async_runtime::spawn(async move {
        let mut applied = on;
        if let (Some(uid), Some(folder), Some(settings)) = (uid, folder, settings) {
            if let Err(e) = imap_client::store_flag(&settings, &folder, uid, flag, on).await {
                log::error!("IMAP {} sync failed for UID {}: {}", field, uid, e);
                applied = !on;
                if let Ok(conn) = db_arc.lock() {
                    let _ = write(&conn, &email_id, applied, replied_at.as_ref().map(|(_, prev)| prev));
                }
            }
        }
        events::emit_email_flag_changed(&app, &account_id, &email_id, field, applied, seq);
    });
    Ok(())
}

#[tauri::command]
fn update_email_pinned(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    email_id: String,
    is_pinned: bool,
) -> Result<(), String> {
    let account_id: Option<String> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE emails SET is_pinned = ?2 WHERE id = ?1",
            rusqlite::params![email_id, is_pinned as i32],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT account_id FROM emails WHERE id = ?1",
            rusqlite::params![email_id],
            |row| row.get(0),
        ).ok()
    };
    let seq = state.next_seq();
    if let Some(account_id) = account_id {
        events::emit_email_flag_changed(&app, &account_id, &email_id, "pinned", is_pinned, seq);
    }
    Ok(())
}

#[tauri::command]
fn update_email_focused(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    email_id: String,
    is_focused: bool,
) -> Result<(), String> {
    let account_id: Option<String> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE emails SET is_focused = ?2, is_focused_manual = 1, focus_source = 'manual' WHERE id = ?1",
            rusqlite::params![email_id, is_focused as i32],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT account_id FROM emails WHERE id = ?1",
            rusqlite::params![email_id],
            |row| row.get(0),
        ).ok()
    };
    let seq = state.next_seq();
    if let Some(account_id) = account_id {
        events::emit_email_flag_changed(&app, &account_id, &email_id, "focused", is_focused, seq);
    }
    Ok(())
}

/// Re-sort the login's Inbox and tell the views which messages changed bucket.
fn resort_inbox(app: &tauri::AppHandle, state: &AppState, conn: &Connection, account_id: &str, login_id: &str) {
    match sorting::sort_inbox(conn, login_id) {
        Ok(changed) => {
            for (id, value) in changed {
                events::emit_email_flag_changed(app, account_id, &id, "focused", value, state.next_seq());
            }
        }
        Err(e) => log::warn!("inbox sort [{}] failed: {}", login_id, e),
    }
}

/// Remember a Move to Priority/Regular, Junk or Not junk as a rule for each sender, and log it as a
/// correction. Returns what undoes it.
#[tauri::command]
fn record_sender_choice(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    senders: Vec<String>,
    choice: String,
) -> Result<Vec<sorting::ChoiceUndo>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?.to_string();
    let undo = sorting::record_choice(&conn, &login, &senders, &choice)?;
    if choice == "priority" || choice == "regular" {
        resort_inbox(&app, &state, &conn, &account_id, &login);
    }
    Ok(undo)
}

#[tauri::command]
fn undo_sender_choice(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    undo: Vec<sorting::ChoiceUndo>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?.to_string();
    sorting::undo_choice(&conn, &login, &undo)?;
    resort_inbox(&app, &state, &conn, &account_id, &login);
    Ok(())
}

#[tauri::command]
fn list_sender_rules(state: tauri::State<'_, AppState>) -> Result<Vec<sorting::SenderRule>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sorting::list_rules(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_sender_rule(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sorting::remove_rule(&conn, &id).map_err(|e| e.to_string())
}

// ── Mail rules ──────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MailRulesView {
    rules: Vec<mail_rules::MailRule>,
    /// AI is configured and on: rules in plain words and suggestions are offered.
    ai_available: bool,
}

#[tauri::command]
fn list_mail_rules(state: tauri::State<'_, AppState>) -> Result<MailRulesView, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let cfg = ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?;
    Ok(MailRulesView { rules: mail_rules::list(&conn).map_err(|e| e.to_string())?, ai_available: mail_rules::ai_available(&cfg) })
}

#[tauri::command]
fn save_mail_rule(state: tauri::State<'_, AppState>, rule: mail_rules::MailRule) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    mail_rules::save(&conn, &rule)
}

#[tauri::command]
fn remove_mail_rule(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    mail_rules::remove(&conn, &id).map_err(|e| e.to_string())
}

#[tauri::command]
fn reorder_mail_rules(state: tauri::State<'_, AppState>, ids: Vec<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    mail_rules::reorder(&conn, &ids).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_mail_rule_enabled(state: tauri::State<'_, AppState>, id: String, enabled: bool) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    mail_rules::set_enabled(&conn, &id, enabled).map_err(|e| e.to_string())
}

fn all_account_ids(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn.prepare("SELECT id FROM accounts").map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())
}

/// The Inbox messages a saved rule would move now, as message ids. Nothing moves.
#[tauri::command]
async fn preview_mail_rule(state: tauri::State<'_, AppState>, id: String) -> Result<Vec<String>, String> {
    let (rule, accounts) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let rule = mail_rules::list(&conn).map_err(|e| e.to_string())?.into_iter().find(|r| r.id == id).ok_or("rule not found")?;
        (rule, all_account_ids(&conn)?)
    };
    Ok(mail_rules::find(&state.db, &rule, &accounts).await?.into_iter().map(|(_, m)| m).collect())
}

/// Run a saved rule now on the messages its preview counted. Returns how many messages moved.
#[tauri::command]
async fn run_mail_rule(app: tauri::AppHandle, state: tauri::State<'_, AppState>, id: String, email_ids: Vec<String>) -> Result<usize, String> {
    let accounts = all_account_ids(&*state.db.lock().map_err(|e| e.to_string())?)?;
    mail_rules::run_now(&state.db, &app, &id, &accounts, &email_ids).await
}

/// A rule to suggest after repeated hand moves, when AI is configured.
#[tauri::command]
fn mail_rule_suggestion(state: tauri::State<'_, AppState>, account_id: String) -> Result<Option<mail_rules::Suggestion>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    if !mail_rules::ai_available(&ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?) {
        return Ok(None);
    }
    mail_rules::suggestion(&conn, &account_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn dismiss_mail_rule_suggestion(state: tauri::State<'_, AppState>, account_id: String, sender: String, folder: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    mail_rules::dismiss(&conn, &account_id, &sender, &folder).map_err(|e| e.to_string())
}

/// An event the AI service finds in an opened message, read once per message (calendar_suggest.rs).
#[tauri::command]
async fn calendar_suggestion(state: tauri::State<'_, AppState>, account_id: String, email_id: String) -> Result<Option<calendar_suggest::Suggestion>, String> {
    calendar_suggest::suggestion(&state.db, &account_id, &email_id, || async {
        pdf_texts(&state, &account_id, &email_id).await.unwrap_or_else(|e| {
            log::warn!("calendar suggestion: PDFs of {} not read: {}", email_id, e);
            Vec::new()
        })
    })
    .await
}

/// PDFs larger than this are not read.
const MAX_PDF_BYTES: i64 = 5 * 1024 * 1024;

/// The text of a message's PDF attachments as (file name, text), fetched on demand.
async fn pdf_texts(state: &tauri::State<'_, AppState>, account_id: &str, email_id: &str) -> Result<Vec<(String, String)>, String> {
    let pdfs: Vec<(i64, String)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT idx, filename FROM email_attachments WHERE email_id = ?1 AND (lower(filename) LIKE '%.pdf' OR mime_type = 'application/pdf') AND size <= ?2 LIMIT 5")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map(rusqlite::params![email_id, MAX_PDF_BYTES], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?;
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut documents = Vec::new();
    for (idx, name) in pdfs {
        let (_, bytes) = load_attachment_bytes(state, account_id, email_id, idx.max(0) as usize).await?;
        // Untrusted files: a parser failure or panic only loses that document.
        match tauri::async_runtime::spawn_blocking(move || pdf_extract::extract_text_from_mem(&bytes).ok()).await.ok().flatten() {
            Some(text) => documents.push((name, text)),
            None => log::warn!("calendar: a PDF of {} could not be read", email_id),
        }
    }
    Ok(documents)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageRef {
    account_id: String,
    email_id: String,
}

/// One event from the selected messages and their PDFs, by the AI service, on the user's command.
/// Bodies and attachments not stored yet are fetched. Nothing is saved.
#[tauri::command]
async fn calendar_from_messages(app: tauri::AppHandle, messages: Vec<MessageRef>) -> Result<calendar_suggest::Suggestion, String> {
    const MAX_MESSAGES: usize = 10;
    if messages.len() > MAX_MESSAGES {
        return Err(format!("Select at most {MAX_MESSAGES} messages."));
    }
    let state = app.state::<AppState>();
    let mut sources = Vec::new();
    for m in &messages {
        let fetched = fetch_email_body(app.clone(), app.state::<AppState>(), m.account_id.clone(), m.email_id.clone()).await?;
        let body = fetched.get("body").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let (date, from, subject): (String, String, String) = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            conn.query_row("SELECT date, from_email, subject FROM emails WHERE id = ?1", [&m.email_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| e.to_string())?
        };
        let documents = pdf_texts(&state, &m.account_id, &m.email_id).await?;
        sources.push(calendar_suggest::Source { date, from, subject, body, documents });
    }
    let account_id = messages.first().map(|m| m.account_id.as_str()).unwrap_or_default();
    calendar_suggest::from_messages(&state.db, account_id, &sources).await
}

/// Link a mail and its tickets to an event; returns the title with the mail's references appended.
#[tauri::command]
fn link_mail_to_event(state: tauri::State<'_, AppState>, event_id: String, account_id: String, email_id: String, title: String) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    calendar_suggest::link(&conn, &event_id, &account_id, &email_id, &title)
}

#[tauri::command]
fn event_linked_mail(state: tauri::State<'_, AppState>, event_id: String) -> Result<Vec<calendar_suggest::LinkedMail>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    calendar_suggest::linked_mail(&conn, &event_id)
}

#[tauri::command]
fn ai_overview(state: tauri::State<'_, AppState>) -> Result<sorting::AiOverview, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sorting::overview(&conn).map_err(|e| e.to_string())
}

// ── Server settings commands ────────────────────────────

#[tauri::command]
/// Save incoming/outgoing server settings for the account's **login**.
///
/// Credentials belong to the login, not the account, so this writes through to
/// every account sharing it — the UI warns when more than one does.
///
/// If the saved credentials turn out to match a *different* login, the account
/// is merged onto that login rather than syncing a second copy of the same
/// server account. That is how a mailbox gets added: create an account for
/// `engineering@`, enter the same credentials as `takashi@`, and it attaches.
fn save_mail_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    settings: sync_state::MailServerSettings,
) -> Result<(), String> {
    // The stored row carries the IDLE support the form does not send.
    let settings = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        sync_state::save_mail_settings(&conn, &login, &settings).map_err(|e| e.to_string())?;

        let (attached, moved) = login::attach_to_matching(&conn, &account_id, &settings)
            .map_err(|e| e.to_string())?;
        if moved {
            log::info!(
                "account {} attached to existing login {} — sharing its synced data",
                account_id, attached
            );
        }
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        sync_state::load_mail_settings(&conn, &login).map_err(|e| e.to_string())?.unwrap_or(settings)
    };
    inbox_idle::watch(&app, &account_id)?;
    let seq = state.next_seq();
    events::emit_settings_mail_server_saved(&app, events::SettingsMailServerSavedEvent {
        account_id,
        settings,
        seq,
    });
    Ok(())
}

#[tauri::command]
fn load_mail_settings(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Option<sync_state::MailServerSettings>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
    sync_state::load_mail_settings(&conn, &login).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_caldav_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    settings: sync_state::DavSettings,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        sync_state::save_caldav_settings(&conn, &login, &settings).map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_settings_caldav_saved(&app, events::SettingsDavSavedEvent {
        account_id,
        settings,
        seq,
    });
    Ok(())
}

#[tauri::command]
fn load_caldav_settings(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Option<sync_state::DavSettings>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
    sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_carddav_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    settings: sync_state::DavSettings,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        sync_state::save_carddav_settings(&conn, &login, &settings).map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_settings_carddav_saved(&app, events::SettingsDavSavedEvent {
        account_id,
        settings,
        seq,
    });
    Ok(())
}

#[tauri::command]
fn load_carddav_settings(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Option<sync_state::DavSettings>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
    sync_state::load_carddav_settings(&conn, &login).map_err(|e| e.to_string())
}

// ── IMAP sync command ───────────────────────────────────

/// Sync result returned to the frontend.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct MailSyncResult {
    new_count: usize,
    deleted_count: usize,
    flag_updates: usize,
    errors: Vec<String>,
}

/// Write a fetched envelope's In-Reply-To, References, Thread-Index and List-Unsubscribe
/// onto a stored row. An envelope without them leaves the row as it is.
fn store_thread_headers(conn: &rusqlite::Connection, email_id: &str, env: &imap_client::EnvelopeInfo) {
    if !env.list_unsubscribe.is_empty() {
        conn.execute(
            "UPDATE emails SET list_unsubscribe = ?1, list_unsubscribe_post = ?2 WHERE id = ?3",
            rusqlite::params![env.list_unsubscribe, env.list_unsubscribe_post as i32, email_id],
        )
        .ok();
    }
    if env.in_reply_to.is_empty() && env.references.is_empty() && env.thread_index.is_empty() {
        return;
    }
    conn.execute(
        "UPDATE emails SET in_reply_to = ?1, thread_refs = ?2, thread_index = ?3 WHERE id = ?4",
        rusqlite::params![env.in_reply_to, env.references, env.thread_index, email_id],
    )
    .ok();
}

/// Replace the label set for `email_id` with `labels`, then apply Gmail's
/// category labels to `is_focused` (Priority bucketing). User-pinned focus
/// (`is_focused_manual = 1`) is never overridden.
fn apply_email_labels(
    conn: &rusqlite::Connection,
    account_id: &str,
    email_id: &str,
    labels: &[String],
) {
    // Replace the per-message label set. Cheap on small label counts.
    conn.execute(
        "DELETE FROM email_labels WHERE email_id = ?1",
        rusqlite::params![email_id],
    ).ok();
    for label in labels {
        if label.is_empty() { continue; }
        conn.execute(
            "INSERT OR IGNORE INTO email_labels (account_id, email_id, label) VALUES (?1, ?2, ?3)",
            rusqlite::params![account_id, email_id, label],
        ).ok();
    }

    // Priority/Regular is applied centrally by the post-sync reclassifier
    // (see `sync_mail`), which reads the now-populated email_labels rows and
    // combines them with the sender heuristic. Doing it here too would race
    // with that sweep.
}

#[tauri::command]
async fn sync_mail(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    // Sync this local folder alone (the Inbox on an IDLE wake); every folder when absent.
    folder: Option<String>,
) -> Result<MailSyncResult, String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();

    // Sync is per-LOGIN, not per-account. Several accounts can be views onto
    // one set of credentials; their mail is fetched once and stored once.
    //
    // `account_id` is deliberately rebound to the login id for the whole body
    // below, because that is the value every `account_id` COLUMN in storage
    // holds (see the db module header). Rebinding once, rather than renaming
    // ~40 uses, means a missed one is impossible — and a missed one would be
    // invisible in testing, since login.id == account.id for any unshared
    // login. The requesting account survives as `event_account_id`, which the
    // echoes below use.
    let account_id: String = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        login::resolve(&conn, &account_id)
            .map_err(|e| e.to_string())?
            .to_string()
    };

    // Collapse a concurrent second pass over the same login. The frontend
    // already loops unique logins, which handles the sequential case; this
    // covers stragglers like fireSyncMail and a manual refresh landing at once.
    let _in_flight = match SyncGuard::acquire(&state.syncing_logins, &account_id) {
        Some(g) => g,
        None => {
            log::info!("sync_mail: login {} already syncing; skipping duplicate pass", account_id);
            events::emit_mail_sync_completed(&app, events::MailSyncCompletedEvent {
                account_id: event_account_id,
                ok: true,
                new_count: 0,
                deleted_count: 0,
                flag_updates: 0,
                errors: Vec::new(),
                seq,
            });
            return Ok(MailSyncResult { new_count: 0, deleted_count: 0, flag_updates: 0, errors: Vec::new() });
        }
    };

    // Wrap the existing IMAP sync logic so we can capture the result and emit
    // `mail:sync-completed` before returning — frontend treats the command as
    // fire-and-forget and reacts to the event.
    let result: Result<MailSyncResult, String> = async {
    // Load settings from DB (need to clone out because we can't hold the lock across await)
    let settings = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No mail server settings configured for this account".to_string())?
    };

    log::info!(
        "sync_mail [{}]: incoming={}:{} security={}",
        account_id, settings.incoming_server, settings.incoming_port, settings.incoming_security
    );

    // Connect to IMAP
    let mut session = imap_client::connect(&settings)
        .await
        .map_err(|e| {
            log::error!("IMAP connect failed for account {}: {:#}", account_id, e);
            format!("IMAP connect failed: {:#}", e)
        })?;

    // List remote folders to map names
    let mailboxes = imap_client::list_mailboxes(&mut session)
        .await
        .map_err(|e| {
            log::error!("Failed to list IMAP folders for account {}: {:#}", account_id, e);
            format!("Failed to list IMAP folders: {:#}", e)
        })?;
    let (remote_folders, own_folders) = imap_client::folder_tree(&mailboxes, &settings.folder_roles);
    let folders_to_sync = {
        let mut conn = state.db.lock().map_err(|e| e.to_string())?;
        sync_state::follow_mailboxes(&mut conn, &account_id, &remote_folders).map_err(|e| e.to_string())?;
        store_own_folders(&mut conn, &account_id, &own_folders).map_err(|e| e.to_string())?;
        // Standard folders carry the server's own name ("Spam", "Trash"), shown as it is.
        for (id, name) in imap_client::role_display_names(&mailboxes, &remote_folders) {
            conn.execute(
                "UPDATE folders SET name = ?3 WHERE account_id = ?1 AND id = ?2",
                rusqlite::params![account_id, id, name],
            ).map_err(|e| e.to_string())?;
        }
        let mut stmt = conn
            .prepare("SELECT id, name FROM folders WHERE account_id = ?1 AND selectable = 1 ORDER BY rowid")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![account_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .filter(|(id, _)| folder.as_deref().is_none_or(|f| f == id))
            .collect::<Vec<_>>();
        rows
    };

    log::info!("sync_mail [{}]: {} remote IMAP folders found", account_id, remote_folders.len());
    for (rname, mapped) in &remote_folders {
        log::info!("  remote folder: \"{}\" → mapped=\"{}\"", rname, mapped);
    }

    // Detect Gmail so we can request X-GM-LABELS during envelope FETCH and
    // surface labels as chips in the reading pane.
    let is_gmail = imap_client::detect_gmail(&mut session).await;
    if is_gmail {
        log::info!("sync_mail [{}]: server advertises X-GM-EXT-1; will fetch X-GM-LABELS", account_id);
    }
    let idle_supported = imap_client::detect_idle(&mut session).await;
    if idle_supported != settings.idle_supported {
        {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            sync_state::save_idle_supported(&conn, &login::LoginId::new_unchecked(&account_id), idle_supported)
                .map_err(|e| e.to_string())?;
        }
        inbox_idle::watch(&app, &event_account_id)?;
    }

    let mut total_new = 0usize;
    let mut total_deleted = 0usize;
    let mut total_flags = 0usize;
    let mut errors = Vec::new();

    let report = |folders_done: usize, fetched: usize, to_fetch: usize| {
        events::emit_mail_sync_progress(&app, events::MailSyncProgressEvent {
            account_id: event_account_id.clone(), folders_done, folders_total: folders_to_sync.len(), fetched, to_fetch,
        });
    };
    report(0, 0, 0);

    // Sync each folder
    for (done, (local_id, _local_name)) in folders_to_sync.iter().enumerate() {
        if done > 0 { report(done, 0, 0); }
        let imap_name = remote_folders.iter()
            .find(|(_, mapped)| mapped == local_id)
            .map(|(name, _)| name.clone());

        let imap_name = match imap_name {
            Some(n) => n,
            None => {
                log::warn!("sync_mail [{}]: no remote folder matches local '{}'", account_id, local_id);
                continue;
            }
        };

        let (prev_state, local_uids) = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            let prev = sync_state::load_imap_folder_state(&conn, &account_id, local_id)
                .map_err(|e| e.to_string())?;
            let uids = sync_state::load_imap_uids(&conn, &account_id, local_id)
                .unwrap_or_default();
            // If we have saved sync state but no local UIDs, a previous sync saved
            // the state but emails were lost — reset to force a full re-fetch.
            if prev.is_some() && uids.is_empty() {
                log::warn!(
                    "sync_mail [{}]: folder '{}' has saved state but no local UIDs — resetting for full fetch",
                    account_id, local_id
                );
                (None, uids)
            } else {
                (prev, uids)
            }
        };

        log::info!("sync_mail [{}]: syncing local '{}' ↔ remote '{}'", account_id, local_id, imap_name);

        let sync_result = match imap_client::sync_folder(
            &mut session, prev_state, local_uids, &account_id, &imap_name, local_id, is_gmail, &settings.incoming_server,
            &|fetched, to_fetch| report(done, fetched, to_fetch),
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                log::error!(
                    "IMAP sync failed for account {} folder {} (remote {}): {:#}",
                    account_id,
                    local_id,
                    imap_name,
                    e
                );
                // A user folder the server will not open (read right withheld) costs only that folder.
                if local_id.starts_with(imap_client::OWN_FOLDER_PREFIX) {
                    errors.push(format!("Sync {} failed: {:#}", local_id, e));
                    continue;
                }
                return Err(format!("Sync {} failed: {:#}", local_id, e));
            }
        };

        log::info!(
            "sync_mail [{}]: folder '{}' result: {} new, {} deleted, {} flag changes, full_resync={}",
            account_id, local_id,
            sync_result.new_emails.len(), sync_result.deleted_uids.len(),
            sync_result.flag_changes.len(), sync_result.full_resync
        );

        // Apply results to local DB in a single transaction per folder
        {
            let mut conn = state.db.lock().map_err(|e| e.to_string())?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;

            for env in &sync_result.new_emails {

                // Skip UIDs we already track and whose row still exists —
                // e.g. our own draft APPEND records its UID at upload time,
                // and the envelope fetch would otherwise re-import it.
                let already_mapped: Option<String> = tx
                    .query_row(
                        "SELECT m.email_id FROM imap_uid_map m JOIN emails e ON e.id = m.email_id
                         WHERE m.account_id = ?1 AND m.folder = ?2 AND m.uid = ?3",
                        rusqlite::params![account_id, local_id, env.uid],
                        |row| row.get(0),
                    )
                    .ok();
                if let Some(mapped_id) = already_mapped {
                    // Envelopes fetched again for their conversation headers.
                    store_thread_headers(&tx, &mapped_id, env);
                    continue;
                }

                // Dedup by Message-ID: if an email with the same non-empty
                // Message-ID already exists for this account, attach the new
                // UID mapping to the existing row and update its folder in
                // place instead of inserting a second copy. Guards against
                // the server moving messages (e.g. Inbox→Trash) between syncs
                // without us observing a clean UID transition.
                let existing_id: Option<String> = if env.message_id.trim().is_empty() {
                    None
                } else {
                    tx.query_row(
                        "SELECT id FROM emails WHERE account_id = ?1 AND message_id = ?2 LIMIT 1",
                        rusqlite::params![account_id, env.message_id],
                        |row| row.get(0),
                    ).ok()
                };

                if let Some(existing_id) = existing_id {
                    // A copy in a user folder (a Gmail label) leaves the row where it still lives.
                    let still_home: bool = local_id.starts_with(imap_client::OWN_FOLDER_PREFIX) && tx
                        .query_row(
                            "SELECT EXISTS (SELECT 1 FROM imap_uid_map m JOIN emails e ON e.id = m.email_id
                             WHERE m.email_id = ?1 AND m.folder = e.folder)",
                            rusqlite::params![existing_id],
                            |row| row.get(0),
                        )
                        .unwrap_or(false);
                    let folder = if still_home { None } else { Some(local_id.as_str()) };
                    tx.execute(
                        "UPDATE emails SET folder = COALESCE(?1, folder), is_read = ?2 WHERE id = ?3",
                        rusqlite::params![folder, env.is_read as i32, existing_id],
                    ).ok();
                    sync_flag_state(&tx, &existing_id, env.is_starred, env.is_completed).ok();
                    store_thread_headers(&tx, &existing_id, env);
                    apply_email_labels(&tx, &account_id, &existing_id, &env.labels);
                    sync_state::insert_imap_uid(&tx, &account_id, local_id, env.uid, &existing_id).ok();
                    continue;
                }

                let email_id = uuid::Uuid::new_v4().to_string();
                let initials = make_initials(&env.from_name, &env.from_email);
                let color = make_avatar_color(&env.from_email);

                tx.execute(
                    "INSERT OR IGNORE INTO emails
                     (id, account_id, from_name, from_email, from_initials, from_color,
                      subject, preview, body, date, is_read, is_starred, is_replied, has_attachment, folder, is_pinned,
                      reply_to, message_id, auth_results, delivered_to, raw_headers, in_reply_to, thread_refs, thread_index,
                      list_unsubscribe, list_unsubscribe_post, reaction)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,0,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26)",
                    rusqlite::params![
                        email_id, account_id,
                        env.from_name, env.from_email, initials, color,
                        env.subject, env.preview,
                        env.body,
                        env.date,
                        env.is_read as i32, env.is_starred as i32, env.is_replied as i32,
                        env.has_attachment as i32, local_id,
                        env.reply_to, env.message_id, env.auth_results,
                        // NULL rather than '' when the server sends no delivery
                        // header: the mailbox filter treats unknown delivery as
                        // "don't hide", but a known-and-unmatched address as
                        // "not mine". Conflating them would hide mail.
                        Some(env.delivered_to.as_str()).filter(|s| !s.is_empty()),
                        env.raw_headers,
                        env.in_reply_to, env.references, env.thread_index,
                        env.list_unsubscribe, env.list_unsubscribe_post as i32,
                        env.reaction,
                    ],
                ).ok();
                sync_flag_state(&tx, &email_id, env.is_starred, env.is_completed).ok();

                for (name, email) in &env.to_list {
                    let ri = make_initials(name, email);
                    let rc = make_avatar_color(email);
                    tx.execute(
                        "INSERT INTO email_recipients (email_id, name, email, initials, color, type)
                         VALUES (?1,?2,?3,?4,?5,'to')",
                        rusqlite::params![email_id, name, email, ri, rc],
                    ).ok();
                }

                for (name, email) in &env.cc_list {
                    let ri = make_initials(name, email);
                    let rc = make_avatar_color(email);
                    tx.execute(
                        "INSERT INTO email_recipients (email_id, name, email, initials, color, type)
                         VALUES (?1,?2,?3,?4,?5,'cc')",
                        rusqlite::params![email_id, name, email, ri, rc],
                    ).ok();
                }

                for (idx, meta) in env.attachments.iter().enumerate() {
                    tx.execute(
                        "INSERT OR IGNORE INTO email_attachments (email_id, idx, filename, mime_type, size) VALUES (?1,?2,?3,?4,?5)",
                        rusqlite::params![email_id, idx as i64, meta.filename, meta.mime_type, meta.size as i64],
                    ).ok();
                }

                // Persist Gmail labels and apply category → Priority mapping.
                apply_email_labels(&tx, &account_id, &email_id, &env.labels);

                // Auto-junk: a sender rule "always junk", an older block entry no "never junk" rule
                // overrides, or a hard authentication failure.
                if local_id == "inbox" {
                    let rule_junk: String = tx
                        .query_row(
                            "SELECT junk FROM sender_rules WHERE account_id = ?1 AND sender = lower(?2)",
                            rusqlite::params![account_id, env.from_email],
                            |row| row.get(0),
                        )
                        .unwrap_or_default();
                    let blocked = rule_junk == "junk"
                        || (rule_junk != "not_junk" && db::is_sender_blocked(&tx, &env.from_email, &account_id));
                    let auth_fail = {
                        let ar = env.auth_results.to_lowercase();
                        ar.contains("spf=fail") || ar.contains("dkim=fail") || ar.contains("dmarc=fail")
                    };
                    if blocked || auth_fail {
                        tx.execute(
                            "UPDATE emails SET folder = 'junk' WHERE id = ?1",
                            rusqlite::params![email_id],
                        ).ok();
                    }
                }

                // Track UID→email_id mapping
                sync_state::insert_imap_uid(&tx, &account_id, local_id, env.uid, &email_id).ok();
                total_new += 1;
            }

            // Handle deletions + flag changes — hoist UID map once instead of per-row
            if !sync_result.deleted_uids.is_empty() || !sync_result.flag_changes.is_empty() {
                let uid_map = sync_state::load_imap_uids(&tx, &account_id, local_id)
                    .unwrap_or_default();

                // Drop the per-folder UID mappings first so the "any other
                // folder still has this email?" check below sees the correct
                // state. Keeping `emails` rows whose Message-ID was re-parented
                // to a different folder during this same sync (Gmail "Not Junk"
                // → Primary) is the whole reason this ordering matters.
                if !sync_result.deleted_uids.is_empty() {
                    sync_state::delete_imap_uids(&tx, &account_id, local_id, &sync_result.deleted_uids).ok();
                }

                for uid in &sync_result.deleted_uids {
                    if let Some((_, email_id)) = uid_map.iter().find(|(u, _)| *u == *uid) {
                        // Only remove the email row if no other folder still
                        // has a UID mapping for it. This makes per-folder
                        // deletion behave as "drop membership" — the row
                        // stays alive for other folders to claim.
                        let still_referenced: i64 = tx
                            .query_row(
                                "SELECT COUNT(*) FROM imap_uid_map WHERE email_id = ?1",
                                rusqlite::params![email_id],
                                |row| row.get(0),
                            )
                            .unwrap_or(0);
                        if still_referenced == 0 {
                            tx.execute("DELETE FROM emails WHERE id = ?1", rusqlite::params![email_id]).ok();
                        } else {
                            tx.execute(
                                "UPDATE emails SET folder = (SELECT folder FROM imap_uid_map WHERE email_id = ?1 LIMIT 1)
                                 WHERE id = ?1 AND folder = ?2",
                                rusqlite::params![email_id, local_id],
                            ).ok();
                            log::info!(
                                "sync_mail [{}]: folder '{}' dropped UID {} for email {}; row retained ({} other folder(s) still reference it)",
                                account_id, local_id, uid, email_id, still_referenced
                            );
                        }
                    }
                    total_deleted += 1;
                }

                for (uid, is_read, is_starred, is_replied, is_completed) in &sync_result.flag_changes {
                    if let Some((_, email_id)) = uid_map.iter().find(|(u, _)| u == uid) {
                        tx.execute(
                            "UPDATE emails SET is_read = ?2, is_replied = ?3 WHERE id = ?1",
                            rusqlite::params![email_id, *is_read as i32, *is_replied as i32],
                        ).ok();
                        sync_flag_state(&tx, email_id, *is_starred, *is_completed).ok();
                        total_flags += 1;
                    }
                }
            }

            sync_state::save_imap_folder_state(&tx, &account_id, local_id, &imap_name, &sync_result.new_state).ok();

            tx.commit().map_err(|e| e.to_string())?;
        }
    }

    // Sort the Inbox now that all folders (sent recipients included) and Gmail labels are stored:
    // sender rules first, then stored AI verdicts, Gmail signals and the sender heuristic (sorting.rs).
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        if let Err(e) = sorting::sort_inbox(&conn, &account_id) {
            log::warn!("sync_mail [{}]: inbox sort failed: {}", account_id, e);
        }
    }

    // The logged-in connection stays ready for opening messages (warm_imap).
    warm_imap::park_session(&settings, session, remote_folders);

    log::info!(
        "sync_mail [{}]: complete — {} new, {} deleted, {} flag updates, {} errors",
        account_id, total_new, total_deleted, total_flags, errors.len()
    );

    Ok(MailSyncResult {
        new_count: total_new,
        deleted_count: total_deleted,
        flag_updates: total_flags,
        errors,
    })
    }.await;

    let event = match &result {
        Ok(r) => events::MailSyncCompletedEvent {
            account_id: event_account_id.clone(),
            ok: true,
            new_count: r.new_count,
            deleted_count: r.deleted_count,
            flag_updates: r.flag_updates,
            errors: r.errors.clone(),
            seq,
        },
        Err(e) => events::MailSyncCompletedEvent {
            account_id: event_account_id.clone(),
            ok: false,
            new_count: 0,
            deleted_count: 0,
            flag_updates: 0,
            errors: vec![e.clone()],
            seq,
        },
    };
    events::emit_mail_sync_completed(&app, event);

    // Fire-and-forget AI classification of newly-synced inbox mail. Gated
    // inside classify_new_mail on ai_config.enabled + the account's
    // junk_filter/priority_detect toggles, so this is a cheap no-op when off.
    // It applies verdicts through the same echo layer the UI already listens to.
    if result.is_ok() {
        let db = state.db.clone();
        let app_for_ai = app.clone();
        let acct = event_account_id.clone();
        tauri::async_runtime::spawn(async move {
            // Answers to the account's own invitations, gated inside on the setting.
            if let Err(e) = rsvp_replies::run_on_new_mail(&db, &app_for_ai, &acct).await {
                log::error!("invitation replies [{}] failed: {}", acct, e);
            }
            if let Err(e) = repair_converted_meetings(&app_for_ai, &acct).await {
                log::error!("meeting repair [{}] failed: {}", acct, e);
            }
            // The owner's mail rules first; what they move is out of the Inbox before AI sorting looks.
            match mail_rules::run_on_new_mail(&db, &app_for_ai, &acct).await {
                Ok(n) if n > 0 => log::info!("mail rules [{}]: moved {} message(s)", acct, n),
                Ok(_) => {}
                Err(e) => log::error!("mail rules [{}] failed: {}", acct, e),
            }
            // Gated inside on the one-time code setting and a language model.
            if let Err(e) = code_expiry::judge_new_mail(&db, &app_for_ai, &acct).await {
                log::error!("code expiry [{}] failed: {}", acct, e);
            }
            match ai_service::classify_new_mail(&db, &app_for_ai, &acct).await {
                Ok(n) if n > 0 => log::info!("ai classify [{}]: applied {} verdict(s)", acct, n),
                Ok(_) => {}
                Err(e) => log::error!("ai classify [{}] failed: {}", acct, e),
            }
            // Gated inside on ai_config + the account's reply_detect toggle.
            // A failure leaves the address pattern in charge of that mail.
            match ai_service::judge_replyability(&db, &app_for_ai, &acct).await {
                Ok(n) if n > 0 => log::info!("ai replyability [{}]: {} verdict(s) differ from the pattern", acct, n),
                Ok(_) => {}
                Err(e) => log::error!("ai replyability [{}] failed: {}", acct, e),
            }
        });
    }

    result
}

// ── Delete email ────────────────────────────────────────

#[tauri::command]
fn delete_email(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    confirmed: bool,
) -> Result<(), String> {
    let seq = state.next_seq();
    mail_service::delete_email(&state.db, &app, seq, &account_id, &email_id, confirmed)
}

// ── Create folder ────────

/// Create a folder on the server under `parent` (a local folder id; "" for the
/// top level) and store the server's folder tree. Returns the folders and the new id.
#[tauri::command]
async fn create_folder(
    state: tauri::State<'_, AppState>,
    account_id: String,
    parent: String,
    name: String,
) -> Result<(Vec<Folder>, String), String> {
    if name.trim().is_empty() {
        return Err("A folder needs a name".into());
    }
    let (login, settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "No mail server settings configured for this account".to_string())?;
        (login, settings)
    };
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let created = async {
        let boxes = imap_client::list_mailboxes(&mut session).await?;
        let (mapping, _) = imap_client::folder_tree(&boxes, &settings.folder_roles);
        let parent_server = server_name_of(&mapping, &parent).ok_or_else(|| anyhow::anyhow!("the parent folder is not on the server"))?;
        imap_client::create_mailbox(&mut session, &parent_server, &name).await
    }.await.map_err(|e| format!("{e:#}"));
    let listed = imap_client::list_mailboxes(&mut session).await.map_err(|e| format!("{e:#}"));
    let _ = session.logout().await;
    let created = created?;
    let (_, nodes) = imap_client::folder_tree(&listed?, &settings.folder_roles);
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    store_own_folders(&mut conn, login.as_str(), &nodes).map_err(|e| e.to_string())?;
    Ok((query_folders(&conn, &login), format!("{}{}", imap_client::OWN_FOLDER_PREFIX, created)))
}

/// The server name behind a local folder id; "" for the top level.
fn server_name_of(mapping: &[(String, String)], local: &str) -> Option<String> {
    if local.is_empty() {
        return Some(String::new());
    }
    if let Some(own) = local.strip_prefix(imap_client::OWN_FOLDER_PREFIX) {
        return Some(own.to_string());
    }
    mapping.iter().find(|(_, l)| l == local).map(|(n, _)| n.clone())
}

/// The server path of an own folder; standard folders and the settings folder are refused.
fn own_folder_path(folder_id: &str) -> Result<&str, String> {
    folder_id
        .strip_prefix(imap_client::OWN_FOLDER_PREFIX)
        .filter(|p| *p != settings_sync_local::FOLDER)
        .ok_or_else(|| "standard folders cannot be moved, renamed or deleted".to_string())
}

/// Refuses when a mailbox below `path` is a standard folder or the settings folder; it would move or vanish with it.
fn refuse_standard_in_subtree(mapping: &[(String, String)], subtree: &[String], path: &str) -> anyhow::Result<()> {
    let standard = |name: &String| {
        name == settings_sync_local::FOLDER
            || mapping.iter().any(|(n, l)| n == name && !l.is_empty() && !l.starts_with(imap_client::OWN_FOLDER_PREFIX))
    };
    match subtree.iter().find(|n| *n != path && standard(n)) {
        Some(n) => Err(anyhow::anyhow!("\"{n}\" is a standard folder; choose another standard folder first")),
        None => Ok(()),
    }
}

/// Move a folder under `parent` (a local folder id, "" for the top level) and/or give it a new name; its subfolders
/// follow. Stored mail and sync positions move with the folder. Returns the folders and the folder's new id.
#[tauri::command]
async fn relocate_folder(
    state: tauri::State<'_, AppState>,
    account_id: String,
    folder_id: String,
    parent: String,
    name: String,
) -> Result<(Vec<Folder>, String), String> {
    let path = own_folder_path(&folder_id)?.to_string();
    let (login, settings) = login_and_settings(&state, &account_id)?;
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let moved = async {
        let boxes = imap_client::list_mailboxes(&mut session).await?;
        let (mapping, _) = imap_client::folder_tree(&boxes, &settings.folder_roles);
        let delim = imap_client::delimiter_of(&boxes, &path);
        let parent_server = server_name_of(&mapping, &parent).ok_or_else(|| anyhow::anyhow!("the destination is not on the server"))?;
        let target = imap_client::relocated_name(&path, &parent_server, &name, &delim)?;
        let subtree: Vec<String> = boxes.iter().map(|b| b.name.clone()).filter(|n| imap_client::in_subtree(n, &path, &delim)).collect();
        refuse_standard_in_subtree(&mapping, &subtree, &path)?;
        if target != path {
            imap_client::rename_mailbox(&mut session, &path, &target, &subtree).await?;
        }
        anyhow::Ok((target, delim))
    }.await.map_err(|e| format!("{e:#}"));
    let listed = imap_client::list_mailboxes(&mut session).await.map_err(|e| format!("{e:#}"));
    let _ = session.logout().await;
    let (target, delim) = moved?;
    let (mapping, nodes) = imap_client::folder_tree(&listed?, &settings.folder_roles);
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    sync_state::rename_folder_tree(&mut conn, login.as_str(), &path, &target, &delim).map_err(|e| e.to_string())?;
    sync_state::follow_mailboxes(&mut conn, login.as_str(), &mapping).map_err(|e| e.to_string())?;
    store_own_folders(&mut conn, login.as_str(), &nodes).map_err(|e| e.to_string())?;
    Ok((query_folders(&conn, &login), format!("{}{}", imap_client::OWN_FOLDER_PREFIX, target)))
}

/// Delete a folder and its subfolders on the server, their messages with them. Returns the folders.
#[tauri::command]
async fn delete_folder(state: tauri::State<'_, AppState>, account_id: String, folder_id: String) -> Result<Vec<Folder>, String> {
    let path = own_folder_path(&folder_id)?.to_string();
    let (login, settings) = login_and_settings(&state, &account_id)?;
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let deleted = async {
        let boxes = imap_client::list_mailboxes(&mut session).await?;
        let delim = imap_client::delimiter_of(&boxes, &path);
        let subtree: Vec<String> = boxes.iter().map(|b| b.name.clone()).filter(|n| imap_client::in_subtree(n, &path, &delim)).collect();
        let (mapping, _) = imap_client::folder_tree(&boxes, &settings.folder_roles);
        refuse_standard_in_subtree(&mapping, &subtree, &path)?;
        imap_client::delete_mailboxes(&mut session, &subtree).await
    }.await.map_err(|e| format!("{e:#}"));
    let listed = imap_client::list_mailboxes(&mut session).await.map_err(|e| format!("{e:#}"));
    let _ = session.logout().await;
    let (_, nodes) = imap_client::folder_tree(&listed?, &settings.folder_roles);
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    // Whatever the server removed before a refusal leaves the tree too.
    store_own_folders(&mut conn, login.as_str(), &nodes).map_err(|e| e.to_string())?;
    deleted?;
    Ok(query_folders(&conn, &login))
}

// ── Standard folders ────────

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StandardFolderChoices {
    /// (server name, label) of every mailbox that can be chosen.
    mailboxes: Vec<(String, String)>,
    /// Role to the chosen server name.
    chosen: imap_client::FolderRoles,
    /// Role to the server name automatic detection gives.
    automatic: imap_client::FolderRoles,
}

fn login_and_settings(state: &AppState, account_id: &str) -> Result<(login::LoginId, sync_state::MailServerSettings), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let login = login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
    let settings = sync_state::load_mail_settings(&conn, &login)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No mail server settings configured for this account".to_string())?;
    Ok((login, settings))
}

/// The server mailboxes the account's standard folders can be chosen from, the choice and what automatic gives.
#[tauri::command]
async fn standard_folder_choices(state: tauri::State<'_, AppState>, account_id: String) -> Result<StandardFolderChoices, String> {
    let (_, settings) = login_and_settings(&state, &account_id)?;
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let listed = imap_client::list_mailboxes(&mut session).await.map_err(|e| format!("{e:#}"));
    let _ = session.logout().await;
    let (mailboxes, automatic) = imap_client::standard_folder_choices(&listed?, &settings.folder_roles);
    Ok(StandardFolderChoices { mailboxes, chosen: settings.folder_roles, automatic })
}

/// Choose the server mailbox for one standard folder, or None for automatic. A mailbox holds one role: choosing it
/// here clears it from another role. Stored mail follows its mailbox to the new local folder at once.
#[tauri::command]
async fn set_standard_folder(
    state: tauri::State<'_, AppState>,
    account_id: String,
    role: String,
    mailbox: Option<String>,
) -> Result<(), String> {
    if !imap_client::STANDARD_ROLES.contains(&role.as_str()) {
        return Err(format!("{role} is not a standard folder"));
    }
    let (login, mut settings) = login_and_settings(&state, &account_id)?;
    settings.folder_roles.retain(|r, m| *r != role && Some(&*m) != mailbox.as_ref());
    if let Some(m) = mailbox {
        settings.folder_roles.insert(role, m);
    }
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync_state::save_folder_roles(&conn, &login, &settings.folder_roles).map_err(|e| e.to_string())?;
    }
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let listed = imap_client::list_mailboxes(&mut session).await.map_err(|e| format!("{e:#}"));
    let _ = session.logout().await;
    let (mapping, nodes) = imap_client::folder_tree(&listed?, &settings.folder_roles);
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    sync_state::follow_mailboxes(&mut conn, login.as_str(), &mapping).map_err(|e| e.to_string())?;
    store_own_folders(&mut conn, login.as_str(), &nodes).map_err(|e| e.to_string())
}

// ── Empty folder (permanently delete all emails in a folder) ────────

#[tauri::command]
fn empty_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    folder: String,
) -> Result<u64, String> {
    // Snapshot email ids + IMAP UIDs in the doomed folder, then delete locally
    // in one transaction so the UI sees the folder empty as soon as it re-reads.
    let (email_ids, uids, settings, reminder_keys) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let view = login::view_of(&conn, &account_id).map_err(|e| e.to_string())?;
        let login_id = view.login.as_str().to_string();

        let sql = format!(
            "SELECT emails.id, m.uid
             FROM emails
             LEFT JOIN imap_uid_map m ON m.email_id = emails.id AND m.folder = emails.folder
             WHERE emails.account_id = ?1 AND emails.folder = ?2{}",
            login::mailbox_clause(view.mailbox.as_deref(), 3),
        );
        let mut params: Vec<&dyn rusqlite::ToSql> = vec![&login_id, &folder];
        if let Some(addr) = view.mailbox.as_ref() {
            params.push(addr);
        }
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows: Vec<(String, Option<u32>)> = stmt
            .query_map(params.as_slice(), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<u32>>(1)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();

        let mut email_ids: Vec<String> = rows.iter().map(|(id, _)| id.clone()).collect();
        email_ids.sort();
        email_ids.dedup();
        let uids: Vec<u32> = rows.iter().filter_map(|(_, uid)| *uid).collect();
        let reminder_keys = star_reminders::keys_of(&conn, &email_ids);

        let settings = sync_state::load_mail_settings(&conn, &view.login)
            .map_err(|e| e.to_string())?;

        (email_ids, uids, settings, reminder_keys)
    };

    // Local delete up front, by the ids read above, in one transaction.
    let deleted = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut deleted = 0u64;
        for id in &email_ids {
            tx.execute("DELETE FROM imap_uid_map WHERE email_id = ?1", [id]).ok();
            tx.execute("DELETE FROM email_recipients WHERE email_id = ?1", [id]).ok();
            deleted += tx.execute("DELETE FROM emails WHERE id = ?1", [id]).map_err(|e| e.to_string())? as u64;
        }
        for k in &reminder_keys {
            star_reminders::set(&tx, k, None).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        deleted
    };

    log::info!("empty_folder: deleted {} emails from {} for account {}", deleted, folder, account_id);

    let seq = state.next_seq();
    let account_for_task = account_id.clone();
    let folder_for_task = folder.clone();

    tauri::async_runtime::spawn(async move {
        if let Some(settings) = settings {
            if !uids.is_empty() {
                let outcome = async {
                    let mut session = imap_client::connect(&settings).await?;
                    let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
                    let imap_folder = remote_folders.iter()
                        .find(|(_, mapped)| *mapped == folder_for_task)
                        .map(|(name, _)| name.clone());

                    if let Some(imap_name) = imap_folder {
                        imap_client::delete_messages(&mut session, &imap_name, &uids).await?;
                    }
                    let _ = session.logout().await;
                    anyhow::Ok(())
                }.await;
                if let Err(e) = outcome {
                    // The local rows stay deleted; the next sync fetches what the server still has.
                    log::error!("IMAP empty folder failed for {}: {}", folder_for_task, e);
                }
            }
        }
        events::emit_email_removed(&app, &account_for_task, email_ids, seq);
    });

    Ok(deleted)
}

// ── Locally saved drafts ────────────────────────────────

/// Payload for `save_draft`: the display fields the message list needs plus
/// the full composer state (`draft_data`), which round-trips verbatim back to
/// the frontend via `Email::draft_data`.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct DraftPayload {
    id: String,
    subject: String,
    preview: String,
    body: String,
    /// RFC 3339, same shape the sync path stores.
    date: String,
    has_attachment: bool,
    to: Vec<Contact>,
    cc: Vec<Contact>,
    draft_data: serde_json::Value,
}

/// Upsert a locally saved draft so it survives a restart. The row is keyed to
/// the login like all mail; `from_*` carries the account identity, which is
/// what the mailbox predicate matches drafts on. The conflict arm is scoped to
/// `folder = 'drafts'` so a colliding id can never overwrite synced mail.
///
/// With `upload`, the draft is also pushed to the server's Drafts mailbox in
/// the background (Outlook-style cross-device drafts) — the frontend sets it
/// on explicit saves and composer-close flushes, not on per-keystroke
/// debounced saves, to keep IMAP traffic sane.
#[tauri::command]
fn save_draft(
    state: tauri::State<'_, AppState>,
    account_id: String,
    draft: DraftPayload,
    upload: bool,
) -> Result<(), String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;

    let login_id = login::resolve(&conn, &account_id)
        .map_err(|e| e.to_string())?
        .as_str()
        .to_string();
    let (name, email_addr, initials, color, alias): (String, String, String, String, Option<String>) = conn
        .query_row(
            "SELECT name, email, initials, color, alias FROM accounts WHERE id = ?1",
            rusqlite::params![account_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .map_err(|e| e.to_string())?;
    let from_name = alias.filter(|s| !s.is_empty()).unwrap_or(name);

    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO emails (id, account_id, from_name, from_email, from_initials, from_color,
                             subject, preview, body, date, is_read, is_starred, is_pinned,
                             is_focused, has_attachment, folder, draft_data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 0, 0, 1, ?11, 'drafts', ?12)
         ON CONFLICT(id) DO UPDATE SET
             subject = excluded.subject, preview = excluded.preview, body = excluded.body,
             date = excluded.date, has_attachment = excluded.has_attachment,
             draft_data = excluded.draft_data
         WHERE emails.folder = 'drafts'",
        rusqlite::params![
            draft.id, login_id, from_name, email_addr, initials, color,
            draft.subject, draft.preview, draft.body, draft.date,
            draft.has_attachment as i32, draft.draft_data.to_string(),
        ],
    )
    .map_err(|e| e.to_string())?;

    tx.execute("DELETE FROM email_recipients WHERE email_id = ?1", rusqlite::params![draft.id])
        .map_err(|e| e.to_string())?;
    for (list, rtype) in [(&draft.to, "to"), (&draft.cc, "cc")] {
        for r in list.iter() {
            tx.execute(
                "INSERT INTO email_recipients (email_id, name, email, initials, color, type)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![draft.id, r.name, r.email, r.initials, r.color, rtype],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    drop(conn);

    if upload {
        let db = state.db.clone();
        let email_id = draft.id.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = mail_service::upload_draft(&db, &account_id, &email_id).await {
                log::error!("Draft upload to server failed for {}: {}", email_id, e);
            }
        });
    }
    Ok(())
}

/// Remove a locally saved draft (discarded, sent, or emptied out by the
/// composer). Scoped to `folder = 'drafts'` so it can never touch synced mail.
/// If the draft has a server copy (uploaded via `save_draft`), it is expunged
/// from the IMAP Drafts mailbox in the background.
#[tauri::command]
fn delete_draft(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
) -> Result<(), String> {
    let (uids, settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login_id = login::resolve(&conn, &account_id)
            .map_err(|e| e.to_string())?
            .as_str()
            .to_string();

        // Server copies to expunge — gathered before the rows go away.
        let uids: Vec<u32> = {
            let mut stmt = conn
                .prepare(
                    "SELECT m.uid FROM imap_uid_map m
                     JOIN emails e ON e.id = m.email_id
                     WHERE m.email_id = ?1 AND m.folder = 'drafts'
                       AND e.account_id = ?2 AND e.folder = 'drafts'",
                )
                .map_err(|e| e.to_string())?;
            let collected: Vec<u32> = stmt
                .query_map(rusqlite::params![email_id, login_id], |row| row.get(0))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            collected
        };
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;

        conn.execute(
            "DELETE FROM email_recipients WHERE email_id IN
                 (SELECT id FROM emails WHERE id = ?1 AND account_id = ?2 AND folder = 'drafts')",
            rusqlite::params![email_id, login_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM imap_uid_map WHERE email_id = ?1 AND folder = 'drafts'",
            rusqlite::params![email_id],
        )
        .ok();
        conn.execute(
            "DELETE FROM emails WHERE id = ?1 AND account_id = ?2 AND folder = 'drafts'",
            rusqlite::params![email_id, login_id],
        )
        .map_err(|e| e.to_string())?;
        (uids, settings)
    };

    if let (Some(settings), false) = (settings, uids.is_empty()) {
        tauri::async_runtime::spawn(async move {
            let outcome = async {
                let mut session = imap_client::connect(&settings).await?;
                let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
                if let Some((name, _)) = remote_folders.iter().find(|(_, mapped)| mapped == "drafts") {
                    imap_client::delete_messages(&mut session, name, &uids).await?;
                }
                let _ = session.logout().await;
                anyhow::Ok(())
            }
            .await;
            if let Err(e) = outcome {
                log::error!("Failed to remove server draft copy for {}: {}", email_id, e);
            }
        });
    }
    Ok(())
}

// ── Batched message operations ──────────────────────────

/// Move many messages to a folder in one IMAP command per source folder. An error means the server refused.
#[tauri::command]
async fn move_emails(state: tauri::State<'_, AppState>, account_id: String, email_ids: Vec<String>, target_folder: String) -> Result<(), String> {
    // A hand move: counted towards a rule suggestion.
    mail_rules::record_hand_moves(&*state.db.lock().map_err(|e| e.to_string())?, &account_id, &email_ids, &target_folder);
    mail_service::move_emails(&state.db, &account_id, &email_ids, &target_folder).await
}

/// Move messages to a folder of another account: stored there first, removed here once stored.
#[tauri::command]
async fn move_emails_to_account(state: tauri::State<'_, AppState>, account_id: String, email_ids: Vec<String>, target_account_id: String, target_folder: String) -> Result<(), String> {
    mail_service::move_to_account(&state.db, &account_id, &email_ids, &target_account_id, &target_folder).await
}

/// Delete many messages: to Deleted, or for good when `permanent` or already in Deleted, which needs `confirmed`.
/// Their star reminders go with them.
#[tauri::command]
async fn delete_emails(state: tauri::State<'_, AppState>, account_id: String, email_ids: Vec<String>, permanent: bool, confirmed: bool) -> Result<(), String> {
    let keys = star_reminders::keys_of(&*state.db.lock().map_err(|e| e.to_string())?, &email_ids);
    mail_service::delete_emails(&state.db, &account_id, &email_ids, permanent, confirmed).await?;
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    for k in keys {
        star_reminders::set(&conn, &k, None).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Mark every message in a folder read: local rows at once, the server's unseen set in one command.
#[tauri::command]
async fn mark_folder_read(state: tauri::State<'_, AppState>, account_id: String, folder: String) -> Result<(), String> {
    mail_service::mark_folder_read(&state.db, &account_id, &folder).await
}

/// Mark many messages read or unread with one \Seen STORE per folder.
#[tauri::command]
async fn set_read_many(state: tauri::State<'_, AppState>, account_id: String, email_ids: Vec<String>, read: bool) -> Result<(), String> {
    mail_service::set_read_many(&state.db, &account_id, &email_ids, read).await
}

// ── Move email to folder ────────────────────────────────

#[tauri::command]
fn move_email(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    target_folder: String,
) -> Result<(), String> {
    let seq = state.next_seq();
    mail_service::move_email(&state.db, &app, seq, &account_id, &email_id, &target_folder)
}

// ── Fetch email body on demand ──────────────────────────

#[tauri::command]
async fn fetch_email_body(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
) -> Result<serde_json::Value, String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();
    let event_email_id = email_id.clone();
    let started = std::time::Instant::now();
    let mut db_wait_ms = 0u128;
    let mut from_server = false;
    let result: Result<serde_json::Value, String> = async {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        db_wait_ms = started.elapsed().as_millis();
        if let Some(stored) = stored_body(&conn, &email_id) {
            return Ok(stored);
        }
    }

    // Need to fetch from IMAP
    let (settings, uid, imap_folder) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings")?;

        // Find the UID for this email. `imap_uid_map.account_id` holds a
        // login id, not an account id — see the `db` module header.
        // UID and folder from one row, home folder first: label folders give a message several UIDs.
        let row: Option<(u32, String)> = conn
            .query_row(
                "SELECT m.uid, m.folder FROM imap_uid_map m JOIN emails e ON e.id = m.email_id
                 WHERE m.email_id = ?1 AND m.account_id = ?2
                 ORDER BY m.folder = e.folder DESC LIMIT 1",
                rusqlite::params![email_id, login.as_str()],
                |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)),
            )
            .ok();

        let (uid, folder) = row.ok_or("Email UID not found")?;
        (settings, uid, folder)
    };

    // Fetch on the ready connection (warm_imap), or a new one
    from_server = true;
    let host = settings.incoming_server.clone();
    let (body, preview, auth_results, has_attachment, attachment_meta) =
        warm_imap::run(&settings, &imap_folder, "message open", move |s, name| {
            let host = host.clone();
            Box::pin(async move { imap_client::fetch_body(s, &name, uid, &host).await })
        })
        .await
        .map_err(|e| {
            log::error!("Failed to fetch IMAP body for email {} uid {} folder {}: {:#}", email_id, uid, imap_folder, e);
            format!("Body fetch failed: {:#}", e)
        })?;

    let conn = state.db.lock().map_err(|e| e.to_string())?;
    Ok(store_body(&conn, &email_id, body, preview, auth_results, has_attachment, &attachment_meta))
    }.await;
    log::info!(
        "message open: {} ms in total, {} ms waiting for the local store, {}",
        started.elapsed().as_millis(), db_wait_ms, if from_server { "fetched from the server" } else { "stored locally" }
    );

    // Emit the body-fetched echo on success so the frontend can patch the
    // email row via the shared event subscription. Errors stay on the return
    // channel — no event is emitted for failed fetches (the existing dataService
    // wrapper still surfaces them to any awaited caller).
    if let Ok(value) = &result {
        let payload = events::EmailBodyFetchedEvent {
            account_id: event_account_id,
            email_id: event_email_id,
            body: value.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            preview: value.get("preview").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            auth_results: value.get("authResults").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            has_attachment: value.get("hasAttachment").and_then(|v| v.as_bool()).unwrap_or(false),
            attachments: value.get("attachments").cloned()
                .and_then(|v| if let serde_json::Value::Array(a) = v { Some(a) } else { None })
                .unwrap_or_default(),
            seq,
        };
        events::emit_email_body_fetched(&app, payload);
    }
    result
}

/// A body already stored on this PC, shaped as `fetch_email_body` returns it. None when absent, or
/// when its attachment list was never stored (mail synced before attachments were read).
fn stored_body(conn: &rusqlite::Connection, email_id: &str) -> Option<serde_json::Value> {
    let (body, preview, auth_results, has_attach): (String, String, String, bool) = conn
        .query_row(
            "SELECT body, preview, COALESCE(auth_results, ''), has_attachment FROM emails WHERE id = ?1 AND body != ''",
            rusqlite::params![email_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, i32>(3)? != 0)),
        )
        .ok()?;
    let attachments: Vec<serde_json::Value> = conn
        .prepare("SELECT idx, filename, mime_type, size FROM email_attachments WHERE email_id = ?1 ORDER BY idx")
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params![email_id], |row| {
                Ok(serde_json::json!({
                    "index": row.get::<_, i64>(0)?,
                    "filename": row.get::<_, String>(1)?,
                    "mimeType": row.get::<_, String>(2)?,
                    "size": row.get::<_, i64>(3)?
                }))
            })
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
        })
        .unwrap_or_default();
    if has_attach && attachments.is_empty() {
        return None;
    }
    Some(serde_json::json!({
        "body": body,
        "preview": imap_client::display_preview(preview),
        "authResults": auth_results,
        "attachments": attachments
    }))
}

/// Store a body fetched from the server with its preview, authentication results and attachment
/// list, and return it shaped as `fetch_email_body` returns it.
fn store_body(
    conn: &rusqlite::Connection,
    email_id: &str,
    body: String,
    preview: String,
    auth_results: String,
    has_attachment: bool,
    attachment_meta: &[imap_client::AttachmentMeta],
) -> serde_json::Value {
    conn.execute(
        "UPDATE emails SET body = ?2, preview = ?3, auth_results = ?4, has_attachment = ?5 WHERE id = ?1",
        rusqlite::params![email_id, body, preview, auth_results, has_attachment as i32],
    ).ok();
    conn.execute("DELETE FROM email_attachments WHERE email_id = ?1", rusqlite::params![email_id]).ok();
    for (idx, meta) in attachment_meta.iter().enumerate() {
        conn.execute(
            "INSERT INTO email_attachments (email_id, idx, filename, mime_type, size) VALUES (?1,?2,?3,?4,?5)",
            rusqlite::params![email_id, idx as i64, meta.filename, meta.mime_type, meta.size as i64],
        ).ok();
    }
    let attachments: Vec<serde_json::Value> = attachment_meta.iter().enumerate().map(|(idx, m)| {
        serde_json::json!({ "index": idx, "filename": m.filename, "mimeType": m.mime_type, "size": m.size })
    }).collect();
    serde_json::json!({
        "body": body,
        "preview": preview,
        "authResults": auth_results,
        "hasAttachment": has_attachment,
        "attachments": attachments
    })
}

/// The bodies of a conversation's messages in one call: those stored on this PC at once, the rest
/// with one FETCH per folder on one connection each, stored for the next open. Answers with every
/// body it has, each with its `emailId`; a message that could not be fetched is left out.
#[tauri::command]
async fn fetch_email_bodies(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_ids: Vec<String>,
) -> Result<Vec<serde_json::Value>, String> {
    let started = std::time::Instant::now();
    let mut found: Vec<serde_json::Value> = Vec::new();
    // Folder → (uid, email id) still to fetch from the server.
    let mut missing: std::collections::HashMap<String, Vec<(u32, String)>> = std::collections::HashMap::new();
    let settings = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        for id in &email_ids {
            if let Some(mut stored) = stored_body(&conn, id) {
                stored["emailId"] = serde_json::Value::String(id.clone());
                found.push(stored);
                continue;
            }
            let row: Option<(u32, String)> = conn
                .query_row(
                    "SELECT m.uid, m.folder FROM imap_uid_map m JOIN emails e ON e.id = m.email_id
                     WHERE m.email_id = ?1 AND m.account_id = ?2
                     ORDER BY m.folder = e.folder DESC LIMIT 1",
                    rusqlite::params![id, login.as_str()],
                    |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)),
                )
                .ok();
            if let Some((uid, folder)) = row {
                missing.entry(folder).or_default().push((uid, id.clone()));
            }
        }
        if missing.is_empty() {
            None
        } else {
            sync_state::load_mail_settings(&conn, &login).map_err(|e| e.to_string())?
        }
    };
    let stored_count = found.len();

    if let Some(settings) = settings {
        let fetches = missing.into_iter().map(|(folder, wanted)| {
            let settings = settings.clone();
            async move {
                let uids: Vec<u32> = wanted.iter().map(|(uid, _)| *uid).collect();
                let host = settings.incoming_server.clone();
                let got = warm_imap::run(&settings, &folder, "conversation open", move |s, name| {
                    let uids = uids.clone();
                    let host = host.clone();
                    Box::pin(async move { imap_client::fetch_bodies_full_batch(s, &name, &uids, &host).await })
                })
                .await;
                (folder, wanted, got)
            }
        });
        for (folder, wanted, got) in futures::future::join_all(fetches).await {
            let rows = match got {
                Ok(rows) => rows,
                Err(e) => {
                    log::error!("Conversation bodies not fetched from {}: {:#}", folder, e);
                    continue;
                }
            };
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            for (uid, html, preview, auth, has_attach, meta) in rows {
                let Some((_, id)) = wanted.iter().find(|(u, _)| *u == uid) else { continue };
                let mut value = store_body(&conn, id, html, preview, auth, has_attach, &meta);
                value["emailId"] = serde_json::Value::String(id.clone());
                found.push(value);
            }
        }
    }
    log::info!(
        "conversation open: {} of {} bodies in {} ms, {} stored locally",
        found.len(), email_ids.len(), started.elapsed().as_millis(), stored_count
    );
    Ok(found)
}

// ── Fetch previews around a viewport anchor ─────────────

/// Fill previews for messages near a given anchor in the same folder, in one
/// IMAP round trip. Called by the frontend when a blank-preview row scrolls
/// into view: `ahead` rows older than the anchor, `behind` rows newer, plus
/// the anchor itself. Only rows whose preview is currently empty are fetched.
#[tauri::command]
async fn fetch_previews_around(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    ahead: u32,
    behind: u32,
) -> Result<serde_json::Value, String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();
    let result: Result<serde_json::Value, String> = async {
    let (settings, anchor_folder, anchor_date, targets) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;

        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings")?;

        let (anchor_folder, anchor_date): (String, String) = conn
            .query_row(
                "SELECT folder, date FROM emails WHERE id = ?1 AND account_id = ?2",
                rusqlite::params![email_id, account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "Anchor email not found".to_string())?;

        // Collect rows in the window: anchor + `ahead` older + `behind` newer,
        // all with empty preview and a known IMAP UID in the same folder.
        let mut targets: Vec<(String, u32)> = Vec::new();

        // Anchor itself (only if still blank)
        if let Ok((id, uid)) = conn.query_row(
            "SELECT e.id, m.uid
               FROM emails e
               JOIN imap_uid_map m ON m.email_id = e.id AND m.folder = e.folder
              WHERE e.id = ?1 AND e.preview = ''",
            rusqlite::params![email_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        ) {
            targets.push((id, uid));
        }

        // Older than anchor (date DESC — closest first)
        let mut older_stmt = conn.prepare(
            "SELECT e.id, m.uid
               FROM emails e
               JOIN imap_uid_map m ON m.email_id = e.id AND m.folder = e.folder
              WHERE e.account_id = ?1
                AND e.folder     = ?2
                AND e.preview    = ''
                AND e.date       < ?3
              ORDER BY e.date DESC
              LIMIT ?4"
        ).map_err(|e| e.to_string())?;
        if let Ok(rows) = older_stmt.query_map(
            rusqlite::params![account_id, anchor_folder, anchor_date, ahead as i64],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        ) {
            for r in rows.flatten() { targets.push(r); }
        }

        // Newer than anchor (date ASC — closest first)
        let mut newer_stmt = conn.prepare(
            "SELECT e.id, m.uid
               FROM emails e
               JOIN imap_uid_map m ON m.email_id = e.id AND m.folder = e.folder
              WHERE e.account_id = ?1
                AND e.folder     = ?2
                AND e.preview    = ''
                AND e.date       > ?3
              ORDER BY e.date ASC
              LIMIT ?4"
        ).map_err(|e| e.to_string())?;
        if let Ok(rows) = newer_stmt.query_map(
            rusqlite::params![account_id, anchor_folder, anchor_date, behind as i64],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        ) {
            for r in rows.flatten() { targets.push(r); }
        }

        (settings, anchor_folder, anchor_date, targets)
    };
    let _ = anchor_date; // retained above for the query; not needed further

    if targets.is_empty() {
        return Ok(serde_json::json!({ "updates": [] }));
    }

    let uids: Vec<u32> = targets.iter().map(|(_, u)| *u).collect();
    let uid_to_email_id: std::collections::HashMap<u32, String> = targets
        .into_iter()
        .map(|(id, uid)| (uid, id))
        .collect();

    let mut session = imap_client::connect(&settings)
        .await
        .map_err(|e| format!("IMAP connect failed: {:#}", e))?;

    let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles)
        .await
        .map_err(|e| e.to_string())?;
    let imap_name = remote_folders.iter()
        .find(|(_, mapped)| *mapped == anchor_folder)
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| anchor_folder.clone());

    let fetched = imap_client::fetch_bodies_full_batch(&mut session, &imap_name, &uids, &settings.incoming_server)
        .await
        .unwrap_or_default();

    session.logout().await.ok();

    // Persist and build the response payload.
    let mut updates = Vec::with_capacity(fetched.len());
    {
        let mut conn = state.db.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for (uid, html, preview, auth, has_attach, attach_meta) in &fetched {
            let Some(id) = uid_to_email_id.get(uid) else { continue };
            tx.execute(
                "UPDATE emails SET body = ?2, preview = ?3, auth_results = ?4, has_attachment = ?5 WHERE id = ?1",
                rusqlite::params![id, html, preview, auth, *has_attach as i32],
            ).ok();
            tx.execute("DELETE FROM email_attachments WHERE email_id = ?1", rusqlite::params![id]).ok();
            for (idx, meta) in attach_meta.iter().enumerate() {
                tx.execute(
                    "INSERT INTO email_attachments (email_id, idx, filename, mime_type, size) VALUES (?1,?2,?3,?4,?5)",
                    rusqlite::params![id, idx as i64, meta.filename, meta.mime_type, meta.size as i64],
                ).ok();
            }
            let attachments: Vec<serde_json::Value> = attach_meta.iter().enumerate().map(|(idx, m)| {
                serde_json::json!({
                    "index": idx,
                    "filename": m.filename,
                    "mimeType": m.mime_type,
                    "size": m.size
                })
            }).collect();
            updates.push(serde_json::json!({
                "id": id,
                "body": html,
                "preview": preview,
                "authResults": auth,
                "hasAttachment": *has_attach,
                "attachments": attachments,
            }));
        }
        tx.commit().ok();
    }

    Ok(serde_json::json!({ "updates": updates }))
    }.await;

    if let Ok(value) = &result {
        if let Some(arr) = value.get("updates").and_then(|v| if let serde_json::Value::Array(a) = v { Some(a.clone()) } else { None }) {
            if !arr.is_empty() {
                let payload = events::EmailPreviewsFetchedEvent {
                    account_id: event_account_id,
                    updates: arr,
                    seq,
                };
                events::emit_email_previews_fetched(&app, payload);
            }
        }
    }
    result
}

// ── Attachments ─────────────────────────────────────────

/// Strip any directory component from a MIME `filename` parameter.
///
/// The value comes from the sender, so `../` or an absolute path in it would
/// otherwise steer our temp-file write outside the per-email directory.
fn sanitize_attachment_filename(filename: &str) -> String {
    // Windows drops trailing dots and spaces and treats `:` as a stream
    // separator, so `invoice.exe.` or `a.pdf:x.exe` would land as something else.
    let base = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if base.is_empty() { "attachment".to_string() } else { base.to_string() }
}

/// Extensions that run code or carry it when opened: the default of the synced `blockedFileTypes` setting.
/// Kept in step with src/lib/utils/attachments.ts, which forces Save As for the same set.
const BLOCKED_OPEN_EXTENSIONS: &[&str] = &[
    "exe", "com", "scr", "pif", "cpl", "dll", "sys", "drv",
    "bat", "cmd", "ps1", "ps2", "psc1", "psc2", "psm1", "psd1",
    "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "ws", "wsc", "sct",
    "msi", "msp", "mst", "reg", "inf", "scf", "lnk", "url",
    "gadget", "application", "appref-ms",
    "chm", "hlp", "msc", "xll", "msix", "msixbundle", "appx", "appxbundle", "appinstaller",
    "rdp", "wsb", "msu", "theme",
    "vhd", "vhdx", "html", "htm", "xhtml", "xht", "mht", "mhtml", "svg",
    "py", "pyw", "pyz", "pl", "rb", "jnlp", "xbap", "iqy", "slk", "one", "onepkg",
    "settingcontent-ms", "library-ms", "searchconnector-ms", "diagcab",
    "mdb", "mde", "accde", "ade", "adp", "website", "msh", "msh1", "msh2", "mshxml", "ins", "isp", "shs",
    "app", "command", "tool", "pkg", "dmg", "mpkg",
    "scpt", "scptd", "workflow", "action", "osascript",
    "sh", "bash", "csh", "ksh", "zsh", "fish",
    "run", "bin", "out", "deb", "rpm", "appimage",
    "jar", "class", "apk", "ipa",
    "docm", "dotm", "xlsm", "xltm", "xlam", "pptm", "potm", "ppam", "sldm",
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz",
    "cab", "iso", "img", "wim", "arj", "lzh", "lha", "z",
];

/// Mark-of-the-Web, so Windows, SmartScreen and Office treat an opened attachment as downloaded
/// (Protected View, the block on macros from the internet). Best effort: FAT volumes hold no streams.
fn mark_from_internet(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// The settings key holding the blocked extensions as a JSON array; empty or missing means the default list.
const BLOCKED_TYPES_KEY: &str = "blockedFileTypes";

/// The extensions that are saved, never opened or previewed: the stored list, or the default.
fn blocked_extensions(conn: &rusqlite::Connection) -> Vec<String> {
    let stored: Vec<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [BLOCKED_TYPES_KEY], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let stored: Vec<String> = stored.iter().map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()).collect();
    if stored.is_empty() {
        BLOCKED_OPEN_EXTENSIONS.iter().map(|e| e.to_string()).collect()
    } else {
        stored
    }
}

/// True when an attachment name must be saved, never opened. Matches the final extension, case-insensitively,
/// after trailing dots and spaces are dropped as Windows drops them: "invoice.exe." and "a.tar.GZ " both match.
fn is_blocked_for_open(name: &str, blocked: &[String]) -> bool {
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    match name.rsplit_once('.') {
        Some((_, ext)) => blocked.iter().any(|b| b.eq_ignore_ascii_case(ext.trim())),
        None => false,
    }
}

/// The blocked extensions of `state`'s database.
fn blocked_list(state: &tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    Ok(blocked_extensions(&conn))
}

/// Fetch one attachment's bytes from the server.
///
/// `imap_uid_map.account_id` holds a **login id** (see the `db` module
/// header), and several mailbox views can share one login. The caller's
/// account id is therefore resolved to its login before the UID lookup —
/// matching on the raw account id made every attachment on a shared-login
/// mailbox fail with "Email UID not found".
async fn load_attachment_bytes(
    state: &tauri::State<'_, AppState>,
    account_id: &str,
    email_id: &str,
    attachment_index: usize,
) -> Result<(String, Vec<u8>), String> {
    // Resolve settings + UID + IMAP folder from DB
    let (settings, uid, imap_folder) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings")?;
        // UID and folder from one row: a UID means nothing in another folder.
        let row: Option<(u32, String)> = conn
            .query_row(
                "SELECT m.uid, m.folder FROM imap_uid_map m JOIN emails e ON e.id = m.email_id
                 WHERE m.email_id = ?1 AND m.account_id = ?2
                 ORDER BY m.folder = e.folder DESC LIMIT 1",
                rusqlite::params![email_id, login.as_str()],
                |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)),
            )
            .ok();
        let (uid, folder) = row.ok_or("Email UID not found")?;
        (settings, uid, folder)
    };

    // Fetch raw MIME on the ready connection (warm_imap), or a new one
    let raw = warm_imap::run(&settings, &imap_folder, "attachment fetch", move |s, name| {
        Box::pin(async move { imap_client::fetch_raw(s, &name, uid).await })
    })
    .await
    .map_err(|e| format!("Body fetch failed: {:#}", e))?;

    match attachment_index {
        ALL_ATTACHMENTS => Ok((String::new(), raw.into_bytes())),
        i => imap_client::extract_attachment_bytes(&raw, i).ok_or_else(|| format!("Attachment index {} not found", i)),
    }
}

/// Passed as the index to `load_attachment_bytes` for the whole raw message.
const ALL_ATTACHMENTS: usize = usize::MAX;

/// Where an attachment is written to be opened: its own name in `dir`, reused when the file there already holds
/// the same bytes. A copy held open by another program (the PDF viewer) cannot be overwritten, so different bytes
/// or a refused write go to a numbered subfolder, keeping the name visible in the program that opens it.
fn place_attachment(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    for n in 0u32..1000 {
        let folder = if n == 0 { dir.to_path_buf() } else { dir.join(n.to_string()) };
        let path = folder.join(name);
        if path.exists() {
            if std::fs::read(&path).is_ok_and(|held| held == bytes) {
                return Ok(path);
            }
            continue;
        }
        if std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&path, bytes)).is_ok() {
            mark_from_internet(&path);
            return Ok(path);
        }
    }
    Err(format!("\"{name}\" could not be written to the temporary folder"))
}

#[tauri::command]
async fn open_attachment(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let (filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;

    // A per-email temp directory so different attachments don't collide
    let tmp_dir = opened_attachments_dir().join(&email_id);
    let safe_name = sanitize_attachment_filename(&filename);
    if is_blocked_for_open(&safe_name, &blocked_list(&state)?) {
        return Err(format!("\"{}\" can run code when opened. Use Save As… instead.", safe_name));
    }
    let tmp_path = place_attachment(&tmp_dir, &safe_name, &bytes)?;

    // A missing handler surfaces here as an opaque opener error — name the
    // file so the user knows which one the desktop couldn't open, and that
    // Save As is the way out.
    app.opener()
        .open_path(tmp_path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| format!("No application is registered to open \"{}\" ({}). Use Save As… instead.", filename, e))?;

    Ok(())
}

/// Put an attachment on the clipboard as a file: the copy written for opening, and for a PNG or JPEG the picture too.
#[tauri::command]
async fn copy_attachment(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<(), String> {
    let (filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;
    let safe_name = sanitize_attachment_filename(&filename);
    if is_blocked_for_open(&safe_name, &blocked_list(&state)?) {
        return Err(format!("\"{}\" can run code when opened. Use Save As… instead.", safe_name));
    }
    let path = place_attachment(&opened_attachments_dir().join(&email_id), &safe_name, &bytes)?;
    let lower = safe_name.to_ascii_lowercase();
    let image = if lower.ends_with(".png") {
        Some("PNG")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("JFIF")
    } else {
        None
    };
    file_clipboard::copy_file(&path, image.map(|f| (f, bytes.as_slice())))
}

/// Open a draft's attachment with the system default app. Draft attachments
/// are local file paths recorded in `draft_data` (nothing is uploaded until
/// send), so the path is resolved from the DB by index rather than trusting
/// the caller with an arbitrary path.
#[tauri::command]
fn open_draft_attachment(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let path = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login_id = login::resolve(&conn, &account_id)
            .map_err(|e| e.to_string())?
            .as_str()
            .to_string();
        let raw: String = conn
            .query_row(
                "SELECT draft_data FROM emails
                 WHERE id = ?1 AND account_id = ?2 AND folder = 'drafts' AND draft_data IS NOT NULL",
                rusqlite::params![email_id, login_id],
                |row| row.get(0),
            )
            .map_err(|_| "Draft not found".to_string())?;
        let data: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        data.get("attachments")
            .and_then(|a| a.get(attachment_index))
            .and_then(|a| a.get("path"))
            .and_then(|p| p.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| format!("Attachment index {} not found", attachment_index))?
    };

    if !std::path::Path::new(&path).exists() {
        return Err(format!("File not found: {}", path));
    }
    app.opener().open_path(&path, None::<&str>).map_err(|e| e.to_string())
}

/// Save an attachment to a user-chosen path (the frontend provides save_path via a dialog).
#[tauri::command]
async fn save_attachment(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
    save_path: String,
) -> Result<(), String> {
    let (_filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;

    std::fs::write(&save_path, &bytes).map_err(|e| e.to_string())?;
    mark_from_internet(std::path::Path::new(&save_path));
    Ok(())
}

/// An attachment's bytes for the in-app preview, as a raw buffer. Types that can run code are refused.
#[tauri::command]
async fn attachment_content(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<tauri::ipc::Response, String> {
    let (filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;
    if is_blocked_for_open(&sanitize_attachment_filename(&filename), &blocked_list(&state)?) {
        return Err(format!("\"{filename}\" can run code when opened. Use Save As… instead."));
    }
    Ok(tauri::ipc::Response::new(bytes))
}

/// Save every attachment of a message into `dir`, each under its own name with a number added where one is taken.
/// Types that can run code are left out. Returns how many were saved.
#[tauri::command]
async fn save_all_attachments(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    dir: String,
) -> Result<usize, String> {
    let (_, raw) = load_attachment_bytes(&state, &account_id, &email_id, ALL_ATTACHMENTS).await?;
    let blocked = blocked_list(&state)?;
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let dir = std::path::Path::new(&dir);
    let mut saved = 0;
    let count = imap_client::extract_attachment_meta(&raw).len();
    for (name, bytes) in (0..count).filter_map(|i| imap_client::extract_attachment_bytes(&raw, i)) {
        let safe = sanitize_attachment_filename(&name);
        if is_blocked_for_open(&safe, &blocked) {
            continue;
        }
        let (stem, ext) = match safe.rsplit_once('.') {
            Some((s, e)) => (s.to_string(), format!(".{e}")),
            None => (safe.clone(), String::new()),
        };
        let path = (1..)
            .map(|n| dir.join(if n == 1 { safe.clone() } else { format!("{stem} ({n}){ext}") }))
            .find(|p| !p.exists())
            .expect("an unused name exists");
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        mark_from_internet(&path);
        saved += 1;
    }
    Ok(saved)
}

// ── Calendar invitations (.ics attachments) ─────────────

/// A calendar invitation parsed out of an `.ics` attachment, shown in the
/// reading pane so the user can read it before deciding to import it.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInvite {
    /// iCalendar UID — carried into the imported event so a later update
    /// from the same organizer lands on the same event.
    pub uid: String,
    /// iTIP METHOD: "REQUEST", "CANCEL", "REPLY", "PUBLISH", or "" when absent.
    pub method: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub is_all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub organizer: Option<EventAttendee>,
    pub attendees: Vec<EventAttendee>,
    pub recurrence: Option<RecurrenceParam>,
    pub alert_minutes: Option<i32>,
    /// The zone the organiser wrote the times in, when the file names one.
    /// `start`/`end` are already converted; this is shown so a reader can see
    /// the times are not the organiser's wall clock.
    pub source_tzid: Option<String>,
    /// Attachment filename, so the preview can offer "Save As…" under it.
    pub filename: String,
    /// Why this event cannot be imported (no readable start), or None.
    pub problem: Option<String>,
    /// The file also changes single occurrences of this series; those changes are not imported.
    pub has_changed_occurrences: bool,
    /// The occurrence this invitation changes or cancels, when it is about one occurrence of a series.
    pub recurrence_id: Option<String>,
    /// The invitation's SEQUENCE, kept with the meeting so a later answer echoes it.
    pub sequence: u32,
    /// The invitation's DTSTAMP, which orders two copies of one SEQUENCE.
    pub dtstamp: Option<String>,
}

/// Read the iTIP `METHOD` property from raw iCalendar text.
fn ical_method(ical: &str) -> String {
    for line in ical.lines() {
        // METHOD is a top-level property; it carries no parameters in practice.
        if let Some(rest) = line.trim().strip_prefix("METHOD:") {
            return rest.trim().to_uppercase();
        }
    }
    String::new()
}

/// Read the `SEQUENCE` of the invitation, which a reply must echo back.
/// Absent means 0, per RFC 5545.
fn ical_sequence(ical: &str) -> u32 {
    for line in ical.lines() {
        if let Some(rest) = line.trim().strip_prefix("SEQUENCE:") {
            return rest.trim().parse().unwrap_or(0);
        }
    }
    0
}

/// A display name without the quotes some clients wrap it in; quotes inside the name stay.
fn clean_name(name: &str) -> &str {
    let mut name = name.trim();
    while let Some(inner) = ['\'', '"'].iter().find_map(|&q| name.strip_prefix(q)?.strip_suffix(q)) {
        name = inner.trim();
    }
    name
}

fn invite_attendee(name: &str, email: &str, role: &str, status: Option<&str>) -> EventAttendee {
    let name = clean_name(name);
    EventAttendee {
        name: if name.is_empty() { email.to_string() } else { name.to_string() },
        email: email.to_string(),
        initials: make_initials(name, email),
        color: make_avatar_color(email),
        role: role.to_string(),
        status: status.map(|s| caldav_client::ical_partstat(s).to_string()),
    }
}

/// Parse raw iCalendar text into a previewable invitation.
fn build_calendar_invite(ical: &str, filename: String) -> Result<CalendarInvite, String> {
    let event = caldav_client::parse_ical_event_public(ical, "", "")
        .ok_or("This attachment has no readable calendar event in it.")?;
    Ok(invite_from_event(event, ical_method(ical), filename))
}

/// Largest iCalendar file read for import: 5 MB.
const MAX_CALENDAR_FILE_BYTES: usize = 5 * 1024 * 1024;

/// Every event in an iCalendar file, for the import list; errors are the codes
/// "too-large", "unreadable" and "no-events", which the frontend words. Changes to single
/// occurrences (RECURRENCE-ID) of a series in the same file are folded into
/// that series and flagged; a lone one is listed as its own event.
fn build_calendar_invites(ical: &str, filename: &str) -> Result<Vec<CalendarInvite>, String> {
    let method = ical_method(ical);
    let events = caldav_client::parse_ical_events(ical, "", "");
    if events.is_empty() {
        return Err("no-events".into());
    }
    let masters: std::collections::HashSet<String> = events.iter()
        .filter(|e| e.recurrence_id.is_none()).map(|e| e.uid.clone()).collect();
    let changed: std::collections::HashSet<String> = events.iter()
        .filter(|e| e.recurrence_id.is_some() && masters.contains(&e.uid)).map(|e| e.uid.clone()).collect();
    Ok(events.into_iter()
        .filter(|e| e.recurrence_id.is_none() || !masters.contains(&e.uid))
        .map(|e| {
            let has_changes = changed.contains(&e.uid);
            let mut invite = invite_from_event(e, method.clone(), filename.to_string());
            invite.has_changed_occurrences = has_changes;
            invite
        })
        .collect())
}

fn invite_from_event(event: caldav_client::ParsedEvent, method: String, filename: String) -> CalendarInvite {
    let readable = |t: &str| chrono::NaiveDateTime::parse_from_str(t.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").is_ok();
    let problem = if !readable(&event.dtstart) {
        Some("No readable start time".to_string())
    } else if !readable(&event.dtend) {
        Some("No readable end time".to_string())
    } else {
        None
    };

    let mut recurrence = event.rrule.as_deref().and_then(|r| parse_rrule_to_recurrence(r, &event.dtstart));
    if let (Some(rec), Some(exdates)) = (recurrence.as_mut(), event.exdates.clone()) {
        if !exdates.is_empty() { rec.exdates = Some(exdates); }
    }

    CalendarInvite {
        uid: event.uid,
        method,
        title: event.summary,
        start: event.dtstart,
        end: event.dtend,
        is_all_day: event.is_all_day,
        location: event.location,
        description: event.description,
        organizer: event.organizer.as_ref().map(|(name, email)| invite_attendee(name, email, "required", None)),
        attendees: event.attendees.iter()
            .map(|(name, email, role, partstat)| invite_attendee(name, email, role, Some(partstat)))
            .collect(),
        recurrence,
        alert_minutes: event.alert_minutes,
        source_tzid: event.source_tzid,
        filename,
        problem,
        has_changed_occurrences: false,
        recurrence_id: event.recurrence_id,
        sequence: event.sequence,
        dtstamp: event.dtstamp,
    }
}

/// Read an iCalendar file chosen by the user (file picker, drag and drop or
/// the file association) for the import list. Read as text only; nothing is
/// written and nothing is fetched.
#[tauri::command]
async fn read_calendar_file(path: String) -> Result<Vec<CalendarInvite>, String> {
    let meta = std::fs::metadata(&path).map_err(|_| "unreadable".to_string())?;
    if meta.len() as usize > MAX_CALENDAR_FILE_BYTES {
        return Err("too-large".into());
    }
    let bytes = std::fs::read(&path).map_err(|_| "unreadable".to_string())?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    build_calendar_invites(&String::from_utf8_lossy(&bytes), &name)
}

/// Every event in an `.ics` attachment, for the import list.
#[tauri::command]
async fn read_calendar_attachment(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<Vec<CalendarInvite>, String> {
    let (filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;
    if bytes.len() > MAX_CALENDAR_FILE_BYTES {
        return Err("too-large".into());
    }
    build_calendar_invites(&String::from_utf8_lossy(&bytes), &filename)
}

/// The iCalendar file named on the command line when the app was started by
/// opening one (the .ics file association), if any.
#[tauri::command]
fn launch_calendar_file() -> Option<String> {
    calendar_file_arg(std::env::args().skip(1))
}

/// The first argument that names an existing .ics file.
fn calendar_file_arg(args: impl Iterator<Item = String>) -> Option<String> {
    args.into_iter().find(|a| {
        a.to_lowercase().ends_with(".ics") && std::path::Path::new(a).is_file()
    })
}

/// Parse an `.ics` attachment into a previewable invitation.
///
/// Nothing is written to the calendar here — the frontend shows the result
/// and the user decides whether to import it via `save_calendar_event`.
#[tauri::command]
async fn preview_calendar_attachment(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
) -> Result<CalendarInvite, String> {
    let (filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;
    let mut invite = build_calendar_invite(&String::from_utf8_lossy(&bytes), filename)?;
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    add_recipients_as_attendees(&conn, &email_id, &mut invite);
    add_sender_as_organizer(&conn, &email_id, &mut invite);
    Ok(invite)
}

/// A request without a usable organiser address (winmail.dat can carry an Exchange path in its
/// place) is answered to the person who sent it.
fn add_sender_as_organizer(conn: &Connection, email_id: &str, invite: &mut CalendarInvite) {
    if invite.method != "REQUEST" || invite.organizer.as_ref().is_some_and(|o| o.email.contains('@')) {
        return;
    }
    let Ok((name, email)) = conn.query_row("SELECT from_name, from_email FROM emails WHERE id = ?1", [email_id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else { return };
    if email.contains('@') {
        invite.organizer = Some(invite_attendee(&name, &email, "required", None));
    }
}

/// A meeting converted from winmail.dat often names no attendee: the message's recipients are the
/// ones invited. Their answers are unknown.
fn add_recipients_as_attendees(conn: &Connection, email_id: &str, invite: &mut CalendarInvite) {
    if invite.filename != tnef::MEETING_FILENAME || invite.method != "REQUEST" || !invite.attendees.is_empty() {
        return;
    }
    let Ok(mut stmt) = conn.prepare("SELECT name, email, type FROM email_recipients WHERE email_id = ?1") else { return };
    let Ok(rows) = stmt.query_map([email_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) else { return };
    invite.attendees = rows
        .filter_map(|r| r.ok())
        .map(|(name, email, kind)| invite_attendee(&name, &email, if kind == "cc" { "optional" } else { "required" }, None))
        .collect();
}

/// Fill in meetings filed from winmail.dat without their agenda, place or attendees, from the mail
/// they came in. Only empty fields are written, locally; nothing is sent. Each message is read once.
async fn repair_converted_meetings(app: &tauri::AppHandle, account_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (login_id, list): (String, Vec<(String, i64)>) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login_id = login::resolve(&conn, account_id).map_err(|e| e.to_string())?.as_str().to_string();
        let mut stmt = conn
            .prepare(
                "SELECT e.id, a.idx FROM emails e JOIN email_attachments a ON a.email_id = e.id
                 WHERE e.account_id = ?1 AND a.filename = ?2 AND NOT EXISTS (SELECT 1 FROM meeting_repair_seen s WHERE s.email_id = e.id)
                   AND EXISTS (SELECT 1 FROM calendar_events c WHERE c.account_id = ?1 AND c.organizer_email IS NOT NULL AND COALESCE(c.description, '') = '')
                 LIMIT 10",
            )
            .map_err(|e| e.to_string())?;
        let list = stmt
            .query_map(rusqlite::params![login_id, tnef::MEETING_FILENAME], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        (login_id, list)
    };
    for (email_id, idx) in list {
        // A failed fetch is tried again after the next sync.
        let Ok((filename, bytes)) = load_attachment_bytes(&state, account_id, &email_id, idx.max(0) as usize).await else { continue };
        let invite = build_calendar_invite(&String::from_utf8_lossy(&bytes), filename);
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("INSERT OR IGNORE INTO meeting_repair_seen (email_id) VALUES (?1)", [&email_id]).map_err(|e| e.to_string())?;
        let Ok(mut invite) = invite else { continue };
        add_recipients_as_attendees(&conn, &email_id, &mut invite);
        let view = login::view_of(&conn, account_id).map_err(|e| e.to_string())?;
        let Some(event) = query_events(&conn, &view).into_iter().find(|e| e.uid.as_deref() == Some(invite.uid.as_str())) else { continue };
        conn.execute(
            "UPDATE calendar_events SET description = COALESCE(NULLIF(description, ''), ?3), location = COALESCE(NULLIF(location, ''), ?4)
             WHERE id = ?1 AND account_id = ?2",
            rusqlite::params![event.id, login_id, invite.description, invite.location],
        )
        .map_err(|e| e.to_string())?;
        let known = event.attendees.unwrap_or_default();
        if known.len() <= 1 {
            let missing: Vec<(String, String, String, String)> = invite.attendees.iter()
                .filter(|a| !known.iter().any(|k| k.email.eq_ignore_ascii_case(&a.email)))
                .map(|a| (a.name.clone(), a.email.clone(), a.role.clone(), String::new()))
                .collect();
            insert_attendees(&conn, &event.id, &missing);
        }
    }
    Ok(())
}

/// Inbox messages of the account already looked at for a meeting request to file.
#[tauri::command]
fn filed_meeting_requests(state: tauri::State<'_, AppState>, account_id: String) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT email_id FROM filed_meeting_requests WHERE account_id = ?1").map_err(|e| e.to_string())?;
    let rows = stmt.query_map(rusqlite::params![account_id], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Record messages as looked at, so a meeting removed or declined later is not filed again.
#[tauri::command]
fn mark_meeting_requests_filed(state: tauri::State<'_, AppState>, account_id: String, email_ids: Vec<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    for id in email_ids {
        conn.execute("INSERT OR IGNORE INTO filed_meeting_requests (account_id, email_id) VALUES (?1, ?2)",
                     rusqlite::params![account_id, id]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SenderSignatureInputs {
    /// The stored messages the signature is learned from, newest first.
    basis: String,
    /// The tail learned from exactly these messages, when one is stored.
    cached: Option<String>,
    /// Their bodies, given only when the tail has to be learned again.
    bodies: Vec<String>,
}

/// What a sender's signature is learned from: their newest stored messages with a body. The tail
/// stored for the same messages comes back instead of the bodies.
#[tauri::command]
fn sender_signature_inputs(state: tauri::State<'_, AppState>, address: String) -> Result<SenderSignatureInputs, String> {
    let address = address.trim().to_lowercase();
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, body FROM emails WHERE lower(from_email) = ?1 AND body != ''
               AND folder NOT IN ('drafts', 'deleted', 'junk')
             ORDER BY date DESC LIMIT 10",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String)> = stmt
        .query_map(rusqlite::params![address], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    let basis = rows.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(",");
    let cached: Option<String> = conn
        .query_row(
            "SELECT tail FROM sender_signatures WHERE address = ?1 AND basis = ?2",
            rusqlite::params![address, basis],
            |r| r.get(0),
        )
        .ok();
    let bodies = if cached.is_some() { Vec::new() } else { rows.into_iter().map(|(_, b)| b).collect() };
    Ok(SenderSignatureInputs { basis, cached, bodies })
}

/// Keep the tail learned for a sender from the messages named by `basis`.
#[tauri::command]
fn store_sender_signature(state: tauri::State<'_, AppState>, address: String, basis: String, tail: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO sender_signatures (address, basis, tail) VALUES (?1, ?2, ?3)",
        rusqlite::params![address.trim().to_lowercase(), basis, tail],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// RSVP to a meeting invitation: mail the organiser an iTIP reply.
///
/// `response` is "accepted", "declined" or "tentative". Returns the address
/// the reply went to, so the UI can say who was told.
///
/// This sends mail the moment it is called — the confirmation is the user
/// clicking Accept/Decline/Tentative in the invitation preview.
#[tauri::command]
async fn respond_to_calendar_invite(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
    attachment_index: usize,
    response: String,
    comment: Option<String>,
) -> Result<String, String> {
    let (partstat, verb) = rsvp_words(&response)?;

    let (_filename, bytes) = load_attachment_bytes(&state, &account_id, &email_id, attachment_index).await?;
    let ical = String::from_utf8_lossy(&bytes).to_string();

    let mut event = caldav_client::parse_ical_event_public(&ical, "", "")
        .ok_or("This attachment has no readable calendar event in it.")?;
    // The answer joins the invitation's conversation.
    let (invitation_id, sender): (String, Option<(String, String)>) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT COALESCE(message_id, ''), from_name, from_email FROM emails WHERE id = ?1", rusqlite::params![email_id],
            |r| Ok((r.get(0)?, Some((r.get(1)?, r.get(2)?)))))
            .unwrap_or_default()
    };
    // As in the preview: no usable organiser address means the answer goes to the sender.
    if !event.organizer.as_ref().is_some_and(|(_, e)| e.contains('@')) {
        if let Some(from) = sender.filter(|(_, e)| e.contains('@')) { event.organizer = Some(from); }
    }
    send_rsvp(&app, &state, &account_id, &event, ical_sequence(&ical), partstat, verb, &invitation_id, comment.as_deref().unwrap_or_default()).await
}

/// Change the user's answer to a meeting already in the calendar: mail the
/// organiser an iTIP reply. The caller saves the new answer on the event.
/// Sends only when called — the confirmation is the user pressing the button.
#[tauri::command]
async fn respond_to_calendar_event(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    event_id: String,
    response: String,
    comment: Option<String>,
) -> Result<String, String> {
    let (partstat, verb) = rsvp_words(&response)?;
    let (event, sequence) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let view = login::view_of(&conn, &account_id).map_err(|e| e.to_string())?;
        let event = query_events(&conn, &view).into_iter().find(|e| e.id == event_id)
            .ok_or("The event is no longer in the calendar.")?;
        // The answer echoes the meeting's SEQUENCE, or the organiser takes it for one to an older version.
        let sequence: i64 = conn.query_row(
            "SELECT sequence FROM calendar_events WHERE id = ?1",
            rusqlite::params![event_id], |r| r.get(0),
        ).unwrap_or(0);
        (event, sequence.max(0) as u32)
    };
    let organizer = event.organizer.as_ref().ok_or("This event names no organiser to reply to.")?;
    let parsed = caldav_client::ParsedEvent {
        uid: event.uid.clone().unwrap_or_else(|| event.id.clone()),
        summary: event.title.clone(),
        dtstart: event.start.clone(),
        dtend: event.end.clone(),
        location: None,
        description: None,
        is_all_day: event.is_all_day,
        organizer: Some((organizer.name.clone(), organizer.email.clone())),
        attendees: event.attendees.clone().unwrap_or_default().iter()
            .map(|a| (a.name.clone(), a.email.clone(), a.role.clone(), a.status.clone().unwrap_or_default()))
            .collect(),
        rrule: None,
        exdates: None,
        alert_minutes: None,
        source_tzid: None,
        dtstamp: None,
        recurrence_id: None, changed: None,
        sequence,
        resource_url: String::new(),
        etag: String::new(),
    };
    send_rsvp(&app, &state, &account_id, &parsed, sequence, partstat, verb, "", comment.as_deref().unwrap_or_default()).await
}

/// Show a followed meeting as free (TRANSP) on its server copy. Nothing else in the copy changes, so a
/// scheduling server sends no reply of its own. A local calendar keeps no free or busy.
#[tauri::command]
async fn mark_event_free(state: tauri::State<'_, AppState>, account_id: String, uid: String) -> Result<(), String> {
    let (dav, login_id, url) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let url: String = conn
            .query_row("SELECT resource_url FROM caldav_resource_state WHERE account_id = ?1 AND uid = ?2",
                rusqlite::params![login.as_str(), uid], |r| r.get(0))
            .unwrap_or_default();
        let dav = sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())?;
        (dav, login.as_str().to_string(), url)
    };
    let (Some(dav), true) = (dav, url.starts_with("http")) else { return Ok(()) };
    let err = |e: anyhow::Error| format!("{e:#}");
    let (ics, etag) = caldav_client::get_ical(&url, &dav.username, &dav.password).await.map_err(err)?;
    caldav_client::put_ical_if_match(&url, &dav.username, &dav.password, with_free_time(&ics), &etag).await.map_err(err)?;
    // The stored ETag stays old, so the next sync reads the copy again.
    log::info!("Followed meeting marked free [{login_id}]");
    Ok(())
}

/// The iCalendar text with every event transparent, which free/busy counts as free.
fn with_free_time(ical: &str) -> String {
    let mut out = String::new();
    for line in ical.split_inclusive('\n') {
        if line.starts_with("TRANSP:") {
            continue;
        }
        if line.trim_end() == "END:VEVENT" {
            out.push_str("TRANSP:TRANSPARENT\r\n");
        }
        out.push_str(line);
    }
    out
}

fn rsvp_words(response: &str) -> Result<(&'static str, &'static str), String> {
    match response.to_lowercase().as_str() {
        "accepted" => Ok(("ACCEPTED", "Accepted")),
        "declined" => Ok(("DECLINED", "Declined")),
        "tentative" => Ok(("TENTATIVE", "Tentatively accepted")),
        other => Err(format!("Unknown response \"{}\"", other)),
    }
}

/// Mail `event`'s organiser an iTIP REPLY with `partstat` from the account's
/// address. Returns the organiser's address.
#[allow(clippy::too_many_arguments)]
async fn send_rsvp(
    app: &tauri::AppHandle,
    state: &tauri::State<'_, AppState>,
    account_id: &str,
    event: &caldav_client::ParsedEvent,
    sequence: u32,
    partstat: &str,
    verb: &str,
    in_reply_to: &str,
    comment: &str,
) -> Result<String, String> {
    let comment = comment.trim();
    let email_id = &event.uid;
    let (_organizer_name, organizer_email) = event.organizer.clone()
        .ok_or("This invitation names no organiser to reply to.")?;

    // Who is replying: the mailbox this invitation was read in.
    let (settings, my_email, my_name, my_alias) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings")?;
        let (name, email, alias): (String, String, String) = conn
            .query_row(
                "SELECT name, email, alias FROM accounts WHERE id = ?1",
                rusqlite::params![account_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2).unwrap_or_default())),
            )
            .map_err(|e| e.to_string())?;
        (settings, email, name, alias)
    };

    // Prefer the ATTENDEE entry the organiser addressed to us: replying under
    // the exact address and CN they invited is what lets their calendar match
    // the answer to the right row.
    let mine = event.attendees.iter().find(|(_, email, _, _)| {
        email.eq_ignore_ascii_case(&my_email) || (!my_alias.is_empty() && email.eq_ignore_ascii_case(&my_alias))
    });
    if mine.is_none() {
        log::warn!(
            "RSVP [{}]: {} is not listed as an attendee; replying under it anyway",
            email_id, my_email
        );
    }
    let (reply_name, reply_email) = match mine {
        Some((name, email, _, _)) => (name.clone(), email.clone()),
        None => (my_name.clone(), my_email.clone()),
    };

    let reply_ics = caldav_client::build_imip_reply(
        event, sequence, &reply_name, &reply_email, partstat, comment,
    );
    let subject = format!("{}: {}", verb, event.summary);
    let mut html_body = format!(
        "<p>{} <strong>{}</strong>.</p>",
        verb, event.summary.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    );
    if !comment.is_empty() {
        html_body.push_str(&format!("<p>{}</p>", invitations::html_escape(comment).replace('\n', "<br>")));
    }

    let domain = reply_email.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let message_id = format!("<{}@{}>", uuid::Uuid::new_v4(), domain);
    let raw = smtp_client::send_invitation_reply(
        &settings, &reply_email, &reply_name, &organizer_email, &subject, &html_body, &reply_ics, &message_id, in_reply_to,
    )
    .await
    .map_err(|e| format!("Couldn't send the reply: {:#}", e))?;

    log::info!("RSVP [{}]: {} sent", email_id, partstat);
    // Listed in Sent at once, as any sent message; the server copy follows.
    let sent = smtp_client::OutboundEmail {
        to: vec![organizer_email.clone()], cc: Vec::new(), bcc: Vec::new(), subject, body_html: html_body,
        attachments: Vec::new(), reply_to_email_id: None, in_reply_to: in_reply_to.to_string(), references: in_reply_to.to_string(),
    };
    mail_service::list_sent_locally(&state.db, account_id, &reply_name, &reply_email, &message_id, &sent);
    let _ = tauri::Emitter::emit(app, "mail:local-change", ());
    let account = account_id.to_string();
    tauri::async_runtime::spawn(async move { mail_service::save_to_sent(&settings, &account, &raw).await });
    Ok(organizer_email)
}

// ── SMTP send command ───────────────────────────────────

/// Send an emoji reaction to a message; see `mail_service::send_reaction`.
#[tauri::command]
async fn send_reaction(state: tauri::State<'_, AppState>, app: tauri::AppHandle, account_id: String, email_id: String, emoji: String) -> Result<(), String> {
    mail_service::send_reaction(&state.db, &app, &account_id, &email_id, &emoji).await
}

#[tauri::command]
async fn send_email(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email: smtp_client::OutboundEmail,
) -> Result<(), String> {
    let seq = state.next_seq();
    mail_service::send_email(&state.db, &app, seq, &account_id, &email).await
}

/// A message in the local Outbox: queued, being sent, or failed.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct OutboxEntry {
    id: String,
    to: Vec<String>,
    cc: Vec<String>,
    bcc: Vec<String>,
    subject: String,
    body_html: String,
    attachments: Vec<smtp_client::AttachmentInfo>,
    /// 'pending', 'sending' or 'failed'.
    status: String,
    error: Option<String>,
    created_at: String,
    reply_to_email_id: Option<String>,
}

/// The account's Outbox: every message not yet accepted by the server, oldest first.
#[tauri::command]
fn list_outbox(state: tauri::State<'_, AppState>, account_id: String) -> Result<Vec<OutboxEntry>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(
        "SELECT id, to_addrs, cc_addrs, bcc_addrs, subject, body_html, attachments, status, error, created_at, reply_to_email_id
         FROM outbox_queue WHERE account_id = ?1 AND status IN ('pending', 'sending', 'failed') ORDER BY created_at",
    ).map_err(|e| e.to_string())?;
    let json = |s: String| serde_json::from_str(&s).unwrap_or_default();
    let rows = stmt.query_map(rusqlite::params![account_id], |r| {
        Ok(OutboxEntry {
            id: r.get(0)?,
            to: json(r.get(1)?),
            cc: json(r.get(2)?),
            bcc: json(r.get(3)?),
            subject: r.get(4)?,
            body_html: r.get(5)?,
            attachments: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
            status: r.get(7)?,
            error: r.get(8)?,
            created_at: r.get(9)?,
            reply_to_email_id: r.get(10)?,
        })
    }).map_err(|e| e.to_string())?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Put a failed Outbox message back in the queue with a fresh retry window.
#[tauri::command]
fn retry_outbox_message(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE outbox_queue SET status = 'pending', error = NULL, first_failed_at = NULL WHERE id = ?1 AND status = 'failed'",
        rusqlite::params![id],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

/// Remove a message from the Outbox. `keep_files` leaves its attachment copies
/// for a composer that reopens the message to edit it.
#[tauri::command]
fn delete_outbox_message(state: tauri::State<'_, AppState>, id: String, keep_files: bool) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let removed = conn.execute("DELETE FROM outbox_queue WHERE id = ?1 AND status != 'sending'", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    if removed == 0 {
        return Err("The message is being sent".into());
    }
    if !keep_files {
        smtp_client::remove_spool(&state.storage_dir, &id);
    }
    Ok(())
}

/// Queue a message in the Outbox to be sent once `delay_secs` have passed, by
/// the flush that follows. Returns its Outbox id.
#[tauri::command]
fn queue_delayed_email(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email: smtp_client::OutboundEmail,
    delay_secs: i64,
) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let from_email: String = conn
        .query_row("SELECT email FROM accounts WHERE id = ?1", rusqlite::params![account_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let (id, _, _) = smtp_client::queue_email(&conn, &state.storage_dir, &account_id, &email, &from_email)
        .map_err(|e| e.to_string())?;
    let due = (chrono::Utc::now() + chrono::Duration::seconds(delay_secs)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    conn.execute("UPDATE outbox_queue SET send_after = ?2 WHERE id = ?1", rusqlite::params![id, due])
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Make a delayed Outbox message due `delay_secs` from now (0: the next flush sends it).
#[tauri::command]
fn reschedule_outbox_message(state: tauri::State<'_, AppState>, id: String, delay_secs: i64) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let due = (chrono::Utc::now() + chrono::Duration::seconds(delay_secs)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    conn.execute("UPDATE outbox_queue SET send_after = ?2 WHERE id = ?1", rusqlite::params![id, due])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Start or stop the IMAP IDLE watch on the Inbox of the account's login, by its inbox push setting.
#[tauri::command]
async fn watch_inbox(app: tauri::AppHandle, account_id: String) -> Result<(), String> {
    inbox_idle::watch(&app, &account_id)
}

/// Leave the mailing list a message came from, by its List-Unsubscribe header:
/// the One-Click POST when offered over HTTPS (RFC 8058), else a message to its
/// mailto: target (RFC 2369). Returns the web address to open in the browser
/// when the list offers only that.
#[tauri::command]
async fn unsubscribe(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    email_id: String,
) -> Result<Option<String>, String> {
    let (header, one_click): (String, bool) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT list_unsubscribe, list_unsubscribe_post FROM emails WHERE id = ?1",
            rusqlite::params![email_id],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .map_err(|e| e.to_string())?
    };
    let targets = imap_client::unsubscribe_targets(&header);
    let scheme_is = |t: &String, s: &str| t.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s));
    let https = targets.iter().find(|t| scheme_is(t, "https:"));

    if let (true, Some(url)) = (one_click, https) {
        // No cookies and no credentials go with it (RFC 8058 §3.1).
        let posted = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(identity::http_user_agent())
            .build()
            .map_err(|e| e.to_string())?
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body("List-Unsubscribe=One-Click")
            .send()
            .await;
        match posted {
            Ok(r) if r.status().is_success() => return Ok(None),
            Ok(r) => log::warn!("unsubscribe [{}]: one-click POST answered {}", email_id, r.status()),
            Err(e) => log::warn!("unsubscribe [{}]: one-click POST failed: {}", email_id, e),
        }
    }

    if let Some(mailto) = targets.iter().find(|t| scheme_is(t, "mailto:")) {
        let parsed = url::Url::parse(mailto).map_err(|e| e.to_string())?;
        let address = percent_decode(parsed.path());
        let param = |name: &str| parsed.query_pairs().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.into_owned());
        let body = param("body").unwrap_or_else(|| "unsubscribe".into());
        let email = smtp_client::OutboundEmail {
            to: vec![address],
            cc: Vec::new(),
            bcc: Vec::new(),
            subject: param("subject").unwrap_or_else(|| "unsubscribe".into()),
            body_html: body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"),
            attachments: Vec::new(),
            reply_to_email_id: None,
            in_reply_to: String::new(),
            references: String::new(),
        };
        let seq = state.next_seq();
        mail_service::send_email(&state.db, &app, seq, &account_id, &email).await?;
        return Ok(None);
    }

    targets
        .iter()
        .find(|t| scheme_is(t, "https:") || scheme_is(t, "http:"))
        .cloned()
        .map(Some)
        .ok_or_else(|| "The message names no way to unsubscribe".to_string())
}

/// Who an unsubscribe for the message reaches, for the question asked first:
/// the web host the One-Click POST or page goes to, or the mailto address.
#[tauri::command]
fn unsubscribe_target(state: tauri::State<'_, AppState>, email_id: String) -> Result<String, String> {
    let (header, one_click): (String, bool) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT list_unsubscribe, list_unsubscribe_post FROM emails WHERE id = ?1",
            rusqlite::params![email_id],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .map_err(|e| e.to_string())?
    };
    let targets = imap_client::unsubscribe_targets(&header);
    let scheme_is = |t: &String, s: &str| t.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s));
    let host = |t: &String| url::Url::parse(t).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| t.clone());
    if let (true, Some(https)) = (one_click, targets.iter().find(|t| scheme_is(t, "https:"))) {
        return Ok(host(https));
    }
    if let Some(mailto) = targets.iter().find(|t| scheme_is(t, "mailto:")) {
        let address = mailto[7..].split('?').next().unwrap_or_default();
        return Ok(percent_decode(address));
    }
    targets
        .iter()
        .find(|t| scheme_is(t, "https:") || scheme_is(t, "http:"))
        .map(host)
        .ok_or_else(|| "The message names no way to unsubscribe".to_string())
}

/// `%XX` escapes decoded; anything malformed is kept as written.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Flush the outbox queue (retry pending sends).
#[tauri::command]
async fn flush_outbox(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<usize, String> {
    let (settings, from_email, from_name) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings")?;
        let (name, email_addr): (String, String) = conn
            .query_row(
                "SELECT name, email FROM accounts WHERE id = ?1",
                rusqlite::params![account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        (settings, email_addr, name)
    };

    // Rows stuck in 'sending' are crash debris only before any send of this process has started.
    let first_flush = state.reconciled_outboxes.lock().map_err(|e| e.to_string())?.insert(account_id.clone());
    if first_flush {
        if let Err(e) = smtp_client::reconcile_sending(state.db.clone(), &account_id, &settings).await {
            log::warn!("reconcile_sending error for {}: {}", account_id, e);
        }
    }

    // Read pending queue entries (after reconcile, these include anything we
    // flipped back from 'sending').
    let conn_data: Vec<(String, String, String, String, String, String, String, String, Option<String>)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn.prepare(
            "SELECT id, to_addrs, cc_addrs, bcc_addrs, subject, body_html, attachments, message_id, reply_to_email_id
             FROM outbox_queue WHERE account_id = ?1 AND status = 'pending'
               AND (send_after IS NULL OR send_after <= ?2) ORDER BY created_at"
        ).map_err(|e| e.to_string())?;
        let out = stmt
            .query_map(rusqlite::params![account_id, chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        out
    };

    let storage_dir = state.storage_dir.clone();
    let mut sent_count = 0usize;

    for (id, to_json, cc_json, bcc_json, subject, body_html, att_json, message_id, reply_to) in conn_data {
        let email = smtp_client::OutboundEmail {
            to: serde_json::from_str(&to_json).unwrap_or_default(),
            cc: serde_json::from_str(&cc_json).unwrap_or_default(),
            bcc: serde_json::from_str(&bcc_json).unwrap_or_default(),
            subject: subject.clone(),
            body_html,
            attachments: serde_json::from_str(&att_json).unwrap_or_default(),
            reply_to_email_id: reply_to.clone(),
            in_reply_to: String::new(),
            references: String::new(),
        };

        // Marked as sending before the SMTP call so reconcile_sending recovers a crash at the next start.
        // Claiming only a row still pending keeps two overlapping flushes from sending it twice.
        let email = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            let claimed = conn.execute("UPDATE outbox_queue SET status = 'sending' WHERE id = ?1 AND status = 'pending'", rusqlite::params![id]).unwrap_or(0);
            if claimed == 0 { continue; }
            smtp_client::with_thread_headers(&conn, &email)
        };

        let mid = if message_id.is_empty() { None } else { Some(message_id.as_str()) };
        match smtp_client::send_email(&settings, &from_email, &from_name, &email, mid).await {
            Ok(raw) => {
                {
                    let conn = state.db.lock().map_err(|e| e.to_string())?;
                    conn.execute("UPDATE outbox_queue SET status = 'sent' WHERE id = ?1", rusqlite::params![id]).ok();
                }
                // Same Sent-folder save the interactive path does — the retry
                // path used to omit it, leaving no Sent copy on non-Proton
                // accounts after a retry-after-failure.
                mail_service::save_to_sent(&settings, &account_id, &raw).await;
                mail_service::list_sent_locally(&state.db, &account_id, &from_name, &from_email, &message_id, &email);
                smtp_client::remove_spool(&storage_dir, &id);
                if let Some(reply_id) = reply_to.as_deref() {
                    mail_service::mark_original_replied(&state.db, &app, &account_id, reply_id).await;
                }
                let _ = app.emit("mail:sent", account_id.clone());
                sent_count += 1;
            }
            Err(e) => {
                let detail = format!("{:#}", e);
                log::error!("Outbox retry failed for account {} queue entry {}: {}", account_id, id, detail);
                let outcome = mail_service::note_send_failure(&state.db, &id, &detail).await;
                let (transient, msg) = match outcome {
                    mail_service::FailureOutcome::Retrying =>
                        (true, format!("Sending delayed, will keep trying: {}", detail)),
                    mail_service::FailureOutcome::Failed =>
                        (false, format!("Couldn't send — kept in the Outbox: {}", detail)),
                };
                let seq = state.next_seq();
                events::emit_mail_send_failed(&app, &account_id, &msg, transient, &subject, seq);
            }
        }
    }

    retry_invitations(&app, &state.db, &account_id, &settings).await;

    Ok(sent_count)
}

// ── Auto-discovery command ───────────────────────────────

#[tauri::command]
async fn discover_mail_settings(email: String) -> Result<autodiscover::DiscoveredConfig, String> {
    autodiscover::discover(&email)
        .await
        .map_err(|e| {
            log::error!("Mail auto-discovery failed for {}: {}", email, e);
            format!("Auto-discovery failed: {:#}", e)
        })
}

// ── Connection test commands ────────────────────────────

#[tauri::command]
async fn test_imap_connection(settings: sync_state::MailServerSettings) -> Result<(), String> {
    let mut session = imap_client::connect(&settings)
        .await
        .map_err(|e| {
            log::error!("IMAP connection test failed for server {}:{}: {:#}", settings.incoming_server, settings.incoming_port, e);
            format!("IMAP connection failed: {:#}", e)
        })?;
    session.logout().await.ok();
    Ok(())
}

#[tauri::command]
async fn test_smtp_connection(settings: sync_state::MailServerSettings) -> Result<(), String> {
    smtp_client::test_connection(&settings)
        .await
        .map_err(|e| {
            log::error!("SMTP connection test failed for server {}:{}: {:#}", settings.smtp_server, settings.smtp_port, e);
            format!("SMTP connection failed: {:#}", e)
        })
}

#[tauri::command]
fn google_sign_in_available() -> bool {
    google_oauth::is_configured()
}

/// Sign in to Google in the browser; returns the value for the password fields and Gmail's display name.
#[tauri::command]
async fn google_sign_in(app: tauri::AppHandle, login_hint: String) -> Result<(String, String), String> {
    use tauri_plugin_opener::OpenerExt;
    google_oauth::sign_in(&login_hint, |url| {
        app.opener().open_url(url, None::<&str>).map_err(|e| anyhow::anyhow!("Could not open the browser: {}", e))
    })
    .await
    .map_err(|e| format!("{:#}", e))
}

/// The calendars on a CalDAV server, found through its calendar-home-set, for
/// the setup picker. Nothing is stored.
#[tauri::command]
async fn list_caldav_calendars(url: String, username: String, password: String) -> Result<Vec<caldav_client::CalendarInfo>, String> {
    caldav_client::discover_calendars(&normalize_url(&url), &username, &password)
        .await
        .map(|(_, calendars, _)| calendars.into_iter().filter(|c| c.holds("VEVENT")).collect())
        .map_err(|e| {
            log::error!("CalDAV calendar discovery failed for {}: {:#}", url, e);
            format!("CalDAV discovery failed: {:#}", e)
        })
}

/// The calendar and contacts addresses of the server at `server`, found with one login. Contacts only that host.
#[tauri::command]
async fn discover_dav_services(server: String, username: String, password: String) -> Result<dav_discovery::Discovery, String> {
    let url = dav_discovery::parse_server(&server)?;
    let auth = google_oauth::dav_authorisation(url.as_str(), &username, &password).await.map_err(|e| format!("{e:#}"))?;
    let transport = dav_discovery::Http::new(auth)?;
    Ok(dav_discovery::discover(&transport, &url).await)
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct CalendarChoice {
    url: String,
    display_name: String,
    color: String,
    visible: bool,
}

/// Record which server calendars the user picked. The sync keeps the visible
/// flag, so unpicked calendars stay hidden.
#[tauri::command]
fn set_caldav_calendar_choice(
    state: tauri::State<'_, AppState>,
    account_id: String,
    calendars: Vec<CalendarChoice>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let lg = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
    for c in &calendars {
        // The 'refetch' ctag, not '': sync_calendars deletes empty-ctag rows without events as phantoms.
        conn.execute(
            "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible, calendar_group)
             VALUES (?1, ?2, 'refetch', ?3, ?4, ?5, 'my')
             ON CONFLICT(account_id, collection_url) DO UPDATE SET visible = excluded.visible",
            rusqlite::params![lg.as_str(), c.url, c.display_name, c.color, c.visible as i32],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn test_caldav_connection(url: String, username: String, password: String) -> Result<(), String> {
    caldav_client::test_connection(&url, &username, &password)
        .await
        .map_err(|e| {
            log::error!("CalDAV connection test failed for {}: {:#}", url, e);
            format!("CalDAV connection failed: {:#}", e)
        })
}

#[tauri::command]
async fn test_carddav_connection(url: String, username: String, password: String) -> Result<(), String> {
    carddav_client::test_connection(&url, &username, &password)
        .await
        .map_err(|e| {
            log::error!("CardDAV connection test failed for {}: {:#}", url, e);
            format!("CardDAV connection failed: {:#}", e)
        })
}

// ── CalDAV sync command ─────────────────────────────────

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
struct CalSyncResult {
    new_count: usize,
    updated_count: usize,
    deleted_count: usize,
}

#[tauri::command]
async fn sync_calendars(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<CalSyncResult, String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();

    // Per-login, like sync_mail. This is the biggest win of the three: today
    // each account re-runs the full CalDAV PROPFIND discovery waterfall, so two
    // accounts on one login discovered the same calendars twice, every sync.
    // `account_id` is rebound to the login id for the body — see sync_mail.
    let account_id: String = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        login::resolve(&conn, &account_id).map_err(|e| e.to_string())?.to_string()
    };
    let _in_flight = match SyncGuard::acquire(&state.syncing_logins, &format!("caldav:{}", account_id)) {
        Some(g) => g,
        // Coalesced: another account on this login is already syncing calendars.
        // Still emit the completion echo, keyed to the REQUESTING account — the
        // frontend increments the network counter per fireSyncCalendars call and
        // only decrements on this event. Skipping it here strands that increment
        // and the activity indicator spins until the watchdog reaps it.
        None => {
            events::emit_calendar_sync_completed(&app, events::CalendarSyncCompletedEvent {
                account_id: event_account_id, ok: true,
                new_count: 0, updated_count: 0, deleted_count: 0, error: None, seq,
            });
            return Ok(CalSyncResult::default());
        }
    };

    let result: Result<CalSyncResult, String> = async {
    log::info!("sync_calendars: starting for login {}", account_id);
    let dav_settings = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync_state::load_caldav_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or("No CalDAV settings configured")?
    };

    // Discover calendars
    let caldav_url = normalize_url(&dav_settings.url);
    let (_home_set_url, calendars, default_cal_url) = caldav_client::discover_calendars(
        &caldav_url, &dav_settings.username, &dav_settings.password,
    )
    .await
    .map_err(|e| {
        log::error!("CalDAV discovery failed for account {}: {}", account_id, e);
        format!("CalDAV discovery failed: {:#}", e)
    })?;
    // A task list that holds no events belongs to the Tasks view, not the calendar.
    let calendars: Vec<_> = calendars.into_iter().filter(|c| c.holds("VEVENT")).collect();

    // ── Clean up phantom collection rows ──────────────────────────────────
    // These are http-URL rows with empty ctag that were created by a previous MKCALENDAR
    // run before we switched to using the canonical server URL.  They have no events or
    // resource-state entries, so they are safe to delete.
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM caldav_collection_state
             WHERE account_id = ?1
               AND collection_url LIKE 'http%'
               AND (ctag = '' OR ctag IS NULL)
               AND NOT EXISTS (
                   SELECT 1 FROM calendar_events e
                   WHERE e.account_id = caldav_collection_state.account_id
                     AND e.calendar_id = caldav_collection_state.collection_url
               )",
            rusqlite::params![account_id],
        ).ok();
    }

    // ── Local calendars are never pushed ──────────────────────────────────
    // With CalDAV the server's calendars are the account's calendars. A local
    // calendar stays only while it still holds events.
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM caldav_collection_state
             WHERE account_id = ?1
               AND collection_url NOT LIKE 'http%'
               AND NOT EXISTS (
                   SELECT 1 FROM calendar_events e
                   WHERE e.account_id = caldav_collection_state.account_id
                     AND e.calendar_id = caldav_collection_state.collection_url
               )",
            rusqlite::params![account_id],
        ).ok();
    }

    // Classify each calendar into "my" or "other" group.
    // "other" = system/auto-generated calendars (Birthdays, Holidays).
    // "my"    = user-created calendars + the provider's default calendar.
    // The provider's default calendar (identified via RFC 6638
    // schedule-default-calendar-URL) is renamed to "Calendar" since providers
    // often name it after the account holder (e.g. "Nakamoto, Takeshi").
    let well_known_other: std::collections::HashSet<&str> =
        ["birthdays", "holidays", "anniversaries"].iter().copied().collect();

    // Rename the provider's default calendar to "Calendar".
    let well_known_names: std::collections::HashSet<&str> =
        ["personal", "work", "birthdays", "holidays", "anniversaries", "calendar"].iter().copied().collect();

    let mut calendars = calendars;
    // Meeting requests are filed here at sync; the heuristic below names it when the server does not.
    let mut default_url = default_cal_url.clone();
    if let Some(ref default_url) = default_cal_url {
        // RFC 6638: use the server-advertised default calendar URL
        for cal in calendars.iter_mut() {
            if cal.url == *default_url {
                log::info!("CalDAV: renaming default calendar \"{}\" → \"Calendar\" (via schedule-default-calendar-URL)", cal.display_name);
                cal.display_name = "Calendar".to_string();
            }
        }
    } else {
        // Fallback: if no schedule-default-calendar-URL, the provider's default
        // is typically the one with a name that doesn't match any well-known
        // calendar name (providers name it after the account holder).
        // Only apply when exactly one calendar matches — multiple candidates are
        // ambiguous and collapsing them all to "Calendar" produces duplicates.
        let candidate_count = calendars.iter().filter(|cal| {
            let lower = cal.display_name.to_lowercase();
            !well_known_names.contains(lower.as_str()) && !well_known_other.contains(lower.as_str())
        }).count();
        if candidate_count == 1 {
            for cal in calendars.iter_mut() {
                let lower = cal.display_name.to_lowercase();
                if !well_known_names.contains(lower.as_str()) && !well_known_other.contains(lower.as_str()) {
                    log::info!("CalDAV: renaming likely default calendar \"{}\" → \"Calendar\" (name heuristic)", cal.display_name);
                    cal.display_name = "Calendar".to_string();
                    default_url = Some(cal.url.clone());
                }
            }
        } else if candidate_count > 1 {
            log::info!("CalDAV: skipping default-calendar rename heuristic — {} ambiguous candidates", candidate_count);
        }
    }

    let cal_groups: std::collections::HashMap<String, &str> = calendars.iter().map(|cal| {
        let lower_name = cal.display_name.to_lowercase();
        let group = if well_known_other.contains(lower_name.as_str()) {
            "other"
        } else {
            "my"
        };
        (cal.url.clone(), group)
    }).collect();

    let mut total_new = 0usize;
    let mut total_updated = 0usize;
    let mut total_deleted = 0usize;

    for cal in &calendars {
        let calendar_group = cal_groups.get(&cal.url).copied().unwrap_or("my");
        let known_ctag = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            conn.query_row(
                "SELECT ctag FROM caldav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
                rusqlite::params![account_id, cal.url],
                |row| row.get::<_, String>(0),
            ).unwrap_or_default()
        };

        let known_etags: Vec<(String, String, String)> = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn.prepare(
                "SELECT resource_url, etag, event_id FROM caldav_resource_state
                 WHERE account_id = ?1 AND collection_url = ?2"
            ).map_err(|e| e.to_string())?;
            let results: Vec<(String, String, String)> = stmt.query_map(rusqlite::params![account_id, cal.url], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
            results
        };

        let (new_events, updated_events, deleted_urls) = caldav_client::sync_calendar(
            &cal.url, &dav_settings.username, &dav_settings.password,
            &known_etags, &known_ctag, &cal.ctag,
        )
        .await
        .map_err(|e| {
            log::error!(
                "CalDAV sync failed for account {} calendar {} ({}): {}",
                account_id,
                cal.display_name,
                cal.url,
                e
            );
            format!("CalDAV sync failed for {}: {:#}", cal.display_name, e)
        })?;

        {
            let conn = state.db.lock().map_err(|e| e.to_string())?;

            // Ensure collection entry exists; always update group and display_name
            // but preserve user's visible flag via ON CONFLICT
            conn.execute(
                "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible, calendar_group)
                 VALUES (?1, ?2, '', ?3, ?4, 1, ?5)
                 ON CONFLICT(account_id, collection_url) DO UPDATE SET
                     calendar_group=excluded.calendar_group,
                     display_name=excluded.display_name",
                rusqlite::params![account_id, cal.url, cal.display_name, cal.color, calendar_group],
            ).ok();

            for evt in &new_events {
                let event_id = uuid::Uuid::new_v4().to_string();
                let exdates_csv = evt.exdates.as_ref().map(|v| v.join(","));
                let (org_name, org_email) = evt.organizer.clone().unzip();
                conn.execute(
                    // No DTSTAMP: a server's copy carries its own revision time, not the organiser's.
                    "INSERT OR IGNORE INTO calendar_events
                     (id, account_id, title, start, end, color, location, description, is_all_day, calendar_id, is_online_meeting, rrule, exdates, alert_minutes, organizer_name, organizer_email, sequence, source_tzid, changed_occurrences)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,?11,?12,?13,?14,?15,?16,?17,?18)",
                    rusqlite::params![
                        event_id, account_id, evt.summary, evt.dtstart, evt.dtend,
                        cal.color, evt.location, evt.description, evt.is_all_day as i32, cal.url, evt.rrule,
                        exdates_csv, evt.alert_minutes, org_name, org_email, evt.sequence,
                        iana_zone(evt.source_tzid.as_deref()), evt.changed,
                    ],
                ).ok();

                // Track etag + original CalDAV UID (needed to PUT updates with the correct UID)
                conn.execute(
                    "INSERT OR REPLACE INTO caldav_resource_state (account_id, collection_url, resource_url, etag, event_id, uid)
                     VALUES (?1,?2,?3,?4,?5,?6)",
                    rusqlite::params![account_id, cal.url, evt.resource_url, evt.etag, event_id, evt.uid],
                ).ok();

                insert_attendees(&conn, &event_id, &evt.attendees);
                total_new += 1;
            }

            for evt in &updated_events {
                let event_id: Option<String> = conn.query_row(
                    "SELECT event_id FROM caldav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, evt.resource_url],
                    |row| row.get(0),
                ).ok();

                if let Some(event_id) = event_id {
                    let exdates_csv = evt.exdates.as_ref().map(|v| v.join(","));
                    let (org_name, org_email) = evt.organizer.clone().unzip();
                    conn.execute(
                        "UPDATE calendar_events SET title=?2, start=?3, end=?4, location=?5, description=?6, is_all_day=?7, rrule=?8, exdates=?9, alert_minutes=?10, organizer_name=?11, organizer_email=?12, sequence=MAX(sequence, ?13), source_tzid=?14, changed_occurrences=?15 WHERE id=?1",
                        rusqlite::params![event_id, evt.summary, evt.dtstart, evt.dtend, evt.location, evt.description, evt.is_all_day as i32, evt.rrule, exdates_csv, evt.alert_minutes, org_name, org_email, evt.sequence, iana_zone(evt.source_tzid.as_deref()), evt.changed],
                    ).ok();

                    conn.execute(
                        "UPDATE caldav_resource_state SET etag = ?3 WHERE account_id = ?1 AND resource_url = ?2",
                        rusqlite::params![account_id, evt.resource_url, evt.etag],
                    ).ok();

                    // Refresh attendees
                    conn.execute("DELETE FROM event_attendees WHERE event_id = ?1", rusqlite::params![event_id]).ok();
                    insert_attendees(&conn, &event_id, &evt.attendees);
                    total_updated += 1;
                }
            }

            for url in &deleted_urls {
                let event_id: Option<String> = conn.query_row(
                    "SELECT event_id FROM caldav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, url],
                    |row| row.get(0),
                ).ok();
                if let Some(event_id) = event_id {
                    conn.execute("DELETE FROM calendar_events WHERE id = ?1", rusqlite::params![event_id]).ok();
                }
                conn.execute(
                    "DELETE FROM caldav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, url],
                ).ok();
                total_deleted += 1;
            }

            // Update sync state; ON CONFLICT DO UPDATE preserves the user's visible flag
            conn.execute(
                "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, last_sync, visible, calendar_group)
                 VALUES (?1,?2,?3,?4,?5,datetime('now'),1,?6)
                 ON CONFLICT(account_id, collection_url) DO UPDATE SET
                     ctag=excluded.ctag, display_name=excluded.display_name,
                     color=excluded.color, last_sync=excluded.last_sync,
                     calendar_group=excluded.calendar_group",
                rusqlite::params![account_id, cal.url, cal.ctag, cal.display_name, cal.color, calendar_group],
            ).ok();
        }
    }

    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE caldav_collection_state SET is_default = (collection_url = ?2) WHERE account_id = ?1",
            rusqlite::params![account_id, default_url.as_deref().unwrap_or("")],
        ).ok();
        for cal in &calendars {
            conn.execute(
                "UPDATE caldav_collection_state SET read_only = ?3 WHERE account_id = ?1 AND collection_url = ?2",
                rusqlite::params![account_id, cal.url, cal.read_only as i32],
            ).ok();
        }
    }

    log::info!("sync_calendars: done for account {} — {} new, {} updated, {} deleted", account_id, total_new, total_updated, total_deleted);
    Ok(CalSyncResult { new_count: total_new, updated_count: total_updated, deleted_count: total_deleted })
    }.await;

    let event = match &result {
        Ok(r) => events::CalendarSyncCompletedEvent {
            account_id: event_account_id.clone(), ok: true,
            new_count: r.new_count, updated_count: r.updated_count, deleted_count: r.deleted_count,
            error: None, seq,
        },
        Err(e) => events::CalendarSyncCompletedEvent {
            account_id: event_account_id.clone(), ok: false,
            new_count: 0, updated_count: 0, deleted_count: 0,
            error: Some(e.clone()), seq,
        },
    };
    events::emit_calendar_sync_completed(&app, event);
    result
}

// ── CardDAV sync command ────────────────────────────────

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
struct ContactSyncResult {
    new_count: usize,
    updated_count: usize,
    deleted_count: usize,
}

#[tauri::command]
async fn sync_contacts(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<ContactSyncResult, String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();

    // Per-login, like sync_mail: CardDAV discovery and address-book sync run
    // once for credentials shared by several accounts. `account_id` is rebound
    // to the login id for the body — see sync_mail for why.
    let account_id: String = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        login::resolve(&conn, &account_id).map_err(|e| e.to_string())?.to_string()
    };
    let _in_flight = match SyncGuard::acquire(&state.syncing_logins, &format!("carddav:{}", account_id)) {
        Some(g) => g,
        // Coalesced — emit the completion echo anyway so the requesting account's
        // network-activity increment is balanced. See sync_calendars.
        None => {
            events::emit_contacts_sync_completed(&app, events::ContactsSyncCompletedEvent {
                account_id: event_account_id, ok: true,
                new_count: 0, updated_count: 0, deleted_count: 0, error: None, seq,
            });
            return Ok(ContactSyncResult::default());
        }
    };

    let result: Result<ContactSyncResult, String> = async {
    log::info!("sync_contacts: starting for login {}", account_id);

    // ── Cleanup: fix stale sync state and duplicates ──────────────────────
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;

        // If we have stored ctags but no contacts, the sync state is stale —
        // reset it so a fresh pull happens.
        let contact_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM contacts WHERE account_id = ?1",
            rusqlite::params![account_id],
            |row| row.get(0),
        ).unwrap_or(0);

        let ctag_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM carddav_collection_state WHERE account_id = ?1 AND ctag != ''",
            rusqlite::params![account_id],
            |row| row.get(0),
        ).unwrap_or(0);

        if contact_count == 0 && ctag_count > 0 {
            log::info!("sync_contacts: stale sync state detected (0 contacts but {} ctags) — resetting for account {}", ctag_count, account_id);
            conn.execute(
                "UPDATE carddav_collection_state SET ctag = '' WHERE account_id = ?1",
                rusqlite::params![account_id],
            ).ok();
            conn.execute(
                "DELETE FROM carddav_resource_state WHERE account_id = ?1",
                rusqlite::params![account_id],
            ).ok();
        }

        // Reset ctag for collections that have a ctag but no resource entries —
        // the ctag was stored but contacts were never tracked (e.g. deduped away).
        conn.execute(
            "UPDATE carddav_collection_state SET ctag = ''
             WHERE account_id = ?1 AND ctag != ''
               AND collection_url NOT IN (
                   SELECT DISTINCT collection_url FROM carddav_resource_state WHERE account_id = ?1
               )",
            rusqlite::params![account_id],
        ).ok();

        if contact_count > 0 {
            // Remove duplicate contacts (same name+email) created before dedup was added
            let deleted_dupes: usize = conn.execute(
                "DELETE FROM contacts WHERE id IN (
                    SELECT c.id FROM contacts c
                    WHERE c.account_id = ?1
                      AND c.id NOT IN (
                        SELECT MIN(c2.id) FROM contacts c2
                        WHERE c2.account_id = ?1
                        GROUP BY c2.name, c2.email
                      )
                )",
                rusqlite::params![account_id],
            ).unwrap_or(0);
            if deleted_dupes > 0 {
                log::info!("sync_contacts: cleaned up {} duplicate contacts for account {}", deleted_dupes, account_id);
                conn.execute(
                    "UPDATE carddav_collection_state SET ctag = '' WHERE account_id = ?1",
                    rusqlite::params![account_id],
                ).ok();
                conn.execute(
                    "DELETE FROM carddav_resource_state WHERE account_id = ?1 AND contact_id NOT IN (SELECT id FROM contacts)",
                    rusqlite::params![account_id],
                ).ok();
            }
        }
    }

    let dav_settings = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync_state::load_carddav_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
            .ok_or("No CardDAV settings configured")?
    };

    let carddav_url = normalize_url(&dav_settings.url);
    let (ab_home_set_url, books) = carddav_client::discover_address_books(
        &carddav_url, &dav_settings.username, &dav_settings.password,
    )
    .await
    .map_err(|e| {
        log::error!("CardDAV discovery failed for account {}: {}", account_id, e);
        format!("CardDAV discovery failed: {:#}", e)
    })?;

    // ── Push local-only address books to the server ───────────────────────
    {
        let local_books: Vec<(String, String)> = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn.prepare(
                "SELECT collection_url, display_name FROM carddav_collection_state
                 WHERE account_id = ?1 AND collection_url NOT LIKE 'http%'"
            ).map_err(|e| e.to_string())?;
            let results: Vec<(String, String)> = stmt.query_map(rusqlite::params![account_id], |row| {
                Ok((row.get::<_,String>(0)?, row.get::<_,String>(1)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
            results
        };

        for (local_url, display_name) in local_books {
            let server_match = books.iter().find(|b| {
                b.display_name.to_lowercase() == display_name.to_lowercase()
            });

            let real_url = match server_match {
                Some(b) => {
                    log::info!("CardDAV: local address book \"{}\" matched server book {}", display_name, b.url);
                    b.url.clone()
                }
                None => {
                    match carddav_client::create_address_book(
                        &ab_home_set_url, &display_name,
                        &dav_settings.username, &dav_settings.password,
                    ).await {
                        Ok(url) => {
                            log::info!("CardDAV: created server address book \"{}\" at {}", display_name, url);
                            url
                        }
                        Err(e) => {
                            log::warn!("CardDAV: could not create address book \"{}\": {} — keeping local", display_name, e);
                            continue;
                        }
                    }
                }
            };

            let conn = state.db.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE carddav_resource_state SET collection_url = ?2
                 WHERE account_id = ?1 AND collection_url = ?3",
                rusqlite::params![account_id, real_url, local_url],
            ).ok();
            conn.execute(
                "UPDATE carddav_collection_state SET collection_url = ?2
                 WHERE account_id = ?1 AND collection_url = ?3",
                rusqlite::params![account_id, real_url, local_url],
            ).ok();
            // (contacts themselves don't store collection_url, only resource_state does)
        }
    }

    let mut total_new = 0usize;
    let mut total_updated = 0usize;
    let mut total_deleted = 0usize;

    // Track vCard UIDs we've already inserted in this sync run so that the same
    // contact appearing in multiple address books (Global, Collected, Contacts)
    // is only stored once.  Maps vCard UID → local contact_id.
    let mut synced_uids: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    for book in &books {
        let known_ctag = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            conn.query_row(
                "SELECT ctag FROM carddav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
                rusqlite::params![account_id, book.url],
                |row| row.get::<_, String>(0),
            ).unwrap_or_default()
        };

        let known_etags: Vec<(String, String, String)> = {
            let conn = state.db.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn.prepare(
                "SELECT resource_url, etag, contact_id FROM carddav_resource_state
                 WHERE account_id = ?1 AND collection_url = ?2"
            ).map_err(|e| e.to_string())?;
            let results: Vec<(String, String, String)> = stmt.query_map(rusqlite::params![account_id, book.url], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
            results
        };

        let (new_contacts, updated_contacts, deleted_urls) = carddav_client::sync_address_book(
            &book.url, &dav_settings.username, &dav_settings.password,
            &known_etags, &known_ctag, &book.ctag,
        )
        .await
        .map_err(|e| {
            log::error!(
                "CardDAV sync failed for account {} address book {} ({}): {}",
                account_id,
                book.display_name,
                book.url,
                e
            );
            format!("CardDAV sync failed for {}: {:#}", book.display_name, e)
        })?;

        // Pictures are stored locally, re-encoded: inline ones decoded here, a URL fetched only
        // over https from the address book's own host. Anything else is dropped.
        let mut new_contacts = new_contacts;
        let mut updated_contacts = updated_contacts;
        for contact in new_contacts.iter_mut().chain(updated_contacts.iter_mut()) {
            let Some(photo) = contact.photo_url.take() else { continue };
            contact.photo_url = if photo.starts_with("data:") {
                contact_photo::normalise_data_uri(&photo)
            } else {
                carddav_client::download_photo(&photo, &book.url, &dav_settings.username, &dav_settings.password)
                    .await
                    .and_then(|bytes| contact_photo::normalise_bytes(&bytes))
            };
        }

        {
            let conn = state.db.lock().map_err(|e| e.to_string())?;

            // Insert new contacts — deduplicate by vCard UID across address books
            for contact in &new_contacts {
                // If we already synced a contact with this vCard UID from another
                // address book, reuse the existing contact_id and skip the insert.
                if let Some(existing_id) = synced_uids.get(&contact.uid) {
                    log::info!(
                        "CardDAV: skipping duplicate contact \"{}\" (UID {}) from book \"{}\", already synced as {}",
                        contact.full_name, contact.uid, book.display_name, existing_id
                    );
                    // Still track the resource_state so etag sync works for this book
                    conn.execute(
                        "INSERT OR REPLACE INTO carddav_resource_state (account_id, collection_url, resource_url, etag, contact_id, vcard_uid)
                         VALUES (?1,?2,?3,?4,?5,?6)",
                        rusqlite::params![account_id, book.url, contact.resource_url, contact.etag, existing_id, contact.uid],
                    ).ok();
                    continue;
                }

                let contact_id = uuid::Uuid::new_v4().to_string();
                let email = contact.emails.first().map(|e| e.email.as_str()).unwrap_or("");
                let initials = make_initials(&contact.full_name, email);
                let color = make_avatar_color(email);
                let phone = contact.phones.iter().find(|p| p.label == "work" || p.label == "other")
                    .map(|p| p.number.clone());
                let mobile = contact.phones.iter().find(|p| p.label == "cell" || p.label == "mobile")
                    .map(|p| p.number.clone());
                let address_scalar = contact.addresses.first().map(|a| {
                    [&a.street, &a.city, &a.region, &a.postal_code, &a.country]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                });

                conn.execute(
                    "INSERT OR IGNORE INTO contacts
                     (id, account_id, name, first_name, last_name, middle_name, prefix, suffix, email, initials, color, phone, mobile, job_title, department, organization, address, birthday, photo_url, is_favorite, rev, notes, extra_props)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,0,?20,?21,?22)",
                    rusqlite::params![
                        contact_id, account_id, contact.full_name,
                        contact.first_name, contact.last_name, contact.middle_name,
                        contact.prefix, contact.suffix,
                        email, initials, color, phone, mobile,
                        if contact.title.is_empty() { None } else { Some(&contact.title) },
                        contact.department,
                        if contact.organization.is_empty() { None } else { Some(&contact.organization) },
                        address_scalar,
                        contact.birthday,
                        contact.photo_url,
                        contact.rev,
                        contact.notes,
                        serde_json::to_string(&contact.extra_props).unwrap_or_else(|_| "[]".into()),
                    ],
                ).ok();

                write_contact_children(&conn, &contact_id, &contact.emails, &contact.phones, &contact.addresses);

                conn.execute(
                    "INSERT OR REPLACE INTO carddav_resource_state (account_id, collection_url, resource_url, etag, contact_id, vcard_uid)
                     VALUES (?1,?2,?3,?4,?5,?6)",
                    rusqlite::params![account_id, book.url, contact.resource_url, contact.etag, contact_id, contact.uid],
                ).ok();

                // Remember this UID so subsequent address books won't create duplicates
                if !contact.uid.is_empty() {
                    synced_uids.insert(contact.uid.clone(), contact_id.clone());
                }
                total_new += 1;
            }

            // Update existing contacts — also deduplicate by vCard UID
            for contact in &updated_contacts {
                // If this UID was already handled from another address book, just update resource_state
                if !contact.uid.is_empty() {
                    if let Some(existing_id) = synced_uids.get(&contact.uid) {
                        conn.execute(
                            "INSERT OR REPLACE INTO carddav_resource_state (account_id, collection_url, resource_url, etag, contact_id, vcard_uid)
                             VALUES (?1,?2,?3,?4,?5,?6)",
                            rusqlite::params![account_id, book.url, contact.resource_url, contact.etag, existing_id, contact.uid],
                        ).ok();
                        continue;
                    }
                }

                let contact_id: Option<String> = conn.query_row(
                    "SELECT contact_id FROM carddav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, contact.resource_url],
                    |row| row.get(0),
                ).ok();

                if let Some(contact_id) = contact_id {
                    let email = contact.emails.first().map(|e| e.email.as_str()).unwrap_or("");
                    let phone = contact.phones.iter().find(|p| p.label == "work" || p.label == "other")
                        .map(|p| p.number.clone());
                    let mobile = contact.phones.iter().find(|p| p.label == "cell" || p.label == "mobile")
                        .map(|p| p.number.clone());
                    let address_scalar = contact.addresses.first().map(|a| {
                        [&a.street, &a.city, &a.region, &a.postal_code, &a.country]
                            .iter()
                            .filter(|s| !s.is_empty())
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    });

                    conn.execute(
                        "UPDATE contacts SET name=?2, email=?3, first_name=?4, last_name=?5, middle_name=?6, prefix=?7, suffix=?8, phone=?9, mobile=?10, job_title=?11, department=?12, organization=?13, address=?14, birthday=?15, photo_url=?16, rev=?17, notes=?18, extra_props=?19 WHERE id=?1",
                        rusqlite::params![
                            contact_id, contact.full_name, email,
                            contact.first_name, contact.last_name, contact.middle_name,
                            contact.prefix, contact.suffix,
                            phone, mobile,
                            if contact.title.is_empty() { None } else { Some(&contact.title) },
                            contact.department,
                            if contact.organization.is_empty() { None } else { Some(&contact.organization) },
                            address_scalar,
                            contact.birthday,
                            contact.photo_url,
                            contact.rev,
                            contact.notes,
                            serde_json::to_string(&contact.extra_props).unwrap_or_else(|_| "[]".into()),
                        ],
                    ).ok();

                    write_contact_children(&conn, &contact_id, &contact.emails, &contact.phones, &contact.addresses);

                    conn.execute(
                        "UPDATE carddav_resource_state SET etag = ?3, vcard_uid = ?4 WHERE account_id = ?1 AND resource_url = ?2",
                        rusqlite::params![account_id, contact.resource_url, contact.etag, contact.uid],
                    ).ok();

                    if !contact.uid.is_empty() {
                        synced_uids.insert(contact.uid.clone(), contact_id.clone());
                    }
                    total_updated += 1;
                }
            }

            for url in &deleted_urls {
                let contact_id: Option<String> = conn.query_row(
                    "SELECT contact_id FROM carddav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, url],
                    |row| row.get(0),
                ).ok();
                if let Some(contact_id) = contact_id {
                    conn.execute("DELETE FROM contacts WHERE id = ?1", rusqlite::params![contact_id]).ok();
                }
                conn.execute(
                    "DELETE FROM carddav_resource_state WHERE account_id = ?1 AND resource_url = ?2",
                    rusqlite::params![account_id, url],
                ).ok();
                total_deleted += 1;
            }

            conn.execute(
                "INSERT INTO carddav_collection_state (account_id, collection_url, ctag, display_name, read_only, last_sync)
                 VALUES (?1,?2,?3,?4,?5,datetime('now'))
                 ON CONFLICT(account_id, collection_url) DO UPDATE SET ctag=excluded.ctag, display_name=excluded.display_name, read_only=excluded.read_only, last_sync=excluded.last_sync",
                rusqlite::params![account_id, book.url, book.ctag, book.display_name, book.read_only as i32],
            ).ok();
        }
    }

    // If the account has no avatar, try to use a matching contact's photo
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let has_avatar: bool = conn.query_row(
            "SELECT avatar_url IS NOT NULL AND avatar_url != '' FROM accounts WHERE id = ?1",
            rusqlite::params![account_id],
            |row| row.get(0),
        ).unwrap_or(false);

        if !has_avatar {
            let account_email: String = conn.query_row(
                "SELECT email FROM accounts WHERE id = ?1",
                rusqlite::params![account_id],
                |row| row.get(0),
            ).unwrap_or_default();

            if !account_email.is_empty() {
                let photo: Option<String> = conn.query_row(
                    "SELECT photo_url FROM contacts c
                     WHERE c.account_id = ?1
                       AND c.photo_url IS NOT NULL AND c.photo_url != ''
                       AND (LOWER(c.email) = LOWER(?2)
                            OR EXISTS (SELECT 1 FROM contact_emails ce
                                       WHERE ce.contact_id = c.id
                                         AND LOWER(ce.address) = LOWER(?2)))
                     LIMIT 1",
                    rusqlite::params![account_id, account_email],
                    |row| row.get(0),
                ).ok();

                if let Some(photo_url) = photo {
                    conn.execute(
                        "UPDATE accounts SET avatar_url = ?2 WHERE id = ?1",
                        rusqlite::params![account_id, photo_url],
                    ).ok();
                    log::info!("sync_contacts: set account {} avatar from matching contact photo", account_id);
                }
            }
        }
    }

    log::info!("sync_contacts: done for account {} — {} new, {} updated, {} deleted", account_id, total_new, total_updated, total_deleted);
    Ok(ContactSyncResult { new_count: total_new, updated_count: total_updated, deleted_count: total_deleted })
    }.await;

    let event = match &result {
        Ok(r) => events::ContactsSyncCompletedEvent {
            account_id: event_account_id.clone(), ok: true,
            new_count: r.new_count, updated_count: r.updated_count, deleted_count: r.deleted_count,
            error: None, seq,
        },
        Err(e) => events::ContactsSyncCompletedEvent {
            account_id: event_account_id.clone(), ok: false,
            new_count: 0, updated_count: 0, deleted_count: 0,
            error: Some(e.clone()), seq,
        },
    };
    events::emit_contacts_sync_completed(&app, event);
    result
}

// ── CalDAV CRUD commands ────────────────────────────────

#[tauri::command]
async fn save_calendar_event(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    event_id: String,
    title: String,
    start: String,
    end: String,
    location: Option<String>,
    description: Option<String>,
    is_all_day: bool,
    calendar_id: String,
    attendees: Vec<AttendeeParam>,
    recurrence: Option<RecurrenceParam>,
    is_online_meeting: bool,
    meeting_url: Option<String>,
    alert_minutes: Option<i32>,
    // Someone else's meeting: written with them as ORGANIZER and never mailed
    // to the attendees. Absent means the user organises it.
    organizer: Option<AttendeeParam>,
    // UID to give a new event, so an invitation or imported event keeps its own.
    uid: Option<String>,
    // Invitation texts in the app's language; absent means English.
    texts: Option<invitations::InvitationTexts>,
    // False files the event without mailing its attendees: an import, a filed invitation, an answer.
    notify: Option<bool>,
    // The SEQUENCE an invitation carried, kept for a meeting someone else organises.
    sequence: Option<u32>,
    // The organiser's time zone and the invitation's DTSTAMP; absent keeps what the event has.
    source_tzid: Option<String>,
    dtstamp: Option<String>,
) -> Result<String, String> {
    let seq = state.next_seq();
    let event_requested_id = event_id.clone();
    let event_account_id = account_id.clone();
    let result: Result<String, String> = async {
    // Load CalDAV settings (optional — events can be saved locally without CalDAV)
    //
    // `calendar_events` and the `caldav_*_state` tables are keyed by **login**,
    // not by mailbox view (see the `db` module header). Resolve once here and
    // use it for every one of them: writing the caller's account id into those
    // columns hides the row from `query_events`, which reads by login — the
    // event saves, nothing displays it, and the echo that clears the progress
    // spinner never fires. `account_id` still addresses the `accounts` table
    // and the echo, which the frontend matches against its own account id.
    let (dav_settings, login_id) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())?;
        // The account's credentials go only to its own calendars' server.
        if !calendar_belongs(&conn, login.as_str(), &calendar_id) {
            return Err("This calendar belongs to another account.".to_string());
        }
        (settings, login.as_str().to_string())
    };

    // Look up existing resource_url + etag + uid (if updating an existing event)
    let existing: Option<(String, String, String)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT rs.resource_url, rs.etag, rs.uid FROM caldav_resource_state rs WHERE rs.account_id = ?1 AND rs.event_id = ?2",
            rusqlite::params![login_id, event_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).ok()
    };

    let is_new = existing.is_none();
    // For updates, use the original CalDAV UID stored at sync time (may differ from our local event_id).
    // For new events, generate a fresh UUID that becomes both the local id and the CalDAV UID.
    let given_uid = uid.filter(|u| !u.trim().is_empty());
    let outside_uid = given_uid.is_some();
    let uid = match &existing {
        Some((_, _, stored_uid)) if !stored_uid.is_empty() => stored_uid.clone(),
        _ => if is_new { given_uid.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()) } else { event_id.clone() },
    };
    // A UID from mail or a file may hold `/`, `?` or `..`, or exist in another account: it stays the
    // iCalendar UID only, and a new event's local id and resource name are a fresh UUID.
    let new_local_id = if is_new && outside_uid { uuid::Uuid::new_v4().to_string() } else { uid.clone() };

    // If CalDAV is configured AND the calendar is a real server collection, push to the server.
    // A PUT failure is non-fatal: log and fall back to local-only storage.
    let rrule_str: Option<String> = recurrence.as_ref().map(recurrence_to_rrule);
    let exdates_str: Option<String> = recurrence.as_ref()
        .and_then(|r| r.exdates.as_ref())
        .map(|v| v.join(","));
    let exdates_vec: Option<Vec<String>> = recurrence.as_ref()
        .and_then(|r| r.exdates.clone());
    let mut parsed_attendees: Vec<(String, String, String, String)> = attendees.iter()
        .map(|a| (a.name.clone(), a.email.clone(), a.role.clone(), a.status.clone().unwrap_or_default()))
        .collect();

    // An update to someone else's meeting keeps its organiser even when the caller passes none.
    let stored_foreign_organizer: Option<(String, String)> = if organizer.is_none() && !is_new {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT e.organizer_name, e.organizer_email, a.email, COALESCE(a.alias, '') FROM calendar_events e, accounts a
             WHERE e.id = ?1 AND a.id = ?2",
            rusqlite::params![event_id, account_id],
            |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?)),
        ).ok().and_then(|(name, email, mine, alias)| {
            let email = email.filter(|e| !e.is_empty())?;
            let own = email.eq_ignore_ascii_case(&mine) || (!alias.is_empty() && email.eq_ignore_ascii_case(&alias));
            if own { None } else { Some((name.unwrap_or_default(), email)) }
        })
    } else {
        None
    };
    let is_invitation = organizer.is_some() || stored_foreign_organizer.is_some();
    // Look up account name/email for ORGANIZER property (needed when attendees exist)
    let organizer_info: Option<(String, String)> = if let Some(o) = &organizer {
        Some((o.name.clone(), o.email.clone()))
    } else if stored_foreign_organizer.is_some() {
        stored_foreign_organizer.clone()
    } else {
        None
    };

    // The user's own name and address: the organiser of a meeting they make, and the sender.
    let (own_identity, smtp_settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let own: Option<(String, String)> = conn.query_row(
            "SELECT name, email FROM accounts WHERE id = ?1",
            rusqlite::params![account_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        ).ok();
        let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?).ok().flatten();
        (own, settings)
    };
    // The saved version, to compare with, and the meeting's SEQUENCE.
    let (stored_sequence, prev_sent) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        saved_snapshot(&conn, &event_id)
    };
    // Someone else's meeting keeps the SEQUENCE its invitation carried, which an answer must echo.
    let prev_sequence = if is_invitation { stored_sequence.max(sequence.unwrap_or(0)) } else { stored_sequence };
    let organizer_info = organizer_info.or_else(|| {
        if !attendees.is_empty() || prev_sent.is_some() { own_identity.clone() } else { None }
    });
    // The stored version's DTSTAMP and organiser zone.
    let (stored_stamp, stored_zone): (Option<String>, Option<String>) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT dtstamp, source_tzid FROM calendar_events WHERE id = ?1", rusqlite::params![event_id],
            |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or((None, None))
    };
    // A copy of someone else's invitation older than the stored version is never applied.
    if let (true, false, Some(given)) = (is_invitation, is_new, sequence) {
        if invitation_is_older(given, dtstamp.as_deref(), stored_sequence, stored_stamp.as_deref()) {
            log::info!("save_calendar_event [{}]: older invitation copy ignored", event_id);
            return Ok(event_id.clone());
        }
    }
    let zone = iana_zone(source_tzid.as_deref()).or(stored_zone);
    let stamp = dtstamp.clone().or(stored_stamp);

    let mut event_model = caldav_client::ParsedEvent {
        uid: uid.clone(),
        summary: title.clone(),
        dtstart: start.clone(),
        dtend: end.clone(),
        location: location.clone(),
        description: description.clone(),
        is_all_day,
        organizer: organizer_info.clone(),
        attendees: parsed_attendees.clone(),
        rrule: rrule_str.clone(),
        exdates: exdates_vec.clone(),
        alert_minutes,
        source_tzid: zone.clone(),
        dtstamp: None,
        recurrence_id: None, changed: None,
        sequence: prev_sequence,
        resource_url: String::new(),
        etag: String::new(),
    };

    // A rule left as it was keeps its stored spelling: the form's model drops COUNT, BYSETPOS and
    // BYMONTHDAY, and a respelled rule would count as a change attendees are told about. The start
    // must be unchanged too, since BYMONTHDAY and BYSETPOS follow the date.
    if let Some(prev) = prev_sent.as_ref() {
        let draft = invitations::Snapshot::of(&event_model, meeting_url.as_deref());
        let rebuilt = prev.rrule.as_deref().and_then(|r| parse_rrule_to_recurrence(r, &prev.start)).map(|r| recurrence_to_rrule(&r));
        if rebuilt.is_some() && rebuilt == event_model.rrule && draft.start == prev.start && draft.all_day == prev.all_day {
            event_model.rrule = prev.rrule.clone();
        }
    }
    let rrule_str = event_model.rrule.clone();

    // Mail only for a meeting the user organises, and only what an attendee needs to know.
    let mut outgoing: Vec<invitations::Outgoing> = Vec::new();
    let mut invalid: Vec<(String, String)> = Vec::new();
    let mut report: Option<invitations::Report> = None;
    if let (false, Some(org)) = (is_invitation || notify == Some(false), own_identity.clone()) {
        let now = invitations::Snapshot::of(&event_model, meeting_url.as_deref());
        let plan = invitations::plan(prev_sent.as_ref(), &now);
        if !plan.is_empty() {
            let sequence = if plan.bump && prev_sent.is_some() { prev_sequence + 1 } else { prev_sequence };
            plan.reset_answers(&mut event_model.attendees);
            parsed_attendees = event_model.attendees.clone();
            let mut ev = event_model.clone();
            ev.sequence = sequence;
            ev.organizer = Some(org.clone());
            let texts = texts.clone().unwrap_or_else(|| invitations::InvitationTexts::english(&ev));
            let everyone: Vec<_> = plan.invite.iter().chain(&plan.update).chain(&plan.cancel).cloned().collect();
            match invitations::prepare(&ev, meeting_url.as_deref(), &plan, &texts, &org) {
                Ok(Ok(prepared)) => {
                    outgoing = prepared.msgs;
                    invalid = prepared.invalid;
                    event_model.sequence = sequence;
                }
                Ok(Err(refusal)) => report = Some(invitations::Report::refused(&refusal, &everyone)),
                Err(e) => report = Some(invitations::Report {
                    failed: everyone.iter().map(|a| a.0.clone()).collect(),
                    error: Some(("failed".into(), e.to_string())),
                    ..Default::default()
                }),
            }
        }
    }
    let sequence = event_model.sequence;

    let is_server_calendar = calendar_id.starts_with("http://") || calendar_id.starts_with("https://");
    // The new ETag, and the server address when the event had none yet (new, or moved from the local calendar).
    let caldav_put: Option<(String, Option<String>)> = if let Some(dav) = dav_settings {
        if is_server_calendar {
            let (resource_url, etag, _) = existing.clone().unwrap_or_default();
            let rehome = resource_url.is_empty() || resource_url.starts_with("local://");
            let resource_url = if rehome {
                format!("{}/{}.ics", calendar_id.trim_end_matches('/'), new_local_id)
            } else {
                resource_url
            };
            let parsed = caldav_client::ParsedEvent { resource_url: resource_url.clone(), etag, ..event_model.clone() };
            match caldav_client::put_event(&calendar_id, &dav.username, &dav.password, &parsed).await {
                Ok(etag) => Some((etag, rehome.then_some(resource_url))),
                Err(e) => {
                    log::warn!("CalDAV PUT failed (saving locally only): {}", e);
                    None
                }
            }
        } else {
            None // the local calendar
        }
    } else {
        None
    };
    let caldav_etag: Option<String> = caldav_put.as_ref().map(|(etag, _)| etag.clone());

    // Persist to local DB
    let local_id = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        if is_new {
            let local_id = new_local_id.clone();
            // Look up calendar color from caldav_collection_state (single source of truth)
            let color: String = conn.query_row(
                "SELECT color FROM caldav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
                rusqlite::params![login_id, calendar_id],
                |row| row.get(0),
            ).unwrap_or_else(|_| "#0078d4".to_string());

            let (org_name, org_email) = organizer_info.clone().unzip();
            conn.execute(
                "INSERT INTO calendar_events (id, account_id, title, start, end, color, location, description, is_all_day, calendar_id, is_online_meeting, meeting_url, rrule, exdates, alert_minutes, organizer_name, organizer_email, sequence, source_tzid, dtstamp)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
                rusqlite::params![local_id, login_id, title, start, end, color, location, description, is_all_day as i32, calendar_id, is_online_meeting as i32, meeting_url, rrule_str, exdates_str, alert_minutes, org_name, org_email, sequence, zone, stamp],
            ).map_err(|e| e.to_string())?;

            insert_attendees(&conn, &local_id, &parsed_attendees);

            // Always track in caldav_resource_state — local events use a local:// URL with empty etag
            // so they can be identified and pushed when CalDAV is later configured
            let res_url = match &caldav_etag {
                Some(_) => format!("{}/{}.ics", calendar_id.trim_end_matches('/'), local_id),
                None    => format!("local://{}.ics", local_id),
            };
            let etag_val = caldav_etag.as_deref().unwrap_or("");
            conn.execute(
                "INSERT OR REPLACE INTO caldav_resource_state (account_id, collection_url, resource_url, etag, event_id, uid)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                rusqlite::params![login_id, calendar_id, res_url, etag_val, local_id, uid],
            ).map_err(|e| e.to_string())?;

            local_id
        } else {
            let (org_name, org_email) = organizer_info.clone().unzip();
            conn.execute(
                "UPDATE calendar_events SET title=?2, start=?3, end=?4, location=?5, description=?6, is_all_day=?7, calendar_id=?8, is_online_meeting=?9, meeting_url=?10, rrule=?11, exdates=?12, alert_minutes=?13, organizer_name=?14, organizer_email=?15, sequence=?16, source_tzid=?17, dtstamp=?18 WHERE id=?1",
                rusqlite::params![event_id, title, start, end, location, description, is_all_day as i32, calendar_id, is_online_meeting as i32, meeting_url, rrule_str, exdates_str, alert_minutes, org_name, org_email, sequence, zone, stamp],
            ).map_err(|e| e.to_string())?;

            // Refresh attendees
            conn.execute("DELETE FROM event_attendees WHERE event_id = ?1", rusqlite::params![event_id]).ok();
            insert_attendees(&conn, &event_id, &parsed_attendees);

            if let Some(etag) = caldav_etag {
                conn.execute(
                    "UPDATE caldav_resource_state SET etag = ?3 WHERE account_id = ?1 AND event_id = ?2",
                    rusqlite::params![login_id, event_id, etag],
                ).map_err(|e| e.to_string())?;
            }
            // Moved from the local calendar: the server copy is the event's resource from now on.
            if let Some((_, Some(resource_url))) = &caldav_put {
                conn.execute(
                    "UPDATE caldav_resource_state SET collection_url = ?3, resource_url = ?4 WHERE account_id = ?1 AND event_id = ?2",
                    rusqlite::params![login_id, event_id, calendar_id, resource_url],
                ).map_err(|e| e.to_string())?;
            }
            event_id.clone()
        }
    };

    if !outgoing.is_empty() || !invalid.is_empty() {
        let from_email = own_identity.as_ref().map(|o| o.1.clone()).unwrap_or_default();
        let mut r = deliver_and_copy(&state.db, smtp_settings.as_ref(), &account_id, &local_id, &title, &from_email, outgoing).await;
        r.add_invalid(&invalid);
        report = Some(r);
    }
    if let Some(report) = report {
        events::emit_calendar_invitation_result(&app, events::CalendarInvitationResultEvent {
            account_id: account_id.clone(), event_id: local_id.clone(), title: title.clone(), report,
        });
    }

    Ok(local_id)
    }.await;

    // Construct + emit the canonical CalendarEvent so subscribers (including
    // MCP agents that didn't drive the save) can apply the new state.
    if let Ok(canonical_id) = &result {
        let event_opt: Option<CalendarEvent> = {
            if let Ok(conn) = state.db.lock() {
                login::view_of(&conn, &event_account_id)
                    .ok()
                    .and_then(|v| query_events(&conn, &v).into_iter().find(|e| e.id == *canonical_id))
            } else {
                None
            }
        };
        if let Some(event) = event_opt {
            events::emit_calendar_event_upserted(&app, events::CalendarEventUpsertedEvent {
                account_id: event_account_id,
                requested_id: event_requested_id,
                event,
                seq,
            });
        }
    }
    result
}

#[tauri::command]
async fn delete_calendar_event(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    event_id: String,
    // Cancellation texts in the app's language; absent means English.
    texts: Option<invitations::InvitationTexts>,
) -> Result<(), String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();
    let event_event_id = event_id.clone();
    let result: Result<(), String> = async {
    // A meeting the user organised and told attendees about is cancelled for them.
    let cancellation = cancellation_for(&state, &account_id, &event_id, texts)?;

    // Attempt CalDAV server delete if settings + resource state are available (non-fatal)
    // `caldav_resource_state` is keyed by login, not by mailbox view.
    let login_id = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        login::resolve(&conn, &account_id).map_err(|e| e.to_string())?.as_str().to_string()
    };
    let caldav_info: Option<(sync_state::DavSettings, String, String)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let settings = sync_state::load_caldav_settings(&conn, &login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .ok()
            .flatten();
        let resource = settings.as_ref().and_then(|_| {
            conn.query_row(
                "SELECT resource_url, etag FROM caldav_resource_state WHERE account_id = ?1 AND event_id = ?2",
                rusqlite::params![login_id, event_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            ).ok()
        });
        match (settings, resource) {
            (Some(s), Some((url, etag))) => Some((s, url, etag)),
            _ => None,
        }
    };

    if let Some((dav_settings, resource_url, etag)) = caldav_info {
        if let Err(e) = caldav_client::delete_event(
            &resource_url, &dav_settings.username, &dav_settings.password, &etag,
        )
        .await
        {
            eprintln!("CalDAV DELETE failed (continuing with local delete): {}", e);
        }
    }

    // Always remove from local DB
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM calendar_events WHERE id = ?1", rusqlite::params![event_id]).ok();
        conn.execute(
            "DELETE FROM caldav_resource_state WHERE account_id = ?1 AND event_id = ?2",
            rusqlite::params![login_id, event_id],
        ).ok();
    }

    if let Some((title, from_email, settings, outcome)) = cancellation {
        let report = match outcome {
            Ok(prepared) => {
                let mut r = deliver_and_copy(&state.db, settings.as_ref(), &account_id, &event_id, &title, &from_email, prepared.msgs).await;
                r.add_invalid(&prepared.invalid);
                r
            }
            Err(report) => report,
        };
        events::emit_calendar_invitation_result(&app, events::CalendarInvitationResultEvent {
            account_id: account_id.clone(), event_id: event_id.clone(), title, report,
        });
    }

    Ok(())
    }.await;

    if result.is_ok() {
        events::emit_calendar_event_removed(&app, &event_account_id, &event_event_id, seq);
    }
    result
}

/// Copies an event, whole, into any account's calendar and returns the copy's id; with
/// `remove_source` it is a move, and the original goes only once the copy is stored.
///
/// The server's own iCalendar text is copied, so the rule, its exceptions and properties
/// the app does not edit travel unchanged; an event without a server copy is written from
/// what the app stores. A move keeps the UID, a duplicate gets a new one. Nobody is mailed:
/// no invitation for the copy, no cancellation for the original.
#[tauri::command]
async fn copy_calendar_event(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    event_id: String,
    target_account_id: String,
    target_calendar_id: String,
    remove_source: bool,
) -> Result<String, String> {
    let seq = state.next_seq();
    let (src_login, src_dav, src_res, stored, online) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let dav = sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())?;
        let res: Option<(String, String, String)> = conn.query_row(
            "SELECT collection_url, resource_url, etag FROM caldav_resource_state WHERE account_id = ?1 AND event_id = ?2",
            rusqlite::params![login.as_str(), event_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).ok();
        let online: (i32, Option<String>) = conn.query_row(
            "SELECT is_online_meeting, meeting_url FROM calendar_events WHERE id = ?1",
            rusqlite::params![event_id], |r| Ok((r.get(0)?, r.get(1)?)),
        ).map_err(|_| "The event is no longer stored".to_string())?;
        (login.as_str().to_string(), dav, res, stored_event(&conn, &event_id), online)
    };
    let (dst_login, dst_dav) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &target_account_id).map_err(|e| e.to_string())?;
        if !calendar_belongs(&conn, login.as_str(), &target_calendar_id) {
            return Err("The chosen calendar is not one of that account's.".to_string());
        }
        (login.as_str().to_string(), sync_state::load_caldav_settings(&conn, &login).map_err(|e| e.to_string())?)
    };

    let server_copy = match (&src_dav, &src_res) {
        (Some(d), Some((coll, res, _))) if res.starts_with("http") => caldav_client::multiget_raw(coll, &d.username, &d.password, std::slice::from_ref(res))
            .await
            .map_err(|e| format!("Couldn't read the event from the server: {e:#}"))?
            .into_iter()
            .next()
            .map(|(_, _, ical)| ical),
        _ => None,
    };
    let ical = match server_copy {
        Some(ical) => ical,
        None => caldav_client::build_ical_event_public(&stored.ok_or("The event is no longer stored")?),
    };
    let new_id = uuid::Uuid::new_v4().to_string();
    let ical = if remove_source { ical } else { with_uid(&ical, &new_id) };

    let create = async {
        let on_server = target_calendar_id.starts_with("http://") || target_calendar_id.starts_with("https://");
        let (res, etag) = match (&dst_dav, on_server) {
            (Some(d), true) => {
                let res = format!("{}/{}.ics", target_calendar_id.trim_end_matches('/'), new_id);
                let etag = caldav_client::put_ical(&res, &d.username, &d.password, ical.clone())
                    .await
                    .map_err(|e| format!("Couldn't store the event in the chosen calendar: {e:#}"))?;
                (res, etag)
            }
            (None, true) => return Err("The chosen calendar's account has no calendar server".to_string()),
            (_, false) => (format!("local://{new_id}.ics"), String::new()),
        };
        let evt = caldav_client::parse_ical_event_public(&ical, &res, &etag).ok_or("The event could not be read")?;
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let color: String = conn.query_row(
            "SELECT color FROM caldav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
            rusqlite::params![dst_login, target_calendar_id], |r| r.get(0),
        ).unwrap_or_else(|_| "#0078d4".to_string());
        let (org_name, org_email) = evt.organizer.clone().unzip();
        conn.execute(
            "INSERT INTO calendar_events (id, account_id, title, start, end, color, location, description, is_all_day, calendar_id, is_online_meeting, meeting_url, rrule, exdates, alert_minutes, organizer_name, organizer_email, sequence, source_tzid)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            rusqlite::params![
                new_id, dst_login, evt.summary, evt.dtstart, evt.dtend, color, evt.location, evt.description,
                evt.is_all_day as i32, target_calendar_id, online.0, online.1, evt.rrule,
                evt.exdates.as_ref().map(|v| v.join(",")), evt.alert_minutes, org_name, org_email, evt.sequence,
                iana_zone(evt.source_tzid.as_deref()),
            ],
        ).map_err(|e| e.to_string())?;
        insert_attendees(&conn, &new_id, &evt.attendees);
        conn.execute(
            "INSERT OR REPLACE INTO caldav_resource_state (account_id, collection_url, resource_url, etag, event_id, uid) VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![dst_login, target_calendar_id, res, etag, new_id, evt.uid],
        ).map_err(|e| e.to_string())?;
        Ok(new_id.clone())
    };
    let remove = || async {
        if !remove_source {
            return Ok(());
        }
        if let (Some(d), Some((_, res, etag))) = (&src_dav, &src_res) {
            if res.starts_with("http") {
                caldav_client::delete_event(res, &d.username, &d.password, etag).await.map_err(|e| format!("{e:#}"))?;
            }
        }
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM calendar_events WHERE id = ?1", rusqlite::params![event_id]).ok();
        conn.execute("DELETE FROM caldav_resource_state WHERE account_id = ?1 AND event_id = ?2", rusqlite::params![src_login, event_id]).ok();
        Ok(())
    };
    let result = create_then_remove(create, remove).await;

    // The copy shows even when the original could not be removed.
    let copy: Option<CalendarEvent> = state.db.lock().ok().and_then(|conn| {
        login::view_of(&conn, &target_account_id).ok().and_then(|v| query_events(&conn, &v).into_iter().find(|e| e.id == new_id))
    });
    if let Some(event) = copy {
        events::emit_calendar_event_upserted(&app, events::CalendarEventUpsertedEvent {
            account_id: target_account_id.clone(), requested_id: new_id.clone(), event, seq,
        });
    }
    if result.is_ok() && remove_source {
        events::emit_calendar_event_removed(&app, &account_id, &event_id, state.next_seq());
    }
    result
}

/// Makes `create`, then runs `remove` only once `create` succeeded: a copy that fails never
/// costs the original. A failed `remove` leaves both.
async fn create_then_remove<T, F, Fut>(create: impl std::future::Future<Output = Result<T, String>>, remove: F) -> Result<T, String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let made = create.await?;
    remove().await.map_err(|e| format!("The copy was made, but the original could not be removed: {e}"))?;
    Ok(made)
}

/// The iCalendar text with every UID set to `uid`; a folded UID line is replaced whole.
fn with_uid(ical: &str, uid: &str) -> String {
    let mut out = Vec::new();
    let mut in_uid = false;
    for line in ical.split_inclusive('\n') {
        if in_uid && (line.starts_with(' ') || line.starts_with('\t')) {
            continue;
        }
        in_uid = line.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("UID:"));
        if in_uid {
            let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
            out.push(format!("UID:{uid}{}", if ending.is_empty() { "\r\n" } else { ending }));
        } else {
            out.push(line.to_string());
        }
    }
    out.concat()
}

/// An event as the app stores it, for one without a server copy.
fn stored_event(conn: &Connection, event_id: &str) -> Option<caldav_client::ParsedEvent> {
    type Row = (String, String, String, Option<String>, Option<String>, i32, Option<String>, Option<String>, Option<i32>, Option<String>, Option<String>, i64, Option<String>);
    let (title, start, end, location, description, all_day, rrule, exdates, alert, org_name, org_email, sequence, tzid): Row = conn.query_row(
        "SELECT title, start, end, location, description, is_all_day, rrule, exdates, alert_minutes, organizer_name, organizer_email, sequence, source_tzid FROM calendar_events WHERE id = ?1",
        rusqlite::params![event_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?)),
    ).ok()?;
    let uid: String = conn.query_row("SELECT uid FROM caldav_resource_state WHERE event_id = ?1", rusqlite::params![event_id], |r| r.get(0))
        .ok().filter(|u: &String| !u.is_empty()).unwrap_or_else(|| event_id.to_string());
    Some(caldav_client::ParsedEvent {
        uid,
        summary: title,
        dtstart: start,
        dtend: end,
        location,
        description,
        is_all_day: all_day != 0,
        organizer: org_email.filter(|e| !e.is_empty()).map(|e| (org_name.unwrap_or_default(), e)),
        attendees: query_event_attendees(conn, event_id).into_iter().map(|a| (a.name, a.email, a.role, a.status.unwrap_or_default())).collect(),
        rrule: rrule.filter(|r| !r.is_empty()),
        exdates: exdates.map(|x| x.split(',').map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).collect()),
        alert_minutes: alert,
        source_tzid: tzid,
        dtstamp: None,
        recurrence_id: None, changed: None,
        sequence: sequence.max(0) as u32,
        resource_url: String::new(),
        etag: String::new(),
    })
}

/// The zone name when it is an IANA zone; a Windows name or an unknown one is not kept.
fn iana_zone(tzid: Option<&str>) -> Option<String> {
    tzid.filter(|z| ical_zone::resolve(z).is_some()).map(str::to_string)
}

type Cancellation = (String, String, Option<sync_state::MailServerSettings>, Result<invitations::Prepared, invitations::Report>);

/// The saved version of an event as attendees see it, and its SEQUENCE; (0, None) for a new event.
fn saved_snapshot(conn: &Connection, event_id: &str) -> (u32, Option<invitations::Snapshot>) {
    type Row = (String, String, String, Option<String>, Option<String>, i32, Option<String>, Option<String>, Option<String>, i64);
    let row: Option<Row> = conn.query_row(
        "SELECT title, start, end, location, description, is_all_day, rrule, exdates, meeting_url, sequence FROM calendar_events WHERE id = ?1",
        rusqlite::params![event_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
    ).ok();
    let Some((title, start, end, location, description, all_day, rrule, exdates, meeting_url, sequence)) = row else { return (0, None) };
    let event = caldav_client::ParsedEvent {
        uid: String::new(),
        summary: title,
        dtstart: start,
        dtend: end,
        location,
        description,
        is_all_day: all_day != 0,
        organizer: None,
        attendees: query_event_attendees(conn, event_id).into_iter()
            .map(|a| (a.name, a.email, a.role, a.status.unwrap_or_default())).collect(),
        rrule: rrule.filter(|r| !r.is_empty()),
        exdates: exdates.map(|x| x.split(',').map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).collect()),
        alert_minutes: None,
        source_tzid: None,
        dtstamp: None,
        recurrence_id: None, changed: None,
        sequence: sequence.max(0) as u32,
        resource_url: String::new(),
        etag: String::new(),
    };
    (event.sequence, Some(invitations::Snapshot::of(&event, meeting_url.as_deref())))
}

/// The cancellation a delete sends: only for a meeting the user organises that has attendees,
/// with the same UID and a higher SEQUENCE. None when nobody is to be told.
fn cancellation_for(state: &AppState, account_id: &str, event_id: &str, texts: Option<invitations::InvitationTexts>) -> Result<Option<Cancellation>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let own: Option<(String, String, String)> = conn.query_row(
        "SELECT name, email, COALESCE(alias, '') FROM accounts WHERE id = ?1",
        rusqlite::params![account_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).ok();
    let Some((own_name, own_email, alias)) = own else { return Ok(None) };
    type Row = (String, String, String, Option<String>, Option<String>, i32, Option<String>, Option<String>, Option<String>, Option<String>, i64);
    let row: Option<Row> = conn.query_row(
        "SELECT title, start, end, location, description, is_all_day, rrule, exdates, meeting_url, organizer_email, sequence
         FROM calendar_events WHERE id = ?1",
        rusqlite::params![event_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?)),
    ).ok();
    let Some((title, start, end, location, description, all_day, rrule, exdates, meeting_url, organizer_email, sequence)) = row else { return Ok(None) };
    let organised_here = organizer_email.as_deref().map_or(true, |e| {
        e.is_empty() || e.eq_ignore_ascii_case(&own_email) || (!alias.is_empty() && e.eq_ignore_ascii_case(&alias))
    });
    let attendees: Vec<(String, String)> = query_event_attendees(&conn, event_id).into_iter().map(|a| (a.name, a.email)).collect();
    if !organised_here || attendees.is_empty() { return Ok(None) }
    let uid: String = conn.query_row(
        "SELECT uid FROM caldav_resource_state WHERE event_id = ?1 AND uid != '' LIMIT 1",
        rusqlite::params![event_id], |r| r.get(0),
    ).unwrap_or_else(|_| event_id.to_string());
    let settings = sync_state::load_mail_settings(&conn, &login::resolve(&conn, account_id).map_err(|e| e.to_string())?).ok().flatten();
    drop(conn);

    let organizer = (own_name, own_email.clone());
    let event = caldav_client::ParsedEvent {
        uid,
        summary: title.clone(),
        dtstart: start,
        dtend: end,
        location,
        description,
        is_all_day: all_day != 0,
        organizer: Some(organizer.clone()),
        attendees: attendees.iter().map(|(n, e)| (n.clone(), e.clone(), "required".into(), "NEEDS-ACTION".into())).collect(),
        rrule: rrule.filter(|r| !r.is_empty()),
        exdates: exdates.map(|x| x.split(',').map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).collect()),
        alert_minutes: None,
        source_tzid: None,
        dtstamp: None,
        recurrence_id: None, changed: None,
        sequence: sequence.max(0) as u32 + 1,
        resource_url: String::new(),
        etag: String::new(),
    };
    let plan = invitations::Plan { cancel: attendees.clone(), bump: true, ..Default::default() };
    let texts = texts.unwrap_or_else(|| invitations::InvitationTexts::english(&event));
    let outcome = match invitations::prepare(&event, meeting_url.as_deref(), &plan, &texts, &organizer) {
        Ok(Ok(prepared)) => Ok(prepared),
        Ok(Err(refusal)) => Err(invitations::Report::refused(&refusal, &attendees)),
        Err(e) => Err(invitations::Report { error: Some(("failed".into(), e.to_string())), ..Default::default() }),
    };
    Ok(Some((title, own_email, settings, outcome)))
}

/// Send prepared invitation messages, put a copy of each one that reached anybody in Sent, and keep
/// each one for the recipients it did not reach, so the outbox retry sends it to them.
#[allow(clippy::too_many_arguments)]
async fn deliver_and_copy(
    db: &Arc<Mutex<Connection>>,
    settings: Option<&sync_state::MailServerSettings>,
    account_id: &str,
    event_id: &str,
    title: &str,
    from_email: &str,
    outgoing: Vec<invitations::Outgoing>,
) -> invitations::Report {
    if let Ok(conn) = db.lock() {
        for msg in &outgoing {
            if let Err(e) = invitations::supersede(&conn, account_id, event_id, &msg.to) {
                log::warn!("Invitation record for {}: {:#}", event_id, e);
            }
        }
    }
    let (report, deliveries) = invitations::deliver(settings, from_email, outgoing).await;
    for d in deliveries {
        let copied = !d.delivered.is_empty();
        if let Ok(conn) = db.lock() {
            if let Err(e) = invitations::queue(&conn, account_id, event_id, title, from_email, d.msg.kind, &d.pending, &d.msg.raw, copied) {
                log::warn!("Invitation record for {}: {:#}", event_id, e);
            }
        }
        if let (true, Some(settings)) = (copied, settings) {
            let (settings, account, raw) = (settings.clone(), account_id.to_string(), d.msg.raw);
            tauri::async_runtime::spawn(async move { mail_service::save_to_sent(&settings, &account, &raw).await });
        }
    }
    report
}

/// Send every kept invitation message of the account to the recipients it has not reached, and
/// report each meeting for which anything changed.
async fn retry_invitations(app: &tauri::AppHandle, db: &Arc<Mutex<Connection>>, account_id: &str, settings: &sync_state::MailServerSettings) {
    let kept = match db.lock() {
        Ok(conn) => {
            if let Err(e) = invitations::drop_orphans(&conn, account_id) {
                log::warn!("Invitation records of deleted meetings: {:#}", e);
            }
            invitations::queued(&conn, account_id)
        }
        Err(_) => return,
    };
    for q in kept {
        let msg = invitations::Outgoing { kind: q.kind, to: q.pending.clone(), raw: q.raw.clone() };
        let (report, deliveries) = invitations::deliver(Some(settings), &q.from_email, vec![msg]).await;
        let Some(d) = deliveries.into_iter().next() else { continue };
        let copied = q.copied || !d.delivered.is_empty();
        if let Ok(conn) = db.lock() {
            if let Err(e) = invitations::set_pending(&conn, &q.id, &d.pending, copied) {
                log::warn!("Invitation record {}: {:#}", q.id, e);
            }
        }
        if copied && !q.copied {
            mail_service::save_to_sent(settings, account_id, &q.raw).await;
        }
        // Still pending for everyone: nothing new to say.
        if d.pending.len() < q.pending.len() {
            events::emit_calendar_invitation_result(app, events::CalendarInvitationResultEvent {
                account_id: account_id.to_string(), event_id: q.event_id.clone(), title: q.title.clone(), report,
            });
        }
    }
}

/// An invitation copy is older than the stored version when its SEQUENCE is lower, or equal with an
/// earlier DTSTAMP. Both stamps are UTC in one spelling, so they compare as text.
fn invitation_is_older(sequence: u32, dtstamp: Option<&str>, stored_sequence: u32, stored_dtstamp: Option<&str>) -> bool {
    sequence < stored_sequence
        || (sequence == stored_sequence && matches!((dtstamp, stored_dtstamp), (Some(a), Some(b)) if a < b))
}

/// A server calendar is one of this login's collections; any other id is a local calendar.
fn calendar_belongs(conn: &Connection, login_id: &str, calendar_id: &str) -> bool {
    if !(calendar_id.starts_with("http://") || calendar_id.starts_with("https://")) {
        return true;
    }
    conn.query_row(
        "SELECT 1 FROM caldav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
        rusqlite::params![login_id, calendar_id], |_| Ok(()),
    ).is_ok()
}

// ── CardDAV CRUD commands ───────────────────────────────

#[tauri::command]
async fn save_contact_entry(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    contact_id: String,
    name: String,
    first_name: Option<String>,
    last_name: Option<String>,
    middle_name: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    emails: Vec<ContactEmailEntry>,
    phones: Vec<ContactPhoneEntry>,
    addresses: Vec<ContactAddressEntry>,
    job_title: Option<String>,
    department: Option<String>,
    organization: Option<String>,
    birthday: Option<String>,
    notes: Option<String>,
    is_favorite: bool,
    photo_url: Option<String>,
    local_only: Option<bool>,
    // The address book for a new contact; absent takes the first one, '' keeps it on this computer.
    book_url: Option<String>,
    // A contact this one copies: properties the app does not edit come from it.
    copy_from: Option<String>,
) -> Result<String, String> {
    let local_only = Some(local_only.unwrap_or(false) || book_url.as_deref() == Some(""));
    let seq = state.next_seq();
    let event_account_id = account_id.clone();
    let event_requested_id = contact_id.clone();
    // A hand-set picture is re-encoded like a synced one; a URL already stored stays as it is.
    let photo_url = match photo_url {
        Some(p) if p.starts_with("data:") => contact_photo::normalise_data_uri(&p),
        other => other,
    };
    let result: Result<String, String> = async {
    // `contacts` and `carddav_resource_state` key on the login id, so `account_id` is rebound to it here;
    // by the account id an identity sharing a login finds nothing and every edit becomes a new contact.
    let (account_id, dav_settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_carddav_settings(&conn, &login)
            .map_err(|e| e.to_string())?;
        (login.to_string(), settings)
    };

    // Look up existing resource_url + etag + collection_url
    let existing: Option<(String, String, String, String)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT rs.resource_url, rs.etag, rs.collection_url, rs.vcard_uid FROM carddav_resource_state rs WHERE rs.account_id = ?1 AND rs.contact_id = ?2",
            rusqlite::params![account_id, contact_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).ok()
    };

    // A local contact lives only in this app's database: an account without an address book, a
    // contact that was never on the server, or one created from a picture for a sender.
    let row_exists: bool = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT 1 FROM contacts WHERE id = ?1 AND account_id = ?2", rusqlite::params![contact_id, account_id], |_| Ok(()))
            .is_ok()
    };
    let dav_settings = match dav_settings {
        Some(s) if !local_only.unwrap_or(false) && !(row_exists && existing.is_none()) => Some(s),
        _ => None,
    };
    let local = dav_settings.is_none();
    let is_new = if local { !row_exists } else { existing.is_none() };
    // The card keeps the UID the server holds (Radicale answers 409 to another); without a stored
    // vcard_uid the href basename is that UID for Radicale- and DAVx5-written files.
    let uid = match &existing {
        None => uuid::Uuid::new_v4().to_string(),
        Some((res, _, _, vuid)) if !vuid.is_empty() => vuid.clone(),
        Some((res, _, _, _)) => res.rsplit('/').next().unwrap_or("")
            .trim_end_matches(".vcf").to_string(),
    };
    let uid = if uid.is_empty() { contact_id.clone() } else { uid };

    // For new contacts, the chosen address book of this login, else the first one
    let chosen_book = book_url.filter(|u| !u.is_empty()).filter(|u| {
        state.db.lock().is_ok_and(|conn| conn.query_row(
            "SELECT 1 FROM carddav_collection_state WHERE account_id = ?1 AND collection_url = ?2",
            rusqlite::params![account_id, u], |_| Ok(()),
        ).is_ok())
    });
    let book_url = if let (Some(book), None) = (&chosen_book, &existing) {
        book.clone()
    } else if let Some(dav_settings) = dav_settings.as_ref().filter(|_| existing.is_none()) {
        let normalized = normalize_url(&dav_settings.url);
        let (_home, books) = carddav_client::discover_address_books(
            &normalized, &dav_settings.username, &dav_settings.password,
        )
        .await
        .map_err(|e| format!("CardDAV discovery failed: {:#}", e))?;
        books.into_iter().next().map(|b| b.url).ok_or("No address books found")?
    } else {
        existing.as_ref().map(|(_, _, coll, _)| coll.clone()).unwrap_or_default()
    };

    let (resource_url, etag) = existing.map(|(r, e, _, _)| (r, e)).unwrap_or_default();

    let fn_first = first_name.clone().unwrap_or_default();
    let fn_last = last_name.clone().unwrap_or_default();
    let fn_middle = middle_name.clone().unwrap_or_default();
    let fn_prefix = prefix.clone().unwrap_or_default();
    let fn_suffix = suffix.clone().unwrap_or_default();

    // Normalize inputs: trim + ensure exactly one default per list.
    let emails = normalize_contact_emails(emails);
    let phones = normalize_contact_phones(phones);
    let addresses = normalize_contact_addresses(addresses);

    let primary_email = emails.iter().find(|e| e.is_default).or_else(|| emails.first())
        .map(|e| e.email.clone()).unwrap_or_default();
    let primary_phone = phones.iter().find(|p| p.label == "work" || p.label == "home" || p.label == "other")
        .map(|p| p.number.clone());
    let primary_mobile = phones.iter().find(|p| p.label == "cell")
        .map(|p| p.number.clone());
    let address_scalar = addresses.iter().find(|a| a.is_default).or_else(|| addresses.first()).map(|a| {
        [&a.street, &a.city, &a.region, &a.postal_code, &a.country]
            .iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    });

    let dav_emails: Vec<carddav_client::ContactEmail> = emails.iter().map(|e| carddav_client::ContactEmail {
        email: e.email.clone(), label: e.label.clone(), is_default: e.is_default,
    }).collect();
    let dav_phones: Vec<carddav_client::ContactPhone> = phones.iter().map(|p| carddav_client::ContactPhone {
        number: p.number.clone(), label: p.label.clone(), subtypes: p.subtypes.clone(), is_default: p.is_default,
    }).collect();
    let dav_addresses: Vec<carddav_client::ContactAddress> = addresses.iter().map(|a| carddav_client::ContactAddress {
        street: a.street.clone(), city: a.city.clone(), region: a.region.clone(),
        postal_code: a.postal_code.clone(), country: a.country.clone(),
        label: a.label.clone(), is_default: a.is_default,
    }).collect();

    let new_rev = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();

    // Properties this app does not model, as last synced: they ride along on the
    // PUT so a save here never strips them from the server copy.
    let extra_props: Vec<String> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT extra_props FROM contacts WHERE id = ?1",
            rusqlite::params![copy_from.as_deref().unwrap_or(&contact_id)],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
    };

    let parsed = carddav_client::ParsedContact {
        uid: uid.clone(),
        full_name: name.clone(),
        first_name: fn_first,
        last_name: fn_last,
        middle_name: fn_middle,
        prefix: fn_prefix,
        suffix: fn_suffix,
        emails: dav_emails,
        phones: dav_phones,
        addresses: dav_addresses,
        organization: organization.clone().unwrap_or_default(),
        department: department.clone(),
        title: job_title.clone().unwrap_or_default(),
        birthday: birthday.clone(),
        photo_url: photo_url.clone(),
        rev: Some(new_rev.clone()),
        notes: notes.clone().filter(|n| !n.trim().is_empty()),
        extra_props,
        resource_url,
        etag,
    };

    let new_etag = match &dav_settings {
        Some(dav) => carddav_client::put_contact(&book_url, &dav.username, &dav.password, &parsed)
            .await
            .map_err(|e| format!("CardDAV PUT failed: {}", e))?,
        None => String::new(),
    };

    // Persist to local DB
    let local_id = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        if is_new {
            let local_id = uuid::Uuid::new_v4().to_string();
            let initials = make_initials(&name, &primary_email);
            let color = make_avatar_color(&primary_email);
            conn.execute(
                "INSERT INTO contacts (id, account_id, name, first_name, last_name, middle_name, prefix, suffix, email, initials, color, phone, mobile, job_title, department, organization, address, birthday, notes, is_favorite, photo_url, rev)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)",
                rusqlite::params![local_id, account_id, name, parsed.first_name, parsed.last_name, parsed.middle_name, parsed.prefix, parsed.suffix, primary_email, initials, color, primary_phone, primary_mobile, job_title, department, organization, address_scalar, birthday, notes, is_favorite as i32, photo_url, new_rev],
            ).map_err(|e| e.to_string())?;

            write_contact_children_local(&conn, &local_id, &emails, &phones, &addresses);
            if local {
                return Ok(local_id);
            }

            let res_url = format!("{}/{}.vcf", book_url.trim_end_matches('/'), uid);
            conn.execute(
                "INSERT OR REPLACE INTO carddav_resource_state (account_id, collection_url, resource_url, etag, contact_id, vcard_uid)
                 VALUES (?1,?2,?3,?4,?5,?6)",
                rusqlite::params![account_id, book_url, res_url, new_etag, local_id, uid],
            ).map_err(|e| e.to_string())?;
            local_id
        } else {
            let initials = make_initials(&name, &primary_email);
            conn.execute(
                "UPDATE contacts SET name=?2, email=?3, initials=?4, first_name=?5, last_name=?6, middle_name=?7, prefix=?8, suffix=?9, phone=?10, mobile=?11, job_title=?12, department=?13, organization=?14, address=?15, birthday=?16, notes=?17, is_favorite=?18, photo_url=?19, rev=?20 WHERE id=?1",
                rusqlite::params![contact_id, name, primary_email, initials, parsed.first_name, parsed.last_name, parsed.middle_name, parsed.prefix, parsed.suffix, primary_phone, primary_mobile, job_title, department, organization, address_scalar, birthday, notes, is_favorite as i32, photo_url, new_rev],
            ).map_err(|e| e.to_string())?;

            write_contact_children_local(&conn, &contact_id, &emails, &phones, &addresses);
            if local {
                return Ok(contact_id.clone());
            }

            conn.execute(
                "UPDATE carddav_resource_state SET etag = ?3 WHERE account_id = ?1 AND contact_id = ?2",
                rusqlite::params![account_id, contact_id, new_etag],
            ).map_err(|e| e.to_string())?;
            contact_id.clone()
        }
    };

    Ok(local_id)
    }.await;

    match &result {
        Ok(id) => log::info!("save_contact_entry: {} saved as {}", event_requested_id, id),
        Err(e) => {
            log::warn!("save_contact_entry: {} failed: {}", event_requested_id, e);
            events::emit_contact_save_failed(&app, &event_account_id, &event_requested_id, "save", e, seq);
        }
    }
    if let Ok(canonical_id) = &result {
        let contact_opt: Option<FullContact> = {
            if let Ok(conn) = state.db.lock() {
                login::view_of(&conn, &event_account_id)
                    .ok()
                    .and_then(|v| query_contacts(&conn, &v).into_iter().find(|c| c.id == *canonical_id))
            } else {
                None
            }
        };
        if let Some(contact) = contact_opt {
            events::emit_contact_upserted(&app, events::ContactUpsertedEvent {
                account_id: event_account_id,
                requested_id: event_requested_id,
                contact,
                seq,
            });
        }
    }
    result
}

fn normalize_contact_emails(mut v: Vec<ContactEmailEntry>) -> Vec<ContactEmailEntry> {
    v.retain_mut(|e| { e.email = e.email.trim().to_string(); !e.email.is_empty() });
    for e in &mut v {
        if e.label.is_empty() { e.label = "work".to_string(); }
    }
    ensure_single_default(&mut v, |e| e.is_default, |e, b| e.is_default = b);
    v
}

fn normalize_contact_phones(mut v: Vec<ContactPhoneEntry>) -> Vec<ContactPhoneEntry> {
    v.retain_mut(|p| { p.number = p.number.trim().to_string(); !p.number.is_empty() });
    for p in &mut v {
        if p.label.is_empty() { p.label = "work".to_string(); }
        p.subtypes.retain(|s| matches!(s.as_str(), "voice" | "text" | "fax" | "video" | "pager"));
    }
    ensure_single_default(&mut v, |p| p.is_default, |p, b| p.is_default = b);
    v
}

fn normalize_contact_addresses(mut v: Vec<ContactAddressEntry>) -> Vec<ContactAddressEntry> {
    v.retain_mut(|a| {
        a.street = a.street.trim().to_string();
        a.city = a.city.trim().to_string();
        a.region = a.region.trim().to_string();
        a.postal_code = a.postal_code.trim().to_string();
        a.country = a.country.trim().to_string();
        !(a.street.is_empty() && a.city.is_empty() && a.region.is_empty() && a.postal_code.is_empty() && a.country.is_empty())
    });
    for a in &mut v {
        if a.label.is_empty() { a.label = "home".to_string(); }
    }
    ensure_single_default(&mut v, |a| a.is_default, |a, b| a.is_default = b);
    v
}

fn ensure_single_default<T, G: Fn(&T) -> bool, S: Fn(&mut T, bool)>(items: &mut [T], get: G, set: S) {
    if items.is_empty() { return; }
    let first_default = items.iter().position(|i| get(i));
    match first_default {
        Some(idx) => {
            for (i, it) in items.iter_mut().enumerate() {
                if i != idx && get(it) { set(it, false); }
            }
        }
        None => set(&mut items[0], true),
    }
}

fn write_contact_children_local(
    conn: &rusqlite::Connection,
    contact_id: &str,
    emails: &[ContactEmailEntry],
    phones: &[ContactPhoneEntry],
    addresses: &[ContactAddressEntry],
) {
    conn.execute("DELETE FROM contact_emails WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    conn.execute("DELETE FROM contact_phones WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    conn.execute("DELETE FROM contact_addresses WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    for (i, e) in emails.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_emails (id, contact_id, address, label, is_default, position) VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![format!("{}-e{}", contact_id, i), contact_id, e.email, e.label, e.is_default as i32, i as i64],
        ).ok();
    }
    for (i, p) in phones.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_phones (id, contact_id, number, label, subtypes, is_default, position) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![format!("{}-p{}", contact_id, i), contact_id, p.number, p.label, p.subtypes.join(","), p.is_default as i32, i as i64],
        ).ok();
    }
    for (i, a) in addresses.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_addresses (id, contact_id, street, city, region, postal_code, country, label, is_default, position) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![format!("{}-a{}", contact_id, i), contact_id, a.street, a.city, a.region, a.postal_code, a.country, a.label, a.is_default as i32, i as i64],
        ).ok();
    }
}

/// Version used during sync that takes carddav_client types.
pub(crate) fn write_contact_children(
    conn: &rusqlite::Connection,
    contact_id: &str,
    emails: &[carddav_client::ContactEmail],
    phones: &[carddav_client::ContactPhone],
    addresses: &[carddav_client::ContactAddress],
) {
    conn.execute("DELETE FROM contact_emails WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    conn.execute("DELETE FROM contact_phones WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    conn.execute("DELETE FROM contact_addresses WHERE contact_id = ?1", rusqlite::params![contact_id]).ok();
    for (i, e) in emails.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_emails (id, contact_id, address, label, is_default, position) VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![format!("{}-e{}", contact_id, i), contact_id, e.email, e.label, e.is_default as i32, i as i64],
        ).ok();
    }
    for (i, p) in phones.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_phones (id, contact_id, number, label, subtypes, is_default, position) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![format!("{}-p{}", contact_id, i), contact_id, p.number, p.label, p.subtypes.join(","), p.is_default as i32, i as i64],
        ).ok();
    }
    for (i, a) in addresses.iter().enumerate() {
        conn.execute(
            "INSERT INTO contact_addresses (id, contact_id, street, city, region, postal_code, country, label, is_default, position) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![format!("{}-a{}", contact_id, i), contact_id, a.street, a.city, a.region, a.postal_code, a.country, a.label, a.is_default as i32, i as i64],
        ).ok();
    }
}

#[tauri::command]
async fn delete_contact_entry(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    contact_id: String,
) -> Result<(), String> {
    let seq = state.next_seq();
    let event_account_id = account_id.clone();
    let event_contact_id = contact_id.clone();
    let result: Result<(), String> = async {
    // Per-login, same reason as save_contact_entry: resource rows are keyed by
    // the login id, not the account id.
    let (account_id, dav_settings) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_carddav_settings(&conn, &login)
            .map_err(|e| e.to_string())?;
        (login.to_string(), settings)
    };

    // A local contact has no server copy: only the database row goes.
    let remote: Option<(String, String)> = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT resource_url, etag FROM carddav_resource_state WHERE account_id = ?1 AND contact_id = ?2",
            rusqlite::params![account_id, contact_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).ok()
    };

    if let Some((resource_url, etag)) = remote {
        let dav_settings = dav_settings.ok_or("No CardDAV settings configured")?;
        carddav_client::delete_contact(
            &resource_url, &dav_settings.username, &dav_settings.password, &etag,
        )
        .await
        .map_err(|e| format!("CardDAV DELETE failed: {}", e))?;
    }

    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM contacts WHERE id = ?1", rusqlite::params![contact_id]).ok();
        conn.execute(
            "DELETE FROM carddav_resource_state WHERE account_id = ?1 AND contact_id = ?2",
            rusqlite::params![account_id, contact_id],
        ).ok();
    }

    Ok(())
    }.await;

    match &result {
        Ok(()) => events::emit_contact_removed(&app, &event_account_id, &event_contact_id, seq),
        Err(e) => {
            log::warn!("delete_contact_entry: {} failed: {}", event_contact_id, e);
            events::emit_contact_save_failed(&app, &event_account_id, &event_contact_id, "delete", e, seq);
        }
    }
    result
}

// ── Frontend log sink ─────────────────────────────────────

/// Uncaught JS errors, unhandled rejections and console.error from the webview,
/// written to the same log file as the backend; a release build has no devtools.
#[tauri::command]
fn frontend_log(level: String, message: String) {
    match level.as_str() {
        "error" => log::error!("[frontend] {}", message),
        "warn" => log::warn!("[frontend] {}", message),
        _ => log::info!("[frontend] {}", message),
    }
}

// ── Toggle Contact Favorite (local-only) ─────────────────

#[tauri::command]
fn toggle_contact_favorite(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    contact_id: String,
    is_favorite: bool,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE contacts SET is_favorite = ?2 WHERE id = ?1",
            rusqlite::params![contact_id, is_favorite as i32],
        ).map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_contact_favorite_changed(&app, &contact_id, is_favorite, seq);
    Ok(())
}

// ── Ignored (Muted) Addresses ────────────────────────────

#[tauri::command]
async fn add_ignored_address(
    state: tauri::State<'_, AppState>,
    email: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO ignored_addresses (email) VALUES (?1)",
        rusqlite::params![email.to_lowercase()],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn remove_ignored_address(
    state: tauri::State<'_, AppState>,
    email: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM ignored_addresses WHERE email = ?1",
        rusqlite::params![email.to_lowercase()],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn get_ignored_addresses(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare("SELECT email FROM ignored_addresses")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| e.to_string())?);
    }
    Ok(result)
}

// ── Sender Blocklist ────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderBlockEntry {
    pub email: String,
    pub account_id: String,
    pub list_type: String,
    pub created_at: String,
}

#[tauri::command]
async fn add_to_sender_blocklist(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email: String,
    list_type: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Local::now().to_rfc3339();
    conn.execute(
        "INSERT OR REPLACE INTO sender_blocklist (email, account_id, list_type, created_at) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![email.to_lowercase(), account_id, list_type, now],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn remove_from_sender_blocklist(
    state: tauri::State<'_, AppState>,
    account_id: String,
    email: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM sender_blocklist WHERE email = ?1 AND account_id = ?2",
        rusqlite::params![email.to_lowercase(), account_id],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn get_sender_blocklist(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Vec<SenderBlockEntry>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn.prepare(
        "SELECT email, account_id, list_type, created_at FROM sender_blocklist WHERE account_id = ?1 ORDER BY created_at DESC"
    ).map_err(|e| e.to_string())?;
    let rows = stmt.query_map(rusqlite::params![account_id], |row| {
        Ok(SenderBlockEntry {
            email: row.get(0)?,
            account_id: row.get(1)?,
            list_type: row.get(2)?,
            created_at: row.get(3)?,
        })
    }).map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| e.to_string())?);
    }
    Ok(result)
}

// ── Contact Lists CRUD ──────────────────────────────────

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactListMember {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactListWithMembers {
    pub id: String,
    pub name: String,
    pub members: Vec<ContactListMember>,
}

#[tauri::command]
fn get_contact_lists(
    state: tauri::State<'_, AppState>,
    account_id: String,
) -> Result<Vec<ContactListWithMembers>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    if has_contacts_server(&conn, &account_id) {
        return Ok(Vec::new());
    }

    let mut list_stmt = conn
        .prepare("SELECT id, name FROM contact_lists WHERE account_id = ?1 ORDER BY name")
        .map_err(|e| e.to_string())?;
    let lists: Vec<(String, String)> = list_stmt
        .query_map(rusqlite::params![account_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut member_stmt = conn
        .prepare("SELECT name, email FROM contact_list_members WHERE list_id = ?1 ORDER BY name, email")
        .map_err(|e| e.to_string())?;

    let mut result = Vec::new();
    for (id, name) in lists {
        let members: Vec<ContactListMember> = member_stmt
            .query_map(rusqlite::params![id], |row| {
                Ok(ContactListMember {
                    name: row.get(0)?,
                    email: row.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        result.push(ContactListWithMembers { id, name, members });
    }

    Ok(result)
}

#[tauri::command]
fn save_contact_list(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    account_id: String,
    id: String,
    name: String,
    members: Vec<ContactListMember>,
) -> Result<String, String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO contact_lists (id, account_id, name) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name",
            rusqlite::params![id, account_id, name],
        ).map_err(|e| e.to_string())?;

        conn.execute(
            "DELETE FROM contact_list_members WHERE list_id = ?1",
            rusqlite::params![id],
        ).map_err(|e| e.to_string())?;

        for m in &members {
            conn.execute(
                "INSERT OR IGNORE INTO contact_list_members (list_id, name, email) VALUES (?1, ?2, ?3)",
                rusqlite::params![id, m.name, m.email],
            ).map_err(|e| e.to_string())?;
        }
    }

    let seq = state.next_seq();
    let list_payload = serde_json::json!({
        "id": id,
        "name": name,
        "members": members.iter().map(|m| serde_json::json!({ "name": m.name, "email": m.email })).collect::<Vec<_>>(),
    });
    events::emit_contact_list_upserted(&app, events::ContactListUpsertedEvent {
        account_id: account_id.clone(),
        requested_id: id.clone(),
        list: list_payload,
        seq,
    });
    Ok(id)
}

#[tauri::command]
fn delete_contact_list(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM contact_lists WHERE id = ?1", rusqlite::params![id])
            .map_err(|e| e.to_string())?;
    }
    let seq = state.next_seq();
    events::emit_contact_list_removed(&app, &id, seq);
    Ok(())
}

// ── Helper utilities ────────────────────────────────────

fn make_initials(name: &str, email: &str) -> String {
    if !name.is_empty() {
        name.split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase()
    } else if !email.is_empty() {
        email.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()
    } else {
        "?".to_string()
    }
}

fn make_avatar_color(email: &str) -> String {
    let colors = ["#0078d4", "#e74856", "#00cc6a", "#f7630c", "#8764b8", "#00b7c3", "#ff8c00", "#e81123"];
    let hash: usize = email.bytes().map(|b| b as usize).sum();
    colors[hash % colors.len()].to_string()
}

// ── Query helpers ───────────────────────────────────────

/// Folders belong to the login — mailboxes on one login share an IMAP folder
/// tree. Their unread badges still differ, because those are derived from the
/// filtered `emails` array, not from here.
fn query_folders(conn: &Connection, login: &login::LoginId) -> Vec<Folder> {
    let mut stmt = conn
        .prepare("SELECT id, name, icon, is_favorite, parent, selectable FROM folders WHERE account_id = ?1 ORDER BY rowid")
        .unwrap();
    stmt.query_map(rusqlite::params![login.as_str()], |row| {
        Ok(Folder {
            id: row.get(0)?,
            name: row.get(1)?,
            icon: row.get(2)?,
            is_favorite: row.get::<_, i32>(3)? != 0,
            parent_id: row.get(4)?,
            selectable: row.get::<_, i32>(5)? != 0,
        })
    })
    .unwrap()
    .filter_map(|r| r.ok())
    .collect()
}

/// Write the server's user folders; a folder gone from the server takes its mail with it.
fn store_own_folders(conn: &mut Connection, login: &str, nodes: &[imap_client::FolderNode]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for n in nodes {
        tx.execute(
            "INSERT INTO folders (id, account_id, name, icon, is_favorite, parent, selectable) VALUES (?1, ?2, ?3, 'folder', 0, ?4, ?5)
             ON CONFLICT(id, account_id) DO UPDATE SET name = ?3, parent = ?4, selectable = ?5",
            rusqlite::params![n.id, login, n.name, n.parent, n.selectable as i32],
        )?;
    }
    let keep: std::collections::HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let stored: Vec<String> = tx
        .prepare("SELECT id FROM folders WHERE account_id = ?1 AND id LIKE 'imap:%'")?
        .query_map(rusqlite::params![login], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    for id in stored.iter().filter(|id| !keep.contains(id.as_str())) {
        let p = rusqlite::params![login, id];
        tx.execute("DELETE FROM imap_uid_map WHERE account_id = ?1 AND folder = ?2", p)?;
        tx.execute(
            "UPDATE emails SET folder = (SELECT m.folder FROM imap_uid_map m WHERE m.email_id = emails.id LIMIT 1)
             WHERE account_id = ?1 AND folder = ?2 AND EXISTS (SELECT 1 FROM imap_uid_map m WHERE m.email_id = emails.id)", p)?;
        tx.execute("DELETE FROM email_recipients WHERE email_id IN (SELECT id FROM emails WHERE account_id = ?1 AND folder = ?2)", p)?;
        tx.execute("DELETE FROM emails WHERE account_id = ?1 AND folder = ?2", p)?;
        tx.execute("DELETE FROM imap_folder_state WHERE account_id = ?1 AND folder = ?2", p)?;
        tx.execute("DELETE FROM folders WHERE account_id = ?1 AND id = ?2", p)?;
    }
    tx.commit()
}

/// Mail visible to one account.
///
/// This is the **only** path that populates `Account.emails`, which is why the
/// mailbox filter lives here: the message list, reading pane and unread badges
/// all derive from that array, so filtering once covers them all.
fn query_emails(conn: &Connection, view: &login::View) -> Vec<Email> {
    let login_id = view.login.as_str();
    let mailbox_clause = login::mailbox_clause(view.mailbox.as_deref(), 2);
    let params = view.params();

    // Build a lookup of contact photos by email address (lowercased).
    // Includes both the primary contacts.email and every entry in contact_emails,
    // so a sender matching any of a contact's addresses resolves the photo.
    // Not mailbox-filtered: a photo is just a rendering detail, and the
    // login's whole address book is fair game for resolving one.
    let contact_photos: std::collections::HashMap<String, String> = {
        let mut stmt = conn
            .prepare(
                "SELECT lower(email), photo_url FROM contacts
                 WHERE account_id = ?1 AND photo_url IS NOT NULL AND photo_url != ''
                 UNION
                 SELECT lower(ce.address), c.photo_url FROM contact_emails ce
                 JOIN contacts c ON ce.contact_id = c.id
                 WHERE c.account_id = ?1 AND c.photo_url IS NOT NULL AND c.photo_url != ''",
            )
            .unwrap();
        stmt.query_map(rusqlite::params![login_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect()
    };

    // The child tables are read once each for the whole result set rather than
    // once per message. Three queries per row was fine at a few hundred
    // messages and is tens of thousands of queries at a large mailbox.
    let in_view = format!("(SELECT id FROM emails WHERE account_id = ?1{mailbox_clause})");
    let mut recipients_by_email = query_recipients_for(conn, &in_view, params.as_slice());
    let mut attachments_by_email = query_attachments_for(conn, &in_view, params.as_slice());
    let mut labels_by_email = query_user_labels_for(conn, &in_view, params.as_slice());
    let mut label_folders_by_email = query_label_folders_for(conn, &in_view, params.as_slice());
    let reply_verdicts = query_reply_verdicts_for(conn, &in_view, params.as_slice());
    let mut sorting_by_email = query_sorting_for(conn, &in_view, params.as_slice());
    let sender_rules = sorting::rules_for_login(conn, login_id).unwrap_or_default();
    let mut auto_moved = mail_rules::moved_marks(conn, &in_view, params.as_slice());

    // `body` is read to derive `search_text` and is not sent. The frontend only
    // ever used it at load time as the raw material for exactly this text, and
    // it fetches the HTML on open — so shipping it meant paying the markup
    // across IPC for every message to keep it resident for the few that are
    // read. The stripped text is a small fraction of the size.
    let sql = format!(
        "SELECT id, from_name, from_email, from_initials, from_color, subject, preview, body, date,
                is_read, is_starred | (is_completed << 1), has_attachment, folder, is_pinned, is_focused,
                COALESCE(reply_to, ''), COALESCE(message_id, ''), COALESCE(auth_results, ''),
                is_replied, replied_at, draft_data, in_reply_to, thread_refs, thread_index, list_unsubscribe != ''
         FROM emails WHERE account_id = ?1{mailbox_clause}
         ORDER BY is_pinned DESC, date DESC",
    );
    let mut stmt = conn.prepare(&sql).unwrap();

    let emails: Vec<Email> = stmt.query_map(params.as_slice(), |row| {
        let email_id: String = row.get(0)?;
        Ok((email_id, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?,
            row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?,
            row.get::<_, i32>(9)?, row.get::<_, i32>(10)?, row.get::<_, i32>(11)?,
            row.get(12)?, row.get::<_, i32>(13)?, row.get::<_, i32>(14)?,
            row.get(15)?, row.get(16)?, row.get(17)?, row.get::<_, i32>(18)?,
            row.get::<_, Option<String>>(19)?, row.get::<_, Option<String>>(20)?,
            row.get::<_, String>(21)?, row.get::<_, String>(22)?, row.get::<_, String>(23)?, row.get::<_, bool>(24)?))
    })
    .unwrap()
    .filter_map(|r| r.ok())
    .map(|(id, fn_, fe, fi, fc, subj, prev, body, date, read, star, att, folder, pinned, focused, reply_to, message_id, auth_results, replied, replied_at, draft_data, in_reply_to, references, thread_index, can_unsubscribe): (String, String, String, String, String, String, String, String, String, i32, i32, i32, String, i32, i32, String, String, String, i32, Option<String>, Option<String>, String, String, String, bool)| {
        let (to_recipients, cc_recipients) = recipients_by_email.remove(&id).unwrap_or_default();
        let photo_url = contact_photos.get(&fe.to_lowercase()).cloned();
        let attachments = attachments_by_email.remove(&id).unwrap_or_default();
        let labels = labels_by_email.remove(&id).unwrap_or_default();
        let mut label_folders = label_folders_by_email.remove(&id).unwrap_or_default();
        label_folders.retain(|f| *f != folder);
        let search_text = search_text::build(&body);
        let mentions = mentions::mentioned(&body);
        let (focus_source, ai_verdict) = sorting_by_email.remove(&id).unwrap_or_default();
        let auto_moved = auto_moved.remove(&id).unwrap_or_default();
        let sender_rule = sender_rules.get(&fe.to_lowercase()).cloned();
        let no_reply = reply_verdicts
            .get(&id)
            .copied()
            .unwrap_or_else(|| reply_policy::pattern_says_no_reply(&fe, &reply_to));
        Email {
            id,
            from: Contact { name: imap_client::decode_mime_header(&fn_), email: fe, initials: fi, color: fc, photo_url },
            to: to_recipients,
            cc: cc_recipients,
            subject: imap_client::decode_mime_header(&subj),
            preview: imap_client::display_preview(prev),
            body: String::new(),
            search_text,
            mentions,
            date,
            is_read: read != 0,
            is_starred: star & 1 != 0,
            is_completed: star & 2 != 0,
            is_pinned: pinned != 0,
            is_focused: focused != 0,
            is_replied: replied != 0,
            replied_at,
            has_attachment: att != 0,
            attachments,
            folder,
            label_folders,
            reply_to,
            no_reply,
            message_id,
            in_reply_to,
            references,
            thread_index,
            can_unsubscribe,
            auth_results,
            labels,
            draft_data: draft_data.and_then(|s| serde_json::from_str(&s).ok()),
            focus_source,
            ai_verdict,
            sender_rule,
            auto_moved,
            reactions: Vec::new(),
        }
    })
    .collect();
    attach_reactions(emails, conn, &format!("SELECT id, in_reply_to, reaction, from_name, from_email FROM emails WHERE account_id = ?1{mailbox_clause} AND reaction != '' ORDER BY date"), params.as_slice())
}

/// Moves each reaction mail onto the message it answers; one whose message is not here stays listed.
fn attach_reactions(mut emails: Vec<Email>, conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<Email> {
    let rows: Vec<(String, String, Reaction)> = conn
        .prepare(sql)
        .and_then(|mut stmt| {
            stmt.query_map(params, |r| {
                Ok((r.get(0)?, r.get(1)?, Reaction { emoji: r.get(2)?, name: imap_client::decode_mime_header(&r.get::<_, String>(3)?), email: r.get(4)? }))
            })?
            .collect()
        })
        .unwrap_or_default();
    let by_mid: std::collections::HashMap<String, usize> = emails.iter().enumerate().filter(|(_, e)| !e.message_id.is_empty()).map(|(i, e)| (e.message_id.clone(), i)).collect();
    let mut moved = std::collections::HashSet::new();
    for (id, target, reaction) in rows {
        if let Some(&i) = by_mid.get(&target) {
            // A sender's later reaction replaces the earlier one (RFC 9078).
            emails[i].reactions.retain(|r| !r.email.eq_ignore_ascii_case(&reaction.email));
            emails[i].reactions.push(reaction);
            moved.insert(id);
        }
    }
    emails.retain(|e| !moved.contains(&e.id));
    emails
}

/// Recipients for every message matching `in_view`, split into (to, cc) per id.
fn query_recipients_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, (Vec<Contact>, Vec<Contact>)> {
    let mut by_email: std::collections::HashMap<String, (Vec<Contact>, Vec<Contact>)> =
        std::collections::HashMap::new();
    let sql = format!(
        "SELECT email_id, name, email, initials, color, type
         FROM email_recipients WHERE email_id IN {in_view}"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return by_email };
    let rows = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, String>(0)?,
            Contact {
                name: row.get(1)?,
                photo_url: None,
                email: row.get(2)?,
                initials: row.get(3)?,
                color: row.get(4)?,
            },
            row.get::<_, String>(5)?,
        ))
    });
    let Ok(rows) = rows else { return by_email };
    for (email_id, contact, kind) in rows.filter_map(|r| r.ok()) {
        let entry = by_email.entry(email_id).or_default();
        match kind.as_str() {
            "to" => entry.0.push(contact),
            "cc" => entry.1.push(contact),
            _ => {}
        }
    }
    by_email
}

/// Attachments for every message matching `in_view`, in index order per id.
fn query_attachments_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, Vec<AttachmentEntry>> {
    let mut by_email: std::collections::HashMap<String, Vec<AttachmentEntry>> =
        std::collections::HashMap::new();
    let sql = format!(
        "SELECT email_id, idx, filename, mime_type, size
         FROM email_attachments WHERE email_id IN {in_view} ORDER BY email_id, idx"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return by_email };
    let rows = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, String>(0)?,
            AttachmentEntry {
                index: row.get(1)?,
                filename: row.get(2)?,
                mime_type: row.get(3)?,
                size: row.get(4)?,
            },
        ))
    });
    let Ok(rows) = rows else { return by_email };
    for (email_id, attachment) in rows.filter_map(|r| r.ok()) {
        by_email.entry(email_id).or_default().push(attachment);
    }
    by_email
}

/// What decided each message's Priority value, and its stored AI verdict, for every message matching `in_view`.
fn query_sorting_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, (String, Option<AiVerdictView>)> {
    let sql = format!(
        "SELECT e.id, CASE WHEN e.is_focused_manual = 1 THEN 'manual' ELSE e.focus_source END,
                c.email_id, COALESCE(c.action, ''), COALESCE(c.is_junk, 0), COALESCE(c.is_priority, 0),
                c.p_spam, c.p_phishing, c.p_priority, COALESCE(c.model, '')
         FROM emails e LEFT JOIN email_ai_classification c ON c.email_id = e.id
         WHERE e.id IN {in_view}"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return Default::default() };
    let Ok(rows) = stmt.query_map(params, |r| {
        let judged: Option<String> = r.get(2)?;
        let verdict = match judged {
            Some(_) => Some(AiVerdictView {
                action: r.get(3)?,
                is_junk: r.get::<_, i32>(4)? != 0,
                is_priority: r.get::<_, i32>(5)? != 0,
                p_spam: r.get(6)?,
                p_phishing: r.get(7)?,
                p_priority: r.get(8)?,
                model: r.get(9)?,
            }),
            None => None,
        };
        Ok((r.get::<_, String>(0)?, (r.get::<_, String>(1)?, verdict)))
    }) else { return Default::default() };
    rows.filter_map(|r| r.ok()).collect()
}

/// Stored model replyability verdicts (`no_reply`) for every message matching
/// `in_view`. A message absent here has no model verdict.
fn query_reply_verdicts_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, bool> {
    let sql = format!("SELECT email_id, no_reply FROM email_reply_verdict WHERE email_id IN {in_view}");
    let Ok(mut stmt) = conn.prepare(&sql) else { return Default::default() };
    let Ok(rows) = stmt.query_map(params, |row| Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)? != 0))) else {
        return Default::default();
    };
    rows.filter_map(|r| r.ok()).collect()
}

/// User-visible labels for every message matching `in_view`, sorted per id.
/// Internal IMAP / Gmail markers are dropped and the leading `\\` stripped for display.
fn query_user_labels_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, Vec<String>> {
    let mut by_email: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let sql = format!(
        "SELECT email_id, label FROM email_labels
         WHERE email_id IN {in_view} ORDER BY email_id, label"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return by_email };
    let rows = stmt.query_map(params, |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    });
    let Ok(rows) = rows else { return by_email };
    for (email_id, label) in rows.filter_map(|r| r.ok()) {
        if is_internal_label(&label) {
            continue;
        }
        by_email.entry(email_id).or_default().push(label.trim_start_matches('\\').to_string());
    }
    by_email
}

/// The user folders holding a server copy of every message matching `in_view`.
fn query_label_folders_for(
    conn: &Connection,
    in_view: &str,
    params: &[&dyn rusqlite::ToSql],
) -> std::collections::HashMap<String, Vec<String>> {
    let mut by_email: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let sql = format!(
        "SELECT DISTINCT email_id, folder FROM imap_uid_map
         WHERE email_id IN {in_view} ORDER BY email_id, folder"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return by_email };
    let rows = stmt.query_map(params, |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    });
    let Ok(rows) = rows else { return by_email };
    for (email_id, folder) in rows.filter_map(|r| r.ok()) {
        if folder.starts_with(imap_client::OWN_FOLDER_PREFIX) {
            by_email.entry(email_id).or_default().push(folder);
        }
    }
    by_email
}

/// True for Gmail / IMAP labels we never want to show as chips. This is an
/// explicit hide-list rather than a "drop everything starting with `\`" rule:
/// `\Important` is Gmail's orange-arrow importance marker, distinct from
/// star/priority, and it belongs on the chip row. `\Starred` is hidden
/// because we already surface star state visually. Folder-like system labels
/// (`\Inbox`, `\Sent`, `\Drafts`, `\Trash`, `\Spam`) are already expressed
/// by the folder pane. `CATEGORY_*` get consumed by the Priority mapping.
fn is_internal_label(label: &str) -> bool {
    matches!(label,
        "\\Inbox"
        | "\\Sent"
        | "\\Draft"
        | "\\Drafts"
        | "\\Trash"
        | "\\Spam"
        | "\\Junk"
        | "\\Muted"
        | "\\Starred"
        | "\\Flagged"
        | "CATEGORY_PERSONAL"
        | "CATEGORY_PROMOTIONS"
        | "CATEGORY_SOCIAL"
        | "CATEGORY_UPDATES"
        | "CATEGORY_FORUMS"
        | "CATEGORY_RESERVATIONS"
        | "CATEGORY_PURCHASES"
    )
}

/// Lightweight recipient suggestion for the compose autocomplete.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipientSuggestion {
    pub name: String,
    pub email: String,
    pub initials: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    pub is_favorite: bool,
    /// "contact", "sender", or "list"
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_id: Option<String>,
}

#[tauri::command]
fn search_recipients(
    state: tauri::State<'_, AppState>,
    query: String,
    account_id: Option<String>,
) -> Result<Vec<RecipientSuggestion>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let q = query.trim().to_lowercase();
    let pattern = format!("%{}%", q);

    let mut results: Vec<RecipientSuggestion> = Vec::new();
    let mut seen_emails: std::collections::HashSet<String> = std::collections::HashSet::new();

    // Helper: check if an email address is a noreply-like address
    fn is_noreply(email: &str) -> bool {
        let local = email.split('@').next().unwrap_or("");
        let stripped: String = local.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        let s = stripped.to_lowercase();
        s.starts_with("noreply") || s.ends_with("noreply")
            || s.starts_with("donotreply") || s.ends_with("donotreply")
            || s.starts_with("noanswer") || s.ends_with("noanswer")
    }

    // 1. Favorite contacts
    {
        let mut stmt = conn
            .prepare(
                "SELECT c.name, c.email, c.initials, c.color, c.photo_url
                 FROM contacts c
                 WHERE c.is_favorite = 1
                   AND (LOWER(c.name) LIKE ?1 OR LOWER(c.email) LIKE ?1)
                   AND LOWER(c.email) NOT IN (SELECT email FROM ignored_addresses)
                 ORDER BY c.name
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![pattern], |row| {
                Ok(RecipientSuggestion {
                    name: row.get(0)?,
                    email: row.get(1)?,
                    initials: row.get(2)?,
                    color: row.get(3)?,
                    photo_url: row.get(4)?,
                    is_favorite: true,
                    source: "contact".to_string(),
                    list_id: None,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            let key = row.email.to_lowercase();
            if seen_emails.insert(key) {
                results.push(row);
            }
        }
    }

    // 2. Rest of contacts (non-favorites)
    {
        let mut stmt = conn
            .prepare(
                "SELECT c.name, c.email, c.initials, c.color, c.photo_url
                 FROM contacts c
                 WHERE c.is_favorite = 0
                   AND (LOWER(c.name) LIKE ?1 OR LOWER(c.email) LIKE ?1)
                   AND LOWER(c.email) NOT IN (SELECT email FROM ignored_addresses)
                 ORDER BY c.name
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![pattern], |row| {
                Ok(RecipientSuggestion {
                    name: row.get(0)?,
                    email: row.get(1)?,
                    initials: row.get(2)?,
                    color: row.get(3)?,
                    photo_url: row.get(4)?,
                    is_favorite: false,
                    source: "contact".to_string(),
                    list_id: None,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            let key = row.email.to_lowercase();
            if seen_emails.insert(key) {
                results.push(row);
            }
        }
    }

    // 3. Contact lists (scoped to account), hidden where the account keeps contacts on a server
    if let Some(acct_id) = account_id.as_ref().filter(|a| !has_contacts_server(&conn, a)) {
        let mut stmt = conn
            .prepare(
                "SELECT cl.id, cl.name, COUNT(clm.email) as member_count
                 FROM contact_lists cl
                 LEFT JOIN contact_list_members clm ON clm.list_id = cl.id
                 WHERE LOWER(cl.name) LIKE ?1 AND cl.account_id = ?2
                 GROUP BY cl.id
                 ORDER BY cl.name
                 LIMIT 10",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![pattern, acct_id], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let count: i64 = row.get(2)?;
                let initials = make_initials(&name, "");
                let color = make_avatar_color(&name);
                Ok(RecipientSuggestion {
                    name,
                    email: format!("{} member{}", count, if count == 1 { "" } else { "s" }),
                    initials,
                    color,
                    photo_url: None,
                    is_favorite: false,
                    source: "list".to_string(),
                    list_id: Some(id),
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            results.push(row);
        }
    }

    // 4. Everyone this account has written to, most recently written first.
    {
        // Mail is stored under the login, so the Sent folder belongs to it.
        let login = account_id.as_deref().and_then(|id| login::resolve(&conn, id).ok());
        let sql = format!(
            // MAX() in the select list makes SQLite take the name from the newest message.
            "SELECT r.name, r.email, r.initials, r.color, MAX(e.date) AS last_sent
             FROM email_recipients r
             INNER JOIN emails e ON e.id = r.email_id
             WHERE e.folder = 'sent' {}
               AND (LOWER(r.name) LIKE ?1 OR LOWER(r.email) LIKE ?1)
               AND LOWER(r.email) NOT IN (SELECT email FROM ignored_addresses)
             GROUP BY LOWER(r.email)
             ORDER BY last_sent DESC
             LIMIT 20",
            if login.is_some() { "AND e.account_id = ?2" } else { "" }
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params: Vec<&dyn rusqlite::ToSql> = match &login {
            Some(l) => vec![&pattern, l],
            None => vec![&pattern],
        };
        let rows = stmt
            .query_map(params.as_slice(), |row| {
                Ok(RecipientSuggestion {
                    name: row.get(0)?,
                    email: row.get(1)?,
                    initials: row.get(2)?,
                    color: row.get(3)?,
                    photo_url: None,
                    is_favorite: false,
                    source: "sender".to_string(),
                    list_id: None,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            let key = row.email.to_lowercase();
            if seen_emails.insert(key) {
                results.push(row);
            }
        }
    }

    // 5. Replyable senders (exclude noreply-like addresses)
    {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT e.from_name, e.from_email, e.from_initials, e.from_color
                 FROM emails e
                 WHERE (LOWER(e.from_name) LIKE ?1 OR LOWER(e.from_email) LIKE ?1)
                 ORDER BY e.from_name
                 LIMIT 20",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params![pattern], |row| {
                Ok(RecipientSuggestion {
                    name: row.get(0)?,
                    email: row.get(1)?,
                    initials: row.get(2)?,
                    color: row.get(3)?,
                    photo_url: None,
                    is_favorite: false,
                    source: "sender".to_string(),
                    list_id: None,
                })
            })
            .map_err(|e| e.to_string())?;
        for row in rows.flatten() {
            if is_noreply(&row.email) {
                continue;
            }
            let key = row.email.to_lowercase();
            if seen_emails.insert(key) {
                results.push(row);
            }
        }
    }

    Ok(results)
}

pub fn query_contacts(conn: &Connection, view: &login::View) -> Vec<FullContact> {
    // `contacts` carries no collection, so the assignment filter rides the
    // existing carddav_resource_state join. Locally-created contacts have no
    // such row (NULL) and stay visible to every view on the login.
    let sql = format!(
        "SELECT c.id, c.name, c.email, c.initials, c.color, c.phone, c.mobile,
                c.job_title, c.department, c.organization, c.address, c.birthday, c.notes,
                c.is_favorite, c.photo_url,
                COALESCE(cs.read_only, 0),
                c.first_name, c.last_name, c.middle_name, c.prefix, c.suffix, c.rev, COALESCE(rs.collection_url, '')
         FROM contacts c
         LEFT JOIN carddav_resource_state rs ON rs.contact_id = c.id AND rs.account_id = c.account_id
         LEFT JOIN carddav_collection_state cs ON cs.collection_url = rs.collection_url AND cs.account_id = c.account_id
         WHERE c.account_id = ?1{}
         ORDER BY c.name",
        login::collection_clause_keep_local(view, "carddav", "rs.collection_url", 2),
    );
    let mut stmt = match conn.prepare(&sql) { Ok(s) => s, Err(_) => return Vec::new() };

    struct Row {
        id: String,
        name: String,
        legacy_email: String,
        initials: String,
        color: String,
        legacy_phone: Option<String>,
        legacy_mobile: Option<String>,
        legacy_address: Option<String>,
        job_title: Option<String>,
        department: Option<String>,
        organization: Option<String>,
        birthday: Option<String>,
        notes: Option<String>,
        is_favorite: bool,
        photo_url: Option<String>,
        is_read_only: bool,
        first_name: Option<String>,
        last_name: Option<String>,
        middle_name: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
        rev: Option<String>,
        book: String,
    }

    let rows: Vec<Row> = stmt.query_map(view.collection_params().as_slice(), |row| {
        Ok(Row {
            id: row.get(0)?,
            name: row.get(1)?,
            legacy_email: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            initials: row.get(3)?,
            color: row.get(4)?,
            legacy_phone: row.get(5)?,
            legacy_mobile: row.get(6)?,
            job_title: row.get(7)?,
            department: row.get(8)?,
            organization: row.get(9)?,
            legacy_address: row.get(10)?,
            birthday: row.get(11)?,
            notes: row.get(12)?,
            is_favorite: row.get::<_, i32>(13)? != 0,
            photo_url: row.get(14)?,
            is_read_only: row.get::<_, i32>(15).unwrap_or(0) != 0,
            first_name: row.get::<_, Option<String>>(16).ok().flatten().filter(|s| !s.is_empty()),
            last_name: row.get::<_, Option<String>>(17).ok().flatten().filter(|s| !s.is_empty()),
            middle_name: row.get::<_, Option<String>>(18).ok().flatten().filter(|s| !s.is_empty()),
            prefix: row.get::<_, Option<String>>(19).ok().flatten().filter(|s| !s.is_empty()),
            suffix: row.get::<_, Option<String>>(20).ok().flatten().filter(|s| !s.is_empty()),
            rev: row.get::<_, Option<String>>(21).ok().flatten(),
            book: row.get(22)?,
        })
    }).ok()
    .into_iter()
    .flat_map(|it| it.flatten())
    .collect();

    let mut out: Vec<FullContact> = Vec::with_capacity(rows.len());
    for r in rows {
        let emails = query_contact_emails(conn, &r.id, &r.legacy_email);
        let phones = query_contact_phones(conn, &r.id, &r.legacy_phone, &r.legacy_mobile);
        let addresses = query_contact_addresses(conn, &r.id, &r.legacy_address);
        let primary_email = emails.iter().find(|e| e.is_default).or_else(|| emails.first())
            .map(|e| e.email.clone()).unwrap_or_default();

        out.push(FullContact {
            id: r.id,
            name: r.name,
            email: primary_email,
            first_name: r.first_name,
            last_name: r.last_name,
            middle_name: r.middle_name,
            prefix: r.prefix,
            suffix: r.suffix,
            emails,
            phones,
            addresses,
            initials: r.initials,
            color: r.color,
            organization: r.organization,
            job_title: r.job_title,
            department: r.department,
            birthday: r.birthday,
            notes: r.notes,
            is_favorite: r.is_favorite,
            photo_url: r.photo_url,
            rev: r.rev,
            is_read_only: r.is_read_only,
            book: r.book,
        });
    }
    out
}

fn query_contact_emails(conn: &Connection, contact_id: &str, legacy: &str) -> Vec<ContactEmailEntry> {
    let rows: Vec<ContactEmailEntry> = conn
        .prepare("SELECT address, label, is_default FROM contact_emails WHERE contact_id = ?1 ORDER BY position, rowid")
        .ok()
        .and_then(|mut s| {
            s.query_map(rusqlite::params![contact_id], |row| Ok(ContactEmailEntry {
                email: row.get(0)?,
                label: row.get::<_, Option<String>>(1)?.unwrap_or_else(|| "work".into()),
                is_default: row.get::<_, i32>(2)? != 0,
            })).ok().map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    if !rows.is_empty() {
        return rows;
    }
    if !legacy.is_empty() {
        vec![ContactEmailEntry { email: legacy.to_string(), label: "work".into(), is_default: true }]
    } else {
        Vec::new()
    }
}

fn query_contact_phones(conn: &Connection, contact_id: &str, legacy_phone: &Option<String>, legacy_mobile: &Option<String>) -> Vec<ContactPhoneEntry> {
    let rows: Vec<ContactPhoneEntry> = conn
        .prepare("SELECT number, label, subtypes, is_default FROM contact_phones WHERE contact_id = ?1 ORDER BY position, rowid")
        .ok()
        .and_then(|mut s| {
            s.query_map(rusqlite::params![contact_id], |row| Ok(ContactPhoneEntry {
                number: row.get(0)?,
                label: row.get::<_, Option<String>>(1)?.unwrap_or_else(|| "work".into()),
                subtypes: row.get::<_, Option<String>>(2)?.unwrap_or_default()
                    .split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                is_default: row.get::<_, i32>(3)? != 0,
            })).ok().map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    if !rows.is_empty() {
        return rows;
    }
    let mut out = Vec::new();
    if let Some(p) = legacy_phone.as_ref().filter(|s| !s.is_empty()) {
        out.push(ContactPhoneEntry { number: p.clone(), label: "work".into(), subtypes: vec!["voice".into()], is_default: true });
    }
    if let Some(m) = legacy_mobile.as_ref().filter(|s| !s.is_empty()) {
        let is_default = out.is_empty();
        out.push(ContactPhoneEntry { number: m.clone(), label: "cell".into(), subtypes: vec!["voice".into()], is_default });
    }
    out
}

fn query_contact_addresses(conn: &Connection, contact_id: &str, legacy: &Option<String>) -> Vec<ContactAddressEntry> {
    let rows: Vec<ContactAddressEntry> = conn
        .prepare("SELECT street, city, region, postal_code, country, label, is_default FROM contact_addresses WHERE contact_id = ?1 ORDER BY position, rowid")
        .ok()
        .and_then(|mut s| {
            s.query_map(rusqlite::params![contact_id], |row| Ok(ContactAddressEntry {
                street: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                city: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                region: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                postal_code: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                country: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                label: row.get::<_, Option<String>>(5)?.unwrap_or_else(|| "home".into()),
                is_default: row.get::<_, i32>(6)? != 0,
            })).ok().map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    if !rows.is_empty() {
        return rows;
    }
    if let Some(a) = legacy.as_ref().filter(|s| !s.is_empty()) {
        vec![ContactAddressEntry { street: a.clone(), label: "home".into(), is_default: true, ..Default::default() }]
    } else {
        Vec::new()
    }
}

/// A local calendar shows only while the login has no calendar on a server (CalDAV or Google); its
/// events stay stored, unseen. `?1` is the login id.
fn hide_local_calendars(column: &str) -> String {
    format!(
        " AND ({column} LIKE 'http%' OR NOT EXISTS (SELECT 1 FROM caldav_collection_state h
                                                  WHERE h.account_id = ?1 AND h.collection_url LIKE 'http%'))"
    )
}

/// Whether the account's login keeps contacts on a server (CardDAV or Google); its local contact
/// lists are then hidden, not deleted.
fn has_contacts_server(conn: &Connection, account_id: &str) -> bool {
    let login = login::resolve(conn, account_id).map(|l| l.as_str().to_string()).unwrap_or_else(|_| account_id.to_string());
    conn.query_row(
        "SELECT 1 FROM carddav_collection_state WHERE account_id = ?1 AND collection_url LIKE 'http%' LIMIT 1",
        [login],
        |_| Ok(()),
    )
    .is_ok()
}

fn query_cal_categories(conn: &Connection, view: &login::View) -> Vec<CalendarCategory> {
    let sql = format!(
        "SELECT cs.collection_url, cs.display_name, cs.color, cs.visible, cs.calendar_group, cs.is_default, cs.read_only
         FROM caldav_collection_state cs
         WHERE cs.account_id = ?1{}{}
         ORDER BY
           CASE cs.calendar_group WHEN 'my' THEN 0 ELSE 1 END,
           cs.rowid",
        login::collection_clause(view, "caldav", "cs.collection_url", 2),
        hide_local_calendars("cs.collection_url"),
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    stmt.query_map(view.collection_params().as_slice(), |row| {
        Ok(CalendarCategory {
            id: row.get(0)?,
            name: row.get(1)?,
            color: row.get(2)?,
            visible: row.get::<_, i32>(3)? != 0,
            group: row.get(4)?,
            is_default: row.get::<_, i32>(5)? != 0,
            read_only: row.get::<_, i32>(6)? != 0,
        })
    })
    .unwrap()
    .filter_map(|r| r.ok())
    .collect()
}

pub fn query_events(conn: &Connection, view: &login::View) -> Vec<CalendarEvent> {
    // The LEFT JOIN needs no change: both sides of `cs.account_id =
    // e.account_id` are login ids.
    let sql = format!(
        "SELECT e.id, e.title, e.start, e.end,
                COALESCE(cs.color, e.color) AS color,
                e.location, e.description,
                e.is_all_day, e.calendar_id, e.is_online_meeting,
                COALESCE(cs.display_name, e.calendar_id) AS calendar_name,
                e.rrule, e.exdates, e.alert_minutes, e.meeting_url,
                e.organizer_name, e.organizer_email,
                (SELECT rs.uid FROM caldav_resource_state rs WHERE rs.account_id = e.account_id AND rs.event_id = e.id LIMIT 1) AS uid,
                e.source_tzid, e.changed_occurrences
         FROM calendar_events e
         LEFT JOIN caldav_collection_state cs
           ON cs.account_id = e.account_id AND cs.collection_url = e.calendar_id
         WHERE e.account_id = ?1{}{} ORDER BY e.start",
        login::collection_clause(view, "caldav", "e.calendar_id", 2),
        hide_local_calendars("e.calendar_id"),
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    stmt.query_map(view.collection_params().as_slice(), |row| {
        let event_id: String = row.get(0)?;
        Ok((event_id, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?,
            row.get(5)?, row.get(6)?, row.get::<_, i32>(7)?, row.get(8)?,
            row.get::<_, i32>(9)?, row.get::<_, String>(10)?, row.get::<_, Option<String>>(11)?,
            row.get::<_, Option<String>>(12)?, row.get::<_, Option<i32>>(13)?, row.get::<_, Option<String>>(14)?,
            (row.get::<_, Option<String>>(15)?, row.get::<_, Option<String>>(16)?, row.get::<_, Option<String>>(17)?, row.get::<_, Option<String>>(18)?, row.get::<_, Option<String>>(19)?)))
    })
    .unwrap()
    .filter_map(|r| r.ok())
    .map(|(id, title, start, end, color, location, description, all_day, cal_id, online, cal_name, rrule, exdates_raw, alert_mins, meeting_url, (org_name, org_email, uid, source_tzid, changed)):
         (String, String, String, String, String, Option<String>, Option<String>, i32, String, i32, String, Option<String>, Option<String>, Option<i32>, Option<String>, (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>))| {
        let attendees_list = query_event_attendees(conn, &id);
        let attendees = if attendees_list.is_empty() { None } else { Some(attendees_list) };
        let is_online = if online != 0 { Some(true) } else { None };
        let mut recurrence = rrule.as_deref().and_then(|r| parse_rrule_to_recurrence(r, &start));
        if let Some(ref mut rec) = recurrence {
            if let Some(ref raw) = exdates_raw {
                let dates: Vec<String> = raw.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if !dates.is_empty() { rec.exdates = Some(dates); }
            }
        }
        CalendarEvent {
            id,
            title,
            start,
            end,
            color,
            location,
            description,
            is_all_day: all_day != 0,
            calendar_id: cal_id,
            calendar_name: cal_name,
            attendees,
            recurrence,
            is_online_meeting: is_online,
            meeting_url,
            alert_minutes: alert_mins,
            organizer: org_email.filter(|e| !e.is_empty())
                .map(|email| invite_attendee(org_name.as_deref().unwrap_or(""), &email, "required", None)),
            uid: uid.filter(|u| !u.is_empty()),
            source_tzid,
            changed: changed.and_then(|c| serde_json::from_str(&c).ok()),
        }
    })
    .collect()
}

/// Write `attendees` (name, email, role, PARTSTAT) for `event_id`.
fn insert_attendees(conn: &Connection, event_id: &str, attendees: &[(String, String, String, String)]) {
    for (name, email, role, partstat) in attendees {
        conn.execute(
            "INSERT INTO event_attendees (event_id, name, email, initials, color, role, partstat) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![event_id, name, email, make_initials(name, email), make_avatar_color(email), role, caldav_client::ical_partstat(partstat)],
        ).ok();
    }
}

fn query_event_attendees(conn: &Connection, event_id: &str) -> Vec<EventAttendee> {
    let mut stmt = conn
        .prepare("SELECT name, email, initials, color, role, partstat FROM event_attendees WHERE event_id = ?1")
        .unwrap();
    stmt.query_map(rusqlite::params![event_id], |row| {
        let (stored, email): (String, String) = (row.get(0)?, row.get(1)?);
        let name = clean_name(&stored);
        Ok(EventAttendee {
            initials: make_initials(name, &email),
            name: if name.is_empty() { email.clone() } else { name.to_string() },
            email,
            color: row.get(3)?,
            role: row.get::<_, String>(4).unwrap_or_else(|_| "required".to_string()),
            status: row.get::<_, Option<String>>(5).unwrap_or(None),
        })
    })
    .unwrap()
    .filter_map(|r| r.ok())
    .collect()
}

/// Parse a raw RRULE string like "FREQ=WEEKLY;INTERVAL=2;UNTIL=20261231T235959Z"
/// into a RecurrenceParam. A COUNT becomes the end date of its last occurrence counted from
/// `start`, so a finished series stops instead of repeating for ever.
fn parse_rrule_to_recurrence(rrule: &str, start: &str) -> Option<RecurrenceParam> {
    let mut freq: Option<String> = None;
    let mut interval = 1u32;
    let mut end_date: Option<String> = None;
    let mut by_day: Option<String> = None;
    let mut count: Option<u32> = None;
    for part in rrule.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            match k.to_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.to_uppercase().as_str() {
                        "DAILY" => "daily",
                        "WEEKLY" => "weekly",
                        "MONTHLY" => "monthly",
                        "YEARLY" => "yearly",
                        _ => return None,
                    }.to_string());
                }
                "INTERVAL" => {
                    interval = v.parse().unwrap_or(1);
                }
                "UNTIL" => {
                    // "20261231T235959Z" → "2026-12-31"
                    if v.len() >= 8 && v.is_ascii() {
                        end_date = Some(format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8]));
                    }
                }
                "BYDAY" => {
                    by_day = Some(v.to_string());
                }
                "COUNT" => count = v.parse().ok(),
                _ => {}
            }
        }
    }
    let freq = freq?;
    if let (None, Some(n)) = (&end_date, count) {
        end_date = count_end_date(&freq, interval.max(1), by_day.as_deref(), n, start)
            .map(|d| d.format("%Y-%m-%d").to_string());
    }
    Some(RecurrenceParam { freq, interval, end_date, by_day, exdates: None })
}

/// Local date of the COUNT-th occurrence; monthly and yearly round up to the end of that
/// period, which holds one occurrence each.
fn count_end_date(freq: &str, interval: u32, by_day: Option<&str>, count: u32, start: &str) -> Option<chrono::NaiveDate> {
    use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
    let naive = NaiveDateTime::parse_from_str(start.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()?;
    let first = if start.ends_with('Z') { naive.and_utc().with_timezone(&chrono::Local).date_naive() } else { naive.date() };
    let n = count.max(1) as i64 - 1;
    let i = interval as i64;
    match freq {
        "daily" => first.checked_add_signed(Duration::days(n * i)),
        "weekly" => {
            let days: Vec<u32> = by_day.unwrap_or("").split(',')
                .filter_map(|t| ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|w| t.ends_with(w)))
                .map(|p| p as u32).collect();
            if days.is_empty() { return first.checked_add_signed(Duration::weeks(n * i)); }
            let week0 = first - Duration::days(first.weekday().num_days_from_monday() as i64);
            let (mut d, mut left) = (first, count.max(1));
            for _ in 0..(count as i64 * 7 * i + 7) {
                let in_week = (d - week0).num_days() / 7 % i == 0;
                if in_week && (d == first || days.contains(&d.weekday().num_days_from_monday())) {
                    left -= 1;
                    if left == 0 { return Some(d); }
                }
                d = d.succ_opt()?;
            }
            None
        }
        "monthly" => {
            let m = first.year() as i64 * 12 + first.month0() as i64 + n * i + 1;
            NaiveDate::from_ymd_opt((m / 12) as i32, (m % 12) as u32 + 1, 1)?.pred_opt()
        }
        "yearly" => NaiveDate::from_ymd_opt(first.year() + (n * i) as i32, 12, 31),
        _ => None,
    }
}

/// Build a raw RRULE string from a RecurrenceParam.
fn recurrence_to_rrule(r: &RecurrenceParam) -> String {
    let freq = match r.freq.as_str() {
        "daily" => "DAILY",
        "weekly" => "WEEKLY",
        "monthly" => "MONTHLY",
        "yearly" => "YEARLY",
        _ => "WEEKLY",
    };
    let mut rrule = format!("FREQ={};INTERVAL={}", freq, r.interval);
    if let Some(ref bd) = r.by_day {
        rrule.push_str(&format!(";BYDAY={}", bd));
    }
    if let Some(ref end) = r.end_date {
        // "2026-12-31" → "20261231T235959Z"
        let compact = end.replace('-', "");
        rrule.push_str(&format!(";UNTIL={}T235959Z", compact));
    }
    rrule
}

/// WebKit cache model override for experiments. Debug builds only; release
/// builds leave wry's default (`WEB_BROWSER`) untouched.
///
/// This exists because the obvious fix was tried and measured, and it was
/// wrong: a reading bench over the whole mailbox at `DOCUMENT_VIEWER` peaked
/// at 1,028 MB against 432 MB for the default, with the memory then released
/// in bulk (‑672 MB, ‑406 MB) when WebKit's memory-pressure handler fired.
/// The growth is decoded image data held until pressure, and the cache model
/// changes when that pressure arrives, not how much is held. Kept as a knob so
/// the next experiment does not have to re-add it.
///
/// `SIMPLE_MAIL_CACHE_MODEL=viewer|document-browser|browser`.
#[cfg(target_os = "linux")]
fn install_webview_cache_model<R: tauri::Runtime>(app: &tauri::App<R>) {
    use webkit2gtk::{CacheModel, WebContextExt, WebViewExt};

    if !cfg!(debug_assertions) {
        return;
    }
    let model = match std::env::var("SIMPLE_MAIL_CACHE_MODEL").ok().as_deref() {
        Some("viewer") => CacheModel::DocumentViewer,
        Some("document-browser") => CacheModel::DocumentBrowser,
        Some("browser") => CacheModel::WebBrowser,
        _ => return,
    };
    let Some(window) = app.get_webview_window("main") else {
        log::warn!("cache model: no main window yet; leaving WebKit default");
        return;
    };
    let result = window.with_webview(move |webview| {
        match webview.inner().context() {
            Some(context) => {
                context.set_cache_model(model);
                log::info!("webkit cache model set to {model:?}");
            }
            None => log::warn!("cache model: webview has no context; leaving WebKit default"),
        }
    });
    if let Err(error) = result {
        log::warn!("cache model: could not reach the webview: {error}");
    }
}

#[cfg(not(target_os = "linux"))]
fn install_webview_cache_model<R: tauri::Runtime>(_app: &tauri::App<R>) {}

/// SIMPLE_MAIL_DATA_DIR runs a separate instance, such as a demo, beside the real one: its own data folder, no
/// single-instance hand-over, no saved window position and no automatic update.
/// Every table the app keeps, created or brought up to date. The settings-sync coverage test builds its
/// schema here, so a table created anywhere else escapes it.
pub(crate) fn init_schema(conn: &Connection) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    db::init_db(conn).map_err(|x| e(&x))?;
    sync_state::init_sync_tables(conn).map_err(|x| e(&x))?;
    ai_config::init_ai_tables(conn).map_err(|x| e(&x))?;
    db::run_migrations(conn).map_err(|x| e(&x))?;
    settings_sync_local::init_tables(conn).map_err(|x| e(&x))?;
    tasks::init_tables(conn).map_err(|x| e(&x))?;
    star_reminders::init_tables(conn).map_err(|x| e(&x))?;
    mail_rules::init_tables(conn).map_err(|x| e(&x))?;
    code_expiry::init_tables(conn).map_err(|x| e(&x))?;
    rsvp_replies::init_tables(conn).map_err(|x| e(&x))?;
    calendar_suggest::init_tables(conn).map_err(|x| e(&x))?;
    // Converted meetings already repaired, so each message is read once.
    conn.execute_batch("CREATE TABLE IF NOT EXISTS meeting_repair_seen (email_id TEXT PRIMARY KEY)").map_err(|x| e(&x))?;
    Ok(())
}

pub(crate) fn separate_data_dir() -> Option<PathBuf> {
    std::env::var_os("SIMPLE_MAIL_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[tauri::command]
fn is_separate_instance() -> bool {
    separate_data_dir().is_some()
}

fn resolve_storage_dir<R: tauri::Runtime>(app: &tauri::App<R>) -> PathBuf {
    if let Some(dir) = separate_data_dir() {
        return dir;
    }
    let home_dir = app.path().home_dir().expect("failed to get user home directory");
    home_dir.join(".simple-mail")
}

fn migrate_legacy_database<R: tauri::Runtime>(app: &tauri::App<R>, storage_dir: &PathBuf) {
    if separate_data_dir().is_some() {
        return;
    }
    let legacy_dir = app.path().app_data_dir().expect("failed to get legacy app data dir");
    if legacy_dir == *storage_dir {
        return;
    }

    let db_name = "mail.db";
    let new_db_path = storage_dir.join(db_name);
    let legacy_db_path = legacy_dir.join(db_name);

    if new_db_path.exists() || !legacy_db_path.exists() {
        return;
    }

    std::fs::create_dir_all(storage_dir).expect("failed to create storage dir for migration");

    for suffix in ["", "-wal", "-shm"] {
        let legacy_path = legacy_dir.join(format!("{db_name}{suffix}"));
        let new_path = storage_dir.join(format!("{db_name}{suffix}"));
        if legacy_path.exists() {
            std::fs::copy(&legacy_path, &new_path).unwrap_or_else(|_| {
                panic!("failed to migrate database file {}", legacy_path.display())
            });
        }
    }
}

// ── DAV server commands ─────────────────────────────────

#[tauri::command]
async fn start_dav_server(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    bind_addr: String,
) -> Result<String, String> {
    let addr: std::net::SocketAddr = bind_addr.parse().map_err(|e| format!("Invalid address: {}", e))?;
    let db = state.db.clone();

    {
        let mut handle = state.dav_handle.lock().map_err(|e| e.to_string())?;
        if let Some(h) = handle.take() {
            h.stop();
        }
    }

    let server_handle = dav_server::start_server(db, addr).await?;
    let actual_addr = server_handle.addr().to_string();

    {
        let mut handle = state.dav_handle.lock().map_err(|e| e.to_string())?;
        *handle = Some(server_handle);
    }

    let seq = state.next_seq();
    events::emit_settings_dav_server_changed(&app, Some(actual_addr.clone()), seq);
    Ok(actual_addr)
}

#[tauri::command]
fn stop_dav_server(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut handle = state.dav_handle.lock().map_err(|e| e.to_string())?;
        if let Some(h) = handle.take() {
            h.stop();
        }
    }
    let seq = state.next_seq();
    events::emit_settings_dav_server_changed(&app, None, seq);
    Ok(())
}

#[tauri::command]
fn get_dav_server_status(state: tauri::State<'_, AppState>) -> Result<Option<String>, String> {
    let handle = state.dav_handle.lock().map_err(|e| e.to_string())?;
    Ok(handle.as_ref().map(|h| h.addr().to_string()))
}

// ── MCP agent server commands ───────────────────────────

/// Start the local MCP agent server on `bind_addr` (loopback only). Returns the
/// bound address. Stops any already-running instance first.
#[tauri::command]
async fn start_agent_server(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    bind_addr: String,
) -> Result<String, String> {
    let addr: std::net::SocketAddr = bind_addr.parse().map_err(|e| format!("Invalid address: {}", e))?;
    if !addr.ip().is_loopback() {
        return Err("MCP server may only bind to a loopback address".to_string());
    }
    let db = state.db.clone();

    {
        let mut handle = state.mcp_handle.lock().map_err(|e| e.to_string())?;
        if let Some(h) = handle.take() {
            h.stop();
        }
    }

    let server_handle = agent_mcp::start_server(db, app.clone(), addr).await?;
    let actual_addr = server_handle.addr().to_string();
    {
        let mut handle = state.mcp_handle.lock().map_err(|e| e.to_string())?;
        *handle = Some(server_handle);
    }
    Ok(actual_addr)
}

#[tauri::command]
fn stop_agent_server(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut handle = state.mcp_handle.lock().map_err(|e| e.to_string())?;
    if let Some(h) = handle.take() {
        h.stop();
    }
    Ok(())
}

#[tauri::command]
fn get_agent_server_status(state: tauri::State<'_, AppState>) -> Result<Option<String>, String> {
    let handle = state.mcp_handle.lock().map_err(|e| e.to_string())?;
    Ok(handle.as_ref().map(|h| h.addr().to_string()))
}

/// Generate a new agent app key. Returns the plaintext **once** — it is not
/// recoverable afterwards (only its SHA-256 is stored).
#[tauri::command]
fn generate_agent_key(state: tauri::State<'_, AppState>, label: String) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let (id, plaintext) = agent_mcp::generate_key(&conn, &label)?;
    Ok(serde_json::json!({ "id": id, "key": plaintext }))
}

#[tauri::command]
fn list_agent_keys(state: tauri::State<'_, AppState>) -> Result<Vec<agent_mcp::AgentKeyInfo>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    agent_mcp::list_keys(&conn)
}

#[tauri::command]
fn revoke_agent_key(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    agent_mcp::revoke_key(&conn, &id)
}

#[tauri::command]
fn add_dav_user(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    email: String,
    password: String,
    account_id: String,
) -> Result<(), String> {
    let users = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let enc_pw = crypto::encrypt_password(&password).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO dav_server_users (email, password, account_id) VALUES (?1, ?2, ?3)",
            rusqlite::params![email.to_lowercase(), enc_pw, account_id],
        ).map_err(|e| e.to_string())?;
        load_dav_users(&conn)
    };
    reload_dav_server_users(&state);
    let seq = state.next_seq();
    events::emit_settings_dav_users_changed(&app, users, seq);
    Ok(())
}

#[tauri::command]
fn remove_dav_user(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    email: String,
) -> Result<(), String> {
    let users = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM dav_server_users WHERE email = ?1",
            rusqlite::params![email.to_lowercase()],
        ).map_err(|e| e.to_string())?;
        load_dav_users(&conn)
    };
    reload_dav_server_users(&state);
    let seq = state.next_seq();
    events::emit_settings_dav_users_changed(&app, users, seq);
    Ok(())
}

/// Hands the running DAV server the current users; the caller must not hold the database lock.
pub(crate) fn reload_dav_server_users(state: &AppState) {
    if let Ok(handle) = state.dav_handle.lock() {
        if let Some(h) = handle.as_ref() {
            h.reload_users(&state.db);
        }
    }
}

#[tauri::command]
fn list_dav_users(state: tauri::State<'_, AppState>) -> Result<Vec<(String, String)>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    Ok(load_dav_users(&conn))
}

// ── Entry point ─────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let separate = separate_data_dir();
    if let Some(dir) = &separate {
        // WebView2 keeps its storage beside the program unless told otherwise.
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", dir.join("webview"));
    }
    let log = match &separate {
        Some(dir) => tauri_plugin_log::Builder::new().clear_targets().targets([
            tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
            tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Folder { path: dir.join("logs"), file_name: None }),
        ]),
        None => tauri_plugin_log::Builder::new(),
    };
    let mut builder = tauri::Builder::default();
    if separate.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Focus the existing window when a second instance is launched
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
            // A second launch by opening an .ics file hands the file to this one.
            if let Some(path) = calendar_file_arg(args.clone().into_iter()) {
                let _ = tauri::Emitter::emit(app, "calendar:open-file", path);
            }
            mail_window::open_mail_arg(app, args);
        }))
        // Size, position and maximised state only: the window draws its own title bar, so decorations stay off.
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .with_filter(|label| label == "main")
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .manage(mail_window::MailWindowRequests::default())
        .plugin(log.level(LevelFilter::Info).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            // Leftovers from a run that ended without a clean exit.
            std::thread::spawn(clear_opened_attachments);
            let storage_dir = resolve_storage_dir(app);
            migrate_legacy_database(app, &storage_dir);
            std::fs::create_dir_all(&storage_dir).expect("failed to create storage dir");
            let db_path = storage_dir.join("mail.db");

            let conn = Connection::open(&db_path).expect("failed to open database");
            conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;").ok();

            init_schema(&conn).expect("failed to initialize database schema");

            // Only seed mock data in debug builds (tauri dev).
            // Release builds (tauri build) start with an empty database.
            #[cfg(debug_assertions)]
            if !db::is_seeded(&conn).unwrap_or(false) {
                db::seed(&conn).expect("failed to seed database");
            }

            let db = Arc::new(Mutex::new(conn));
            app.manage(AppState {
                db: db.clone(),
                dav_handle: Mutex::new(None),
                mcp_handle: Mutex::new(None),
                storage_dir: storage_dir.clone(),
                offline_workers: Mutex::new(std::collections::HashMap::new()),
                event_seq: AtomicU64::new(0),
                syncing_logins: Mutex::new(std::collections::HashSet::new()),
                inbox_watchers: Mutex::new(std::collections::HashMap::new()),
                reconciled_outboxes: Mutex::new(std::collections::HashSet::new()),
            });

            // Resume offline-download workers for any accounts that had the
            // toggle enabled in a previous session.
            resume_offline_workers(app.handle().clone(), db.clone(), storage_dir.clone());
            code_expiry::start(db.clone(), app.handle().clone());
            install_webview_cache_model(app);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bench::bench_config,
            bench::bench_sample,
            bench::bench_append,
            get_all_accounts,
            is_separate_instance,
            mail_window::open_mail_window,
            mail_window::take_mail_window_request,
            mail_window::launch_mail_arg,
            mail_window::read_eml_file,
            window_chrome,
            regional_settings,
            user_display_name,
            get_setting,
            set_setting,
            get_storage_info,
            set_storage_quota,
            get_account_offline_download,
            send_reaction,
            set_account_offline_download,
            get_offline_download_status,
            update_account,
            set_account_is_mailbox,
            get_login_siblings,
            get_account_collections,
            set_account_collection,
            add_account,
            delete_account,
            set_account_positions,
            update_email_read,
            update_email_starred,
            set_email_flag_state,
            star_reminders::star_reminders_list,
            star_reminders::star_reminder_set,
            update_email_replied,
            update_email_pinned,
            update_email_focused,
            record_sender_choice,
            undo_sender_choice,
            list_sender_rules,
            remove_sender_rule,
            list_mail_rules,
            save_mail_rule,
            remove_mail_rule,
            reorder_mail_rules,
            set_mail_rule_enabled,
            preview_mail_rule,
            run_mail_rule,
            mail_rule_suggestion,
            dismiss_mail_rule_suggestion,
            calendar_suggestion,
            calendar_from_messages,
            link_mail_to_event,
            event_linked_mail,
            ai_overview,
            delete_email,
            empty_folder,
            create_folder,
            relocate_folder,
            move_emails,
            move_emails_to_account,
            delete_emails,
            set_read_many,
            mark_folder_read,
            delete_folder,
            standard_folder_choices,
            set_standard_folder,
            move_email,
            save_draft,
            delete_draft,
            save_mail_settings,
            load_mail_settings,
            save_caldav_settings,
            load_caldav_settings,
            save_carddav_settings,
            load_carddav_settings,
            sync_mail,
            watch_inbox,
            unsubscribe,
            unsubscribe_target,
            fetch_email_body,
            fetch_email_bodies,
            fetch_previews_around,
            open_attachment,
            copy_attachment,
            attachment_content,
            save_all_attachments,
            open_draft_attachment,
            save_attachment,
            preview_calendar_attachment,
            filed_meeting_requests,
            sender_signature_inputs,
            store_sender_signature,
            mark_meeting_requests_filed,
            respond_to_calendar_invite,
            respond_to_calendar_event,
            mark_event_free,
            read_calendar_file,
            read_calendar_attachment,
            launch_calendar_file,
            send_email,
            flush_outbox,
            list_outbox,
            retry_outbox_message,
            delete_outbox_message,
            queue_delayed_email,
            reschedule_outbox_message,
            discover_mail_settings,
            test_imap_connection,
            google_sign_in_available,
            google_sign_in,
            test_smtp_connection,
            test_caldav_connection,
            list_caldav_calendars,
            discover_dav_services,
            set_caldav_calendar_choice,
            test_carddav_connection,
            sync_calendars,
            sync_contacts,
            save_calendar_event,
            delete_calendar_event,
            save_contact_entry,
            delete_contact_entry,
            start_dav_server,
            stop_dav_server,
            get_dav_server_status,
            start_agent_server,
            stop_agent_server,
            get_agent_server_status,
            generate_agent_key,
            list_agent_keys,
            revoke_agent_key,
            add_dav_user,
            remove_dav_user,
            list_dav_users,
            search_recipients,
            get_contact_lists,
            list_address_books,
            copy_calendar_event,
            save_contact_list,
            delete_contact_list,
            toggle_contact_favorite,
            frontend_log,
            add_ignored_address,
            remove_ignored_address,
            get_ignored_addresses,
            add_to_sender_blocklist,
            remove_from_sender_blocklist,
            get_sender_blocklist,
            get_ai_config,
            set_ai_config,
            remove_decision_key,
            test_ai_config,
            test_decision_config,
            get_account_ai_features,
            set_account_ai_features,
            ai_draft_reply,
            settings_sync_local::settings_sync_profiles,
            settings_sync_local::settings_sync_create_profile,
            settings_sync_local::settings_sync_add_account,
            settings_sync_local::settings_sync_set_carrier,
            settings_sync_local::settings_sync_set_folder,
            settings_sync_local::settings_sync_forget,
            settings_sync_local::settings_sync_passphrase,
            settings_sync_local::settings_sync_export,
            settings_sync_local::settings_sync_import,
            settings_sync_local::settings_sync_discover,
            settings_sync_local::settings_sync_stored,
            settings_sync_local::settings_sync_run,
            tasks::get_tasks,
            tasks::sync_tasks,
            tasks::save_task,
            tasks::delete_task,
            tasks::set_task_list_visible,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                warm_imap::close_all();
                clear_opened_attachments();
            }
        });
}

/// Attachments opened from mail are written here so the desktop can open them.
fn opened_attachments_dir() -> std::path::PathBuf {
    match separate_data_dir() {
        Some(dir) => dir.join("opened-attachments"),
        None => std::env::temp_dir().join("mail_attachments"),
    }
}

/// Deletes opened attachments file by file, so one still held open by another
/// program is left for the next run instead of stopping the rest.
fn clear_opened_attachments() {
    let Ok(dirs) = std::fs::read_dir(opened_attachments_dir()) else { return };
    for dir in dirs.flatten() {
        if let Ok(files) = std::fs::read_dir(dir.path()) {
            for f in files.flatten() {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let _ = std::fs::remove_dir(dir.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A re-sync never loses or flips the flag state, on a server with keywords or without.
    #[test]
    fn a_resync_keeps_the_flag_state() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE emails (id TEXT, is_starred INTEGER, is_completed INTEGER);
            INSERT INTO emails VALUES ('flagged', 1, 0), ('done', 0, 1), ('none', 0, 0);").unwrap();
        let state = |id: &str| conn.query_row("SELECT is_starred, is_completed FROM emails WHERE id = ?1", [id], |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?))).unwrap();
        // A server without keywords reports a completed message as plain.
        for (id, flagged) in [("flagged", true), ("done", false), ("none", false)] {
            sync_flag_state(&conn, id, flagged, false).unwrap();
        }
        assert_eq!([state("flagged"), state("done"), state("none")], [(true, false), (false, true), (false, false)]);
        sync_flag_state(&conn, "none", false, true).unwrap();
        sync_flag_state(&conn, "done", true, false).unwrap();
        assert_eq!([state("none"), state("done")], [(false, true), (true, false)]);
    }

    #[tokio::test]
    async fn original_is_removed_only_after_the_copy_is_made() {
        let removed = std::cell::Cell::new(false);
        let failed = create_then_remove(async { Err::<(), _>("refused".to_string()) }, || async { removed.set(true); Ok(()) }).await;
        assert!(failed.is_err() && !removed.get(), "a failed copy must keep the original");
        let moved = create_then_remove(async { Ok::<_, String>(1) }, || async { removed.set(true); Ok(()) }).await;
        assert_eq!(moved, Ok(1));
        assert!(removed.get());
    }

    #[test]
    fn count_ends_the_series() {
        // Monday 2019-01-07, Mondays and Wednesdays every other week, 5 times: ends Monday 2019-02-04.
        let r = parse_rrule_to_recurrence("FREQ=WEEKLY;INTERVAL=2;COUNT=5;BYDAY=MO,WE", "2019-01-07T09:00:00").unwrap();
        assert_eq!(r.end_date.as_deref(), Some("2019-02-04"));
        let r = parse_rrule_to_recurrence("FREQ=DAILY;COUNT=3", "2019-01-07T09:00:00").unwrap();
        assert_eq!(r.end_date.as_deref(), Some("2019-01-09"));
    }

    /// Standard folders and the settings folder are never moved, renamed or deleted, and no folder goes into itself.
    #[test]
    fn standard_folders_stay_and_no_folder_moves_into_itself() {
        for id in ["inbox", "sent", "drafts", "deleted", "junk", "archive", "imap:Simple Mail Settings"] {
            assert!(own_folder_path(id).is_err(), "{id} must not move");
        }
        assert_eq!(own_folder_path("imap:Reise"), Ok("Reise"));
        assert!(imap_client::relocated_name("Reise", "Reise/Italia", "Reise", "/").is_err());
        assert!(imap_client::relocated_name("Reise", "Reise", "Reise", "/").is_err());
        assert_eq!(imap_client::relocated_name("Reise", "INBOX", "Reise", "/").unwrap(), "INBOX/Reise");
        assert_eq!(imap_client::relocated_name("Reise", "Reiser", "Reise", "/").unwrap(), "Reiser/Reise");
    }

    /// An Outlook meeting request, trimmed to the properties the preview reads.
    const OUTLOOK_INVITE: &str = "BEGIN:VCALENDAR\r\n\
METHOD:REQUEST\r\n\
PRODID:Microsoft Exchange Server 2010\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
ORGANIZER;CN=Alex Rivera:mailto:organizer@partner.example\r\n\
ATTENDEE;ROLE=REQ-PARTICIPANT;CN=Shaw Tan:mailto:attendee@consult.example\r\n\
ATTENDEE;ROLE=OPT-PARTICIPANT;CN=Sam Patel:mailto:optional@partner.example\r\n\
DESCRIPTION:Planning call\r\n\
UID:040000008200E00074C5B7101A82E00800000000\r\n\
SUMMARY:Quarterly Planning Review\r\n\
DTSTART;TZID=SE Asia Standard Time:20260916T140000\r\n\
DTEND;TZID=SE Asia Standard Time:20260916T150000\r\n\
LOCATION:Microsoft Teams Meeting\r\n\
BEGIN:VALARM\r\n\
TRIGGER:-PT15M\r\n\
ACTION:DISPLAY\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn previews_an_outlook_meeting_request() {
        let invite = build_calendar_invite(OUTLOOK_INVITE, "calendar.ics".into()).unwrap();

        assert_eq!(invite.method, "REQUEST");
        assert_eq!(invite.title, "Quarterly Planning Review");
        assert_eq!(invite.start, "2026-09-16T14:00:00");
        assert_eq!(invite.end, "2026-09-16T15:00:00");
        assert!(!invite.is_all_day);
        assert_eq!(invite.location.as_deref(), Some("Microsoft Teams Meeting"));
        assert_eq!(invite.alert_minutes, Some(15));
        assert!(invite.recurrence.is_none());

        let organizer = invite.organizer.expect("organizer");
        assert_eq!(organizer.email, "organizer@partner.example");
        assert_eq!(organizer.initials, "AR");

        assert_eq!(invite.attendees.len(), 2);
        assert_eq!(invite.attendees[0].role, "required");
        assert_eq!(invite.attendees[1].role, "optional");
    }

    /// The same request as Outlook actually sends it: times in the organiser's
    /// zone, with a VTIMEZONE block defining that zone's offsets.
    fn eastern_invite(dtstart: &str, dtend: &str) -> String {
        format!("BEGIN:VCALENDAR\r\n\
METHOD:REQUEST\r\n\
PRODID:Microsoft Exchange Server 2010\r\n\
VERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\n\
TZID:Eastern Standard Time\r\n\
BEGIN:STANDARD\r\n\
DTSTART:16011101T020000\r\n\
TZOFFSETFROM:-0400\r\n\
TZOFFSETTO:-0500\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11\r\n\
END:STANDARD\r\n\
BEGIN:DAYLIGHT\r\n\
DTSTART:16010308T020000\r\n\
TZOFFSETFROM:-0500\r\n\
TZOFFSETTO:-0400\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3\r\n\
END:DAYLIGHT\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\n\
UID:040000008200E00074C5B7101A82E008\r\n\
SUMMARY:Planning Review\r\n\
DTSTART;TZID=Eastern Standard Time:{dtstart}\r\n\
DTEND;TZID=Eastern Standard Time:{dtend}\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n")
    }

    #[test]
    fn eastern_daylight_time_is_converted_to_utc() {
        // 16 September is between the second Sunday of March and the first
        // Sunday of November, so the zone is on EDT (UTC-4): 2 PM → 18:00Z.
        let invite = build_calendar_invite(&eastern_invite("20260916T140000", "20260916T150000"), "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-09-16T18:00:00Z");
        assert_eq!(invite.end, "2026-09-16T19:00:00Z");
        assert_eq!(invite.source_tzid.as_deref(), Some("Eastern Standard Time"));
    }

    #[test]
    fn eastern_standard_time_is_converted_to_utc() {
        // January is outside daylight saving, so the zone is on EST (UTC-5).
        let invite = build_calendar_invite(&eastern_invite("20260115T140000", "20260115T150000"), "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-01-15T19:00:00Z");
        assert_eq!(invite.end, "2026-01-15T20:00:00Z");
    }

    #[test]
    fn a_time_just_after_the_spring_switch_uses_the_new_offset() {
        // The second Sunday of March 2026 is the 8th; 3 AM that day is already EDT.
        let invite = build_calendar_invite(&eastern_invite("20260308T030000", "20260308T040000"), "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-03-08T07:00:00Z");
    }

    #[test]
    fn a_time_just_before_the_spring_switch_uses_the_old_offset() {
        let invite = build_calendar_invite(&eastern_invite("20260308T010000", "20260308T020000"), "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-03-08T06:00:00Z");
    }

    #[test]
    fn southern_hemisphere_daylight_saving_spans_new_year() {
        // Sydney: daylight from the first Sunday of October to the first
        // Sunday of April, so January is on UTC+11, not the +10 standard.
        let ical = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VTIMEZONE\r\n\
TZID:AUS Eastern Standard Time\r\n\
BEGIN:STANDARD\r\n\
DTSTART:16010405T030000\r\n\
TZOFFSETFROM:+1100\r\n\
TZOFFSETTO:+1000\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=4\r\n\
END:STANDARD\r\n\
BEGIN:DAYLIGHT\r\n\
DTSTART:16011004T020000\r\n\
TZOFFSETFROM:+1000\r\n\
TZOFFSETTO:+1100\r\n\
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=10\r\n\
END:DAYLIGHT\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\n\
UID:syd-1\r\n\
SUMMARY:Sydney standup\r\n\
DTSTART;TZID=\"AUS Eastern Standard Time\":20260115T090000\r\n\
DTEND;TZID=\"AUS Eastern Standard Time\":20260115T093000\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let invite = build_calendar_invite(ical, "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-01-14T22:00:00Z");
        // A quoted TZID parameter resolves the same as a bare one.
        assert_eq!(invite.source_tzid.as_deref(), Some("AUS Eastern Standard Time"));
    }

    #[test]
    fn a_utc_start_is_left_alone() {
        let ical = OUTLOOK_INVITE.replace(
            "DTSTART;TZID=SE Asia Standard Time:20260916T140000",
            "DTSTART:20260916T140000Z",
        );
        let invite = build_calendar_invite(&ical, "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-09-16T14:00:00Z");
        assert_eq!(invite.source_tzid, None);
    }

    #[test]
    fn a_tzid_with_no_vtimezone_stays_a_wall_clock_reading() {
        // OUTLOOK_INVITE names a zone but ships no VTIMEZONE to resolve it.
        // Inventing an offset would be worse than showing the time as written.
        let invite = build_calendar_invite(OUTLOOK_INVITE, "calendar.ics".into()).unwrap();

        assert_eq!(invite.start, "2026-09-16T14:00:00");
        assert_eq!(invite.source_tzid.as_deref(), Some("SE Asia Standard Time"));
    }

    #[test]
    fn an_all_day_date_stays_floating() {
        let ical = OUTLOOK_INVITE
            .replace("DTSTART;TZID=SE Asia Standard Time:20260916T140000", "DTSTART;VALUE=DATE:20260916")
            .replace("DTEND;TZID=SE Asia Standard Time:20260916T150000", "DTEND;VALUE=DATE:20260917");
        let invite = build_calendar_invite(&ical, "calendar.ics".into()).unwrap();

        assert!(invite.is_all_day);
        assert_eq!(invite.start, "2026-09-16T00:00:00");
    }

    #[test]
    fn recurring_invite_carries_its_rule() {
        let ical = OUTLOOK_INVITE.replace(
            "SUMMARY:",
            "RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=WE\r\nSUMMARY:",
        );
        let recurrence = build_calendar_invite(&ical, "calendar.ics".into())
            .unwrap()
            .recurrence
            .expect("recurrence");

        assert_eq!(recurrence.freq, "weekly");
        assert_eq!(recurrence.interval, 1);
    }

    #[test]
    fn an_rsvp_carries_the_single_replying_attendee() {
        let ical = eastern_invite("20260916T140000", "20260916T150000").replace(
            "SUMMARY:Planning Review\r\n",
            "SEQUENCE:3\r\n\
ORGANIZER;CN=Jordan Lee:mailto:organizer@client.example\r\n\
ATTENDEE;ROLE=REQ-PARTICIPANT;CN=Shaw Tan:mailto:attendee@consult.example\r\n\
ATTENDEE;ROLE=REQ-PARTICIPANT;CN=Casey:mailto:colleague@client.example\r\n\
SUMMARY:Planning Review\r\n",
        );
        let event = caldav_client::parse_ical_event_public(&ical, "", "").unwrap();

        let reply = caldav_client::build_imip_reply(
            &event, ical_sequence(&ical), "Shaw Tan", "attendee@consult.example", "ACCEPTED", "",
        );

        assert!(reply.contains("METHOD:REPLY"));
        assert!(reply.contains("UID:040000008200E00074C5B7101A82E008"));
        // The organiser matches a reply to a meeting by UID *and* SEQUENCE.
        assert!(reply.contains("SEQUENCE:3"));
        assert!(reply.contains("ORGANIZER;CN=Jordan Lee:mailto:organizer@client.example"));
        assert!(reply.contains("ATTENDEE;CN=Shaw Tan;PARTSTAT=ACCEPTED:mailto:attendee@consult.example"));
        // Only the replying attendee belongs in a reply — never the whole list.
        assert_eq!(reply.matches("ATTENDEE").count(), 1);
        assert!(!reply.contains("colleague@client.example"));
        // Times echo back in UTC, so the organiser needs no VTIMEZONE to read them.
        assert!(reply.contains("DTSTART:20260916T180000Z"));
    }

    #[test]
    fn a_missing_sequence_replies_as_zero() {
        assert_eq!(ical_sequence("BEGIN:VEVENT\r\nUID:x\r\n"), 0);
        assert_eq!(ical_sequence("SEQUENCE:7\r\n"), 7);
    }

    #[test]
    fn a_declined_rsvp_says_so() {
        let ical = eastern_invite("20260916T140000", "20260916T150000").replace(
            "SUMMARY:",
            "ORGANIZER;CN=Joe:mailto:joe@example.com\r\nSUMMARY:",
        );
        let event = caldav_client::parse_ical_event_public(&ical, "", "").unwrap();
        let reply = caldav_client::build_imip_reply(&event, 0, "Shaw", "shaw@example.com", "DECLINED", "");

        assert!(reply.contains("PARTSTAT=DECLINED"));
    }

    #[test]
    fn non_calendar_attachment_is_rejected() {
        assert!(build_calendar_invite("just some text", "notes.txt".into()).is_err());
    }

    /// A Teams cancellation and a request carry METHOD in any case and each
    /// attendee's answer; the card shows both, so a slip shows a person the
    /// wrong answer or offers to accept a cancelled meeting.
    #[test]
    fn an_invitation_carries_its_method_and_each_attendees_answer() {
        let ical = OUTLOOK_INVITE
            .replace("METHOD:REQUEST", "METHOD:cancel")
            .replace("ATTENDEE;ROLE=REQ-PARTICIPANT;CN=Shaw Tan", "ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=accepted;CN=Shaw Tan")
            .replace("ATTENDEE;ROLE=OPT-PARTICIPANT;CN=Sam Patel", "ATTENDEE;PARTSTAT=DECLINED;ROLE=OPT-PARTICIPANT;CN=Sam Patel")
            .replace("DESCRIPTION:", "ATTENDEE;CN=Kim:mailto:kim@partner.example\r\nDESCRIPTION:");
        let invite = build_calendar_invite(&ical, "invite.ics".into()).unwrap();

        assert_eq!(invite.method, "CANCEL");
        let status: Vec<_> = invite.attendees.iter().map(|a| a.status.as_deref().unwrap_or("")).collect();
        assert_eq!(status, ["ACCEPTED", "DECLINED", "NEEDS-ACTION"]);
    }

    /// A file of several events lists each one; a change to one occurrence
    /// folds into its series, and an event with no readable start is marked
    /// so the import refuses the whole selection rather than half of it.
    #[test]
    fn a_calendar_file_lists_every_event_and_marks_the_unreadable_one() {
        let ev = |uid: &str, extra: &str| format!(
            "BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{uid}\r\nDTSTART:20261201T090000Z\r\nDTEND:20261201T100000Z\r\n{extra}END:VEVENT\r\n");
        let ical = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}{}{}{}{}{}END:VCALENDAR\r\n",
            ev("one", ""),
            ev("series", "RRULE:FREQ=WEEKLY\r\nX-UNKNOWN-PROP:ignored\r\n"),
            ev("series", "RECURRENCE-ID:20261208T090000Z\r\n"),
            ev("three", "ATTACH:https://example.invalid/never-fetched\r\n"),
            ev("four", ""),
            "BEGIN:VEVENT\r\nUID:broken\r\nSUMMARY:broken\r\nDTSTART:not-a-date\r\nEND:VEVENT\r\n",
        );
        let invites = build_calendar_invites(&ical, "five.ics").unwrap();

        let uids: Vec<_> = invites.iter().map(|i| i.uid.as_str()).collect();
        assert_eq!(uids, ["one", "series", "three", "four", "broken"]);
        assert!(invites[1].has_changed_occurrences);
        assert!(invites[1].recurrence.is_some());
        let refused: Vec<_> = invites.iter().filter(|i| i.problem.is_some()).map(|i| i.uid.as_str()).collect();
        assert_eq!(refused, ["broken"]);
        assert!(build_calendar_invites("not a calendar", "x.ics").is_err());
    }

    #[test]
    fn method_defaults_to_empty_when_absent() {
        assert_eq!(ical_method("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"), "");
        assert_eq!(ical_method("METHOD:cancel\r\n"), "CANCEL");
    }

    #[test]
    fn attachment_filenames_cannot_escape_their_directory() {
        assert_eq!(sanitize_attachment_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_attachment_filename("C:\\Windows\\evil.dll"), "evil.dll");
        assert_eq!(sanitize_attachment_filename("report.pdf"), "report.pdf");
        assert_eq!(sanitize_attachment_filename(".."), "attachment");
        assert_eq!(sanitize_attachment_filename("  "), "attachment");
    }

    #[test]
    fn dangerous_attachments_cannot_be_opened() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)").unwrap();
        let default = blocked_extensions(&conn);
        for name in ["invoice.exe", "invoice.exe.", "invoice.EXE . .", "help.chm", "page.html", "disk.vhdx", "app.msix", "add.xll", "snap.msc", "x.tar.gz"] {
            let safe = sanitize_attachment_filename(name);
            assert!(is_blocked_for_open(&safe, &default), "{name} opened as {safe}");
            assert!(is_blocked_for_open(name, &default), "{name} opened unsanitised");
        }
        assert_eq!(sanitize_attachment_filename("invoice.pdf:x.exe"), "invoice.pdf");
        assert!(!is_blocked_for_open(&sanitize_attachment_filename("report.pdf."), &default));

        // A user-edited list replaces the default; an empty one means the default again.
        conn.execute("INSERT INTO settings VALUES (?1, ?2)", [BLOCKED_TYPES_KEY, r#"[".PDF", "exe"]"#]).unwrap();
        let edited = blocked_extensions(&conn);
        assert!(is_blocked_for_open("report.pdf. ", &edited));
        assert!(is_blocked_for_open("invoice.exe.", &edited));
        assert!(!is_blocked_for_open("archive.zip", &edited));
        conn.execute("UPDATE settings SET value = '[]' WHERE key = ?1", [BLOCKED_TYPES_KEY]).unwrap();
        assert!(is_blocked_for_open("archive.zip", &blocked_extensions(&conn)));
    }

    #[test]
    fn moving_a_meeting_asks_again_and_other_changes_keep_answers() {
        let snap = |start: &str, location: &str, description: &str| invitations::Snapshot {
            title: "Plan".into(), start: start.into(), end: "2026-12-01T10:00:00Z".into(),
            location: Some(location.into()), description: Some(description.into()),
            attendees: vec![("Ann".into(), "ann@example.com".into())], ..Default::default()
        };
        let answered = || vec![("Ann".to_string(), "ann@example.com".to_string(), "required".to_string(), "ACCEPTED".to_string())];
        let prev = snap("2026-12-01T09:00:00Z", "Room 1", "Agenda");
        let answers_after = |now: invitations::Snapshot| {
            let mut a = answered();
            invitations::plan(Some(&prev), &now).reset_answers(&mut a);
            a[0].3.clone()
        };
        assert_eq!(answers_after(snap("2026-12-01T08:30:00Z", "Room 1", "Agenda")), "NEEDS-ACTION");
        assert_eq!(answers_after(invitations::Snapshot { rrule: Some("FREQ=WEEKLY".into()), ..prev.clone() }), "NEEDS-ACTION");
        assert_eq!(answers_after(snap("2026-12-01T09:00:00Z", "Room 2", "New agenda")), "ACCEPTED");
    }

    fn calendar_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        sync_state::init_sync_tables(&conn).unwrap();
        db::run_migrations(&conn).unwrap();
        conn
    }

    #[test]
    fn a_calendar_of_another_login_gets_no_credentials() {
        let conn = calendar_db();
        for (id, login) in [("first", "first"), ("second", "second")] {
            conn.execute("INSERT INTO accounts (id, name, email, initials, color, login_id) VALUES (?1, ?1, ?1, 'A', '#000', ?2)",
                rusqlite::params![id, login]).unwrap();
        }
        conn.execute("INSERT INTO caldav_collection_state (account_id, collection_url) VALUES ('first', 'https://dav.first.example/cal/')", []).unwrap();
        assert!(calendar_belongs(&conn, "first", "https://dav.first.example/cal/"));
        assert!(!calendar_belongs(&conn, "second", "https://dav.first.example/cal/"));
        assert!(calendar_belongs(&conn, "second", "personal"));
    }

    #[test]
    fn an_older_invitation_copy_is_never_applied() {
        assert!(invitation_is_older(1, None, 2, None));
        assert!(invitation_is_older(2, Some("2026-11-01T10:00:00Z"), 2, Some("2026-11-02T10:00:00Z")));
        assert!(!invitation_is_older(2, Some("2026-11-03T10:00:00Z"), 2, Some("2026-11-02T10:00:00Z")));
        assert!(!invitation_is_older(2, None, 2, Some("2026-11-02T10:00:00Z")));
        assert!(!invitation_is_older(3, Some("2026-11-01T10:00:00Z"), 2, Some("2026-11-02T10:00:00Z")));
    }

    #[test]
    fn a_cancellation_with_one_bad_address_reaches_the_others() {
        let event = caldav_client::ParsedEvent {
            uid: "u1".into(), summary: "Review".into(), dtstart: "2026-12-01T09:00:00Z".into(), dtend: "2026-12-01T10:00:00Z".into(),
            location: None, description: None, is_all_day: false, organizer: Some(("Org".into(), "org@example.org".into())),
            attendees: vec![], rrule: None, exdates: None, alert_minutes: None, source_tzid: None, dtstamp: None,
            recurrence_id: None, changed: None, sequence: 1, resource_url: String::new(), etag: String::new(),
        };
        let plan = invitations::Plan {
            cancel: vec![("Ann".into(), "ann@example.org".into()), ("Bad".into(), "not an address".into())],
            bump: true, ..Default::default()
        };
        let organizer = ("Org".to_string(), "org@example.org".to_string());
        let texts = invitations::InvitationTexts::english(&event);
        let prepared = invitations::prepare(&event, None, &plan, &texts, &organizer).unwrap().unwrap();
        assert_eq!(prepared.msgs.len(), 1);
        assert_eq!(prepared.msgs[0].to, vec![("Ann".to_string(), "ann@example.org".to_string())]);
        assert!(prepared.invalid.is_empty());
    }

    #[test]
    fn the_delivery_record_keeps_only_undelivered_recipients() {
        use invitations::Kind;
        let conn = calendar_db();
        let ann = ("Ann".to_string(), "ann@example.org".to_string());
        let bob = ("Bob".to_string(), "bob@example.org".to_string());
        invitations::queue(&conn, "acct", "ev1", "Review", "org@example.org", Kind::Invitation, &[ann.clone(), bob.clone()], b"raw", false).unwrap();
        invitations::queue(&conn, "acct", "ev1", "Review", "org@example.org", Kind::Update, &[], b"raw", true).unwrap();
        let kept = invitations::queued(&conn, "acct");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].pending, vec![ann.clone(), bob.clone()]);
        assert!(invitations::queued(&conn, "other").is_empty());

        // A newer message to Ann takes her off the older one; another meeting's message changes nothing.
        invitations::supersede(&conn, "acct", "ev2", &[bob.clone()]).unwrap();
        invitations::supersede(&conn, "acct", "ev1", &[("ANN".into(), "ANN@example.org".into())]).unwrap();
        assert_eq!(invitations::queued(&conn, "acct")[0].pending, vec![bob.clone()]);

        // Delivered to everyone left: the record is gone.
        let id = invitations::queued(&conn, "acct")[0].id.clone();
        invitations::set_pending(&conn, &id, &[], true).unwrap();
        assert!(invitations::queued(&conn, "acct").is_empty());
    }

    #[test]
    fn a_deleted_meeting_drops_its_kept_invitation_but_not_its_cancellation() {
        use invitations::Kind;
        let conn = calendar_db();
        let ann = [("Ann".to_string(), "ann@example.org".to_string())];
        conn.execute("INSERT INTO accounts (id, name, email, initials, color, login_id) VALUES ('acct', 'acct', 'acct', 'A', '#000', 'acct')", []).unwrap();
        conn.execute("INSERT INTO calendar_events (id, account_id, title, start, end, color, calendar_id)
                      VALUES ('live', 'acct', 'Kept', '2026-12-01T10:00:00Z', '2026-12-01T11:00:00Z', '#000', 'cal')", []).unwrap();
        for (event, kind) in [("live", Kind::Invitation), ("gone", Kind::Invitation), ("gone", Kind::Update), ("gone", Kind::Cancel)] {
            invitations::queue(&conn, "acct", event, "Review", "org@example.org", kind, &ann, b"raw", false).unwrap();
        }
        invitations::drop_orphans(&conn, "acct").unwrap();
        let left: Vec<_> = invitations::queued(&conn, "acct").into_iter().map(|q| (q.event_id, q.kind.as_str())).collect();
        assert_eq!(left, vec![("live".to_string(), "invitation"), ("gone".to_string(), "cancel")]);
    }
}
