//! mail_service.rs — Service layer for mail mutations and reads.
//!
//! These are plain functions (not `#[tauri::command]`) so every surface can
//! share them: the Tauri command wrappers (UI), the internal agent harness
//! (in-process, no auth), and the external MCP server (Phase 4). Each takes the
//! shared DB handle + an `AppHandle` (to emit the same push echoes) + a `seq`
//! computed by the caller via `AppState::next_seq()`.
//!
//! `move_email` / `delete_email` are behavior-preserving extractions of the
//! former command bodies. `search` / `get` are new reads used by classification
//! candidate selection (P2) and the MCP tools (P4).

use std::sync::{Arc, Mutex};
use rusqlite::{Connection, OptionalExtension};
use tauri::{AppHandle, Emitter, Manager};

use crate::{events, imap_client, smtp_client, sync_state};

/// How long a message keeps retrying after its FIRST failure before it is
/// marked failed in the Outbox. Measured from the first failure, not from
/// queue time: a laptop closed with the mail still queued must get a genuine
/// attempt on wake. One hour absorbs a Bridge restart, a wifi drop, or one of
/// this box's silent resets, while still surfacing a real misconfiguration
/// within the same sitting rather than retrying invisibly for a day.
const RETRY_WINDOW_SECS: i64 = 3600;

/// Outcome of a send attempt that did not succeed.
pub enum FailureOutcome {
    /// Still within the retry window; row left 'pending' for the next flush.
    Retrying,
    /// Retry window elapsed; the row stays in the Outbox as 'failed' until it
    /// is retried, edited or deleted.
    Failed,
}

