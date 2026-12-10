//! imap_client.rs — Efficient IMAP4 sync engine.
//!
//! Design goals:
//!   • Envelope-only initial fetch (subject, from, date, flags) — body fetched on demand
//!   • UID-based delta sync: only fetch UIDs > UIDNEXT from last sync
//!   • CONDSTORE (HIGHESTMODSEQ) for flag changes without full re-scan
//!   • IDLE support for real-time push notifications
//!   • Paged fetches in chunks of 100 to avoid memory spikes on huge mailboxes
//!   • Multi-device safe: detects UID validity changes and does full re-sync

use anyhow::{Result, Context, bail};
use async_imap::types::{Fetch, Flag};
use async_native_tls::TlsConnector;
use base64::Engine;
use chrono::DateTime;
use futures::{AsyncRead, AsyncWrite, TryStreamExt};
use std::collections::HashSet;
use std::fmt::Debug;
use tokio::net::TcpStream;
use tokio_util::compat::TokioAsyncReadCompatExt;

use crate::sync_state::{ImapFolderState, MailServerSettings};

/// Envelope data extracted from IMAP FETCH — lightweight, no body.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvelopeInfo {
    pub uid: u32,
    pub from_name: String,
    pub from_email: String,
    /// Address the server actually delivered this message to, from
    /// `Delivered-To` / `X-Original-To` / `X-Envelope-To`. Empty when the
    /// server sends none of them.
    ///
    /// This is the only signal that identifies the recipient of a **BCC'd** or
    /// alias-forwarded message, which names the address in no other header —
    /// so it is what lets several mailboxes share one login and still split
    /// their mail correctly.
    pub delivered_to: String,
    pub to_list: Vec<(String, String)>, // (name, email)
    pub cc_list: Vec<(String, String)>, // (name, email)
    pub reply_to: String,
    pub message_id: String,
    /// `<id>` of the message this one answers; empty when absent.
    pub in_reply_to: String,
    /// The References chain as space-separated `<id>` tokens, oldest first.
    pub references: String,
    /// Microsoft's Thread-Index header as sent (base64); empty when absent.
    pub thread_index: String,
    /// List-Unsubscribe targets (RFC 2369) as sent, whitespace removed; empty when absent.
    pub list_unsubscribe: String,
    /// List-Unsubscribe-Post names One-Click (RFC 8058).
    pub list_unsubscribe_post: bool,
    pub subject: String,
    pub date: String,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_replied: bool,
    /// The $Completed keyword: the flag of a message marked complete.
    pub is_completed: bool,
    pub has_attachment: bool,
    pub preview: String,
    #[serde(skip)]
    pub body: String,
    /// Parsed Authentication-Results: "spf=pass dkim=pass dmarc=pass" etc.
    pub auth_results: String,
    /// The message's full header block, verbatim — the evidence the spam,
    /// phishing and replyability judgments read (Received chain, Return-Path,
    /// List-*, Auto-Submitted, …). Filled only where the whole message is
    /// fetched; empty otherwise.
    #[serde(skip)]
    pub raw_headers: String,
    /// The emoji when this message is a reaction to the one in `in_reply_to`
    /// (see [`extract_reaction`]); empty otherwise. Filled only where the whole
    /// message is fetched.
    #[serde(skip)]
    pub reaction: String,
    /// Gmail labels (X-GM-LABELS) including internal markers like \Inbox or
    /// CATEGORY_PERSONAL. Empty for non-Gmail servers. Display-side strips the
    /// internal markers; storage keeps them so the Priority mapper can read
    /// them without a second round trip.
    pub labels: Vec<String>,
    /// Per-attachment metadata extracted during body fetch.
    #[serde(skip)]
    pub attachments: Vec<AttachmentMeta>,
}

/// Result of a sync operation.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub new_emails: Vec<EnvelopeInfo>,
    pub deleted_uids: Vec<u32>,
    pub flag_changes: Vec<(u32, bool, bool, bool, bool)>, // (uid, is_read, is_starred, is_replied, is_completed)
    pub full_resync: bool,
    #[serde(skip)]
    pub new_state: ImapFolderState,
}

// ── Connection ──────────────────────────────────────────

pub(crate) trait ImapTransport: AsyncRead + AsyncWrite + Unpin + Send + Debug {}

impl<T> ImapTransport for T where T: AsyncRead + AsyncWrite + Unpin + Send + Debug {}

pub(crate) type ImapSession = async_imap::Session<Box<dyn ImapTransport>>;

/// Connect and authenticate to the IMAP server, returning a live session.
///
/// Bounded: a server that accepts TCP but stalls the greeting/TLS/LOGIN
/// (typical when a per-user connection cap is hit) must fail loudly instead of
/// hanging its caller forever. Every connect in the app funnels through here —
/// sync, Sent-folder append, outbox reconcile, offline download — so this is
/// the one choke point that keeps them all cancellable.
///
/// Retried, but only for transport failures that a cold start explains:
/// launching right after boot races protonmail-bridge binding 127.0.0.1:1143
/// (connection refused) and wifi association giving resolved a usable uplink
/// (temporary failure in name resolution). Both clear on their own within
/// seconds, so surfacing them as a hard sync error just trains the user to
/// re-sync by hand. Nothing else is retried — a refused login, a bad TLS cert
/// or a stalled greeting is a real fault and repeating it only delays the
/// message that says so.
pub async fn connect(settings: &MailServerSettings) -> Result<ImapSession> {
    // 1+2+4+8 = 15s of patience, front-loaded. Each retried failure returns
    // immediately (refused/NXDOMAIN never stall), so this is wall-clock cost
    // only when the wait is the actual fix.
    const BACKOFF_MS: [u64; 4] = [1000, 2000, 4000, 8000];

    let mut attempt = 0usize;
    let mut freed = false;
    loop {
        let outcome =
            match tokio::time::timeout(std::time::Duration::from_secs(30), connect_inner(settings)).await {
                Ok(r) => r,
                // A stall is not a cold start — it burns the full 30s per try,
                // so retrying it would blow the bound this function promises.
                Err(_) => {
                    let msg = format!(
                        "IMAP connect to {}:{} timed out after 30s (server or connection-limit stall)",
                        settings.incoming_server, settings.incoming_port
                    );
                    crate::warm_imap::release_for_limit(settings, &msg).await;
                    bail!(msg)
                }
            };

        match outcome {
            Ok(session) => {
                if attempt > 0 {
                    log::info!(
                        "IMAP connect to {}:{} succeeded on attempt {} — transport was still coming up",
                        settings.incoming_server, settings.incoming_port, attempt + 1
                    );
                }
                return Ok(session);
            }
            Err(e) if attempt < BACKOFF_MS.len() && is_transient_transport(&e) => {
                let delay = BACKOFF_MS[attempt];
                log::warn!(
                    "IMAP connect to {}:{} failed ({:#}); transport not ready, retrying in {}ms ({}/{})",
                    settings.incoming_server, settings.incoming_port, e, delay,
                    attempt + 1, BACKOFF_MS.len()
                );
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                attempt += 1;
            }
            // A connection-limit refusal frees the ready connection kept for opening messages; one more try then.
            Err(e) => {
                if !freed && crate::warm_imap::release_for_limit(settings, &format!("{:#}", e)).await {
                    freed = true;
                    continue;
                }
                return Err(e);
            }
        }
    }
}

/// True when the connect failed in a way that means "not up *yet*" rather than
/// "misconfigured". Matched on the error chain's text because the DNS case
/// arrives from the resolver as an uncategorised `io::Error` with no kind to
/// test — `ErrorKind::ConnectionRefused` alone would miss it.
fn is_transient_transport(err: &anyhow::Error) -> bool {
    // Never retry past a TLS or auth failure that merely happens to mention a
    // refused connection somewhere in its chain.
    let full = format!("{:#}", err).to_ascii_lowercase();
    if full.contains("tls handshake failed") || is_auth_rejection(&full) {
        return false;
    }

    for cause in err.chain() {
        if let Some(io_err) = cause.downcast_ref::<std::io::Error>() {
            if matches!(
                io_err.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::NetworkUnreachable
                    | std::io::ErrorKind::HostUnreachable
                    | std::io::ErrorKind::ConnectionReset
            ) {
                return true;
            }
        }
    }

    // Resolver failures while the link is still associating.
    full.contains("temporary failure in name resolution")
        || full.contains("failed to lookup address information")
        || full.contains("name or service not known")
}

async fn connect_inner(settings: &MailServerSettings) -> Result<ImapSession> {
    let host = &settings.incoming_server;
    let port = settings.incoming_port as u16;
    let security = settings.incoming_security.to_ascii_lowercase();

    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .with_context(|| format!("Failed to connect to IMAP server {}:{}", host, port))?;

    // Wrap tokio TcpStream with compat to provide futures_io traits
    let tcp_compat = tcp.compat();

    let tls = TlsConnector::new();
    let client = match security.as_str() {
        "ssl" => {
            let tls_stream = tls
                .connect(host, tcp_compat)
                .await
                .with_context(|| format!("TLS handshake failed for IMAP {}:{} using implicit TLS", host, port))?;
            let mut client = async_imap::Client::new(Box::new(tls_stream) as Box<dyn ImapTransport>);
            client
                .read_response()
                .await
                .with_context(|| format!("Failed to read IMAP greeting from {}:{}", host, port))?;
            client
        }
        "tls" => {
            let mut client = async_imap::Client::new(Box::new(tcp_compat) as Box<dyn ImapTransport>);
            client
                .read_response()
                .await
                .with_context(|| format!("Failed to read IMAP greeting from {}:{} before STARTTLS", host, port))?;
            client
                .run_command_and_check_ok("STARTTLS", None)
                .await
                .with_context(|| format!("IMAP STARTTLS command failed for {}:{}", host, port))?;

            let stream = client.into_inner();
            let tls_stream = tls
                .connect(host, stream)
                .await
                .with_context(|| format!("TLS handshake failed for IMAP {}:{} after STARTTLS", host, port))?;
            async_imap::Client::new(Box::new(tls_stream) as Box<dyn ImapTransport>)
        }
        "none" => {
            let mut client = async_imap::Client::new(Box::new(tcp_compat) as Box<dyn ImapTransport>);
            client
                .read_response()
                .await
                .with_context(|| format!("Failed to read IMAP greeting from {}:{}", host, port))?;
            client
        }
        _ => {
            bail!("Unsupported IMAP security mode '{}' for {}:{}", settings.incoming_security, host, port);
        }
    };

    log::info!("IMAP connected to {}:{} using '{}', attempting login", host, port, security);

    let login = if settings.incoming_password.starts_with(crate::google_oauth::TOKEN_PREFIX) {
        let token = crate::google_oauth::access_token_for(host, &settings.incoming_password).await?;
        let response = crate::google_oauth::xoauth2_response(&settings.incoming_username, &token);
        client.authenticate("XOAUTH2", XOAuth2 { response: Some(response) }).await
    } else {
        client.login(&settings.incoming_username, &settings.incoming_password).await
    };
    let mut session = match login {
        Ok(session) => session,
        Err((e, _)) => {
            // The transport is already proven at this point — TCP, TLS and the
            // greeting all succeeded. Saying "connect failed" here sends users
            // hunting through port and SSL/STARTTLS settings that were never
            // wrong. Name the rejection for what it is, and point at the two
            // account-side switches that actually cause it.
            let detail = e.to_string();
            if is_auth_rejection(&detail) {
                bail!(
                    "IMAP server {}:{} rejected the credentials for '{}' ({}). \
                     The connection itself succeeded — TLS and the port are fine, so this is \
                     an authentication failure, not a connection failure. Check that the \
                     password is correct, and note that some providers refuse the normal web \
                     password: they require an app-specific password, and some also need IMAP \
                     access switched on in their web settings.",
                    host, port, settings.incoming_username, detail.trim()
                );
            }
            return Err(anyhow::Error::new(e))
                .with_context(|| format!("IMAP login failed for {}:{} using {}", host, port, security));
        }
    };

    log::info!("IMAP login successful for {}:{}", host, port);

    // RFC 2971 ID — best-effort; servers without the extension return BAD,
    // which must not sink the session. Some providers (e.g. Yahoo) require
    // ID to be sent before further commands will succeed.
    let fields = crate::identity::imap_id_fields();
    let id_pairs: Vec<(&str, Option<&str>)> = fields.iter()
        .map(|(k, v)| (*k, Some(v.as_str())))
        .collect();
    if let Err(e) = session.id(id_pairs).await {
        log::debug!("IMAP ID not accepted by {}:{} ({}); continuing without it", host, port, e);
    }

    Ok(session)
}

/// SASL XOAUTH2: the initial response, then an empty reply to the error
/// challenge Google sends on failure so the server can answer NO.
struct XOAuth2 {
    response: Option<String>,
}

impl async_imap::Authenticator for XOAuth2 {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        self.response.take().unwrap_or_default()
    }
}

/// Does this LOGIN/AUTHENTICATE error mean "the server understood us and said
/// no" rather than "the connection broke"?
///
/// Servers word the refusal freely — RFC 3501 only suggests the
/// `[AUTHENTICATIONFAILED]` response code, and plenty omit it. mail.com answers
/// a bare `NO authentication failed`, Gmail `[AUTHENTICATIONFAILED] Invalid
/// credentials`, Yahoo `[AUTHENTICATIONFAILED] AUTHENTICATE failed`. Matching
/// the text is unavoidable; matching it loosely is the point, since a missed
/// match only falls back to the previous, vaguer message.
fn is_auth_rejection(detail: &str) -> bool {
    let d = detail.to_ascii_lowercase();
    [
        "authenticationfailed",
        "authentication failed",
        "authenticate failed",
        "invalid credentials",
        "invalid login",
        "login failed",
        "authorization failed",
        "auth failed",
        "bad credentials",
        "password",
    ]
    .iter()
    .any(|needle| d.contains(needle))
}

/// Probe the post-login server for the X-GM-EXT-1 capability (Gmail-only).
/// Returning false on error is intentional — non-Gmail servers shouldn't be
/// burdened with a Gmail-specific FETCH atom.
pub async fn detect_gmail(session: &mut ImapSession) -> bool {
    match session.capabilities().await {
        Ok(caps) => caps.has_str("X-GM-EXT-1"),
        Err(_) => false,
    }
}

/// Whether the server advertises IDLE (RFC 2177); false when the capabilities cannot be read.
pub async fn detect_idle(session: &mut ImapSession) -> bool {
    session.capabilities().await.is_ok_and(|caps| caps.has_str("IDLE"))
}

