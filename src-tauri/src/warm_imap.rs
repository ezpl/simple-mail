//! One ready, logged-in IMAP connection per mailbox login for opening messages
//! and attachments, so an open costs a SELECT and a FETCH instead of a full
//! TCP, TLS, LOGIN, ID and LIST sequence.
//!
//! - The connection is parked after an open, or handed over by a finished sync
//!   pass; nothing connects at start-up.
//! - An open takes the parked connection out of the pool. A second open while
//!   the first holds it connects afresh, so no open waits behind another fetch;
//!   the spare is logged out when it comes back to a full slot.
//! - A connection unused past `IDLE_LIMIT`, older than `MAX_AGE` (OAuth access
//!   tokens expire), or logged in with settings that have since changed
//!   (password, server, folder choices) is closed instead of used.
//! - After `PROBE_AFTER` without server traffic (sleep, a network change) a NOOP
//!   with a short timeout checks the connection before it is used.
//! - A failure on a reused connection is retried once on a new connection.
//! - A server that refuses a connection for a connection limit gets the parked
//!   connection back and no parking for `REFUSED_PAUSE`; opens then connect per
//!   open, one connection each.
//! - Removing an account and quitting close the parked connection.

use crate::imap_client::{self, ImapSession};
use crate::sync_state::MailServerSettings;
use anyhow::Result;
use futures::future::BoxFuture;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex, Once};
use std::time::{Duration, Instant, SystemTime};

const IDLE_LIMIT: Duration = Duration::from_secs(10 * 60);
const MAX_AGE: Duration = Duration::from_secs(45 * 60);
const PROBE_AFTER: Duration = Duration::from_secs(60);
const KEEPALIVE_EVERY: Duration = Duration::from_secs(4 * 60);
const SHORT_TIMEOUT: Duration = Duration::from_secs(5);
const REFUSED_PAUSE: Duration = Duration::from_secs(30 * 60);
const KEEPER_TICK: Duration = Duration::from_secs(60);

type Folders = Vec<(String, String)>;

struct Parked {
    session: ImapSession,
    fingerprint: u64,
    folders: Option<Folders>,
    opened: SystemTime,
    /// Last open served; drives the idle limit.
    last_used: SystemTime,
    /// Last exchange known to have worked; drives the probe and keepalive.
    last_seen: SystemTime,
}

#[derive(Default)]
struct Slot {
    parked: Option<Parked>,
    refused_until: Option<SystemTime>,
}

static POOL: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);
static KEEPER: Once = Once::new();

fn key(s: &MailServerSettings) -> String {
    format!("{}:{}:{}", s.incoming_server.to_ascii_lowercase(), s.incoming_port, s.incoming_username.to_ascii_lowercase())
}

/// Everything a login and the folder mapping depend on; a change closes the parked connection.
fn fingerprint(s: &MailServerSettings) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&s.incoming_server, s.incoming_port, &s.incoming_username, &s.incoming_password, &s.incoming_security, &s.folder_roles).hash(&mut h);
    h.finish()
}

/// Wall-clock time since `t`; a clock that went backwards counts as long ago.
fn since(now: SystemTime, t: SystemTime) -> Duration {
    now.duration_since(t).unwrap_or(Duration::MAX)
}

#[derive(Debug, PartialEq)]
enum Reuse {
    Discard,
    Probe,
    Direct,
}

fn reuse_of(p_fp: u64, opened: SystemTime, last_used: SystemTime, last_seen: SystemTime, fp: u64, now: SystemTime) -> Reuse {
    if p_fp != fp || since(now, opened) >= MAX_AGE || since(now, last_used) >= IDLE_LIMIT {
        Reuse::Discard
    } else if since(now, last_seen) >= PROBE_AFTER {
        Reuse::Probe
    } else {
        Reuse::Direct
    }
}

fn may_park(refused_until: Option<SystemTime>, now: SystemTime) -> bool {
    refused_until.is_none_or(|t| now >= t)
}

/// Does a connect failure read as the server's per-user connection limit?
pub(crate) fn is_connection_limit(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "too many",
        "maximum number of connections",
        "connection limit",
        "connections exceeded",
        "max_userip_connections",
        "simultaneous connections",
        "[limit]",
        "[unavailable]",
        "connection-limit stall",
    ]
    .iter()
    .any(|n| t.contains(n))
}

/// A connection out of the pool for one open.
struct Lease {
    session: ImapSession,
    folders: Option<Folders>,
    opened: SystemTime,
    warm: bool,
}