/// Set the \Answered flag on the message this send was replying to — locally and
/// over IMAP — but only after SMTP has accepted. Best-effort: a reply that was
/// sent must not be reported as failed just because the flag write hiccuped.
pub async fn mark_original_replied(
    db: &Arc<Mutex<Connection>>,
    app: &AppHandle,
    account_id: &str,
    reply_to_email_id: &str,
) {
    let now = chrono::Utc::now().to_rfc3339();
    let (uid, folder, settings) = {
        let conn = match db.lock() { Ok(c) => c, Err(_) => return };
        let _ = conn.execute(
            "UPDATE emails SET is_replied = 1, replied_at = ?2 WHERE id = ?1",
            rusqlite::params![reply_to_email_id, now],
        );
        let uid_folder: Option<(u32, String)> = conn.query_row(
            "SELECT uid, folder FROM imap_uid_map WHERE email_id = ?1",
            rusqlite::params![reply_to_email_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).ok();
        let settings = match crate::login::resolve(&conn, account_id)
            .ok()
            .and_then(|login| sync_state::load_mail_settings(&conn, &login).ok().flatten())
        {
            Some(s) => s,
            None => return,
        };
        match uid_folder {
            Some((u, f)) => (u, f, settings),
            None => return,   // local-only message, nothing to flag on the server
        }
    };

    if let Err(e) = imap_client::store_flag(&settings, &folder, uid, async_imap::types::Flag::Answered, true).await {
        // The local is_replied=1 stands regardless: the reply WAS sent. Only the
        // server-side flag mirror failed, and the next sync reconciles it.
        log::warn!("send: \\Answered flag not mirrored to server for {}: {}", reply_to_email_id, e);
    }
    // Tell the running UI to show the reply indicator now, rather than waiting
    // for the next full sync.
    let seq = app.state::<crate::AppState>().next_seq();
    events::emit_email_flag_changed(app, account_id, reply_to_email_id, "replied", true, seq);
}

/// Record a failed attempt against an outbox row and decide its fate: keep
/// retrying inside the window, or mark it failed. Either way it stays in the Outbox.
pub async fn note_send_failure(
    db: &Arc<Mutex<Connection>>,
    outbox_id: &str,
    err: &str,
) -> FailureOutcome {
    let now = chrono::Utc::now();

    // Stamp the first failure and read back whether the window has elapsed.
    let (first_failed_at, give_up) = {
        let conn = match db.lock() { Ok(c) => c, Err(_) => return FailureOutcome::Retrying };
        let existing: Option<String> = conn.query_row(
            "SELECT first_failed_at FROM outbox_queue WHERE id = ?1",
            rusqlite::params![outbox_id],
            |row| row.get(0),
        ).ok().flatten();
        let first = existing.unwrap_or_else(|| now.to_rfc3339());
        let elapsed = chrono::DateTime::parse_from_rfc3339(&first)
            .map(|t| now.signed_duration_since(t.with_timezone(&chrono::Utc)).num_seconds())
            .unwrap_or(0);
        (first, elapsed >= RETRY_WINDOW_SECS)
    };

    if !give_up {
        if let Ok(conn) = db.lock() {
            let _ = conn.execute(
                "UPDATE outbox_queue SET status = 'pending', error = ?2, \
                 retry_count = retry_count + 1, first_failed_at = ?3 WHERE id = ?1",
                rusqlite::params![outbox_id, err, first_failed_at],
            );
        }
        return FailureOutcome::Retrying;
    }

    // Window elapsed: keep the message in the Outbox, marked failed with its reason.
    if let Ok(conn) = db.lock() {
        let _ = conn.execute(
            "UPDATE outbox_queue SET status = 'failed', error = ?2 WHERE id = ?1",
            rusqlite::params![outbox_id, err],
        );
    }
    FailureOutcome::Failed
}

/// Move an email to `target_folder`. Applies the local DB change up front, then
/// performs the IMAP move in the background; on failure the folder is rolled
/// back. Emits `mail:email-folder-changed` with the applied folder.
pub fn move_email(
    db: &Arc<Mutex<Connection>>,
    app: &AppHandle,
    seq: u64,
    account_id: &str,
    email_id: &str,
    target_folder: &str,
) -> Result<(), String> {
    let account_id = account_id.to_string();
    let email_id = email_id.to_string();
    let target_folder = target_folder.to_string();

    let (current_folder, uid, message_id, settings) = {
        let conn = db.lock().map_err(|e| e.to_string())?;

        // Scope the lookup to what this account can actually see. The row is
        // fetched by id alone otherwise, which lets any caller holding an id
        // mutate any message — reachable across mailboxes now that a shared
        // login puts siblings in one id space, and reachable from MCP, where
        // the caller is an external agent granted access to one account only.
        if !is_visible(&conn, &account_id, &email_id)? {
            return Err("Email not found".to_string());
        }

        let (current_folder, message_id): (String, String) = conn
            .query_row(
                "SELECT folder, COALESCE(message_id, '') FROM emails WHERE id = ?1",
                rusqlite::params![email_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "Email not found".to_string())?;

        // A message can sit in several folders (Gmail labels); move the copy in this one.
        let uid: Option<u32> = conn
            .query_row(
                "SELECT uid FROM imap_uid_map WHERE email_id = ?1 AND folder = ?2",
                rusqlite::params![email_id, current_folder],
                |row| row.get(0),
            )
            .ok();

        let settings = sync_state::load_mail_settings(&conn, &crate::login::resolve(&conn, &account_id).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;

        (current_folder, uid, message_id, settings)
    };

    if current_folder == target_folder {
        return Ok(());
    }

    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE emails SET folder = ?1 WHERE id = ?2",
            rusqlite::params![target_folder, email_id],
        ).map_err(|e| e.to_string())?;
        // Drop the stale source-folder UID mapping now; the IMAP task will
        // re-insert the destination mapping if the move succeeds. If IMAP
        // fails we leave the row mapping-less and the next sync rebuilds it.
        conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1 AND folder = ?2", rusqlite::params![email_id, current_folder]).ok();
    }

    let db_arc = db.clone();
    let app = app.clone();

    tauri::async_runtime::spawn(async move {
        let mut applied_folder = target_folder.clone();
        if let (Some(uid), Some(settings)) = (uid, settings) {
            let outcome = async {
                let mut session = imap_client::connect(&settings).await?;
                let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();

                let source_imap = remote_folders.iter()
                    .find(|(_, mapped)| *mapped == current_folder)
                    .map(|(name, _)| name.clone());
                let target_imap = remote_folders.iter()
                    .find(|(_, mapped)| *mapped == target_folder)
                    .map(|(name, _)| name.clone());

                let res = if let (Some(source), Some(target)) = (source_imap, target_imap) {
                    imap_client::move_message(&mut session, &source, &target, uid, &message_id).await
                } else {
                    log::warn!("Could not find IMAP folder mapping for move: {} -> {}", current_folder, target_folder);
                    Ok(None)
                };
                let _ = session.logout().await;
                res
            }.await;

            match outcome {
                Ok(new_uid) => {
                    if let Some(new_uid) = new_uid {
                        if let Ok(conn) = db_arc.lock() {
                            sync_state::insert_imap_uid(&conn, &account_id, &target_folder, new_uid, &email_id).ok();
                        }
                    }
                }
                Err(e) => {
                    log::error!("IMAP move failed for UID {} from {} to {}: {}", uid, current_folder, target_folder, e);
                    applied_folder = current_folder.clone();
                    if let Ok(conn) = db_arc.lock() {
                        let _ = conn.execute(
                            "UPDATE emails SET folder = ?1 WHERE id = ?2",
                            rusqlite::params![applied_folder, email_id],
                        );
                    }
                }
            }
        }
        events::emit_email_folder_changed(&app, &account_id, &email_id, &applied_folder, seq);
    });

    Ok(())
}

/// Delete an email: move to "deleted", or for good when already there, which needs `confirmed`. The local change
/// applies at once and the IMAP work runs in the background; without a server Trash the move fails and is rolled back.
pub fn delete_email(
    db: &Arc<Mutex<Connection>>,
    app: &AppHandle,
    seq: u64,
    account_id: &str,
    email_id: &str,
    confirmed: bool,
) -> Result<(), String> {
    let account_id = account_id.to_string();
    let email_id = email_id.to_string();

    let (folder, uid, message_id, settings, login) = {
        let conn = db.lock().map_err(|e| e.to_string())?;

        // Same scope guard as move_email — deleting is the more destructive of
        // the two, so an unscoped id lookup here is the worse hole.
        if !is_visible(&conn, &account_id, &email_id)? {
            return Err("Email not found".to_string());
        }

        let (folder, message_id): (String, String) = conn
            .query_row(
                "SELECT folder, COALESCE(message_id, '') FROM emails WHERE id = ?1",
                rusqlite::params![email_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "Email not found".to_string())?;

        // The UID of the copy in the folder the delete acts on; a label's UID names another message here.
        let uid: Option<u32> = conn
            .query_row(
                "SELECT uid FROM imap_uid_map WHERE email_id = ?1 AND folder = ?2",
                rusqlite::params![email_id, folder],
                |row| row.get(0),
            )
            .ok();

        let login = crate::login::resolve(&conn, &account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login).map_err(|e| e.to_string())?;

        (folder, uid, message_id, settings, login.to_string())
    };

    if folder == "deleted" && !confirmed {
        // Already in Deleted: an unconfirmed delete has nothing left to do, and never deletes for good.
        events::emit_email_folder_changed(app, &account_id, &email_id, "deleted", seq);
        return Ok(());
    }
    let permanent = folder == "deleted";
    let reminder_keys = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let keys = crate::star_reminders::keys_of(&conn, std::slice::from_ref(&email_id));
        if permanent {
            conn.execute("DELETE FROM email_recipients WHERE email_id = ?1", rusqlite::params![email_id]).ok();
            conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1", rusqlite::params![email_id]).ok();
            conn.execute("DELETE FROM emails WHERE id = ?1", rusqlite::params![email_id])
                .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE emails SET folder = 'deleted' WHERE id = ?1",
                rusqlite::params![email_id],
            ).map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1", rusqlite::params![email_id]).ok();
        }
        keys
    };

    let db_arc = db.clone();
    let app = app.clone();
    let folder_clone = folder.clone();

    tauri::async_runtime::spawn(async move {
        let mut soft_delete_failed = false;

        if let (Some(uid), Some(settings)) = (uid, settings) {
            let outcome = async {
                let mut session = imap_client::connect(&settings).await?;
                let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
                let source_imap = remote_folders.iter()
                    .find(|(_, mapped)| *mapped == folder_clone)
                    .map(|(name, _)| name.clone());

                let res: anyhow::Result<Option<u32>> = if let Some(source) = source_imap {
                    if permanent {
                        imap_client::delete_messages(&mut session, &source, &[uid]).await.map(|_| None)
                    } else {
                        let trash_imap = remote_folders.iter()
                            .find(|(_, mapped)| mapped == "deleted")
                            .map(|(name, _)| name.clone());
                        match trash_imap {
                            Some(trash) => imap_client::move_message(&mut session, &source, &trash, uid, &message_id).await,
                            None => Err(anyhow::anyhow!("no Trash folder on the server")),
                        }
                    }
                } else {
                    Ok(None)
                };
                let _ = session.logout().await;
                res
            }.await;

            match outcome {
                Ok(new_uid) => {
                    if let Some(new_uid) = new_uid {
                        if let Ok(conn) = db_arc.lock() {
                            sync_state::insert_imap_uid(&conn, &login, "deleted", new_uid, &email_id).ok();
                        }
                    }
                }
                Err(e) => {
                    log::error!("IMAP delete/move-to-trash failed for UID {}: {}", uid, e);
                    if !permanent {
                        if let Ok(conn) = db_arc.lock() {
                            let _ = conn.execute(
                                "UPDATE emails SET folder = ?1 WHERE id = ?2",
                                rusqlite::params![folder_clone, email_id],
                            );
                            // The copy is still in its folder on the server; without its UID the next sync takes it for new mail.
                            sync_state::insert_imap_uid(&conn, &login, &folder_clone, uid, &email_id).ok();
                        }
                        soft_delete_failed = true;
                    }
                }
            }
        }

        if !soft_delete_failed {
            if let Ok(conn) = db_arc.lock() {
                for k in &reminder_keys {
                    crate::star_reminders::set(&conn, k, None).ok();
                }
            }
        }
        if permanent {
            events::emit_email_removed(&app, &account_id, vec![email_id], seq);
        } else if soft_delete_failed {
            events::emit_email_folder_changed(&app, &account_id, &email_id, &folder_clone, seq);
        } else {
            events::emit_email_folder_changed(&app, &account_id, &email_id, "deleted", seq);
        }
    });

    Ok(())
}