/// Map IMAP folder name to our local folder id.
/// Handles common IMAP folder names, special-use attributes, and
/// hierarchical names like "INBOX.Sent" or "INBOX/Drafts".
pub fn map_folder_name(imap_name: &str) -> Option<&'static str> {
    let lower = imap_name.to_lowercase();
    // Strip common hierarchy prefixes ("INBOX.", "INBOX/", "[Gmail]/")
    let leaf = lower
        .strip_prefix("inbox.")
        .or_else(|| lower.strip_prefix("inbox/"))
        .unwrap_or(&lower);
    match leaf {
        "inbox" => Some("inbox"),
        "sent" | "sent items" | "sent messages" | "[gmail]/sent mail" => Some("sent"),
        "drafts" | "draft" | "[gmail]/drafts" => Some("drafts"),
        "trash" | "deleted items" | "deleted" | "[gmail]/trash" | "[gmail]/bin" => Some("deleted"),
        "junk" | "junk email" | "spam" | "bulk mail" | "[gmail]/spam" => Some("junk"),
        "archive" | "archives" => Some("archive"),
        _ => None,
    }
}

// ── Sync: envelope-only delta fetch ─────────────────────

/// Perform a delta sync on a single IMAP folder.
///
/// Strategy:
///   1. SELECT folder, get UIDVALIDITY + UIDNEXT + HIGHESTMODSEQ
///   2. If UIDVALIDITY changed → full re-sync (another client deleted/recreated mailbox)
///   3. Fetch UIDs from UIDNEXT..* to find new messages (envelope only)
///   4. If CONDSTORE supported and HIGHESTMODSEQ changed → fetch flag updates
///   5. Compare local UID set with server UID set to find deletions
///   6. Pages fetches in chunks of FETCH_PAGE_SIZE
pub async fn sync_folder(
    session: &mut ImapSession,
    prev_state: Option<ImapFolderState>,
    local_uids: Vec<(u32, String)>,
    account_id: &str,
    imap_folder: &str,
    local_folder: &str,
    is_gmail: bool,
    imap_host: &str,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<SyncResult> {
    const FETCH_PAGE_SIZE: usize = 100;

    // SELECT the folder
    let mailbox = session
        .select(imap_folder)
        .await
        .context(format!("Failed to SELECT {}", imap_folder))?;

    let uid_validity = mailbox.uid_validity.unwrap_or(0);
    let uid_next = mailbox.uid_next.unwrap_or(1);
    let highest_modseq = mailbox
        .highest_modseq
        .unwrap_or(0);

    log::info!(
        "sync_folder {}/{}: exists={}, uid_validity={}, uid_next={}, modseq={}, local_uids={}",
        account_id, local_folder, mailbox.exists, uid_validity, uid_next, highest_modseq, local_uids.len()
    );

    let mut result = SyncResult {
        new_emails: Vec::new(),
        deleted_uids: Vec::new(),
        flag_changes: Vec::new(),
        full_resync: false,
        new_state: ImapFolderState {
            uid_validity,
            uid_next,
            highest_modseq,
        },
    };

    // Check UID validity — if changed, everything must be re-synced
    if let Some(ref prev) = prev_state {
        if prev.uid_validity != uid_validity && prev.uid_validity != 0 {
            log::warn!(
                "UIDVALIDITY changed for {}/{}: {} → {}. Full re-sync required.",
                account_id, local_folder, prev.uid_validity, uid_validity
            );
            result.full_resync = true;
        }
    }

    // Determine the UID range to fetch
    let fetch_from = if result.full_resync {
        1u32
    } else if let Some(ref prev) = prev_state {
        prev.uid_next
    } else {
        // First sync — fetch envelopes only for the most recent batch
        // For huge mailboxes, only sync the last ~500 messages initially
        let exists = mailbox.exists;
        if exists > 500 {
            // Fetch sequence numbers to get the UIDs of the last 500
            let range = format!("{}:*", exists.saturating_sub(499));
            let fetches: Vec<Fetch> = session.fetch(&range, "(UID)").await?.try_collect().await?;
            let mut min_uid = u32::MAX;
            for f in &fetches {
                if let Some(uid) = f.uid {
                    min_uid = min_uid.min(uid);
                }
            }
            if min_uid == u32::MAX { 1 } else { min_uid }
        } else {
            1
        }
    };

    log::info!(
        "sync_folder {}/{}: fetching UIDs from {} (uid_next={}), full_resync={}",
        account_id, local_folder, fetch_from, uid_next, result.full_resync
    );

    // Fetch new message envelopes (body + preview fetched on demand)
    if fetch_from < uid_next || result.full_resync {
        let range = format!("{}:*", fetch_from);
        // The delivery headers ride along on this existing FETCH — no extra
        // round trip. See `parse_delivered_to` for why PEEK and why these
        // three fields specifically.
        let query = envelope_query(is_gmail);

        log::info!("sync_folder {}/{}: uid_fetch range='{}' query='{}'", account_id, local_folder, range, query);
        let fetches: Vec<Fetch> = session.uid_fetch(&range, query).await?.try_collect().await?;
        log::info!("sync_folder {}/{}: got {} fetch responses", account_id, local_folder, fetches.len());
        let mut page_count = 0;

        for fetch in &fetches {
            if let Some(uid) = fetch.uid {
                result.new_emails.push(envelope_info(uid, fetch));
                page_count += 1;

                // Log progress for large syncs
                if page_count % FETCH_PAGE_SIZE == 0 {
                    log::info!("Synced {} envelopes for {}/{}", page_count, account_id, local_folder);
                }
            }
        }
    } else {
        log::info!(
            "sync_folder {}/{}: skipping fetch — fetch_from ({}) >= uid_next ({}) and not full_resync",
            account_id, local_folder, fetch_from, uid_next
        );
    }

    // ── Second pass: fetch full bodies for new messages to extract previews ──
    //
    // On initial sync or full resync, only fetch bodies for the most recent
    // messages — older ones load lazily via `fetch_email_body` when the user
    // opens them. This keeps the initial sync of a large mailbox from turning
    // into hundreds of serial IMAP round trips.
    if !result.new_emails.is_empty() {
        const INITIAL_BODY_FETCH_CAP: usize = 30;
        let is_initial = prev_state.is_none() || result.full_resync;

        // A UID already stored locally (envelopes fetched again for their
        // headers) keeps the body it has.
        let known: HashSet<u32> = local_uids.iter().map(|(u, _)| *u).collect();
        let unknown: Vec<u32> = result.new_emails.iter().map(|e| e.uid).filter(|u| !known.contains(u)).collect();
        let new_uids: Vec<u32> = if is_initial && unknown.len() > INITIAL_BODY_FETCH_CAP {
            let mut sorted = unknown;
            sorted.sort_unstable_by(|a, b| b.cmp(a));
            sorted.truncate(INITIAL_BODY_FETCH_CAP);
            sorted
        } else {
            unknown
        };

        log::info!(
            "sync_folder {}/{}: fetching bodies for {}/{} new emails (initial={})",
            account_id, local_folder, new_uids.len(), result.new_emails.len(), is_initial
        );

        let uid_to_idx: std::collections::HashMap<u32, usize> = result.new_emails.iter()
            .enumerate()
            .map(|(i, e)| (e.uid, i))
            .collect();

        for (i, chunk) in new_uids.chunks(25).enumerate() {
            progress(i * 25, new_uids.len());
            let range: Vec<String> = chunk.iter().map(|u| u.to_string()).collect();
            let range_str = range.join(",");

            match session.uid_fetch(&range_str, "(UID BODY.PEEK[])").await {
                Ok(stream) => {
                    let fetches: Vec<Fetch> = stream.try_collect().await.unwrap_or_default();
                    for fetch in &fetches {
                        if let (Some(uid), Some(raw_bytes)) = (fetch.uid, fetch.body()) {
                            let raw = String::from_utf8_lossy(raw_bytes);
                            let preview = extract_preview(&raw);
                            let html = extract_html_body(&raw);
                            let auth = extract_auth_results(&raw, imap_host);
                            let attach_meta = extract_attachment_meta(&raw);
                            let has_attach = !attach_meta.is_empty();
                            if let Some(&idx) = uid_to_idx.get(&uid) {
                                result.new_emails[idx].preview = preview;
                                result.new_emails[idx].body = html;
                                result.new_emails[idx].auth_results = auth;
                                result.new_emails[idx].raw_headers = extract_raw_headers(&raw).to_string();
                                result.new_emails[idx].reaction = extract_reaction(&raw);
                                result.new_emails[idx].has_attachment = has_attach;
                                result.new_emails[idx].attachments = attach_meta;
                            }
                        }
                    }
                }
                Err(e) => {
                    log::warn!("sync_folder {}/{}: body batch fetch failed: {}", account_id, local_folder, e);
                }
            }
        }
        log::info!("sync_folder {}/{}: body fetch complete", account_id, local_folder);
    }

    // Reconcile server UIDs with our local UID set: detect deletions AND
    // backfill any UIDs the server still has that we don't. The backfill
    // recovers from local data loss (crash mid-sync, or historical bugs that
    // nuked rows) — without it, a gap-fill only happens when the user
    // deletes sync state or bumps UIDVALIDITY.
    if !result.full_resync {
        // Always query the full server UID list when we have prior state,
        // even if local_uids is empty — that case is exactly when the local
        // store was wiped and we need to recover.
        let need_reconcile = prev_state.is_some() || !local_uids.is_empty();
        if need_reconcile {
            const GAP_FILL_CAP: usize = 200;

            let local_uid_set: HashSet<u32> = local_uids.iter().map(|(u, _)| *u).collect();
            let fetches: Vec<Fetch> = session.uid_fetch("1:*", "(UID)").await?.try_collect().await?;
            let server_uids: HashSet<u32> = fetches.iter().filter_map(|f| f.uid).collect();

            for uid in &local_uid_set {
                if !server_uids.contains(uid) {
                    result.deleted_uids.push(*uid);
                }
            }

            // Backfill: UIDs server has that we don't, and that we haven't
            // already fetched in this pass (the UID-next range above covers
            // fetch_from..*; exclude those to avoid double-work).
            let already_fetched: HashSet<u32> = result.new_emails.iter().map(|e| e.uid).collect();
            let mut missing: Vec<u32> = server_uids.iter()
                .filter(|u| !local_uid_set.contains(u) && !already_fetched.contains(u))
                .copied()
                .collect();
            if !missing.is_empty() {
                missing.sort_unstable_by(|a, b| b.cmp(a)); // newest-first
                if missing.len() > GAP_FILL_CAP {
                    missing.truncate(GAP_FILL_CAP);
                    log::warn!(
                        "sync_folder {}/{}: {} missing UIDs exceeds cap; backfilling top {} by UID and deferring the rest",
                        account_id, local_folder, missing.len() + GAP_FILL_CAP, GAP_FILL_CAP
                    );
                } else {
                    log::info!(
                        "sync_folder {}/{}: backfilling {} missing server UID(s)",
                        account_id, local_folder, missing.len()
                    );
                }

                // Batch envelope fetch for the missing UIDs.
                let query = envelope_query(is_gmail);
                for (i, chunk) in missing.chunks(100).enumerate() {
                    progress(i * 100, missing.len());
                    let range: Vec<String> = chunk.iter().map(|u| u.to_string()).collect();
                    let range_str = range.join(",");
                    match session.uid_fetch(&range_str, query).await {
                        Ok(stream) => {
                            let chunk_fetches: Vec<Fetch> = stream.try_collect().await.unwrap_or_default();
                            for fetch in &chunk_fetches {
                                if let Some(uid) = fetch.uid {
                                    result.new_emails.push(envelope_info(uid, fetch));
                                }
                            }
                        }
                        Err(e) => {
                            log::warn!(
                                "sync_folder {}/{}: gap-fill fetch failed for range {}: {}",
                                account_id, local_folder, range_str, e
                            );
                        }
                    }
                }
            }
        }
    }

    // Detect flag changes via CONDSTORE if available
    if !result.full_resync {
        if let Some(ref prev) = prev_state {
            if prev.highest_modseq > 0 && highest_modseq > prev.highest_modseq {
                let range = format!("1:* (CHANGEDSINCE {})", prev.highest_modseq);
                if let Ok(stream) = session.uid_fetch(&range, "(UID FLAGS)").await {
                    let fetches: Vec<Fetch> = stream.try_collect().await.unwrap_or_default();
                    for fetch in &fetches {
                        if let Some(uid) = fetch.uid {
                            let is_read = has_flag(fetch, Flag::Seen);
                            let is_starred = has_flag(fetch, Flag::Flagged);
                            let is_replied = has_flag(fetch, Flag::Answered);
                            result.flag_changes.push((uid, is_read, is_starred, is_replied, has_completed(fetch)));
                        }
                    }
                }
            }
        }
    }

    Ok(result)
}

// ── Fetch email body on demand ──────────────────────────

/// Fetch the full RFC 822 body for a single message by UID.
/// Returns `(html_body, plain_text_preview, auth_results, has_attachment, attachments)`.
pub async fn fetch_body(session: &mut ImapSession, imap_folder: &str, uid: u32, imap_host: &str) -> Result<(String, String, String, bool, Vec<AttachmentMeta>)> {
    session.select(imap_folder).await?;

    let uid_str = uid.to_string();
    let fetches: Vec<Fetch> = session.uid_fetch(&uid_str, "BODY.PEEK[]").await?.try_collect().await?;

    for fetch in &fetches {
        if let Some(body) = fetch.body() {
            let raw = String::from_utf8_lossy(body).to_string();
            let html = extract_html_body(&raw);
            let preview = extract_preview(&raw);
            let auth = extract_auth_results(&raw, imap_host);
            let attachments = extract_attachment_meta(&raw);
            let has_attach = !attachments.is_empty();
            return Ok((html, preview, auth, has_attach, attachments));
        }
    }

    bail!("No body found for UID {}", uid)
}

/// Fetch the raw RFC 822 bytes for a single message by UID.
/// Used by `open_attachment` to extract individual attachment bytes without
/// re-parsing the full body pipeline.
pub async fn fetch_raw(session: &mut ImapSession, imap_folder: &str, uid: u32) -> Result<String> {
    session.select(imap_folder).await?;

    let uid_str = uid.to_string();
    let fetches: Vec<Fetch> = session.uid_fetch(&uid_str, "BODY.PEEK[]").await?.try_collect().await?;

    for fetch in &fetches {
        if let Some(body) = fetch.body() {
            return Ok(String::from_utf8_lossy(body).to_string());
        }
    }

    bail!("No raw body found for UID {}", uid)
}

/// Fetch full body + derived metadata for multiple UIDs at once (paged).
/// Mirrors the second pass in `sync_folder` but callable for backfill.
/// Returns `(uid, html, preview, auth_results, has_attachment, attachments)`.
pub async fn fetch_bodies_full_batch(
    session: &mut ImapSession,
    imap_folder: &str,
    uids: &[u32],
    imap_host: &str,
) -> Result<Vec<(u32, String, String, String, bool, Vec<AttachmentMeta>)>> {
    if uids.is_empty() { return Ok(Vec::new()); }

    session.select(imap_folder).await?;

    let mut results = Vec::with_capacity(uids.len());

    for chunk in uids.chunks(25) {
        let range: Vec<String> = chunk.iter().map(|u| u.to_string()).collect();
        let range_str = range.join(",");

        match session.uid_fetch(&range_str, "(UID BODY.PEEK[])").await {
            Ok(stream) => {
                let fetches: Vec<Fetch> = stream.try_collect().await.unwrap_or_default();
                for fetch in &fetches {
                    if let (Some(uid), Some(raw_bytes)) = (fetch.uid, fetch.body()) {
                        let raw = String::from_utf8_lossy(raw_bytes);
                        let html = extract_html_body(&raw);
                        let preview = extract_preview(&raw);
                        let auth = extract_auth_results(&raw, imap_host);
                        let attach_meta = extract_attachment_meta(&raw);
                        let has_attach = !attach_meta.is_empty();
                        results.push((uid, html, preview, auth, has_attach, attach_meta));
                    }
                }
            }
            Err(e) => {
                log::warn!("fetch_bodies_full_batch: chunk failed on {}: {}", imap_folder, e);
            }
        }
    }

    Ok(results)
}

// ── IDLE for real-time push ─────────────────────────────

/// Start IMAP IDLE (RFC 2177) on the given folder. Returns when the server
/// sends an update (new mail, flag change, expunge), with `true`, or after
/// `timeout` without one, with `false`. The caller re-syncs on `true`.
///
/// `timeout` is how long to IDLE before restarting (RFC recommends ≤29 min).
pub async fn idle_wait(
    mut session: ImapSession,
    imap_folder: &str,
    timeout: std::time::Duration,
) -> Result<(ImapSession, bool)> {
    session.select(imap_folder).await?;

    let mut idle = session.idle();
    idle.init().await?;

    let woke = {
        let (idle_future, _stop) = idle.wait_with_timeout(timeout);
        matches!(idle_future.await?, async_imap::extensions::idle::IdleResponse::NewData(_))
    };

    let session = idle.done().await?;
    Ok((session, woke))
}

// ── Folder listing ──────────────────────────────────────

/// List all IMAP folders / mailboxes.
///
/// Uses RFC 6154 special-use attributes (`\Sent`, `\Trash`, …) when the server
/// provides them, which works regardless of the folder's display language.
/// Falls back to English name matching via `map_folder_name` for servers
/// that don't advertise attributes. User folders map to `imap:<name>`.
/// `chosen` is the account's standard-folder choice, role to server name.
pub async fn list_folders(session: &mut ImapSession, chosen: &FolderRoles) -> Result<Vec<(String, String)>> {
    Ok(folder_tree(&list_mailboxes(session).await?, chosen).0)
}

/// Standard folder role to the server mailbox chosen for it.
pub type FolderRoles = std::collections::BTreeMap<String, String>;

/// The roles a server mailbox can be chosen for.
pub const STANDARD_ROLES: [&str; 5] = ["sent", "drafts", "deleted", "junk", "archive"];

/// A mailbox that can hold a standard role: selectable, not Inbox, not hidden or virtual.
fn can_hold_role(b: &Mailbox) -> bool {
    !b.noselect && !matches!(b.role, Some("") | Some("inbox"))
}

/// The roles after the account's choice: a chosen mailbox takes its role from every other; a choice naming a
/// mailbox the server no longer lists is ignored, so that role is found automatically.
fn chosen_roles(boxes: &[Mailbox], chosen: &FolderRoles) -> Vec<Option<&'static str>> {
    let mut roles: Vec<_> = boxes.iter().map(|b| b.role).collect();
    for role in STANDARD_ROLES {
        let Some(name) = chosen.get(role) else { continue };
        let Some(i) = boxes.iter().position(|b| &b.name == name && can_hold_role(b)) else { continue };
        for r in roles.iter_mut().filter(|r| **r == Some(role)) {
            *r = None;
        }
        roles[i] = Some(role);
    }
    roles
}