fn logout_later(mut session: ImapSession) {
    tauri::async_runtime::spawn(async move {
        let _ = tokio::time::timeout(SHORT_TIMEOUT, session.logout()).await;
    });
}

async fn take_warm(settings: &MailServerSettings) -> Option<Lease> {
    let parked = POOL.lock().ok()?.get_mut(&key(settings))?.parked.take()?;
    let lease = Lease { session: parked.session, folders: parked.folders, opened: parked.opened, warm: true };
    match reuse_of(parked.fingerprint, parked.opened, parked.last_used, parked.last_seen, fingerprint(settings), SystemTime::now()) {
        Reuse::Discard => {
            logout_later(lease.session);
            None
        }
        Reuse::Direct => Some(lease),
        Reuse::Probe => {
            let mut lease = lease;
            match tokio::time::timeout(SHORT_TIMEOUT, lease.session.noop()).await {
                Ok(Ok(())) => Some(lease),
                _ => {
                    log::info!("Ready IMAP connection did not answer; opening a new one");
                    None
                }
            }
        }
    }
}

async fn fresh(settings: &MailServerSettings) -> Result<Lease> {
    let session = imap_client::connect(settings).await?;
    Ok(Lease { session, folders: None, opened: SystemTime::now(), warm: false })
}

fn park(settings: &MailServerSettings, lease: Lease) {
    let now = SystemTime::now();
    let mut pool = match POOL.lock() {
        Ok(p) => p,
        Err(_) => return logout_later(lease.session),
    };
    let slot = pool.entry(key(settings)).or_default();
    if slot.parked.is_some() || !may_park(slot.refused_until, now) {
        drop(pool);
        return logout_later(lease.session);
    }
    slot.parked = Some(Parked {
        session: lease.session,
        fingerprint: fingerprint(settings),
        folders: lease.folders,
        opened: lease.opened,
        last_used: now,
        last_seen: now,
    });
    drop(pool);
    KEEPER.call_once(|| {
        tauri::async_runtime::spawn(keeper());
    });
}

/// Hand a finished sync pass's connection and folder list to the pool instead of logging out.
pub fn park_session(settings: &MailServerSettings, session: ImapSession, folders: Folders) {
    park(settings, Lease { session, folders: Some(folders), opened: SystemTime::now(), warm: true });
}

/// Called when a connect for this login failed. On a connection-limit refusal
/// the parked connection is logged out and parking pauses; true when a
/// connection was freed, so one more connect is worth trying.
pub async fn release_for_limit(settings: &MailServerSettings, error_text: &str) -> bool {
    if !is_connection_limit(error_text) {
        return false;
    }
    let freed = POOL.lock().ok().and_then(|mut pool| {
        let slot = pool.entry(key(settings)).or_default();
        slot.refused_until = Some(SystemTime::now() + REFUSED_PAUSE);
        slot.parked.take()
    });
    log::warn!("IMAP server refused a connection for its connection limit; ready connection paused for {} min", REFUSED_PAUSE.as_secs() / 60);
    match freed {
        Some(mut p) => {
            let _ = tokio::time::timeout(SHORT_TIMEOUT, p.session.logout()).await;
            true
        }
        None => false,
    }
}

/// Close the parked connection for these settings (account removed).
pub fn close(settings: &MailServerSettings) {
    let parked = POOL.lock().ok().and_then(|mut p| p.remove(&key(settings))).and_then(|s| s.parked);
    if let Some(p) = parked {
        logout_later(p.session);
    }
}

/// Drop every parked connection (app exit); the sockets close with them.
pub fn close_all() {
    if let Ok(mut p) = POOL.lock() {
        p.clear();
    }
}

/// Close idle connections and keep the rest alive with NOOP.
async fn keeper() {
    loop {
        tokio::time::sleep(KEEPER_TICK).await;
        let now = SystemTime::now();
        let due: Vec<(String, Parked)> = match POOL.lock() {
            Ok(mut pool) => pool
                .iter_mut()
                .filter(|(_, s)| s.parked.as_ref().is_some_and(|p| {
                    since(now, p.last_used) >= IDLE_LIMIT || since(now, p.opened) >= MAX_AGE || since(now, p.last_seen) >= KEEPALIVE_EVERY
                }))
                .filter_map(|(k, s)| s.parked.take().map(|p| (k.clone(), p)))
                .collect(),
            Err(_) => return,
        };
        for (k, mut p) in due {
            if since(now, p.last_used) >= IDLE_LIMIT || since(now, p.opened) >= MAX_AGE {
                let _ = tokio::time::timeout(SHORT_TIMEOUT, p.session.logout()).await;
                continue;
            }
            if !matches!(tokio::time::timeout(SHORT_TIMEOUT, p.session.noop()).await, Ok(Ok(()))) {
                continue;
            }
            p.last_seen = SystemTime::now();
            let back = POOL.lock().ok().and_then(|mut pool| {
                let slot = pool.get_mut(&k)?;
                if slot.parked.is_none() {
                    slot.parked = Some(p);
                    None
                } else {
                    Some(p)
                }
            });
            if let Some(mut p) = back {
                let _ = tokio::time::timeout(SHORT_TIMEOUT, p.session.logout()).await;
            }
        }
    }
}