/// APPEND a just-sent message to the account's Sent folder over IMAP.
///
/// Best-effort and self-contained (its own IMAP session), so it can run from
/// both the interactive send and the outbox retry without threading a session
/// through. Called for EVERY successful send — the retry path used to skip it,
/// which left no Sent copy for providers that don't save server-side (Proton
/// does; privateemail.com does not). Providers that DO auto-save dedup the
/// APPEND on Message-ID, so calling it unconditionally is safe.
pub async fn save_to_sent(
    settings: &sync_state::MailServerSettings,
    account_id: &str,
    raw_message: &[u8],
) {
    match imap_client::connect(settings).await {
        Ok(mut session) => {
            let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
            let sent_imap_name = remote_folders.iter()
                .find(|(_, mapped)| mapped == "sent")
                .map(|(name, _)| name.clone());

            let sent_folder = match sent_imap_name {
                Some(name) => name,
                None => {
                    let folder_name = "Sent";
                    log::info!("No Sent folder found — creating '{}'", folder_name);
                    if let Err(e) = session.create(folder_name).await {
                        log::error!("Failed to create Sent folder: {}", e);
                    }
                    folder_name.to_string()
                }
            };

            // A provider that files what it submits has the message already.
            let message_id = mail_parser::MessageParser::default().parse(raw_message).and_then(|m| m.message_id().map(str::to_string));
            let stored = match message_id {
                Some(id) if session.select(&sent_folder).await.is_ok() => session
                    .uid_search(format!("HEADER Message-ID \"{}\"", id.replace('"', "")))
                    .await
                    .is_ok_and(|found| !found.is_empty()),
                _ => false,
            };
            if stored {
                log::info!("Sent message already in '{}'", sent_folder);
            } else if let Err(e) = imap_client::append_to_mailbox(&mut session, &sent_folder, raw_message, "(\\Seen)").await {
                log::error!("Failed to save sent message to '{}': {}", sent_folder, e);
            } else {
                log::info!("Sent message saved to IMAP folder '{}'", sent_folder);
            }
            let _ = session.logout().await;
        }
        Err(e) => {
            log::error!("IMAP connect failed when saving to Sent for account {}: {}", account_id, e);
        }
    }
}

/// Send `emoji` as a reaction to a stored message, to its sender and the other
/// recipients. Google-hosted recipients (gmail.com, googlemail.com, or a domain
/// whose mail server is Google's) get Gmail's format, the rest RFC 9078; mixed
/// recipients get both in the one message. Sent directly, not through the
/// Outbox; the Sent copy carries the reaction so it shows at once.
pub async fn send_reaction(
    db: &Arc<Mutex<Connection>>,
    app: &AppHandle,
    account_id: &str,
    email_id: &str,
    emoji: &str,
) -> Result<(), String> {
    let emoji = emoji.trim();
    if emoji.is_empty() {
        return Err("No reaction".into());
    }
    let (settings, from_email, from_name, subject, message_id, refs, recipients) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let login = crate::login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings configured")?;
        let (name, from_email): (String, String) = conn
            .query_row("SELECT name, email FROM accounts WHERE id = ?1", rusqlite::params![account_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?;
        let (sender, reply_to, subject, message_id, refs): (String, String, String, String, String) = conn
            .query_row(
                "SELECT from_email, COALESCE(reply_to, ''), subject, COALESCE(message_id, ''), COALESCE(thread_refs, '') FROM emails WHERE id = ?1",
                rusqlite::params![email_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(|e| e.to_string())?;
        if message_id.trim().is_empty() {
            return Err("The message has no Message-ID to react to".into());
        }
        let own: Vec<String> = conn
            .prepare("SELECT lower(email) FROM accounts")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        let others: Vec<String> = conn
            .prepare("SELECT email FROM email_recipients WHERE email_id = ?1")
            .and_then(|mut s| s.query_map(rusqlite::params![email_id], |r| r.get(0))?.collect())
            .unwrap_or_default();
        let first = if reply_to.trim().is_empty() { sender } else { reply_to };
        let mut recipients: Vec<String> = Vec::new();
        for a in smtp_client::parse_recipient_list(&first).into_iter().chain(others) {
            let a = a.trim().to_string();
            if !a.is_empty() && !own.contains(&a.to_lowercase()) && !recipients.iter().any(|r| r.eq_ignore_ascii_case(&a)) {
                recipients.push(a);
            }
        }
        (settings, from_email, name, imap_client::decode_mime_header(&subject), message_id.trim().to_string(), refs, recipients)
    };
    if recipients.is_empty() {
        return Err("Nobody to send the reaction to".into());
    }

    let mut domains: Vec<String> = recipients.iter().filter_map(|a| a.rsplit_once('@').map(|(_, d)| d.trim_end_matches('>').to_lowercase())).collect();
    domains.sort();
    domains.dedup();
    let mut gmail_domains = 0;
    for d in &domains {
        if d == "gmail.com" || d == "googlemail.com" || crate::autodiscover::mx_provider_domains(d).await.iter().any(|p| p == "google.com") {
            gmail_domains += 1;
        }
    }
    let gmail = gmail_domains > 0;
    let rfc = gmail_domains < domains.len();

    let subject = if subject.to_lowercase().starts_with("re:") { subject } else { format!("Re: {subject}") };
    let references = if refs.trim().is_empty() { message_id.clone() } else { format!("{} {}", refs.trim(), message_id) };
    let domain = from_email.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let own_mid = format!("<{}@{}>", uuid::Uuid::new_v4(), domain);
    let message = smtp_client::build_reaction(&from_email, &from_name, &recipients, &subject, &message_id, &references, &own_mid, emoji, rfc, gmail)
        .map_err(|e| format!("{:#}", e))?;
    let raw = message.formatted();
    smtp_client::send_raw(&settings, &from_email, &recipients, &raw).await.map_err(|e| format!("{:#}", e))?;

    save_to_sent(&settings, account_id, &raw).await;
    let sent = smtp_client::OutboundEmail {
        to: recipients,
        cc: Vec::new(),
        bcc: Vec::new(),
        subject,
        body_html: emoji.to_string(),
        attachments: Vec::new(),
        reply_to_email_id: None,
        in_reply_to: message_id,
        references,
    };
    list_sent_locally(db, account_id, &from_name, &from_email, &own_mid, &sent);
    if let Ok(conn) = db.lock() {
        conn.execute("UPDATE emails SET reaction = ?1 WHERE message_id = ?2", rusqlite::params![emoji, own_mid]).ok();
    }
    let _ = app.emit("mail:sent", account_id);
    Ok(())
}

/// List a message the server has just accepted in Sent at once, from the local copy.
/// The next sync finds the server copy by Message-ID and attaches its UID to this row,
/// so no duplicate appears; a row with that Message-ID already there is left alone.
pub fn list_sent_locally(
    db: &Arc<Mutex<Connection>>,
    account_id: &str,
    from_name: &str,
    from_email: &str,
    message_id: &str,
    email: &smtp_client::OutboundEmail,
) {
    if message_id.is_empty() {
        return;
    }
    let Ok(mut conn) = db.lock() else { return };
    let Ok(login) = crate::login::resolve(&conn, account_id) else { return };
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM emails WHERE account_id = ?1 AND message_id = ?2)",
            rusqlite::params![login.as_str(), message_id],
            |r| r.get(0),
        )
        .unwrap_or(true);
    if exists {
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    let preview: String = imap_client::strip_html_tags(&email.body_html).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let Ok(tx) = conn.transaction() else { return };
    let inserted = tx.execute(
        "INSERT INTO emails (id, account_id, from_name, from_email, from_initials, from_color,
                             subject, preview, body, date, is_read, is_starred, is_pinned,
                             is_focused, has_attachment, folder, message_id, in_reply_to, thread_refs)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 0, 0, 1, ?11, 'sent', ?12, ?13, ?14)",
        rusqlite::params![
            id, login.as_str(), from_name, from_email,
            crate::make_initials(from_name, from_email), crate::make_avatar_color(from_email),
            email.subject, preview, email.body_html, chrono::Utc::now().to_rfc3339(),
            !email.attachments.is_empty() as i32, message_id, email.in_reply_to, email.references,
        ],
    );
    if inserted.is_err() {
        return;
    }
    for (list, rtype) in [(&email.to, "to"), (&email.cc, "cc")] {
        for address in list {
            let _ = tx.execute(
                "INSERT INTO email_recipients (email_id, name, email, initials, color, type)
                 VALUES (?1, '', ?2, ?3, ?4, ?5)",
                rusqlite::params![id, address, crate::make_initials("", address), crate::make_avatar_color(address), rtype],
            );
        }
    }
    let _ = tx.commit();
}