/// The mailboxes offered for the standard folders as (server name, label), and the mailbox each role falls to
/// automatically given the other choices. A label is the folder's name, or its full path where names repeat.
pub fn standard_folder_choices(boxes: &[Mailbox], chosen: &FolderRoles) -> (Vec<(String, String)>, FolderRoles) {
    let offered: Vec<&Mailbox> = boxes.iter().filter(|b| can_hold_role(b)).collect();
    let leaf = |b: &Mailbox| {
        let name = match b.delimiter.as_deref().filter(|d| !d.is_empty()) {
            Some(d) => b.name.rsplit(d).next().unwrap_or(&b.name),
            None => b.name.as_str(),
        };
        decode_mailbox_name(name)
    };
    let list = offered
        .iter()
        .map(|b| {
            let short = leaf(b);
            let repeats = offered.iter().filter(|o| leaf(o) == short).count() > 1;
            (b.name.clone(), if repeats { decode_mailbox_name(&b.name) } else { short })
        })
        .collect();
    let mut automatic = FolderRoles::new();
    for role in STANDARD_ROLES {
        let mut others = chosen.clone();
        others.remove(role);
        if let Some((name, _)) = folder_tree(boxes, &others).0.into_iter().find(|(_, l)| l == role) {
            automatic.insert(role.to_string(), name);
        }
    }
    (list, automatic)
}

/// One LIST entry, reduced to what folder mapping needs.
pub struct Mailbox {
    pub name: String,
    pub delimiter: Option<String>,
    pub noselect: bool,
    /// Standard role from attributes or name; `Some("")` means never sync.
    pub role: Option<&'static str>,
}

/// A user folder or tree node as stored in the `folders` table.
#[derive(Debug, PartialEq)]
pub struct FolderNode {
    pub id: String,
    pub name: String,
    /// Local id of the parent folder; "" at the top level.
    pub parent: String,
    pub selectable: bool,
}

pub const OWN_FOLDER_PREFIX: &str = "imap:";

pub async fn list_mailboxes(session: &mut ImapSession) -> Result<Vec<Mailbox>> {
    use async_imap::types::NameAttribute;

    let list: Vec<_> = session.list(None, Some("*")).await?.try_collect().await?;
    let mut boxes = Vec::new();
    for mailbox in &list {
        let name = mailbox.name().to_string();
        let noselect = mailbox.attributes().iter().any(|a| match a {
            NameAttribute::NoSelect => true,
            NameAttribute::Extension(s) => s.eq_ignore_ascii_case("\\NonExistent"),
            _ => false,
        });

        // Try RFC 6154 special-use attributes first (language-independent)
        let from_attr = mailbox.attributes().iter().find_map(|attr| match attr {
            NameAttribute::Sent     => Some("sent"),
            NameAttribute::Drafts   => Some("drafts"),
            NameAttribute::Trash    => Some("deleted"),
            NameAttribute::Junk     => Some("junk"),
            NameAttribute::Archive => Some("archive"),
            // Skip \All (Gmail's "All Mail"): it contains every message in
            // the account, so syncing it retriggers the Message-ID dedup path
            // in sync_mail and moves Inbox rows to Archive. Gmail users keep
            // their Inbox/Sent/Trash folders; archived-only mail remains
            // reachable via Gmail web. Matches Thunderbird's default.
            NameAttribute::All => Some(""),
            // Virtual views over mail already in other folders.
            NameAttribute::Flagged => Some(""),
            NameAttribute::Extension(s) if s.eq_ignore_ascii_case("\\Important") => Some(""),
            _ => None,
        });

        // INBOX is always "INBOX" per RFC 3501, but handle case-insensitive
        let role = if name.eq_ignore_ascii_case("INBOX") {
            Some("inbox")
        } else if name == crate::settings_sync_local::FOLDER {
            Some("")
        } else {
            // Fallback: English name matching for servers without attributes
            from_attr.or_else(|| map_folder_name(&name))
        };

        boxes.push(Mailbox { name, delimiter: mailbox.delimiter().map(str::to_string), noselect, role });
    }
    Ok(boxes)
}

/// Map mailboxes to local ids and build the user-folder tree. A second mailbox
/// with a taken role becomes a user folder rather than vanishing.
/// `chosen` is the account's standard-folder choice; a mailbox that loses its role becomes a user folder.
pub fn folder_tree(boxes: &[Mailbox], chosen: &FolderRoles) -> (Vec<(String, String)>, Vec<FolderNode>) {
    let roles = chosen_roles(boxes, chosen);
    let mut taken = std::collections::HashSet::new();
    let mut mapping = Vec::new();
    for (b, role) in boxes.iter().zip(&roles) {
        let local = match *role {
            Some("") => String::new(),
            Some(role) if !b.noselect && taken.insert(role) => role.to_string(),
            _ if b.noselect => String::new(),
            _ => format!("{OWN_FOLDER_PREFIX}{}", b.name),
        };
        mapping.push((b.name.clone(), local));
    }

    let role_of = |name: &str| -> Option<String> {
        mapping.iter()
            .find(|(n, l)| n == name && !l.is_empty() && !l.starts_with(OWN_FOLDER_PREFIX))
            .map(|(_, l)| l.clone())
    };
    let mut nodes: Vec<FolderNode> = Vec::new();
    for (b, (_, local)) in boxes.iter().zip(&mapping) {
        let own = local.starts_with(OWN_FOLDER_PREFIX) || (local.is_empty() && b.noselect);
        if !own { continue; }
        let segments: Vec<&str> = match b.delimiter.as_deref().filter(|d| !d.is_empty()) {
            Some(d) => b.name.split(d).collect(),
            None => vec![b.name.as_str()],
        };
        let delim = b.delimiter.as_deref().unwrap_or("");
        let mut parent = String::new();
        for depth in 0..segments.len() {
            let path = segments[..=depth].join(delim);
            let is_leaf = depth + 1 == segments.len();
            if let Some(role) = role_of(&path) {
                parent = role;
                continue;
            }
            let id = format!("{OWN_FOLDER_PREFIX}{path}");
            match nodes.iter_mut().find(|n| n.id == id) {
                Some(existing) => {
                    if is_leaf { existing.selectable = !b.noselect; }
                }
                None => nodes.push(FolderNode {
                    id: id.clone(),
                    name: decode_mailbox_name(segments[depth]),
                    parent: parent.clone(),
                    selectable: is_leaf && !b.noselect,
                }),
            }
            parent = id;
        }
    }
    // A node that holds no mail and no folders is noise.
    while let Some(i) = nodes.iter().position(|n| !n.selectable && !nodes.iter().any(|c| c.parent == n.id)) {
        nodes.remove(i);
    }
    (mapping, nodes)
}

/// The server's own leaf name for each standard folder other than Inbox, as
/// (local id, display name). `mapping` is the first half of `folder_tree(boxes, …)`.
pub fn role_display_names(boxes: &[Mailbox], mapping: &[(String, String)]) -> Vec<(String, String)> {
    boxes.iter().zip(mapping)
        .filter(|(_, (_, local))| matches!(local.as_str(), "sent" | "drafts" | "deleted" | "junk" | "archive"))
        .map(|(b, (name, local))| {
            let leaf = b.delimiter.as_deref().filter(|d| !d.is_empty())
                .and_then(|d| name.rsplit(d).next())
                .unwrap_or(name);
            (local.clone(), decode_mailbox_name(leaf))
        })
        .collect()
}

/// Decode an RFC 3501 modified UTF-7 mailbox name for display.
pub fn decode_mailbox_name(raw: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else { out.push_str(&rest[start..]); return out; };
        let chunk = &after[..end];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let b64 = chunk.replace(',', "/");
            let decoded = base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.as_bytes())
                .ok()
                .and_then(|bytes| {
                    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                    String::from_utf16(&units).ok()
                });
            match decoded {
                Some(s) => out.push_str(&s),
                None => { out.push('&'); out.push_str(chunk); out.push('-'); }
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Encode a mailbox name in RFC 3501 modified UTF-7.
pub fn encode_mailbox_name(name: &str) -> String {
    fn flush(out: &mut String, pending: &mut Vec<u16>) {
        if pending.is_empty() { return; }
        let bytes: Vec<u8> = pending.iter().flat_map(|u| u.to_be_bytes()).collect();
        out.push('&');
        out.push_str(&base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes).replace('/', ","));
        out.push('-');
        pending.clear();
    }
    let mut out = String::new();
    let mut pending: Vec<u16> = Vec::new();
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut out, &mut pending);
            if c == '&' { out.push_str("&-") } else { out.push(c) }
        } else {
            pending.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut out, &mut pending);
    out
}

/// Create a mailbox under `parent` (a server name, "" for the top level) with the
/// server's delimiter. Returns the new mailbox's server name.
pub async fn create_mailbox(session: &mut ImapSession, parent: &str, name: &str) -> Result<String> {
    let boxes = list_mailboxes(session).await?;
    let delimiter = boxes.iter()
        .find(|b| b.name == parent)
        .or_else(|| boxes.first())
        .and_then(|b| b.delimiter.clone())
        .unwrap_or_else(|| "/".to_string());
    let leaf = encode_mailbox_name(name.trim());
    let full = if parent.is_empty() { leaf } else { format!("{parent}{delimiter}{leaf}") };
    session.create(&full).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let _ = session.subscribe(&full).await;
    Ok(full)
}

/// The server's hierarchy delimiter: the one `name` was listed with, else the first listed, else "/".
pub fn delimiter_of(boxes: &[Mailbox], name: &str) -> String {
    boxes.iter()
        .find(|b| b.name == name)
        .or_else(|| boxes.iter().find(|b| b.delimiter.is_some()))
        .and_then(|b| b.delimiter.clone())
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/".to_string())
}

/// Whether `name` is `path` or lies below it.
pub fn in_subtree(name: &str, path: &str, delim: &str) -> bool {
    name == path || name.strip_prefix(path).is_some_and(|rest| rest.starts_with(delim))
}

