//! New mail in the Inbox within a second of reaching the server: one long-lived
//! IMAP IDLE (RFC 2177) session per login, watching its Inbox. On a server
//! update it emits `mail:inbox-changed` with the account id that asked for the
//! watch; the frontend syncs that Inbox. The periodic sync stays for every other
//! folder.
//!
//! - One watcher per login, held in `AppState::inbox_watchers`; asking again is
//!   a no-op while one runs.
//! - Runs only while the login's inbox push setting is on and its server
//!   advertises IDLE; asking while either is off stops a running watcher.
//! - A dropped connection reconnects after a pause that doubles from 30 s to
//!   5 min and resets once a connection holds.
//! - The watcher ends when the login has no mail settings any more (account
//!   removed) or its token is cancelled.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

use crate::{imap_client, login, sync_state};

/// How long one IDLE lasts before it is renewed. Under the 29 minutes RFC 2177
/// allows; short enough that a connection dropped without a word (sleep, a
/// network change) is noticed and replaced within this time.
const IDLE_RENEW: Duration = Duration::from_secs(10 * 60);
const FIRST_RETRY: Duration = Duration::from_secs(30);
const LAST_RETRY: Duration = Duration::from_secs(5 * 60);
/// How long a wake waits for a running sync of the same login to finish.
const SYNC_WAIT_LIMIT: Duration = Duration::from_secs(120);

pub const INBOX_CHANGED: &str = "mail:inbox-changed";

/// Bring the watcher of `account_id`'s login in line with its settings: one runs
/// while inbox push is on and the server supports IDLE, none otherwise.
pub fn watch(app: &AppHandle, account_id: &str) -> Result<(), String> {
    let state = app.state::<crate::AppState>();
    let (login_id, wanted) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let login = login::resolve(&conn, account_id).map_err(|e| e.to_string())?;
        let wanted = sync_state::load_mail_settings(&conn, &login)
            .map_err(|e| e.to_string())?
            .is_some_and(|s| s.inbox_push && s.idle_supported);
        (login.as_str().to_string(), wanted)
    };
    let cancel = {
        let mut watchers = state.inbox_watchers.lock().map_err(|e| e.to_string())?;
        if !wanted {
            if let Some(token) = watchers.remove(&login_id) { token.cancel(); }
            return Ok(());
        }
        if watchers.get(&login_id).is_some_and(|t| !t.is_cancelled()) {
            return Ok(());
        }
        let token = CancellationToken::new();
        watchers.insert(login_id.clone(), token.clone());
        token
    };
    let (app, db, account_id) = (app.clone(), state.db.clone(), account_id.to_string());
    tauri::async_runtime::spawn(async move {
        log::info!("inbox_idle [{}] started", login_id);
        run(&app, &db, &login_id, &account_id, &cancel).await;
        cancel.cancel();
        log::info!("inbox_idle [{}] stopped", login_id);
    });
    Ok(())
}

async fn run(app: &AppHandle, db: &Arc<Mutex<Connection>>, login_id: &str, account_id: &str, cancel: &CancellationToken) {
    let mut retry = FIRST_RETRY;
    loop {
        let settings = {
            let Ok(conn) = db.lock() else { return };
            match sync_state::load_mail_settings(&conn, &login::LoginId::new_unchecked(login_id)) {
                Ok(Some(s)) => s,
                _ => return,
            }
        };
        let outcome = tokio::select! {
            _ = cancel.cancelled() => return,
            r = watch_session(app, &settings, login_id, account_id, &mut retry) => r,
        };
        if let Err(e) = outcome {
            log::warn!("inbox_idle [{}]: {:#}; retrying in {} s", login_id, e, retry.as_secs());
        }
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tokio::time::sleep(retry) => {}
        }
        retry = (retry * 2).min(LAST_RETRY);
    }
}

/// One connection's life: IDLE on the Inbox, renewed until the connection fails.
async fn watch_session(
    app: &AppHandle,
    settings: &sync_state::MailServerSettings,
    login_id: &str,
    account_id: &str,
    retry: &mut Duration,
) -> anyhow::Result<()> {
    let mut session = imap_client::connect(settings).await?;
    let inbox = imap_client::list_folders(&mut session, &settings.folder_roles).await?
        .into_iter()
        .find(|(_, mapped)| mapped == "inbox")
        .map(|(name, _)| name)
        .unwrap_or_else(|| "INBOX".to_string());
    loop {
        let (next, woke) = imap_client::idle_wait(session, &inbox, IDLE_RENEW).await?;
        session = next;
        *retry = FIRST_RETRY;
        if woke {
            wait_for_running_sync(app, login_id).await;
            let _ = app.emit(INBOX_CHANGED, account_id);
        }
    }
}

/// A sync already running for this login would skip the Inbox sync the wake
/// asks for, so the wake is held until that sync ends.
async fn wait_for_running_sync(app: &AppHandle, login_id: &str) {
    let state = app.state::<crate::AppState>();
    let started = std::time::Instant::now();
    while started.elapsed() < SYNC_WAIT_LIMIT {
        let busy = state.syncing_logins.lock().map(|s| s.contains(login_id)).unwrap_or(false);
        if !busy { return; }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