/// Send an email via SMTP, then APPEND it to the Sent folder over IMAP.
///
/// Queues the message first (persisted record with a stable Message-ID) so a
/// crash between SMTP submission and the status update can be reconciled against
/// the Sent folder on the next startup. On SMTP failure the outbox row is reset
/// to `pending` for retry and `mail:send-failed` is emitted. This is `async` and
/// awaits inline (unlike move/delete it has no optimistic-UI spawn).
pub async fn send_email(
    db: &Arc<Mutex<Connection>>,
    app: &AppHandle,
    seq: u64,
    account_id: &str,
    email: &smtp_client::OutboundEmail,
) -> Result<(), String> {
    let (settings, from_email, from_name) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        // SMTP credentials belong to the login; the From address below comes
        // from the account. That split is what lets a mailbox send as its own
        // address over a login it shares with a sibling.
        let login = crate::login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
        let settings = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .ok_or("No mail settings configured")?;

        let (name, email_addr): (String, String) = conn
            .query_row(
                "SELECT name, email FROM accounts WHERE id = ?1",
                rusqlite::params![account_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;

        (settings, email_addr, name)
    };

    // Always queue first so there's a persisted record with a stable Message-ID.
    // If we crash between SMTP submission and the status update, reconcile_sending
    // can verify against the Sent folder on the next startup. queue_email also
    // spools the attachments into the queue's own directory, so a later retry
    // does not depend on the original file (a network mount, a Downloads folder)
    // still being present — and returns the email rewritten to point there.
    let storage_dir = app.state::<crate::AppState>().storage_dir.clone();
    let (outbox_id, message_id, email) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        smtp_client::queue_email(&conn, &storage_dir, account_id, email, &from_email)
            .map_err(|e| e.to_string())?
    };
    let email = &email;
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE outbox_queue SET status = 'sending' WHERE id = ?1",
            rusqlite::params![outbox_id],
        )
        .map_err(|e| e.to_string())?;
    }

    let raw_message = match smtp_client::send_email(&settings, &from_email, &from_name, email, Some(&message_id)).await {
        Ok(raw) => {
            {
                let conn = db.lock().map_err(|e| e.to_string())?;
                conn.execute(
                    "UPDATE outbox_queue SET status = 'sent' WHERE id = ?1",
                    rusqlite::params![outbox_id],
                )
                .map_err(|e| e.to_string())?;
            }
            // The message is out; its spooled attachment copies are no longer needed.
            smtp_client::remove_spool(&storage_dir, &outbox_id);
            raw
        }
        Err(e) => {
            // {:#} prints the whole anyhow chain (e.g. "SMTP send failed:
            // invalid peer certificate: UnknownIssuer") instead of just the
            // outer context, so the log and the toast name the real cause.
            let detail = format!("{:#}", e);
            log::error!("SMTP send failed for account {}: {}", account_id, detail);
            let outcome = note_send_failure(db, &outbox_id, &detail).await;
            let (transient, err_msg) = match outcome {
                FailureOutcome::Retrying =>
                    (true, format!("Sending delayed, will keep trying: {}", detail)),
                FailureOutcome::Failed =>
                    (false, format!("Couldn't send — kept in the Outbox: {}", detail)),
            };
            events::emit_mail_send_failed(app, account_id, &err_msg, transient, &email.subject, seq);
            return Err(err_msg);
        }
    };

    // SMTP accepted: only now flag the message we replied to as answered. Doing
    // it optimistically at compose time (as the UI did) mislabels a reply that
    // in fact failed as "You replied".
    if let Some(reply_id) = email.reply_to_email_id.as_deref() {
        mark_original_replied(db, app, account_id, reply_id).await;
    }

    // Save to Sent folder via IMAP APPEND. Best-effort: the message has been
    // SUBMITTED — whatever happens below must not leave the send unresolved.
    save_to_sent(&settings, account_id, &raw_message).await;
    list_sent_locally(db, account_id, &from_name, &from_email, &message_id, email);

    // Emitted unconditionally once SMTP has accepted the message. This event
    // is what stops the compose spinner and clears the optimistic Sent
    // placeholder — gating it on the append succeeding (as before) meant an
    // IMAP hiccup here left the UI spinning forever over a mail that had in
    // fact been sent.
    let _ = app.emit("mail:sent", account_id);

    Ok(())
}