/// The new server name for an own folder moved under `parent` ("" for the top level) and/or renamed to `leaf`.
/// Refuses a move into the folder itself or one of its subfolders, and a name holding the delimiter.
pub fn relocated_name(path: &str, parent: &str, leaf: &str, delim: &str) -> Result<String> {
    let leaf = leaf.trim();
    if leaf.is_empty() || leaf.contains(delim) {
        anyhow::bail!("a folder name cannot be empty or contain {delim}");
    }
    if !parent.is_empty() && in_subtree(parent, path, delim) {
        anyhow::bail!("a folder cannot be moved into itself or its own subfolders");
    }
    let leaf = encode_mailbox_name(leaf);
    Ok(if parent.is_empty() { leaf } else { format!("{parent}{delim}{leaf}") })
}

/// Rename a mailbox; the server takes its subfolders along. Subscriptions follow.
pub async fn rename_mailbox(session: &mut ImapSession, from: &str, to: &str, subtree: &[String]) -> Result<()> {
    session.rename(from, to).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    for old in subtree {
        let new = format!("{to}{}", &old[from.len()..]);
        let _ = session.unsubscribe(old).await;
        let _ = session.subscribe(&new).await;
    }
    Ok(())
}

/// Delete mailboxes, deepest first so a parent is empty of folders when its turn comes. Messages go with them.
pub async fn delete_mailboxes(session: &mut ImapSession, names: &[String]) -> Result<()> {
    let mut names = names.to_vec();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in &names {
        let _ = session.unsubscribe(n).await;
        session.delete(n).await.map_err(|e| anyhow::anyhow!("could not delete {}: {e}", decode_mailbox_name(n)))?;
    }
    Ok(())
}

// ── Flag mutations (multi-device safe) ──────────────────

/// Set flags on messages by UID. Uses +FLAGS so it's additive and safe
/// even if another client has modified flags concurrently.
pub async fn set_flags(
    session: &mut ImapSession,
    imap_folder: &str,
    uids: &[u32],
    flags: &[Flag<'_>],
) -> Result<()> {
    if uids.is_empty() { return Ok(()); }
    session.select(imap_folder).await?;

    let flag_strs: Vec<String> = flags.iter().map(|f| flag_to_str(f)).collect();
    store_uids(session, &uid_set(uids), &format!("+FLAGS.SILENT ({})", flag_strs.join(" "))).await
}

/// One flag set or cleared on one message over its own connection. A folder the server lacks is not an error.
pub async fn store_flag(settings: &MailServerSettings, folder: &str, uid: u32, flag: Flag<'_>, on: bool) -> Result<()> {
    let mut session = connect(settings).await?;
    let remote = list_folders(&mut session, &settings.folder_roles).await.unwrap_or_default();
    let res = match remote.iter().find(|(_, mapped)| mapped == folder) {
        Some((name, _)) if on => set_flags(&mut session, name, &[uid], &[flag]).await,
        Some((name, _)) => remove_flags(&mut session, name, &[uid], &[flag]).await,
        None => Ok(()),
    };
    let _ = session.logout().await;
    res
}

/// Every unseen message in the folder marked \Seen: one UID SEARCH UNSEEN, then one STORE on that set.
pub async fn mark_folder_seen(session: &mut ImapSession, imap_folder: &str) -> Result<()> {
    session.select(imap_folder).await?;
    let mut uids: Vec<u32> = session.uid_search("UNSEEN").await?.into_iter().collect();
    if uids.is_empty() { return Ok(()); }
    uids.sort_unstable();
    store_uids(session, &uid_set(&uids), "+FLAGS.SILENT (\\Seen)").await
}

/// Remove flags from messages by UID.
pub async fn remove_flags(
    session: &mut ImapSession,
    imap_folder: &str,
    uids: &[u32],
    flags: &[Flag<'_>],
) -> Result<()> {
    if uids.is_empty() { return Ok(()); }
    session.select(imap_folder).await?;

    let flag_strs: Vec<String> = flags.iter().map(|f| flag_to_str(f)).collect();
    store_uids(session, &uid_set(uids), &format!("-FLAGS.SILENT ({})", flag_strs.join(" "))).await
}

/// Move a message to another folder (IMAP MOVE or COPY+DELETE).
/// Returns the new UID in the destination folder if it can be resolved via a
/// Message-ID SEARCH — otherwise Ok(None) (caller should drop the stale map
/// entry and let the next sync discover the message).
pub async fn move_message(
    session: &mut ImapSession,
    from_folder: &str,
    to_folder: &str,
    uid: u32,
    message_id: &str,
) -> Result<Option<u32>> {
    session.select(from_folder).await?;
    let uid_str = uid.to_string();

    // Try MOVE extension first (RFC 6851), fall back to COPY + STORE \Deleted + EXPUNGE
    if session.uid_mv(&uid_str, to_folder).await.is_err() {
        session.uid_copy(&uid_str, to_folder).await?;
        expunge_uids(session, &uid_str).await?;
    }

    // Resolve the new UID in the destination by Message-ID header SEARCH.
    // Works on every server; independent of UIDPLUS / COPYUID support.
    let new_uid = find_uid_by_message_id(session, to_folder, message_id).await.ok().flatten();
    Ok(new_uid)
}

/// The UIDs as an IMAP set with consecutive runs written `a:b`, so a large folder fits in one
/// command line. Only the given UIDs are named; never `*`, which would reach newer mail.
pub(crate) fn uid_set(uids: &[u32]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        while i + 1 < sorted.len() && sorted[i + 1] == sorted[i] + 1 {
            i += 1;
        }
        parts.push(if sorted[i] == start { start.to_string() } else { format!("{}:{}", start, sorted[i]) });
        i += 1;
    }
    parts.join(",")
}

/// Move many messages in one UID MOVE (or UID COPY + STORE + EXPUNGE). Returns (new UID, Message-ID) of what
/// arrived in the destination, read in one FETCH of the UIDs from its UIDNEXT before the move.
pub async fn move_messages(session: &mut ImapSession, from_folder: &str, to_folder: &str, uids: &[u32]) -> Result<Vec<(u32, String)>> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let next = session.status(to_folder, "(UIDNEXT)").await?.uid_next.unwrap_or(1);
    session.select(from_folder).await?;
    let set = uid_set(uids);
    if session.uid_mv(&set, to_folder).await.is_err() {
        session.uid_copy(&set, to_folder).await?;
        expunge_uids(session, &set).await?;
    }
    session.select(to_folder).await?;
    let fetches: Vec<_> = session
        .uid_fetch(format!("{next}:*"), "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])")
        .await?
        .try_collect()
        .await?;
    Ok(fetches
        .iter()
        .filter_map(|f| f.uid.filter(|u| *u >= next).map(|u| (u, parse_envelope(f).5)))
        .collect())
}

/// One message as the server holds it, for storing on another server: raw bytes, its flags as an APPEND
/// flag list, and its arrival time as an APPEND date.
pub async fn fetch_for_copy(session: &mut ImapSession, folder: &str, uid: u32) -> Result<(Vec<u8>, String, Option<String>)> {
    session.select(folder).await?;
    let fetches: Vec<Fetch> = session.uid_fetch(uid.to_string(), "(FLAGS INTERNALDATE BODY.PEEK[])").await?.try_collect().await?;
    let f = fetches.iter().find(|f| f.body().is_some()).with_context(|| format!("no message with UID {uid} in {folder}"))?;
    let flags: Vec<String> = f
        .flags()
        .filter_map(|fl| match fl {
            Flag::Seen => Some("\\Seen".to_string()),
            Flag::Answered => Some("\\Answered".to_string()),
            Flag::Flagged => Some("\\Flagged".to_string()),
            Flag::Draft => Some("\\Draft".to_string()),
            Flag::Custom(c) if !c.starts_with('\\') => Some(c.to_string()),
            _ => None,
        })
        .collect();
    let date = f.internal_date().map(|d| d.format("\"%d-%b-%Y %H:%M:%S %z\"").to_string());
    Ok((f.body().unwrap_or_default().to_vec(), format!("({})", flags.join(" ")), date))
}

/// Delete many messages for good: one STORE \Deleted and one expunge of just those UIDs.
pub async fn delete_messages(session: &mut ImapSession, folder: &str, uids: &[u32]) -> Result<()> {
    if uids.is_empty() {
        return Ok(());
    }
    session.select(folder).await?;
    expunge_uids(session, &uid_set(uids)).await
}

/// UID STORE with the tagged reply checked: async-imap's `uid_store` stream ends Ok on a NO or BAD.
pub(crate) async fn store_uids(session: &mut ImapSession, set: &str, change: &str) -> Result<()> {
    session.run_command_and_check_ok(format!("UID STORE {set} {change}")).await?;
    Ok(())
}

/// Flags the set \Deleted, then UID EXPUNGE (UIDPLUS), else a plain EXPUNGE; every tagged reply is checked.
pub(crate) async fn expunge_uids(session: &mut ImapSession, set: &str) -> Result<()> {
    store_uids(session, set, "+FLAGS.SILENT (\\Deleted)").await?;
    if session.run_command_and_check_ok(format!("UID EXPUNGE {set}")).await.is_err() {
        session.run_command_and_check_ok("EXPUNGE").await?;
    }
    Ok(())
}

/// SELECT a folder and return the UID of a message matching the given Message-ID.
/// Strips surrounding angle brackets for broader server compatibility.
pub async fn find_uid_by_message_id(
    session: &mut ImapSession,
    folder: &str,
    message_id: &str,
) -> Result<Option<u32>> {
    let trimmed = message_id.trim().trim_start_matches('<').trim_end_matches('>');
    if trimmed.is_empty() { return Ok(None); }
    session.select(folder).await?;
    let query = format!("HEADER Message-ID \"{}\"", trimmed.replace('"', "\\\""));
    let uids = session.uid_search(&query).await?;
    Ok(uids.into_iter().max())
}

/// Append a raw RFC 822 message to a mailbox with the given flag list —
/// `"(\\Seen)"` for sent copies, `"(\\Seen \\Draft)"` for server drafts.
pub async fn append_to_mailbox(
    session: &mut ImapSession,
    imap_folder: &str,
    raw_message: &[u8],
    flags: &str,
) -> Result<()> {
    session
        .append(imap_folder, Some(flags), None, raw_message)
        .await
        .with_context(|| format!("IMAP APPEND to '{}' failed", imap_folder))?;
    Ok(())
}

// ── Helpers ─────────────────────────────────────────────

fn has_flag(fetch: &Fetch, flag: Flag<'_>) -> bool {
    fetch.flags().any(|f| f == flag)
}

/// The keyword marking a flag complete; IMAP has no standard flag for it.
const COMPLETED: &str = "$Completed";

fn has_completed(fetch: &Fetch) -> bool {
    fetch.flags().any(|f| matches!(f, Flag::Custom(ref c) if c.eq_ignore_ascii_case(COMPLETED)))
}

/// The flag state of one message on the server: \Flagged when flagged, and the $Completed keyword when
/// complete where the folder takes keywords of its own (PERMANENTFLAGS \*); elsewhere completion stays local.
pub async fn store_flag_state(settings: &MailServerSettings, folder: &str, uid: u32, flagged: bool, completed: bool) -> Result<()> {
    let mut session = connect(settings).await?;
    let res = store_flag_state_in(&mut session, settings, folder, uid, flagged, completed).await;
    let _ = session.logout().await;
    res
}

async fn store_flag_state_in(session: &mut ImapSession, settings: &MailServerSettings, folder: &str, uid: u32, flagged: bool, completed: bool) -> Result<()> {
    let remote = list_folders(session, &settings.folder_roles).await.unwrap_or_default();
    let Some((name, _)) = remote.iter().find(|(_, mapped)| mapped == folder) else { return Ok(()) };
    let mailbox = session.select(name).await?;
    let set = uid.to_string();
    store_uids(session, &set, if flagged { "+FLAGS.SILENT (\\Flagged)" } else { "-FLAGS.SILENT (\\Flagged)" }).await?;
    if mailbox.permanent_flags.contains(&Flag::MayCreate) {
        let sign = if completed { '+' } else { '-' };
        store_uids(session, &set, &format!("{sign}FLAGS.SILENT ({COMPLETED})")).await?;
    }
    Ok(())
}

/// Extract Gmail X-GM-LABELS as owned strings; empty Vec on non-Gmail or
/// when the FETCH didn't request labels.
///
/// Labels returned as IMAP quoted-strings need unescaping: imap-proto's
/// `quoted` parser uses nom's `escaped` combinator, which preserves
/// `\\` and `\"` escape sequences in its output rather than decoding them.
/// Without this pass, `\Important` comes through as `\\Important` (two
/// backslashes) because Gmail quotes it on the wire as `"\\Important"`.
fn extract_gmail_labels(fetch: &Fetch) -> Vec<String> {
    fetch.gmail_labels()
        .map(|labels| labels.iter().map(|c| unescape_imap_quoted(c)).collect())
        .unwrap_or_default()
}

/// Delivered-To, else X-Original-To, else X-Envelope-To; unauthenticated, so only for splitting mail between the user's own mailboxes.
/// Never request BODY.PEEK[HEADER] and HEADER.FIELDS in one FETCH: imap-proto merges them.
fn parse_delivered_to(fetch: &Fetch) -> String {
    fetch.header().map(|raw| pick_delivered_to(&String::from_utf8_lossy(raw))).unwrap_or_default()
}