/// The operation an open runs: the session and the server name of the message's folder.
pub type Op<'a, T> = BoxFuture<'a, Result<T>>;

async fn attempt<T, F>(lease: &mut Lease, settings: &MailServerSettings, folder: &str, op: &F, list_ms: &mut u128) -> Result<T>
where
    F: for<'a> Fn(&'a mut ImapSession, String) -> Op<'a, T>,
{
    if lease.folders.is_none() {
        let t = Instant::now();
        lease.folders = Some(imap_client::list_folders(&mut lease.session, &settings.folder_roles).await?);
        *list_ms += t.elapsed().as_millis();
    }
    let name = lease.folders.as_deref().unwrap_or_default().iter()
        .find(|(_, mapped)| mapped == folder)
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| folder.to_string());
    op(&mut lease.session, name).await
}

/// Run `op` on the ready connection, or a new one, against `folder` (the local
/// folder id). `what` names the operation in the timing log.
pub async fn run<T, F>(settings: &MailServerSettings, folder: &str, what: &str, op: F) -> Result<T>
where
    F: for<'a> Fn(&'a mut ImapSession, String) -> Op<'a, T>,
{
    let start = Instant::now();
    let mut list_ms = 0;
    let (mut lease, mut how) = match take_warm(settings).await {
        Some(l) => (l, "ready"),
        None => (fresh(settings).await?, "new"),
    };
    let connect_ms = start.elapsed().as_millis();
    let mut result = attempt(&mut lease, settings, folder, &op, &mut list_ms).await;
    if let Err(e) = &result {
        if lease.warm {
            log::info!("{}: ready connection failed ({:#}); retrying once on a new connection", what, e);
            lease = fresh(settings).await?;
            how = "ready, then new";
            result = attempt(&mut lease, settings, folder, &op, &mut list_ms).await;
        }
    }
    let total = start.elapsed().as_millis();
    log::info!(
        "{}: {} ms on a {} connection (connect {} ms, folder list {} ms, fetch {} ms){}",
        what, total, how, connect_ms, list_ms, total.saturating_sub(connect_ms + list_ms),
        if result.is_ok() { "" } else { ", failed" }
    );
    if result.is_ok() {
        park(settings, lease);
    } else {
        logout_later(lease.session);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + secs)
    }

    #[test]
    fn reuse_follows_settings_age_and_idle_time() {
        let t0 = at(0);
        assert_eq!(reuse_of(1, t0, t0, t0, 1, at(10)), Reuse::Direct);
        assert_eq!(reuse_of(1, t0, t0, t0, 2, at(10)), Reuse::Discard, "a changed password must not reuse the old login");
        assert_eq!(reuse_of(1, t0, t0, t0, 1, at(90)), Reuse::Probe, "a quiet connection is checked before use");
        assert_eq!(reuse_of(1, t0, t0, t0, 1, at(11 * 60)), Reuse::Discard, "past the idle limit");
        assert_eq!(reuse_of(1, t0, at(44 * 60), at(44 * 60), 1, at(46 * 60)), Reuse::Discard, "past the maximum age");
        assert_eq!(reuse_of(1, at(10), at(10), at(10), 1, at(0)), Reuse::Discard, "a clock that went back");
    }

    #[test]
    fn connection_limit_refusals_pause_parking() {
        assert!(is_connection_limit("BYE [UNAVAILABLE] Too many simultaneous connections"));
        assert!(is_connection_limit("Maximum number of connections from user+IP exceeded (mail_max_userip_connections=10)"));
        assert!(!is_connection_limit("rejected the credentials: AUTHENTICATIONFAILED Invalid credentials"));
        assert!(!may_park(Some(at(100)), at(50)));
        assert!(may_park(Some(at(100)), at(100)));
        assert!(may_park(None, at(0)));
    }
}