/// Push a locally saved draft to the server's Drafts mailbox so it can be
/// picked up from other devices (Outlook-style cross-device drafts).
///
/// APPENDs a fresh copy stamped with a new `<uuid@domain>` Message-ID (written
/// to the local row first, so the sync dedup maps the server copy back onto
/// it), records the new UID, then removes the previous server copy. The local
/// DB is already saved when this runs — a failure here only means the server
/// copy is stale, and the next save retries. Accounts without mail settings
/// (local/demo) are a silent no-op.
pub async fn upload_draft(
    db: &Arc<Mutex<Connection>>,
    account_id: &str,
    email_id: &str,
) -> Result<(), String> {

    let (settings, from_name, from_email, old_mid, draft_json, old_uids) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let login = crate::login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
        let Some(settings) = sync_state::load_mail_settings(&conn, &login).map_err(|e| e.to_string())? else {
            return Ok(());
        };
        let (from_name, from_email, old_mid, draft_json): (String, String, String, String) = conn
            .query_row(
                "SELECT from_name, from_email, COALESCE(message_id, ''), draft_data
                 FROM emails
                 WHERE id = ?1 AND account_id = ?2 AND folder = 'drafts' AND draft_data IS NOT NULL",
                rusqlite::params![email_id, login.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .map_err(|_| "Draft not found".to_string())?;
        let old_uids: Vec<u32> = {
            let mut stmt = conn
                .prepare("SELECT uid FROM imap_uid_map WHERE email_id = ?1 AND folder = 'drafts'")
                .map_err(|e| e.to_string())?;
            let collected: Vec<u32> = stmt
                .query_map(rusqlite::params![email_id], |row| row.get(0))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            collected
        };
        (settings, from_name, from_email, old_mid, draft_json, old_uids)
    };

    // Assemble the outbound form from the stored composer state. Recipients
    // are display strings that may hold half-typed entries — those stay in
    // the local draft but are dropped from the MIME copy. Attachments are
    // local paths; missing files are skipped rather than failing the upload.
    let data: serde_json::Value = serde_json::from_str(&draft_json).map_err(|e| e.to_string())?;
    let field = |k: &str| data.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let attachments: Vec<smtp_client::AttachmentInfo> = data
        .get("attachments")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let name = a.get("name")?.as_str()?.to_string();
                    let path = a.get("path")?.as_str()?.to_string();
                    if std::path::Path::new(&path).exists() {
                        Some(smtp_client::AttachmentInfo { name, path })
                    } else {
                        log::warn!("upload_draft [{}]: attachment missing on disk, skipped: {}", email_id, path);
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let outbound = smtp_client::OutboundEmail {
        to: smtp_client::parse_recipient_list(&field("to")),
        cc: smtp_client::parse_recipient_list(&field("cc")),
        bcc: smtp_client::parse_recipient_list(&field("bcc")),
        subject: field("subject"),
        body_html: field("body"),
        attachments,
        reply_to_email_id: None,
        in_reply_to: String::new(),
        references: String::new(),
    };

    // Fresh Message-ID per save: the previous server copy is replaced, and
    // other devices see the replacement as a new message (their stale row
    // drops off when its UID disappears). Written to the local row BEFORE the
    // APPEND so a sync racing this upload still dedups onto our row.
    let domain = from_email.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let new_mid = format!("<{}@{}>", uuid::Uuid::new_v4(), domain);
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE emails SET message_id = ?1 WHERE id = ?2",
            rusqlite::params![new_mid, email_id],
        )
        .map_err(|e| e.to_string())?;
    }

    let message = smtp_client::build_message(&from_email, &from_name, &outbound, Some(&new_mid))
        .await
        .map_err(|e| e.to_string())?;
    let raw = message.formatted();

    let mut session = imap_client::connect(&settings)
        .await
        .map_err(|e| format!("IMAP connect failed: {}", e))?;

    let result = async {
        let remote_folders = imap_client::list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
        let drafts_folder = match remote_folders.iter().find(|(_, mapped)| mapped == "drafts") {
            Some((name, _)) => name.clone(),
            None => {
                log::info!("upload_draft: no Drafts folder found — creating 'Drafts'");
                if let Err(e) = session.create("Drafts").await {
                    log::error!("Failed to create Drafts folder: {}", e);
                }
                "Drafts".to_string()
            }
        };

        imap_client::append_to_mailbox(&mut session, &drafts_folder, &raw, "(\\Seen \\Draft)")
            .await
            .map_err(|e| e.to_string())?;

        // Learn the appended copy's UID so sync recognizes it as already ours.
        let new_uid = imap_client::find_uid_by_message_id(&mut session, &drafts_folder, &new_mid)
            .await
            .ok()
            .flatten();
        if let Some(uid) = new_uid {
            if let Ok(conn) = db.lock() {
                sync_state::insert_imap_uid(&conn, account_id, "drafts", uid, email_id).ok();
            }
        } else {
            log::warn!("upload_draft [{}]: appended copy's UID not found (sync will dedup by Message-ID)", email_id);
        }

        // Replace semantics: drop the previous server copy (tracked UIDs, plus
        // a Message-ID search in case a UID was never learned).
        let mut stale: Vec<u32> = old_uids.clone();
        if !old_mid.trim().is_empty() && old_mid != new_mid {
            if let Ok(Some(uid)) = imap_client::find_uid_by_message_id(&mut session, &drafts_folder, &old_mid).await {
                if !stale.contains(&uid) {
                    stale.push(uid);
                }
            }
        }
        stale.retain(|u| Some(*u) != new_uid);
        if !stale.is_empty() {
            imap_client::delete_messages(&mut session, &drafts_folder, &stale).await.map_err(|e| format!("{e:#}"))?;
            if let Ok(conn) = db.lock() {
                sync_state::delete_imap_uids(&conn, account_id, "drafts", &stale).ok();
            }
        }

        log::info!(
            "upload_draft [{}]: uploaded to '{}' (uid={:?}, replaced {} old copies)",
            email_id, drafts_folder, new_uid, stale.len()
        );
        Ok::<(), String>(())
    }
    .await;

    let _ = session.logout().await;
    result
}

// ── Reads (used by P2 classification + P4 MCP) ──────────

/// Compact email summary for search results / classification candidates.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailSummary {
    pub id: String,
    pub from_name: String,
    pub from_email: String,
    pub subject: String,
    pub date: String,
    pub folder: String,
    pub snippet: String,
}

/// Full email content for drafting context / MCP get.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailFull {
    pub id: String,
    pub from_name: String,
    pub from_email: String,
    pub subject: String,
    pub preview: String,
    pub body: String,
    pub folder: String,
    pub date: String,
    pub message_id: String,
    pub is_read: bool,
    /// Reply-To header address; empty when the message had none.
    pub reply_to: String,
}