/// The header-picking half of [`parse_delivered_to`], split out so it can be
/// tested without constructing a `Fetch`.
fn pick_delivered_to(text: &str) -> String {
    for want in ["delivered-to", "x-original-to", "x-envelope-to"] {
        for line in text.lines() {
            let Some((name, value)) = line.split_once(':') else { continue };
            if !name.trim().eq_ignore_ascii_case(want) {
                continue;
            }
            // Accept both `foo@bar` and `Name <foo@bar>`.
            let v = value.trim();
            let addr = match (v.find('<'), v.find('>')) {
                (Some(a), Some(b)) if b > a + 1 => &v[a + 1..b],
                _ => v,
            };
            let addr = addr.trim().trim_matches('"').trim();
            if !addr.is_empty() {
                return addr.to_lowercase();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::{decode_mailbox_name, encode_mailbox_name, folder_tree, is_auth_rejection, is_transient_transport, pick_delivered_to, FolderNode, Mailbox};

    #[test]
    fn mailbox_name_is_modified_utf7() {
        assert_eq!(encode_mailbox_name("Kvitteringer æøå & Co"), "Kvitteringer &AOYA+ADl- &- Co");
        assert_eq!(decode_mailbox_name(&encode_mailbox_name("Blåbær/日本")), "Blåbær/日本");
    }

    fn mb(name: &str, delim: Option<&str>, noselect: bool, role: Option<&'static str>) -> Mailbox {
        Mailbox { name: name.into(), delimiter: delim.map(Into::into), noselect, role }
    }
    fn node(id: &str, name: &str, parent: &str, selectable: bool) -> FolderNode {
        FolderNode { id: id.into(), name: name.into(), parent: parent.into(), selectable }
    }

    #[test]
    fn uid_set_names_exactly_the_given_uids() {
        assert_eq!(super::uid_set(&[7, 3, 4, 5, 9, 10, 4, 12]), "3:5,7,9:10,12");
        assert_eq!(super::uid_set(&[]), "");
    }

    #[test]
    fn builds_the_user_folder_tree() {
        let (mapping, nodes) = folder_tree(&[
            mb("INBOX", Some("."), false, Some("inbox")),
            mb("INBOX.Kunder", Some("."), false, None),
            mb("Prosjekter", Some("/"), true, None),
            mb("Prosjekter/Hytta/T&APg-mmer", Some("/"), false, None),
            mb("Archive", Some("/"), false, Some("archive")),
            mb("Archives", Some("/"), false, Some("archive")),
            mb("[Gmail]", Some("/"), true, None),
            mb("[Gmail]/All Mail", Some("/"), false, Some("")),
            mb("Flat", None, false, None),
        ], &Default::default());
        assert_eq!(nodes, vec![
            node("imap:INBOX.Kunder", "Kunder", "inbox", true),
            node("imap:Prosjekter", "Prosjekter", "", false),
            node("imap:Prosjekter/Hytta", "Hytta", "imap:Prosjekter", false),
            node("imap:Prosjekter/Hytta/T&APg-mmer", "Tømmer", "imap:Prosjekter/Hytta", true),
            node("imap:Archives", "Archives", "", true),
            node("imap:Flat", "Flat", "", true),
        ]);
        let local = |n: &str| mapping.iter().find(|(m, _)| m == n).unwrap().1.clone();
        assert_eq!(local("Archive"), "archive");
        assert_eq!(local("Prosjekter"), "");
        assert_eq!(local("[Gmail]/All Mail"), "");
        assert_eq!(local("Prosjekter/Hytta/T&APg-mmer"), "imap:Prosjekter/Hytta/T&APg-mmer");

        // Two mailboxes fit Junk: the first listed wins until the account chooses the other, which then takes the
        // role with its subfolders while the first becomes an ordinary folder. A choice no longer listed is ignored.
        let boxes = [
            mb("INBOX", Some("/"), false, Some("inbox")),
            mb("Junk", Some("/"), false, Some("junk")),
            mb("Spam", Some("/"), false, Some("junk")),
            mb("Spam/Nyhetsbrev", Some("/"), false, None),
        ];
        let local = |mapping: &[(String, String)], n: &str| mapping.iter().find(|(m, _)| m == n).unwrap().1.clone();

        let (mapping, nodes) = folder_tree(&boxes, &Default::default());
        assert_eq!((local(&mapping, "Junk"), local(&mapping, "Spam")), ("junk".into(), "imap:Spam".into()));
        assert_eq!(nodes[1], node("imap:Spam/Nyhetsbrev", "Nyhetsbrev", "imap:Spam", true));

        let chosen = [("junk".to_string(), "Spam".to_string())].into();
        let (mapping, nodes) = folder_tree(&boxes, &chosen);
        assert_eq!((local(&mapping, "Junk"), local(&mapping, "Spam")), ("imap:Junk".into(), "junk".into()));
        assert_eq!(nodes, vec![
            node("imap:Junk", "Junk", "", true),
            node("imap:Spam/Nyhetsbrev", "Nyhetsbrev", "junk", true),
        ]);
        let (list, automatic) = super::standard_folder_choices(&boxes, &chosen);
        assert_eq!(list.len(), 3, "Inbox is not offered");
        assert_eq!(automatic.get("junk").map(String::as_str), Some("Junk"));

        let gone = [("junk".to_string(), "Søppel".to_string())].into();
        assert_eq!(local(&folder_tree(&boxes, &gone).0, "Junk"), "junk");
    }

    /// Verbatim from a live `imap.mail.com:993` LOGIN — the failure that got
    /// reported as a broken SSL/TLS connection, because the cause was buried
    /// under a message naming the port and security mode.
    #[test]
    fn recognizes_the_mail_dot_com_refusal() {
        assert!(is_auth_rejection(
            r#"no response: code: None, info: Some("authentication failed")"#
        ));
    }

    #[test]
    fn recognizes_the_common_provider_wordings() {
        for detail in [
            "[AUTHENTICATIONFAILED] Invalid credentials (Failure)",
            "[AUTHENTICATIONFAILED] AUTHENTICATE failed.",
            "NO LOGIN failed",
            "Invalid login or password",
        ] {
            assert!(is_auth_rejection(detail), "should classify: {detail}");
        }
    }

    // ── Cold-start transport classification ──────────────

    /// The two failures a launch-right-after-boot actually produces: bridge
    /// not yet bound to 127.0.0.1:1143, and resolved with no uplink because
    /// wifi is still associating. Both must be retried, not reported.
    #[test]
    fn retries_the_cold_start_failures() {
        let refused = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "Connection refused (os error 111)",
        ))
        .context("Failed to connect to IMAP server 127.0.0.1:1143");
        assert!(is_transient_transport(&refused));

        // Verbatim shape of the resolver failure — an uncategorised io::Error,
        // so only the text identifies it.
        let dns = anyhow::Error::new(std::io::Error::other(
            "failed to lookup address information: Temporary failure in name resolution",
        ))
        .context("Failed to connect to IMAP server imap.privateemail.com:993");
        assert!(is_transient_transport(&dns));
    }

    /// Real faults must fail on the first attempt. Retrying a wrong password
    /// or an untrusted cert only delays the message that explains it.
    #[test]
    fn does_not_retry_real_faults() {
        let auth = anyhow::anyhow!(
            "IMAP server mail.example.com:993 rejected the credentials for 'zero' \
             ([AUTHENTICATIONFAILED] Invalid credentials)"
        );
        assert!(!is_transient_transport(&auth));

        let tls = anyhow::Error::new(std::io::Error::other("certificate verify failed"))
            .context("TLS handshake failed for IMAP mail.example.com:993 using implicit TLS");
        assert!(!is_transient_transport(&tls));
    }

    /// A cert failure whose chain happens to mention a refused connection is
    /// still a cert failure — the TLS guard has to outrank the io::ErrorKind
    /// walk, or a pinning break would silently burn the whole backoff budget.
    #[test]
    fn tls_failure_outranks_a_refused_cause() {
        let mixed = anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "connection refused",
        ))
        .context("TLS handshake failed for IMAP 127.0.0.1:1143 using implicit TLS");
        assert!(!is_transient_transport(&mixed));
    }

    /// End-to-end proof the loop actually backs off and then gives up, rather
    /// than retrying forever or returning instantly. Ignored by default: it
    /// spends the real 15s budget. Run with
    /// `cargo test --lib exhausts_the_backoff_budget -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn exhausts_the_backoff_budget_then_reports() {
        let settings = crate::sync_state::MailServerSettings {
            protocol: "imap".into(),
            // Port 1 on loopback: nothing binds it, so every attempt is
            // refused immediately and only the sleeps take time.
            incoming_server: "127.0.0.1".into(),
            incoming_port: 1,
            incoming_username: "nobody".into(),
            incoming_password: "nothing".into(),
            incoming_security: "ssl".into(),
            smtp_server: String::new(),
            smtp_port: 0,
            smtp_username: String::new(),
            smtp_password: String::new(),
            smtp_security: String::new(),
            sync_interval_minutes: 5,
            folder_roles: Default::default(),
            inbox_push: true,
            idle_supported: false,
        };

        let started = std::time::Instant::now();
        let err = super::connect(&settings).await.unwrap_err();
        let elapsed = started.elapsed();

        assert!(
            elapsed >= std::time::Duration::from_secs(15),
            "should have spent the full 1+2+4+8s budget, took {elapsed:?}"
        );
        assert!(
            elapsed < std::time::Duration::from_secs(25),
            "should give up after the budget, not keep retrying; took {elapsed:?}"
        );
        let msg = format!("{:#}", err);
        assert!(
            msg.contains("Failed to connect to IMAP server 127.0.0.1:1"),
            "final error should be the underlying refusal, got: {msg}"
        );
    }

    /// Transport and protocol faults must keep the old, unmassaged message —
    /// telling someone to check their app password when the TCP stream died
    /// is the same misdirection in the other direction.
    #[test]
    fn leaves_transport_failures_alone() {
        for detail in [
            "connection reset by peer",
            "unexpected end of file",
            "io: broken pipe",
            "BAD Command unrecognized",
        ] {
            assert!(!is_auth_rejection(detail), "should not classify: {detail}");
        }
    }

    #[test]
    fn reads_a_plain_delivered_to() {
        let h = "Delivered-To: engineering@cortexist.com\r\nSubject: hi\r\n";
        assert_eq!(pick_delivered_to(h), "engineering@cortexist.com");
    }

    #[test]
    fn normalizes_case_so_it_can_be_compared_directly() {
        let h = "Delivered-To: Engineering@Cortexist.COM\r\n";
        assert_eq!(pick_delivered_to(h), "engineering@cortexist.com");
    }

    #[test]
    fn unwraps_an_angle_bracketed_address() {
        let h = "Delivered-To: Engineering Team <engineering@cortexist.com>\r\n";
        assert_eq!(pick_delivered_to(h), "engineering@cortexist.com");
    }

    #[test]
    fn falls_back_through_the_x_variants() {
        assert_eq!(
            pick_delivered_to("X-Original-To: engineering@cortexist.com\r\n"),
            "engineering@cortexist.com"
        );
        assert_eq!(
            pick_delivered_to("X-Envelope-To: engineering@cortexist.com\r\n"),
            "engineering@cortexist.com"
        );
    }

    #[test]
    fn prefers_delivered_to_over_the_x_variants() {
        let h = "X-Original-To: old@cortexist.com\r\nDelivered-To: engineering@cortexist.com\r\n";
        assert_eq!(pick_delivered_to(h), "engineering@cortexist.com");
    }

    #[test]
    fn header_name_matching_is_not_a_substring_match() {
        // Must not be mistaken for Delivered-To.
        let h = "X-Not-Delivered-To-Anyone: nobody@x.com\r\n";
        assert_eq!(pick_delivered_to(h), "");
    }

    /// Absent or unparsable ⇒ empty, which the caller stores as NULL. That's
    /// what makes the mailbox filter fail *open* rather than hiding the message.
    #[test]
    fn missing_or_empty_header_yields_nothing() {
        assert_eq!(pick_delivered_to(""), "");
        assert_eq!(pick_delivered_to("Subject: hi\r\nFrom: a@b.com\r\n"), "");
        assert_eq!(pick_delivered_to("Delivered-To:   \r\n"), "");
        assert_eq!(pick_delivered_to("garbage without a colon\r\n"), "");
    }
}

/// Reverse IMAP quoted-string escaping: `\\` → `\`, `\"` → `"`. Leaves
/// unquoted/atom-parsed labels unchanged.
fn unescape_imap_quoted(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&next) = chars.peek() {
                if next == '\\' || next == '"' {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

fn flag_to_str(flag: &Flag<'_>) -> String {
    match flag {
        Flag::Seen => "\\Seen".to_string(),
        Flag::Answered => "\\Answered".to_string(),
        Flag::Flagged => "\\Flagged".to_string(),
        Flag::Deleted => "\\Deleted".to_string(),
        Flag::Draft => "\\Draft".to_string(),
        Flag::Recent => "\\Recent".to_string(),
        Flag::MayCreate => "\\*".to_string(),
        Flag::Custom(s) => s.to_string(),
    }
}

/// The FETCH items for a message's list entry; Gmail adds its labels.
fn envelope_query(is_gmail: bool) -> &'static str {
    if is_gmail {
        "(UID FLAGS X-GM-LABELS BODY.PEEK[HEADER.FIELDS (FROM TO CC REPLY-TO SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES THREAD-INDEX DELIVERED-TO X-ORIGINAL-TO X-ENVELOPE-TO LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)])"
    } else {
        "(UID FLAGS BODY.PEEK[HEADER.FIELDS (FROM TO CC REPLY-TO SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES THREAD-INDEX DELIVERED-TO X-ORIGINAL-TO X-ENVELOPE-TO LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)])"
    }
}

/// A message's list entry from an `envelope_query` response; body and preview are fetched on demand.
fn envelope_info(uid: u32, fetch: &Fetch) -> EnvelopeInfo {
    let envelope = parse_envelope(fetch);
    let thread = parse_thread_headers(fetch);
    let unsubscribe = parse_list_unsubscribe(fetch);
    EnvelopeInfo {
        uid,
        from_name: envelope.0,
        from_email: envelope.1,
        delivered_to: parse_delivered_to(fetch),
        to_list: envelope.2,
        cc_list: envelope.3,
        reply_to: envelope.4,
        message_id: envelope.5,
        in_reply_to: thread.0,
        references: thread.1,
        thread_index: thread.2,
        list_unsubscribe: unsubscribe.0,
        list_unsubscribe_post: unsubscribe.1,
        subject: envelope.6,
        date: envelope.7,
        is_read: has_flag(fetch, Flag::Seen),
        is_starred: has_flag(fetch, Flag::Flagged),
        is_completed: has_completed(fetch),
        is_replied: has_flag(fetch, Flag::Answered),
        has_attachment: envelope.8,
        preview: String::new(),
        body: String::new(),
        auth_results: String::new(),
        raw_headers: String::new(),
        reaction: String::new(),
        labels: extract_gmail_labels(fetch),
        attachments: Vec::new(),
    }
}

/// Extract sender name and email from IMAP envelope.
fn parse_envelope(fetch: &Fetch) -> (String, String, Vec<(String, String)>, Vec<(String, String)>, String, String, String, String, bool) {
    // Built from the raw header literal, never ENVELOPE: Proton Bridge writes illegal quoted strings for some
    // non-ASCII names there, and imap-proto then rejects the whole FETCH (see `parse_delivered_to` for one section).
    let raw = match fetch.header() {
        Some(h) => h,
        None => return Default::default(),
    };
    let msg = match mail_parser::MessageParser::default().parse_headers(raw) {
        Some(m) => m,
        None => return Default::default(),
    };

    fn pair(a: &mail_parser::Addr<'_>) -> (String, String) {
        (
            a.name().map(|n| n.trim().to_string()).unwrap_or_default(),
            a.address().map(|e| e.trim().to_string()).unwrap_or_default(),
        )
    }
    fn list(addr: Option<&mail_parser::Address<'_>>) -> Vec<(String, String)> {
        addr.map(|a| a.iter().map(pair).collect()).unwrap_or_default()
    }

    let (from_name, from_email) = msg.from().and_then(|a| a.first()).map(pair).unwrap_or_default();
    let to_list = list(msg.to());
    let cc_list = list(msg.cc());
    let reply_to = msg.reply_to().and_then(|a| a.first()).map(|a| pair(a).1).unwrap_or_default();
    // Keep the angle brackets: the rest of the app stores Message-IDs as the
    // header value, which is how ENVELOPE delivered them.
    let message_id = msg.message_id().map(|m| format!("<{}>", m.trim_matches(|c| c == '<' || c == '>'))).unwrap_or_default();
    let subject = msg.subject().map(|s| s.trim().to_string()).unwrap_or_default();
    let date = msg
        .date()
        .map(|d| d.to_rfc3339())
        .or_else(|| {
            // mail-parser gave up on the date; fall back to the raw header text
            // and the loose parsers below, as before.
            msg.header_raw("Date").map(|d| {
                DateTime::parse_from_rfc2822(d.trim())
                    .map(|dt| dt.to_rfc3339())
                    .unwrap_or_else(|_| parse_loose_date(d).unwrap_or_else(|| d.trim().to_string()))
            })
        })
        .unwrap_or_default();

    // has_attachment is detected during the body-fetch pass (see second pass below)
    // where we have the full RFC 822 bytes available for MIME inspection.
    let has_attachment = false;

    (from_name, from_email, to_list, cc_list, reply_to, message_id, subject, date, has_attachment)
}

/// In-Reply-To and References from the fetched header block, each id in
/// `<id>` form like `message_id`; References space-separated, oldest first.
fn parse_thread_headers(fetch: &Fetch) -> (String, String, String) {
    let Some(msg) = fetch.header().and_then(|raw| mail_parser::MessageParser::default().parse_headers(raw)) else {
        return Default::default();
    };
    let ids = |v: &mail_parser::HeaderValue<'_>| -> Vec<String> {
        v.as_text_list()
            .unwrap_or_default()
            .iter()
            .map(|id| id.trim().trim_matches(|c| c == '<' || c == '>'))
            .filter(|id| !id.is_empty())
            .map(|id| format!("<{}>", id))
            .collect()
    };
    let in_reply_to = ids(msg.in_reply_to()).into_iter().next().unwrap_or_default();
    let thread_index: String = msg.header_raw("Thread-Index").unwrap_or_default().split_whitespace().collect();
    (in_reply_to, ids(msg.references()).join(" "), thread_index)
}