/// Whether `email_id` is within `account_id`'s view — same scope as [`get`],
/// but against an already-held connection, so a caller holding the `db` lock
/// can check without deadlocking on it.
///
/// Guards the mutating operations. They look their row up by id alone, and ids
/// are UUIDs from a shared space: every account on one login draws from the
/// same `emails` table, so an id belonging to a sibling mailbox would otherwise
/// be perfectly usable.
fn is_visible(conn: &Connection, account_id: &str, email_id: &str) -> Result<bool, String> {
    let view = crate::login::view_of(conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();

    let sql = format!(
        "SELECT 1 FROM emails WHERE id = ?1 AND account_id = ?2{}",
        crate::login::mailbox_clause(view.mailbox.as_deref(), 3),
    );
    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&email_id, &login_id];
    if let Some(addr) = view.mailbox.as_ref() {
        params.push(addr);
    }
    Ok(conn
        .query_row(&sql, params.as_slice(), |_| Ok(()))
        .optional()
        .map_err(|e| e.to_string())?
        .is_some())
}

/// Search the emails **visible to an account** by a free-text query over
/// subject/sender/preview/body. Returns up to `limit` most-recent matches.
///
/// Scoped exactly like the account's own message list: the login owns the data,
/// and a mailbox account sees only mail for its address. External agents reach
/// this through MCP, so without the scope a mailbox's agent could read its
/// sibling's mail — and a mailbox account would find nothing at all, since its
/// mail is keyed to the login rather than to it.
pub fn search(
    db: &Arc<Mutex<Connection>>,
    account_id: &str,
    query: &str,
    limit: i64,
) -> Result<Vec<EmailSummary>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let view = crate::login::view_of(&conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();
    let like = format!("%{}%", query.trim());

    let sql = format!(
        "SELECT id, from_name, from_email, subject, date, folder, substr(preview, 1, 200)
         FROM emails
         WHERE account_id = ?1
           AND (subject LIKE ?2 OR from_name LIKE ?2 OR from_email LIKE ?2 OR preview LIKE ?2 OR body LIKE ?2){}
         ORDER BY date DESC
         LIMIT ?3",
        crate::login::mailbox_clause(view.mailbox.as_deref(), 4),
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;

    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&login_id, &like, &limit];
    if let Some(addr) = view.mailbox.as_ref() {
        params.push(addr);
    }
    let rows = stmt.query_map(params.as_slice(), |row| {
        Ok(EmailSummary {
            id: row.get(0)?,
            from_name: row.get(1)?,
            from_email: row.get(2)?,
            subject: row.get(3)?,
            date: row.get(4)?,
            folder: row.get(5)?,
            snippet: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    }).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Load a single email's full content, if it is visible to this account.
///
/// Scoped like [`search`]: `None` for a message that belongs to a sibling
/// mailbox on the same login. Email ids are guessable UUIDs from a shared id
/// space, so this check is what stops an external agent reading across
/// mailboxes by id.
pub fn get(
    db: &Arc<Mutex<Connection>>,
    account_id: &str,
    email_id: &str,
) -> Result<Option<EmailFull>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let view = crate::login::view_of(&conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();

    let sql = format!(
        "SELECT id, from_name, from_email, subject, preview, body, folder, date, COALESCE(message_id,''), is_read,
                COALESCE(reply_to,'')
         FROM emails WHERE id = ?1 AND account_id = ?2{}",
        crate::login::mailbox_clause(view.mailbox.as_deref(), 3),
    );
    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&email_id, &login_id];
    if let Some(addr) = view.mailbox.as_ref() {
        params.push(addr);
    }
    conn.query_row(
        &sql,
        params.as_slice(),
        |row| Ok(EmailFull {
            id: row.get(0)?,
            from_name: row.get(1)?,
            from_email: row.get(2)?,
            subject: row.get(3)?,
            preview: row.get(4)?,
            body: row.get(5)?,
            folder: row.get(6)?,
            date: row.get(7)?,
            message_id: row.get(8)?,
            is_read: row.get::<_, i32>(9)? != 0,
            reply_to: row.get(10)?,
        }),
    ).optional().map_err(|e| e.to_string())
}

// ── Batched message operations ──────────────────────────

/// One message a batch acts on: id, folder, UID of its copy in that folder, Message-ID.
struct BatchRow {
    id: String,
    folder: String,
    uid: Option<u32>,
    message_id: String,
}

fn batch_rows(conn: &Connection, account_id: &str, ids: &[String]) -> Result<Vec<BatchRow>, String> {
    let mut out = Vec::new();
    for id in ids {
        if !is_visible(conn, account_id, id)? {
            continue;
        }
        let (folder, message_id): (String, String) = conn
            .query_row("SELECT folder, COALESCE(message_id, '') FROM emails WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?;
        let uid = conn
            .query_row("SELECT uid FROM imap_uid_map WHERE email_id = ?1 AND folder = ?2", rusqlite::params![id, folder], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        out.push(BatchRow { id: id.clone(), folder, uid, message_id });
    }
    Ok(out)
}

fn settings_of(conn: &Connection, account_id: &str) -> Result<(String, Option<sync_state::MailServerSettings>), String> {
    let login = crate::login::resolve(conn, account_id).map_err(|e| e.to_string())?;
    let settings = sync_state::load_mail_settings(conn, &login).map_err(|e| e.to_string())?;
    Ok((login.to_string(), settings))
}

/// Rows grouped by their folder, in first-seen order.
fn by_folder(rows: Vec<BatchRow>) -> Vec<(String, Vec<BatchRow>)> {
    let mut groups: Vec<(String, Vec<BatchRow>)> = Vec::new();
    for r in rows {
        match groups.iter_mut().find(|(f, _)| *f == r.folder) {
            Some((_, g)) => g.push(r),
            None => groups.push((r.folder.clone(), vec![r])),
        }
    }
    groups
}

/// Move messages to `target`: one IMAP move per source folder, then the local rows. Returns an error naming the
/// refusal when the server refuses; folders moved before the refusal stay moved.
pub async fn move_emails(db: &Arc<Mutex<Connection>>, account_id: &str, ids: &[String], target: &str) -> Result<(), String> {
    let (login, settings, rows) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let (login, settings) = settings_of(&conn, account_id)?;
        let rows: Vec<BatchRow> = batch_rows(&conn, account_id, ids)?.into_iter().filter(|r| r.folder != target).collect();
        (login, settings, rows)
    };
    if rows.is_empty() {
        return Ok(());
    }
    let mut session = None;
    let mut remote: Vec<(String, String)> = Vec::new();
    for (folder, group) in by_folder(rows) {
        let uids: Vec<u32> = group.iter().filter_map(|r| r.uid).collect();
        let mut landed = Vec::new();
        if let (false, Some(settings)) = (uids.is_empty(), settings.as_ref()) {
            if session.is_none() {
                let mut s = imap_client::connect(settings).await.map_err(|e| format!("{e:#}"))?;
                remote = imap_client::list_folders(&mut s, &settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
                session = Some(s);
            }
            let name_of = |local: &str| remote.iter().find(|(_, l)| l == local).map(|(n, _)| n.clone());
            let (Some(from), Some(to)) = (name_of(&folder), name_of(target)) else {
                return Err(format!("no server folder for {folder} or {target}"));
            };
            let s = session.as_mut().expect("connected above");
            landed = match imap_client::move_messages(s, &from, &to, &uids).await {
                Ok(l) => l,
                Err(e) => {
                    let _ = s.logout().await;
                    return Err(format!("{e:#}"));
                }
            };
        }
        let conn = db.lock().map_err(|e| e.to_string())?;
        for r in &group {
            conn.execute("UPDATE emails SET folder = ?1 WHERE id = ?2", rusqlite::params![target, r.id]).map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1 AND folder = ?2", rusqlite::params![r.id, folder]).ok();
            if r.uid.is_none() || r.message_id.is_empty() {
                continue;
            }
            if let Some(i) = landed.iter().position(|(_, m)| *m == r.message_id) {
                let (uid, _) = landed.remove(i);
                sync_state::insert_imap_uid(&conn, &login, target, uid, &r.id).ok();
            }
        }
    }
    if let Some(mut s) = session {
        let _ = s.logout().await;
    }
    Ok(())
}

/// The two servers of a move between accounts.
trait Transfer {
    /// Store one message in the target; Ok only once the target has confirmed it.
    async fn store(&mut self, uid: u32) -> Result<(), String>;
    /// Remove messages from the source for good.
    async fn remove(&mut self, uids: &[u32]) -> Result<(), String>;
}

/// Store each message in the target, then remove from the source only those the target took; the first
/// refusal ends the run. Returns the UIDs removed and the refusal.
async fn transfer(t: &mut impl Transfer, uids: &[u32]) -> (Vec<u32>, Result<(), String>) {
    let mut stored = Vec::new();
    let mut outcome = Ok(());
    for &uid in uids {
        match t.store(uid).await {
            Ok(()) => stored.push(uid),
            Err(e) => {
                outcome = Err(e);
                break;
            }
        }
    }
    if !stored.is_empty() {
        if let Err(e) = t.remove(&stored).await {
            return (Vec::new(), Err(e));
        }
    }
    (stored, outcome)
}

struct ImapTransfer {
    from: imap_client::ImapSession,
    from_folder: String,
    to: imap_client::ImapSession,
    to_folder: String,
}

impl Transfer for ImapTransfer {
    async fn store(&mut self, uid: u32) -> Result<(), String> {
        let (raw, flags, date) = imap_client::fetch_for_copy(&mut self.from, &self.from_folder, uid).await.map_err(|e| format!("{e:#}"))?;
        self.to.append(&self.to_folder, Some(&flags), date.as_deref(), raw).await.map_err(|e| format!("{e:#}"))
    }

    async fn remove(&mut self, uids: &[u32]) -> Result<(), String> {
        imap_client::delete_messages(&mut self.from, &self.from_folder, uids).await.map_err(|e| format!("{e:#}"))
    }
}

/// Move messages to a folder of another account. Each message, raw with its flags and date, is stored in the
/// target first and removed from the source only once the target has it; the target's copy arrives with its
/// next sync. Accounts on one login move as within one account.
pub async fn move_to_account(db: &Arc<Mutex<Connection>>, account_id: &str, ids: &[String], target_account: &str, target: &str) -> Result<(), String> {
    let (login, settings, target_login, target_settings, rows) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let (login, settings) = settings_of(&conn, account_id)?;
        let (target_login, target_settings) = settings_of(&conn, target_account)?;
        (login, settings, target_login, target_settings, batch_rows(&conn, account_id, ids)?)
    };
    if login == target_login {
        return move_emails(db, account_id, ids, target).await;
    }
    if rows.is_empty() {
        return Ok(());
    }
    if rows.iter().any(|r| r.uid.is_none()) {
        return Err("a message is not on the server yet".to_string());
    }
    let (Some(settings), Some(target_settings)) = (settings, target_settings) else {
        return Err("no mail server settings".to_string());
    };
    let mut from = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let from_remote = imap_client::list_folders(&mut from, &settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
    let mut to = imap_client::connect(&target_settings).await.map_err(|e| format!("{e:#}"))?;
    let to_remote = imap_client::list_folders(&mut to, &target_settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
    let Some(to_folder) = to_remote.iter().find(|(_, l)| l == target).map(|(n, _)| n.clone()) else {
        return Err(format!("no server folder for {target}"));
    };
    let mut t = ImapTransfer { from, from_folder: String::new(), to, to_folder };
    let mut result = Ok(());
    for (folder, group) in by_folder(rows) {
        let Some(name) = from_remote.iter().find(|(_, l)| *l == folder).map(|(n, _)| n.clone()) else {
            result = Err(format!("no server folder for {folder}"));
            break;
        };
        t.from_folder = name;
        let uids: Vec<u32> = group.iter().filter_map(|r| r.uid).collect();
        let (removed, outcome) = transfer(&mut t, &uids).await;
        let conn = db.lock().map_err(|e| e.to_string())?;
        for r in group.iter().filter(|r| r.uid.is_some_and(|u| removed.contains(&u))) {
            conn.execute("DELETE FROM email_recipients WHERE email_id = ?1", [&r.id]).ok();
            conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1", [&r.id]).ok();
            conn.execute("DELETE FROM emails WHERE id = ?1 AND account_id = ?2", rusqlite::params![r.id, login]).map_err(|e| e.to_string())?;
        }
        drop(conn);
        if outcome.is_err() {
            result = outcome;
            break;
        }
    }
    let _ = t.from.logout().await;
    let _ = t.to.logout().await;
    result
}

/// Whether a delete removes messages for good. Only a confirmed request does: an unconfirmed one moves what is not
/// yet in Deleted there and leaves what already is, so a list that has not yet seen a message reach Deleted never
/// turns an ordinary delete into a refusal.
pub fn goes_for_good(folders: &[&str], permanent: bool, confirmed: bool) -> bool {
    confirmed && (permanent || folders.contains(&"deleted"))
}

/// Delete messages: to Deleted, or for good with `confirmed`. A permanent request without `confirmed` is refused.
pub async fn delete_emails(db: &Arc<Mutex<Connection>>, account_id: &str, ids: &[String], permanent: bool, confirmed: bool) -> Result<(), String> {
    if permanent && !confirmed {
        return Err("permanent deletion needs confirmation".to_string());
    }
    let (login, settings, rows) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let (login, settings) = settings_of(&conn, account_id)?;
        (login, settings, batch_rows(&conn, account_id, ids)?)
    };
    let folders: Vec<&str> = rows.iter().map(|r| r.folder.as_str()).collect();
    if !goes_for_good(&folders, permanent, confirmed) {
        return move_emails(db, account_id, ids, "deleted").await;
    }
    let mut session = None;
    let mut remote: Vec<(String, String)> = Vec::new();
    for (folder, group) in by_folder(rows) {
        let uids: Vec<u32> = group.iter().filter_map(|r| r.uid).collect();
        if let (false, Some(settings)) = (uids.is_empty(), settings.as_ref()) {
            if session.is_none() {
                let mut s = imap_client::connect(settings).await.map_err(|e| format!("{e:#}"))?;
                remote = imap_client::list_folders(&mut s, &settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
                session = Some(s);
            }
            let Some(name) = remote.iter().find(|(_, l)| *l == folder).map(|(n, _)| n.clone()) else {
                return Err(format!("no server folder for {folder}"));
            };
            let s = session.as_mut().expect("connected above");
            if let Err(e) = imap_client::delete_messages(s, &name, &uids).await {
                let _ = s.logout().await;
                return Err(format!("{e:#}"));
            }
        }
        let conn = db.lock().map_err(|e| e.to_string())?;
        for r in &group {
            conn.execute("DELETE FROM email_recipients WHERE email_id = ?1", [&r.id]).ok();
            conn.execute("DELETE FROM imap_uid_map WHERE email_id = ?1", [&r.id]).ok();
            conn.execute("DELETE FROM emails WHERE id = ?1 AND account_id = ?2", rusqlite::params![r.id, login]).map_err(|e| e.to_string())?;
        }
    }
    if let Some(mut s) = session {
        let _ = s.logout().await;
    }
    Ok(())
}

/// Mark messages read or unread: one STORE of \Seen per folder, then the local rows.
pub async fn set_read_many(db: &Arc<Mutex<Connection>>, account_id: &str, ids: &[String], read: bool) -> Result<(), String> {
    let (settings, rows) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let (_, settings) = settings_of(&conn, account_id)?;
        (settings, batch_rows(&conn, account_id, ids)?)
    };
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        for r in &rows {
            conn.execute("UPDATE emails SET is_read = ?1 WHERE id = ?2", rusqlite::params![read as i32, r.id]).map_err(|e| e.to_string())?;
        }
    }
    let Some(settings) = settings else { return Ok(()) };
    let groups: Vec<(String, Vec<u32>)> = by_folder(rows)
        .into_iter()
        .map(|(f, g)| (f, g.iter().filter_map(|r| r.uid).collect::<Vec<u32>>()))
        .filter(|(_, u)| !u.is_empty())
        .collect();
    if groups.is_empty() {
        return Ok(());
    }
    let mut s = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let remote = imap_client::list_folders(&mut s, &settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
    let flags = [async_imap::types::Flag::Seen];
    let mut result = Ok(());
    for (folder, uids) in groups {
        let Some(name) = remote.iter().find(|(_, l)| *l == folder).map(|(n, _)| n.clone()) else { continue };
        let r = if read {
            imap_client::set_flags(&mut s, &name, &uids, &flags).await
        } else {
            imap_client::remove_flags(&mut s, &name, &uids, &flags).await
        };
        if let Err(e) = r {
            result = Err(format!("{e:#}"));
            break;
        }
    }
    let _ = s.logout().await;
    result
}

/// Every message in one folder marked read (subfolders not included): the local rows at once, then
/// the server's unseen set in one command. When the server refuses, the local rows go back to unread.
pub async fn mark_folder_read(db: &Arc<Mutex<Connection>>, account_id: &str, folder: &str) -> Result<(), String> {
    if folder == "outbox" {
        return Ok(());
    }
    let (settings, ids) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let (login, settings) = settings_of(&conn, account_id)?;
        let mut stmt = conn
            .prepare("SELECT id FROM emails WHERE account_id = ?1 AND folder = ?2 AND is_read = 0")
            .map_err(|e| e.to_string())?;
        let ids: Vec<String> = stmt
            .query_map(rusqlite::params![login, folder], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        for id in &ids {
            conn.execute("UPDATE emails SET is_read = 1 WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
        }
        (settings, ids)
    };
    let Some(settings) = settings else { return Ok(()) };
    let outcome: Result<(), String> = async {
        let mut s = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
        let remote = imap_client::list_folders(&mut s, &settings.folder_roles).await.map_err(|e| format!("{e:#}"))?;
        let r = match remote.iter().find(|(_, l)| l == folder) {
            Some((name, _)) => imap_client::mark_folder_seen(&mut s, name).await.map_err(|e| format!("{e:#}")),
            None => Err(format!("folder {folder} not found on the server")),
        };
        let _ = s.logout().await;
        r
    }
    .await;
    if outcome.is_err() {
        if let Ok(conn) = db.lock() {
            for id in &ids {
                let _ = conn.execute("UPDATE emails SET is_read = 0 WHERE id = ?1", [id]);
            }
        }
    }
    outcome
}

#[cfg(test)]
mod batch_tests {
    /// Only a confirmed delete removes mail for good; an unconfirmed one reaching mail already in Deleted moves the rest.
    #[test]
    fn only_a_confirmed_delete_goes_for_good() {
        assert!(!super::goes_for_good(&["inbox", "deleted"], false, false));
        assert!(super::goes_for_good(&["inbox", "deleted"], false, true));
        assert!(super::goes_for_good(&["inbox"], true, true));
        assert!(!super::goes_for_good(&["inbox", "junk"], false, true));
    }

    struct Fake {
        refuse: u32,
        stored: Vec<u32>,
        removed: Vec<u32>,
    }

    impl super::Transfer for Fake {
        async fn store(&mut self, uid: u32) -> Result<(), String> {
            if uid == self.refuse {
                return Err("refused".to_string());
            }
            self.stored.push(uid);
            Ok(())
        }
        async fn remove(&mut self, uids: &[u32]) -> Result<(), String> {
            self.removed.extend_from_slice(uids);
            Ok(())
        }
    }

    /// A move between accounts removes from the source only what the target has stored.
    #[tokio::test]
    async fn a_move_between_accounts_removes_only_what_the_target_stored() {
        let mut f = Fake { refuse: 2, stored: vec![], removed: vec![] };
        let (removed, outcome) = super::transfer(&mut f, &[1, 2, 3]).await;
        assert!(outcome.is_err());
        assert_eq!((removed, f.stored, f.removed), (vec![1], vec![1], vec![1]));
        let mut f = Fake { refuse: 1, stored: vec![], removed: vec![] };
        let (removed, outcome) = super::transfer(&mut f, &[1, 2]).await;
        assert!(outcome.is_err() && removed.is_empty() && f.removed.is_empty());
    }
}