/// List-Unsubscribe as sent with folding removed, and whether List-Unsubscribe-Post offers One-Click.
fn parse_list_unsubscribe(fetch: &Fetch) -> (String, bool) {
    let Some(msg) = fetch.header().and_then(|raw| mail_parser::MessageParser::default().parse_headers(raw)) else {
        return Default::default();
    };
    let targets: String = msg.header_raw("List-Unsubscribe").unwrap_or_default().split_whitespace().collect();
    let one_click = msg.header_raw("List-Unsubscribe-Post")
        .is_some_and(|v| v.split_whitespace().collect::<String>().eq_ignore_ascii_case("List-Unsubscribe=One-Click"));
    (targets, one_click)
}

/// The targets of a List-Unsubscribe value: each `<…>` entry, in order.
pub fn unsubscribe_targets(value: &str) -> Vec<String> {
    value.split('<').skip(1).filter_map(|s| s.split_once('>')).map(|(t, _)| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// Parse loose date formats commonly seen in IMAP envelopes.
fn parse_loose_date(s: &str) -> Option<String> {
    // Try without day name: "10 Mar 2025 14:30:00 +0000"
    let formats = [
        "%d %b %Y %H:%M:%S %z",
        "%d %b %Y %H:%M:%S",
        "%a, %d %b %Y %H:%M:%S %z",
    ];
    for fmt in &formats {
        if let Ok(dt) = DateTime::parse_from_str(s.trim(), fmt) {
            return Some(dt.to_rfc3339());
        }
    }
    // Last resort: try chrono's parser for NaiveDateTime without timezone
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(s.trim(), "%d %b %Y %H:%M:%S") {
        let dt = ndt.and_utc();
        return Some(dt.to_rfc3339());
    }
    None
}

/// Extract a short plain-text preview (~200 chars) from a raw MIME message snippet.
///
/// Guarantee: the returned string is never empty if the message was parsed at
/// all. A genuinely textless message (e.g. attachment-only) yields a single
/// space so callers can distinguish "fetched, nothing to preview" from
/// "envelope-only, preview not yet fetched" (which stays as `""`).
pub(crate) fn extract_preview(raw: &str) -> String {
    let result = extract_preview_inner(raw);
    if result.is_empty() { " ".to_string() } else { result }
}

fn extract_preview_inner(raw: &str) -> String {
    if let Some(msg) = mail_parser::MessageParser::default().parse(raw.as_bytes()) {
        // Prefer plain text part, but skip it if it looks like CSS/code
        if let Some(text) = msg.body_text(0) {
            let trimmed = text.trim();
            if !trimmed.is_empty() && !looks_like_css(trimmed) {
                let cleaned = clean_preview(&text);
                if !cleaned.is_empty() {
                    return cleaned;
                }
            }
        }
        // Fall back to HTML stripped of tags and style/script/hidden content.
        // Email marketers routinely open with a hidden preheader stuffed with
        // invisible spacer characters, so an initial preview that reduces to
        // empty or a handful of punctuation marks isn't meaningful — retry
        // the next HTML part.
        for idx in 0..msg.parts.len().max(1) {
            if let Some(html) = msg.body_html(idx) {
                let cleaned = clean_preview(&strip_html_tags(&html));
                if has_visible_text(&cleaned) {
                    return cleaned;
                }
            }
        }
        // Last resort: plain text part even if it's mostly whitespace.
        if let Some(text) = msg.body_text(0) {
            return clean_preview(&text);
        }
    }
    // Fallback: skip headers, strip tags from body
    if let Some(body) = raw.split("\r\n\r\n").nth(1) {
        return clean_preview(&strip_html_tags(body));
    }
    String::new()
}

/// Cheap combining-mark check covering the three core Unicode ranges. We
/// don't need perfect coverage — the goal is to drop stray combining diacritics
/// that marketing preheaders leave over base characters to pad the preview.
fn is_combining_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | // Combining Diacritical Marks
        0x1AB0..=0x1AFF | // Combining Diacritical Marks Extended
        0x1DC0..=0x1DFF | // Combining Diacritical Marks Supplement
        0x20D0..=0x20FF | // Combining Diacritical Marks for Symbols
        0xFE20..=0xFE2F)  // Combining Half Marks
}

/// Return true if `s` has at least a few printable, non-punctuation characters.
/// Used to reject preview strings that reduce to only spacer punctuation after
/// invisible characters are stripped.
fn has_visible_text(s: &str) -> bool {
    s.chars().filter(|c| c.is_alphanumeric()).count() >= 3
}

/// Metadata for a single MIME attachment part.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AttachmentMeta {
    pub filename: String,
    pub mime_type: String,
    pub size: usize,
}

/// Every attachment as `(filename, MIME type, bytes)`. A winmail.dat part is
/// replaced by the files inside it, typed by their names like any other attachment.
fn attachment_parts(raw: &str) -> Vec<(String, String, Option<Vec<u8>>)> {
    use mail_parser::MimeHeaders;

    let mut result = Vec::new();
    let Some(msg) = mail_parser::MessageParser::default().parse(raw.as_bytes()) else { return result };
    let shown = inline_image_cids(&msg);
    let mut idx = 0;
    while let Some(part) = msg.attachment(idx) {
        idx += 1;
        if part_cid(part).is_some_and(|cid| shown.contains(cid)) {
            continue;
        }
        let filename = part.attachment_name()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or("attachment")
            .to_string();
        let mime_type = part.content_type().map(|ct| {
            let sub = ct.c_subtype.as_deref().unwrap_or("octet-stream");
            format!("{}/{}", ct.c_type.as_ref(), sub)
        }).unwrap_or_else(|| "application/octet-stream".to_string());
        let bytes: Option<Vec<u8>> = Some(part.contents().to_vec());
        let is_tnef = mime_type.eq_ignore_ascii_case(crate::tnef::MIME_TYPE)
            || filename.eq_ignore_ascii_case("winmail.dat");
        if let (true, Some(data)) = (is_tnef, &bytes) {
            // An undecodable winmail.dat stays listed as itself.
            if let Ok(t) = crate::tnef::decode(data) {
                for f in t.files {
                    let mime = mime_guess::from_path(&f.filename).first_or_octet_stream().essence_str().to_string();
                    result.push((f.filename, mime, Some(f.data)));
                }
                continue;
            }
        }
        result.push((filename, mime_type, bytes));
    }
    result
}

fn part_cid<'a>(part: &'a mail_parser::MessagePart<'_>) -> Option<&'a str> {
    use mail_parser::MimeHeaders;
    part.content_id().map(|id| id.trim_matches(|c| c == '<' || c == '>')).filter(|id| !id.is_empty())
}

/// Content-IDs of image parts the body shows: referenced by `cid:` in the HTML, or marked inline.
fn inline_image_cids(msg: &mail_parser::Message<'_>) -> std::collections::HashSet<String> {
    use mail_parser::MimeHeaders;
    let html = msg.body_html(0).unwrap_or_default();
    msg.parts.iter()
        .filter(|p| p.content_type().is_some_and(|ct| ct.c_type.eq_ignore_ascii_case("image")))
        .filter_map(|p| {
            let cid = part_cid(p)?;
            let inline = p.content_disposition().is_some_and(|d| d.is_inline());
            (inline || html.contains(&format!("cid:{cid}"))).then(|| cid.to_string())
        })
        .collect()
}

/// Extract metadata (filename, MIME type, size) for every attachment in the message.
pub fn extract_attachment_meta(raw: &str) -> Vec<AttachmentMeta> {
    attachment_parts(raw)
        .into_iter()
        .map(|(filename, mime_type, bytes)| AttachmentMeta { filename, mime_type, size: bytes.map_or(0, |b| b.len()) })
        .collect()
}

/// Extract the raw bytes for attachment at `idx` from a raw RFC 822 message.
/// Returns `(filename, bytes)` or `None` if the index is out of range.
pub fn extract_attachment_bytes(raw: &str, idx: usize) -> Option<(String, Vec<u8>)> {
    let (filename, _, bytes) = attachment_parts(raw).into_iter().nth(idx)?;
    Some((filename, bytes?))
}

/// Detect if text content looks like CSS rather than readable email body.
fn looks_like_css(text: &str) -> bool {
    let end = text.char_indices().nth(300).map(|(i, _)| i).unwrap_or(text.len());
    let sample = &text[..end];
    let brace_count = sample.chars().filter(|&c| c == '{' || c == '}').count();
    brace_count >= 3 || sample.contains("!important") || sample.contains("font-weight:") || sample.contains("line-height:")
}

/// Strip HTML tags and content inside style/script and visually-hidden
/// elements (preheader spacers). Handles the common inline-style patterns
/// used by marketing mail: `display:none`, `visibility:hidden`, `opacity:0`,
/// and Outlook's `mso-hide:all`.
pub(crate) fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut skip_verbatim = false;                 // inside <style> / <script>
    let mut hidden_stack: Vec<String> = Vec::new(); // nested hidden elements
    let mut tag_buf = String::new();
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag_buf.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let tag_lower = tag_buf.to_lowercase();

                // style/script — skip their text content wholesale
                if tag_lower.starts_with("style") || tag_lower.starts_with("script") {
                    skip_verbatim = true;
                } else if tag_lower.starts_with("/style") || tag_lower.starts_with("/script") {
                    skip_verbatim = false;
                }

                // Extract the element name (first word after "/" if closing).
                let is_closing = tag_lower.starts_with('/');
                let name: String = tag_lower
                    .trim_start_matches('/')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                let is_self_closing = tag_buf.trim_end().ends_with('/');

                // A line break or block boundary separates words: "Hei<br>Da" reads "Hei Da".
                if !skip_verbatim && hidden_stack.is_empty() && is_break_tag(&name) {
                    out.push(' ');
                }

                if !name.is_empty() {
                    if is_closing {
                        // Pop the innermost matching hidden element.
                        if let Some(pos) = hidden_stack.iter().rposition(|n| n == &name) {
                            hidden_stack.truncate(pos);
                        }
                    } else if !is_self_closing && is_hidden_tag(&tag_lower) {
                        hidden_stack.push(name);
                    }
                }

                tag_buf.clear();
            }
            _ if in_tag => { tag_buf.push(ch); }
            _ if !skip_verbatim && hidden_stack.is_empty() => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Heuristic: does this opening tag's attribute blob indicate the element is
/// visually hidden? Operates on the already-lowercased tag contents, e.g.
/// `div style="display:none; ...; mso-hide:all"`.
fn is_hidden_tag(tag_lower: &str) -> bool {
    // Collapse whitespace so "display : none" matches too.
    let normalized: String = tag_lower.chars().filter(|c| !c.is_whitespace()).collect();
    normalized.contains("display:none")
        || normalized.contains("visibility:hidden")
        || normalized.contains("opacity:0")
        || normalized.contains("max-height:0")
        || normalized.contains("mso-hide:all")
        || normalized.contains("hidden=\"true\"")
        || normalized.contains("hidden=true")
}

/// Elements whose start or end separates the text around them.
fn is_break_tag(name: &str) -> bool {
    matches!(name, "br" | "p" | "div" | "li" | "tr" | "td" | "th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote")
}

/// The list preview of a stored HTML body, or None when it holds no visible text.
pub(crate) fn preview_of_html(html: &str) -> Option<String> {
    let cleaned = clean_preview(&strip_html_tags(html));
    has_visible_text(&cleaned).then_some(cleaned)
}

/// Named and numeric HTML character references as the characters they stand for. The result is
/// plain text; anything that is not a complete, known reference stays as written.
pub(crate) fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // The longest HTML5 entity name is 31 characters.
        let end = rest.bytes().take(34).position(|b| b == b';');
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let Some(number) = name.strip_prefix('#') else {
                return quick_xml::escape::resolve_html5_entity(name).map(str::to_string);
            };
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            match code {
                // HTML reads these as Windows-1252.
                0x80..=0x9F => Some(decode_charset("windows-1252", &[code as u8])),
                _ => char::from_u32(code).filter(|&c| c != '\0').map(String::from),
            }
        });
        match (decoded, end) {
            (Some(decoded), Some(end)) => {
                out.push_str(&decoded);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A stored preview as the list shows it: rows saved with HTML entities are decoded on reading.
pub(crate) fn display_preview(stored: String) -> String {
    if !stored.contains('&') {
        return stored;
    }
    let cleaned = clean_preview(&stored);
    // A single space means "fetched, nothing to preview"; empty would fetch it again.
    if cleaned.is_empty() { " ".to_string() } else { cleaned }
}

/// Decode entities, collapse whitespace and truncate to ~200 chars for the message list.
fn clean_preview(text: &str) -> String {
    let decoded = decode_entities(text);
    let trimmed = decoded.trim_start_matches('\u{FEFF}');
    // Strip zero-width and other invisible Unicode characters used as email preview spacers.
    // U+034F (COMBINING GRAPHEME JOINER) shows up rendered as `͏` and is a
    // favorite preheader filler; the combining-mark ranges below catch stray
    // diacritics left behind by Gmail-style spacer trickery.
    let stripped: String = trimmed.chars().filter(|&c| !matches!(c,
        '\u{034F}' |
        '\u{00AD}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' |
        '\u{180E}' |
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{200E}' | '\u{200F}' |
        '\u{202A}' | '\u{202B}' | '\u{202C}' | '\u{202D}' | '\u{202E}' |
        '\u{2028}' | '\u{2029}' | '\u{2060}' | '\u{2061}' | '\u{2062}' | '\u{2063}' | '\u{2064}' |
        '\u{FEFF}' |
        '\u{3164}' | '\u{FFA0}'
    ) && !is_combining_mark(c)).collect();
    let collapsed: String = stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.len() > 200 {
        let mut end = 200;
        while !collapsed.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}…", &collapsed[..end])
    } else {
        collapsed
    }
}

/// Decode RFC 2047 encoded-words in a MIME header value.
/// Handles `=?charset?Q?...?=` (quoted-printable) and `=?charset?B?...?=` (base64).
pub fn decode_mime_header(input: &str) -> String {
    // Fast path: no encoded-words
    if !input.contains("=?") {
        return input.to_string();
    }

    let mut result = String::with_capacity(input.len());
    let mut remaining = input;

    while let Some(start) = remaining.find("=?") {
        // Text before the encoded-word
        let prefix = &remaining[..start];
        // Only add whitespace-only prefix between adjacent encoded-words if it's not just spacing
        if !prefix.is_empty() && (!result.ends_with('?') || prefix.trim().len() > 0) {
            result.push_str(prefix);
        }
        remaining = &remaining[start + 2..];

        let Some(q1) = remaining.find('?') else {
            result.push_str("=?");
            break;
        };
        let charset = &remaining[..q1];
        remaining = &remaining[q1 + 1..];

        // Parse encoding (Q or B)
        let Some(q2) = remaining.find('?') else {
            result.push_str(&format!("=?{}?", charset));
            break;
        };
        let encoding = &remaining[..q2];
        remaining = &remaining[q2 + 1..];

        let Some(end) = remaining.find("?=") else {
            result.push_str(&format!("=?{}?{}?", charset, encoding));
            break;
        };
        let encoded_text = &remaining[..end];
        remaining = &remaining[end + 2..];

        // Decode the payload bytes
        let decoded_bytes = match encoding.to_ascii_uppercase().as_str() {
            "Q" => decode_quoted_printable_header(encoded_text),
            "B" => base64::engine::general_purpose::STANDARD
                .decode(encoded_text)
                .unwrap_or_else(|_| encoded_text.as_bytes().to_vec()),
            _ => encoded_text.as_bytes().to_vec(),
        };

        // Convert decoded bytes using the specified charset
        let decoded = decode_charset(charset, &decoded_bytes);
        result.push_str(&decoded);
    }

    // Append any remaining text
    result.push_str(remaining);
    result
}

/// Decode quoted-printable bytes in an RFC 2047 Q-encoded word.
/// In Q-encoding, underscores represent spaces and =XX is a hex byte.
fn decode_quoted_printable_header(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'_' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'=' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(
                &String::from_utf8_lossy(&bytes[i + 1..i + 3]),
                16,
            ) {
                out.push(byte);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Decode bytes from a given charset to a UTF-8 String.
fn decode_charset(charset: &str, bytes: &[u8]) -> String {
    match charset.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" => String::from_utf8_lossy(bytes).to_string(),
        "ISO-8859-1" | "LATIN1" | "LATIN-1" => {
            bytes.iter().map(|&b| b as char).collect()
        }
        "ISO-8859-15" | "LATIN9" => {
            // ISO-8859-15 is mostly ISO-8859-1 with a few overrides
            bytes.iter().map(|&b| match b {
                0xA4 => '\u{20AC}', // Euro sign
                0xA6 => '\u{0160}', // Š
                0xA8 => '\u{0161}', // š
                0xB4 => '\u{017D}', // Ž
                0xB8 => '\u{017E}', // ž
                0xBC => '\u{0152}', // Œ
                0xBD => '\u{0153}', // œ
                0xBE => '\u{0178}', // Ÿ
                _ => b as char,
            }).collect()
        }
        "US-ASCII" | "ASCII" => String::from_utf8_lossy(bytes).to_string(),
        "WINDOWS-1252" | "CP1252" => {
            bytes.iter().map(|&b| match b {
                0x80 => '\u{20AC}',
                0x85 => '\u{2026}',
                0x91 => '\u{2018}',
                0x92 => '\u{2019}',
                0x93 => '\u{201C}',
                0x94 => '\u{201D}',
                0x96 => '\u{2013}',
                0x97 => '\u{2014}',
                _ => b as char,
            }).collect()
        }
        _ => {
            // Fallback: try UTF-8, then latin1
            String::from_utf8(bytes.to_vec())
                .unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect())
        }
    }
}

/// The header section of a raw RFC 822 message: everything before the first
/// blank line. A message with no body separator is all header.
pub(crate) fn extract_raw_headers(raw: &str) -> &str {
    let end = [raw.find("\r\n\r\n"), raw.find("\n\n")].into_iter().flatten().min();
    end.map_or(raw, |i| &raw[..i])
}

/// Unfolded header fields of a header block, topmost first, names lower-cased.
fn header_fields(block: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in block.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            out.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    out
}

/// The organisation-level domain of a host name ("mx1.mail.example.co.uk" → "example.co.uk").
/// None for an IP literal or a single-label name.
fn registrable_domain(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() { return None; }
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    if n < 2 { return None; }
    let two_level_suffix = n >= 3 && labels[n - 1].len() == 2
        && matches!(labels[n - 2], "co" | "com" | "net" | "org" | "gov" | "ac" | "edu");
    Some(labels[n - if two_level_suffix { 3 } else { 2 }..].join("."))
}

/// The word following `key` in a Received header, stripped of brackets.
fn received_word(received: &str, key: &str) -> Option<String> {
    let mut words = received.split_whitespace();
    while let Some(w) = words.next() {
        if w.eq_ignore_ascii_case(key) {
            return words.next().map(|s| s.trim_matches(|c| "[]();".contains(c)).to_ascii_lowercase());
        }
    }
    None
}

/// Whether a Received hop came from outside the organisation whose domains are `own`. The connecting
/// host is read from the TCP information the receiving server wrote, never from the HELO name the
/// sender chose: "(rdns [ip])" (Postfix, Sendmail), "([ip] helo=…)" after the verified name (Exim).
/// Exchange writes only "(ip)"; a private address there is internal, and a public one, which
/// Microsoft 365 also uses between its own servers, falls back to the HELO name.
fn received_from_outside(received: &str, own: &[String]) -> bool {
    let by = received_word(received, "by").and_then(|b| registrable_domain(&b));
    let outside_name = |name: &str| registrable_domain(name).is_some_and(|d| !own.contains(&d) && by.as_ref() != Some(&d));
    let outside_ip = |ip: std::net::IpAddr| match ip {
        std::net::IpAddr::V4(v4) => !(v4.is_loopback() || v4.is_private() || v4.is_link_local()),
        std::net::IpAddr::V6(v6) => !(v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00),
    };
    let lower = received.to_ascii_lowercase();
    let Some(from) = received_word(received, "from") else { return false };
    let after_from = lower.find("from ").map_or("", |i| &lower[i + 5..]);
    let tcp = after_from.split_once('(').filter(|(before, _)| !before.contains(" by ")).and_then(|(_, rest)| rest.split_once(')')).map(|(t, _)| t.trim());
    let Some(tcp) = tcp else {
        return match from.parse() { Ok(ip) => outside_ip(ip), Err(_) => outside_name(&from) };
    };
    let bracket_ip = tcp.split_once('[').and_then(|(_, r)| r.split_once(']')).and_then(|(ip, _)| ip.trim_start_matches("ipv6:").parse().ok());
    let Some(ip) = bracket_ip else {
        return match tcp.parse() {
            Ok(ip) if !outside_ip(ip) => false,
            _ => from.parse().map_or_else(|_| outside_name(&from), outside_ip),
        };
    };
    let rdns = if tcp.contains("helo=") { Some(from.as_str()) } else { tcp.split('[').next().map(str::trim).filter(|n| n.contains('.') && !n.contains(' ')) };
    match rdns.filter(|n| n.parse::<std::net::IpAddr>().is_err()) {
        Some(name) => outside_name(name),
        None => outside_ip(ip),
    }
}

/// Methods taken from one Authentication-Results value, with the authserv-id when it names one.
/// Each item after a `;` is a result; the first item is the authserv-id unless it is a result.
fn auth_items(value: &str) -> (Option<String>, Vec<(String, String)>) {
    let mut id = None;
    let mut results = Vec::new();
    for (i, item) in value.split(';').map(str::trim).enumerate() {
        let lower = item.to_ascii_lowercase();
        if i == 0 && !lower.contains('=') {
            id = lower.split_whitespace().next().map(str::to_string);
            continue;
        }
        let Some((method, rest)) = lower.split_once('=') else { continue };
        if !matches!(method.trim(), "spf" | "dkim" | "dmarc") { continue; }
        let result: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if !result.is_empty() { results.push((method.trim().to_string(), result)); }
    }
    (id, results)
}

/// SPF, DKIM and DMARC results as the receiving server recorded them (RFC 8601), as a compact
/// summary like "spf=pass dkim=pass dmarc=pass"; empty when the receiving server recorded none.
///
/// A sender's own server may write Authentication-Results before the message leaves (Microsoft 365
/// writes "dkim=none … dmarc=none"); those lie below the Received header of the hop into the
/// receiving organisation and are ignored. Above that hop, headers whose authserv-id shares the
/// IMAP host's domain are trusted; failing that, the topmost one and any with its authserv-id.
/// ARC-Authentication-Results (highest i=) is read only when no Authentication-Results is trusted.
/// Each method comes from the topmost trusted header that reports it; several DKIM results there: pass wins.
pub(crate) fn extract_auth_results(raw: &str, imap_host: &str) -> String {
    let own_domain = registrable_domain(imap_host);
    let mut own: Vec<String> = own_domain.iter().cloned().collect();
    let mut ar: Vec<String> = Vec::new();
    let mut arc: Vec<(u32, String)> = Vec::new();
    for (name, value) in header_fields(extract_raw_headers(raw)) {
        match name.as_str() {
            "received" => {
                if received_from_outside(&value, &own) { break; }
                own.extend(received_word(&value, "by").and_then(|b| registrable_domain(&b)));
            }
            "authentication-results" => ar.push(value),
            "arc-authentication-results" => {
                let (first, rest) = value.split_once(';').unwrap_or((&value, ""));
                let i = first.trim().strip_prefix("i=").and_then(|n| n.trim().parse().ok()).unwrap_or(0);
                arc.push((i, rest.to_string()));
            }
            _ => {}
        }
    }

    let parsed: Vec<_> = ar.iter().map(|v| auth_items(v)).collect();
    let matching: Vec<&Vec<(String, String)>> = parsed.iter()
        .filter(|(id, _)| own_domain.is_some() && id.as_deref().and_then(registrable_domain) == own_domain)
        .map(|(_, r)| r)
        .collect();
    let trusted: Vec<&Vec<(String, String)>> = if !matching.is_empty() {
        matching
    } else if let Some((top_id, _)) = parsed.first() {
        parsed.iter().enumerate()
            .filter(|(i, (id, _))| *i == 0 || (top_id.is_some() && id == top_id))
            .map(|(_, (_, r))| r)
            .collect()
    } else {
        Vec::new()
    };
    let arc_items;
    let trusted = if trusted.is_empty() {
        match arc.iter().max_by_key(|(i, _)| *i) {
            Some((_, v)) => { arc_items = auth_items(v).1; vec![&arc_items] }
            None => return String::new(),
        }
    } else {
        trusted
    };

    let mut parts = Vec::new();
    for method in ["spf", "dkim", "dmarc"] {
        let header = trusted.iter().find(|r| r.iter().any(|(m, _)| m == method));
        let mut results = header.into_iter().flat_map(|r| r.iter()).filter(|(m, _)| m == method).map(|(_, r)| r.as_str());
        let first = results.next();
        let chosen = if method == "dkim" && first != Some("pass") {
            results.find(|r| *r == "pass").or(first)
        } else {
            first
        };
        if let Some(r) = chosen { parts.push(format!("{method}={r}")); }
    }
    parts.join(" ")
}

#[cfg(test)]
mod auth_results_tests {
    use super::extract_auth_results;

    const HOST: &str = "imap.receiver.example";
    const BORDER: &str = "Received: from mail.sender.test (mail.sender.test [203.0.113.5])\r\n by mx1.receiver.example with ESMTPS; Mon, 7 Dec 2026 10:00:00 +0000\r\n";
    const M365_SENDER: &str = "Authentication-Results: dkim=none (message not signed)\r\n header.d=none;dmarc=none action=none header.from=sender.test;\r\n";

    fn msg(headers: &str) -> String { format!("{headers}Subject: x\r\n\r\nbody\r\n") }

    #[test]
    fn sender_side_m365_header_below_the_receiving_one_is_ignored() {
        let raw = msg(&format!("Authentication-Results: mx1.receiver.example; spf=pass smtp.mailfrom=sender.test;\r\n dkim=pass header.d=sender.test; dmarc=pass header.from=sender.test\r\n{BORDER}{M365_SENDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=pass dkim=pass dmarc=pass");
    }

    #[test]
    fn receiving_header_without_authserv_match_falls_back_to_the_topmost() {
        let raw = msg(&format!("Authentication-Results: spf=pass (sender IP is 203.0.113.5) smtp.mailfrom=sender.test; dkim=pass (signature was verified) header.d=sender.test;dmarc=pass action=none header.from=sender.test;compauth=pass reason=100\r\n{M365_SENDER}{BORDER}"));
        assert_eq!(extract_auth_results(&raw, "outlook.office365.com"), "spf=pass dkim=pass dmarc=pass");
    }

    #[test]
    fn a_real_failure_is_kept() {
        let raw = msg(&format!("Authentication-Results: mx1.receiver.example; spf=fail smtp.mailfrom=sender.test; dkim=fail header.d=sender.test; dmarc=fail header.from=sender.test\r\n{BORDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=fail dkim=fail dmarc=fail");
    }

    #[test]
    fn only_a_sender_side_header_gives_no_summary() {
        let raw = msg(&format!("{BORDER}{M365_SENDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "");
    }

    #[test]
    fn folded_header_is_read_whole() {
        let raw = msg(&format!("Authentication-Results: mx1.receiver.example;\r\n\tspf=softfail\r\n\t smtp.mailfrom=sender.test;\r\n\tdkim=none;\r\n\tdmarc=none\r\n{BORDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=softfail dkim=none dmarc=none");
    }

    #[test]
    fn several_dkim_results_pass_wins() {
        let raw = msg(&format!("Authentication-Results: mx1.receiver.example; dkim=fail header.d=old.test; dkim=pass header.d=sender.test; spf=pass\r\n{BORDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=pass dkim=pass");
    }

    // Microsoft 365 as documented: hops between its own servers carry public IPv6 addresses in "(ip)",
    // the border hop "(ip)" of the sender, and the receiving header no authserv-id.
    const M365_INBOUND: &str = "Received: from AM0PR04MB1234.eurprd04.prod.outlook.com (2603:10a6:208:16a::14) by DB9PR04MB5678.eurprd04.prod.outlook.com (2603:10a6:10:2c1::9) with Microsoft SMTP Server; Mon, 7 Dec 2026 10:00:02 +0000\r\n\
        Received: from DU6PEPF0000A7E1.eurprd02.prod.outlook.com (2603:10a6:10:42::cafe) by AM0PR04MB1234.eurprd04.prod.outlook.com (2603:10a6:208:16a::14) with Microsoft SMTP Server; Mon, 7 Dec 2026 10:00:01 +0000\r\n\
        Authentication-Results: spf=pass (sender IP is 203.0.113.5) smtp.mailfrom=sender.test; dkim=none (message not signed) header.d=none;dmarc=fail action=quarantine header.from=sender.test;compauth=fail reason=001\r\n";

    #[test]
    fn m365_internal_hops_are_crossed_and_a_header_below_the_border_is_not_read() {
        let border = "Received: from mx.outlook.com (203.0.113.5) by DU6PEPF0000A7E1.mail.protection.outlook.com (10.167.8.40) with Microsoft SMTP Server; Mon, 7 Dec 2026 10:00:00 +0000\r\n";
        let forged = "Authentication-Results: spf=pass smtp.mailfrom=sender.test; dkim=pass header.d=sender.test; dmarc=pass header.from=sender.test\r\n";
        let raw = msg(&format!("{M365_INBOUND}{border}{forged}"));
        assert_eq!(extract_auth_results(&raw, "outlook.office365.com"), "spf=pass dkim=none dmarc=fail");
    }

    #[test]
    fn a_helo_in_the_receiving_domain_does_not_admit_a_forged_header() {
        let border = "Received: from relay.receiver.example (unknown [203.0.113.5]) by mx1.receiver.example with ESMTPS; Mon, 7 Dec 2026 10:00:00 +0000\r\n";
        let forged = "Authentication-Results: mx1.receiver.example; dkim=pass header.d=sender.test\r\n";
        let raw = msg(&format!("Authentication-Results: mx1.receiver.example; spf=pass smtp.mailfrom=sender.test; dkim=fail header.d=sender.test; dmarc=fail header.from=sender.test\r\n{border}{forged}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=pass dkim=fail dmarc=fail");
    }

    #[test]
    fn arc_is_read_only_without_a_trusted_header() {
        let raw = msg(&format!("ARC-Authentication-Results: i=1; relay.test; spf=fail\r\nARC-Authentication-Results: i=2; mx1.receiver.example; spf=pass; dkim=pass\r\n{BORDER}"));
        assert_eq!(extract_auth_results(&raw, HOST), "spf=pass dkim=pass");
    }
}

/// The emoji when the message is a reaction, or empty: an RFC 9078 part with
/// `Content-Disposition: reaction`, Gmail's `text/vnd.google.email-reaction+json`
/// part, or Outlook's notification mail ("… reacted to your message"), whose
/// reaction is a picture named in its alt text.
pub(crate) fn extract_reaction(raw: &str) -> String {
    use mail_parser::MimeHeaders;
    let Some(msg) = mail_parser::MessageParser::default().parse(raw.as_bytes()) else { return String::new() };
    for part in &msg.parts {
        let text = || part.text_contents().unwrap_or("").trim().to_string();
        if part.content_disposition().is_some_and(|d| d.c_type.eq_ignore_ascii_case("reaction")) {
            let emoji = text();
            if !emoji.is_empty() && emoji.chars().count() <= 16 {
                return emoji;
            }
        }
        if part.content_type().is_some_and(|ct| ct.c_subtype.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("vnd.google.email-reaction+json"))) {
            if let Some(emoji) = serde_json::from_str::<serde_json::Value>(&text()).ok().and_then(|v| v["emoji"].as_str().map(str::to_string)) {
                return emoji;
            }
        }
    }
    let html = msg.body_html(0).unwrap_or_default();
    if !html.to_ascii_lowercase().contains("reacted to your message") {
        return String::new();
    }
    const OUTLOOK: &[(&str, &str)] = &[("like", "👍"), ("heart", "❤️"), ("love", "❤️"), ("laugh", "😆"), ("surprised", "😮"), ("sad", "😢"), ("celebrate", "🎉")];
    html.split("alt=").skip(1)
        .filter_map(|s| s.trim_start_matches(['"', '\'']).split(['"', '\'']).next())
        .find_map(|alt| OUTLOOK.iter().find(|(name, _)| alt.trim().eq_ignore_ascii_case(name)).map(|(_, e)| e.to_string()))
        .unwrap_or_default()
}

/// The body to show. A message carrying a winmail.dat that decodes starts with
/// `tnef::CONVERTED_MARK`, and its body is the one inside winmail.dat unless the
/// message has an HTML part of its own.
pub(crate) fn extract_html_body(raw: &str) -> String {
    // The mark is the app's own; a sender's copy of it is dropped.
    let body = mime_html_body(raw).replace(crate::tnef::CONVERTED_MARK, "");
    let Some((tnef, has_html)) = winmail(raw) else { return body };
    let html = if has_html { body } else { tnef.html.unwrap_or(body) };
    format!("{}{}", crate::tnef::CONVERTED_MARK, html)
}

/// The decoded winmail.dat of a message, and whether the message has an HTML part besides.
fn winmail(raw: &str) -> Option<(crate::tnef::TnefMessage, bool)> {
    use mail_parser::{MimeHeaders, PartType};
    // Most mail has none; the check spares them a second parse.
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("ms-tnef") && !lower.contains("winmail.dat") { return None; }
    let msg = mail_parser::MessageParser::default().parse(raw.as_bytes())?;
    let tnef = msg.attachments.iter().filter_map(|&i| msg.parts.get(i as usize)).find_map(|part| {
        let is_tnef = part.content_type().is_some_and(|ct| {
            ct.c_subtype.as_deref().is_some_and(|s| format!("{}/{}", ct.c_type, s).eq_ignore_ascii_case(crate::tnef::MIME_TYPE))
        }) || part.attachment_name().is_some_and(|n| n.eq_ignore_ascii_case("winmail.dat"));
        match &part.body {
            PartType::Binary(d) | PartType::InlineBinary(d) if is_tnef => crate::tnef::decode(d.as_ref()).ok(),
            _ => None,
        }
    })?;
    let has_html = msg.html_body.iter().any(|&i| matches!(msg.parts.get(i as usize).map(|p| &p.body), Some(PartType::Html(_))));
    Some((tnef, has_html))
}

/// The HTML body of a raw RFC 822 message, else its plain text wrapped in <pre>;
/// `cid:` images are resolved to `data:` URIs.
fn mime_html_body(raw: &str) -> String {
    let message = match mail_parser::MessageParser::default().parse(raw.as_bytes()) {
        Some(msg) => msg,
        None => {
            log::warn!("mail-parser failed to parse message, using fallback");
            return fallback_extract(raw);
        }
    };

    // Prefer HTML body, then plain text
    if let Some(html) = message.body_html(0) {
        return append_unreferenced_inline_images(&message, &html, resolve_cid_references(&message, &html));
    }

    if let Some(text) = message.body_text(0) {
        let pre = format!(
            "<pre style=\"white-space: pre-wrap; font-family: inherit;\">{}</pre>",
            html_escape(&text)
        );
        return append_unreferenced_inline_images(&message, "", pre);
    }

    // Walk all parts looking for any text content
    for part_id in 0..message.parts.len() {
        if let Some(html) = message.body_html(part_id) {
            return resolve_cid_references(&message, &html);
        }
    }
    for part_id in 0..message.parts.len() {
        if let Some(text) = message.body_text(part_id) {
            return format!(
                "<pre style=\"white-space: pre-wrap; font-family: inherit;\">{}</pre>",
                html_escape(&text)
            );
        }
    }

    fallback_extract(raw)
}

/// Inline images the HTML never references, appended so they show and stay out of the attachments.
fn append_unreferenced_inline_images(message: &mail_parser::Message<'_>, html: &str, mut body: String) -> String {
    use mail_parser::{MimeHeaders, PartType};
    let shown = inline_image_cids(message);
    for part in &message.parts {
        if part_cid(part).filter(|c| shown.contains(*c) && !html.contains(&format!("cid:{c}"))).is_none() { continue }
        let (PartType::Binary(data) | PartType::InlineBinary(data)) = &part.body else { continue };
        let ct = part.content_type().map(|ct| format!("{}/{}", ct.c_type, ct.c_subtype.as_deref().unwrap_or("png"))).unwrap_or_default();
        let b64 = base64::engine::general_purpose::STANDARD.encode(data.as_ref());
        body.push_str(&format!("<p><img src=\"data:{ct};base64,{b64}\" alt=\"\"></p>"));
    }
    body
}

/// Replace `cid:xxx` references in HTML with inline `data:` URIs built from
/// the message's MIME parts that carry a matching Content-ID header.
fn resolve_cid_references(message: &mail_parser::Message<'_>, html: &str) -> String {
    use mail_parser::MimeHeaders;
    use mail_parser::PartType;

    // Quick check — skip the work if there are no cid: references
    if !html.contains("cid:") {
        return html.to_string();
    }

    // Build a map of content-id → data URI from all MIME parts
    let mut cid_map: std::collections::HashMap<&str, String> = std::collections::HashMap::new();

    for part in &message.parts {
        let cid = match part.content_id() {
            Some(id) => id.trim_matches(|c| c == '<' || c == '>'),
            None => continue,
        };

        let ct = part.content_type().map(|ct| {
            let main = ct.c_type.as_ref();
            let sub = ct.c_subtype.as_deref().unwrap_or("octet-stream");
            format!("{}/{}", main, sub)
        }).unwrap_or_else(|| "application/octet-stream".to_string());

        let bytes: Option<&[u8]> = match &part.body {
            PartType::Binary(data) | PartType::InlineBinary(data) => Some(data.as_ref()),
            _ => None,
        };

        if let Some(data) = bytes {
            let b64 = base64::engine::general_purpose::STANDARD.encode(data);
            cid_map.insert(cid, format!("data:{};base64,{}", ct, b64));
        }
    }

    if cid_map.is_empty() {
        return html.to_string();
    }

    // Replace all cid: references in the HTML
    let mut result = html.to_string();
    for (cid, data_uri) in &cid_map {
        let target = format!("cid:{}", cid);
        let grown = result.matches(&target).count().saturating_mul(data_uri.len());
        if result.len().saturating_add(grown) <= crate::tnef::MAX_INLINED_BODY_BYTES {
            result = result.replace(&target, data_uri);
        }
    }
    result
}

/// Simple HTML entity escaping for plaintext bodies.
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Last-resort extraction when mail-parser fails.
fn fallback_extract(raw: &str) -> String {
    let text = raw
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or(raw);
    format!("<pre style=\"white-space: pre-wrap;\">{}</pre>", html_escape(text))
}

#[cfg(test)]
mod inline_image_tests {
    use super::{extract_attachment_meta, extract_html_body};

    const MESSAGE: &str = "From: a@example.test\r\nTo: b@example.test\r\nSubject: Logo\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: multipart/related; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello</p><img src=\"cid:logo@x\">\r\n\
--r\r\nContent-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo@x>\r\nContent-Disposition: attachment; filename=\"logo.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n\
--r\r\nContent-Type: image/png; name=\"badge.png\"\r\nContent-ID: <badge@x>\r\nContent-Disposition: inline; filename=\"badge.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgp=\r\n\
--r--\r\n\
--m\r\nContent-Type: image/png; name=\"photo.png\"\r\nContent-Disposition: attachment; filename=\"photo.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgq=\r\n\
--m--\r\n";

    #[test]
    fn images_the_body_shows_are_not_attachments() {
        let names: Vec<String> = extract_attachment_meta(MESSAGE).into_iter().map(|a| a.filename).collect();
        assert_eq!(names, ["photo.png"]);
        let html = extract_html_body(MESSAGE);
        assert!(!html.contains("cid:"), "{html}");
        assert_eq!(html.matches("data:image/png;base64,").count(), 2, "{html}");
    }
}
