//! # `account_id` in this schema means *login id*
//!
//! A **login** is one set of server credentials. An **account** is a *view*
//! onto a login: an identity (address, name, colour) plus an optional mailbox
//! filter. Several accounts can share one login when several addresses are
//! delivered to the same server account.
//!
//! All *synced-data* tables are keyed by **login**, and their column is still
//! named `account_id` for historical reasons — it holds a [`crate::login::LoginId`],
//! not an `accounts.id`. Obtain one only via [`crate::login::resolve`].
//!
//! | `account_id` holds a **login id** | `account_id` holds a real **account id** |
//! |---|---|
//! | `emails`, `email_labels`, `folders` | `account_ai_features` (per-view toggles) |
//! | `imap_folder_state`, `imap_uid_map` | `account_collections` (per-view assignment) |
//! | `calendar_events`, `caldav_*_state` | `outbox_queue` (sending identity) |
//! | `contacts`, `carddav_*_state` | `dav_server_users` (per-address login) |
//! | `mail_server_settings`, `caldav_settings`, `carddav_settings` | |
//! | `sender_blocklist` | |
//!
//! Child tables (`email_recipients`, `event_attendees`, `contact_*`) are keyed
//! indirectly through their parent's id and so need no login column.

use rusqlite::{Connection, Result, params};
#[cfg(debug_assertions)]
use chrono::Local;
use crate::crypto;

/// Create all tables with the current schema (idempotent — safe to call on existing DBs).
pub fn init_db(conn: &Connection) -> Result<()> {
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS settings (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- One set of server credentials. Owns every synced row: the
        -- credential tables (mail_server_settings, caldav_settings,
        -- carddav_settings) and all sync state are keyed by this id, stored
        -- in columns named `account_id`. See the module header.
        CREATE TABLE IF NOT EXISTS logins (
            id         TEXT PRIMARY KEY,
            created_at TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS accounts (
            id         TEXT PRIMARY KEY,
            name       TEXT NOT NULL,
            email      TEXT NOT NULL,
            initials   TEXT NOT NULL,
            color      TEXT NOT NULL,
            avatar_url TEXT,
            alias      TEXT NOT NULL DEFAULT '',
            position   INTEGER NOT NULL DEFAULT 0
        );

        -- Which CalDAV/CardDAV collections a mailbox account shows. Only
        -- consulted when accounts.is_mailbox = 1; a non-mailbox account shows
        -- every collection belonging to its login.
        CREATE TABLE IF NOT EXISTS account_collections (
            account_id     TEXT NOT NULL,
            kind           TEXT NOT NULL,      -- 'caldav' | 'carddav'
            collection_url TEXT NOT NULL,
            PRIMARY KEY (account_id, kind, collection_url),
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS folders (
            id          TEXT NOT NULL,
            account_id  TEXT NOT NULL,
            name        TEXT NOT NULL,
            icon        TEXT NOT NULL,
            is_favorite INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (id, account_id),
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS contacts (
            id          TEXT PRIMARY KEY,
            account_id  TEXT NOT NULL,
            name        TEXT NOT NULL,
            first_name  TEXT NOT NULL DEFAULT '',
            last_name   TEXT NOT NULL DEFAULT '',
            middle_name TEXT NOT NULL DEFAULT '',
            prefix      TEXT NOT NULL DEFAULT '',
            suffix      TEXT NOT NULL DEFAULT '',
            email       TEXT NOT NULL,
            initials    TEXT NOT NULL,
            color       TEXT NOT NULL,
            organization TEXT,
            phone       TEXT,
            mobile      TEXT,
            job_title   TEXT,
            department  TEXT,
            address     TEXT,
            birthday    TEXT,
            notes       TEXT,
            photo_url   TEXT,
            is_favorite INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS emails (
            id              TEXT PRIMARY KEY,
            account_id      TEXT NOT NULL,
            from_name       TEXT NOT NULL,
            from_email      TEXT NOT NULL,
            from_initials   TEXT NOT NULL,
            from_color      TEXT NOT NULL,
            subject         TEXT NOT NULL,
            preview         TEXT NOT NULL,
            body            TEXT NOT NULL,
            date            TEXT NOT NULL,
            is_read         INTEGER NOT NULL DEFAULT 0,
            is_starred      INTEGER NOT NULL DEFAULT 0,
            is_pinned       INTEGER NOT NULL DEFAULT 0,
            is_focused      INTEGER NOT NULL DEFAULT 1,
            is_focused_manual INTEGER NOT NULL DEFAULT 0,
            has_attachment  INTEGER NOT NULL DEFAULT 0,
            folder          TEXT NOT NULL,
            reply_to        TEXT NOT NULL DEFAULT '',
            message_id      TEXT NOT NULL DEFAULT '',
            auth_results    TEXT NOT NULL DEFAULT '',
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS email_recipients (
            email_id TEXT NOT NULL,
            name     TEXT NOT NULL,
            email    TEXT NOT NULL,
            initials TEXT NOT NULL,
            color    TEXT NOT NULL,
            type     TEXT NOT NULL DEFAULT 'to',
            FOREIGN KEY (email_id) REFERENCES emails(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS calendar_events (
            id                TEXT PRIMARY KEY,
            account_id        TEXT NOT NULL,
            title             TEXT NOT NULL,
            start             TEXT NOT NULL,
            end               TEXT NOT NULL,
            color             TEXT NOT NULL,
            location          TEXT,
            description       TEXT,
            is_all_day        INTEGER NOT NULL DEFAULT 0,
            calendar_id       TEXT NOT NULL,
            is_online_meeting INTEGER NOT NULL DEFAULT 0,
            meeting_url       TEXT,
            rrule             TEXT,
            exdates           TEXT,
            alert_minutes     INTEGER,
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS event_attendees (
            event_id TEXT NOT NULL,
            name     TEXT NOT NULL,
            email    TEXT NOT NULL,
            initials TEXT NOT NULL,
            color    TEXT NOT NULL,
            role     TEXT NOT NULL DEFAULT 'required',
            FOREIGN KEY (event_id) REFERENCES calendar_events(id) ON DELETE CASCADE
        );

        -- Ignored email addresses: emails from these senders are skipped during
        -- sync, and contacts matching these addresses are not imported.
        CREATE TABLE IF NOT EXISTS ignored_addresses (
            email TEXT PRIMARY KEY
        );

        -- Contact lists (local-only distribution groups)
        CREATE TABLE IF NOT EXISTS contact_lists (
            id         TEXT PRIMARY KEY,
            account_id TEXT NOT NULL DEFAULT '',
            name       TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS contact_list_members (
            list_id TEXT NOT NULL,
            name    TEXT NOT NULL DEFAULT '',
            email   TEXT NOT NULL,
            FOREIGN KEY (list_id) REFERENCES contact_lists(id) ON DELETE CASCADE,
            PRIMARY KEY (list_id, email)
        );

        CREATE TABLE IF NOT EXISTS email_attachments (
            email_id  TEXT    NOT NULL,
            idx       INTEGER NOT NULL,
            filename  TEXT    NOT NULL,
            mime_type TEXT    NOT NULL,
            size      INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (email_id, idx),
            FOREIGN KEY (email_id) REFERENCES emails(id) ON DELETE CASCADE
        );

        -- Sender blocklist: block/allow entries per account.
        -- list_type is 'block' or 'allow'. Allow overrides block (e.g.
        -- innocent@spammer.com allowed even when *@spammer.com is blocked).
        CREATE TABLE IF NOT EXISTS sender_blocklist (
            email      TEXT NOT NULL,
            account_id TEXT NOT NULL,
            list_type  TEXT NOT NULL DEFAULT 'block',
            created_at TEXT NOT NULL,
            PRIMARY KEY (email, account_id),
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );
    ")?;

    // Incremental migrations — ignore errors on duplicate column (already applied)
    conn.execute("ALTER TABLE emails ADD COLUMN is_replied INTEGER NOT NULL DEFAULT 0", []).ok();
    conn.execute("ALTER TABLE emails ADD COLUMN replied_at TEXT", []).ok();
    conn.execute("ALTER TABLE contacts ADD COLUMN rev TEXT", []).ok();
    // vCard properties this app does not model, as a JSON array of lines, so a
    // save writes them back instead of stripping them from the server copy.
    conn.execute("ALTER TABLE contacts ADD COLUMN extra_props TEXT", []).ok();
    // The server's vCard UID. A PUT must carry the UID already in the file
    // (Radicale answers 409 otherwise), and the local contact id is not it.
    conn.execute("ALTER TABLE carddav_resource_state ADD COLUMN vcard_uid TEXT NOT NULL DEFAULT ''", []).ok();

    // The login this account is a view onto. Seeded in run_migrations.
    conn.execute("ALTER TABLE accounts ADD COLUMN login_id TEXT NOT NULL DEFAULT ''", []).ok();
    // 1 ⇒ show only mail addressed to accounts.email; 0 ⇒ show everything on
    // the login. Read-time filter only — flipping it stores nothing.
    conn.execute("ALTER TABLE accounts ADD COLUMN is_mailbox INTEGER NOT NULL DEFAULT 0", []).ok();
    // Envelope delivery address (Delivered-To / X-Original-To / X-Envelope-To).
    // NULL on rows synced before this column existed — the mailbox filter falls
    // back to email_recipients (To/Cc) for those, so no re-sync is needed.
    conn.execute("ALTER TABLE emails ADD COLUMN delivered_to TEXT", []).ok();
    // Composer state (ComposeDraft JSON) for locally saved drafts, so a draft
    // reopens with Bcc/attachments intact after a restart. NULL for synced mail.
    conn.execute("ALTER TABLE emails ADD COLUMN draft_data TEXT", []).ok();
    // User IMAP folders: parent folder's local id, and whether the folder holds mail.
    conn.execute("ALTER TABLE folders ADD COLUMN parent TEXT NOT NULL DEFAULT ''", []).ok();
    conn.execute("ALTER TABLE folders ADD COLUMN selectable INTEGER NOT NULL DEFAULT 1", []).ok();

    // Multi-value contact child tables (vCard 3.0 / CardDAV-aligned)
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS contact_emails (
            id         TEXT PRIMARY KEY,
            contact_id TEXT NOT NULL,
            address    TEXT NOT NULL,
            label      TEXT NOT NULL DEFAULT 'other',
            is_default INTEGER NOT NULL DEFAULT 0,
            position   INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (contact_id) REFERENCES contacts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS contact_phones (
            id         TEXT PRIMARY KEY,
            contact_id TEXT NOT NULL,
            number     TEXT NOT NULL,
            label      TEXT NOT NULL DEFAULT 'other',
            subtypes   TEXT NOT NULL DEFAULT '',
            is_default INTEGER NOT NULL DEFAULT 0,
            position   INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (contact_id) REFERENCES contacts(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS contact_addresses (
            id          TEXT PRIMARY KEY,
            contact_id  TEXT NOT NULL,
            street      TEXT NOT NULL DEFAULT '',
            city        TEXT NOT NULL DEFAULT '',
            region      TEXT NOT NULL DEFAULT '',
            postal_code TEXT NOT NULL DEFAULT '',
            country     TEXT NOT NULL DEFAULT '',
            label       TEXT NOT NULL DEFAULT 'other',
            is_default  INTEGER NOT NULL DEFAULT 0,
            position    INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY (contact_id) REFERENCES contacts(id) ON DELETE CASCADE
        );
    ").ok();

    // Per-message labels (Gmail X-GM-LABELS, possibly other servers later).
    // Folders are still single-membership; labels are an orthogonal display
    // attribute. Internal Gmail markers like \Inbox / CATEGORY_PERSONAL get
    // stored verbatim and filtered at the read layer.
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS email_labels (
            account_id TEXT NOT NULL,
            email_id   TEXT NOT NULL,
            label      TEXT NOT NULL,
            PRIMARY KEY (email_id, label),
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE,
            FOREIGN KEY (email_id)   REFERENCES emails(id)   ON DELETE CASCADE
        );
    ").ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_email_labels_email_id ON email_labels(email_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_email_labels_label    ON email_labels(account_id, label)", []).ok();

    // Indexes — hot paths are "emails for this account+folder" and FK joins on email_id
    conn.execute("CREATE INDEX IF NOT EXISTS idx_emails_account_folder ON emails(account_id, folder)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_emails_date ON emails(date)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_emails_account_message_id ON emails(account_id, message_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_email_recipients_email_id ON email_recipients(email_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_email_attachments_email_id ON email_attachments(email_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_contact_emails_contact_id ON contact_emails(contact_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_contact_phones_contact_id ON contact_phones(contact_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_contact_addresses_contact_id ON contact_addresses(contact_id)", []).ok();
    // Mailbox filter reads delivered_to for the account's whole login.
    conn.execute("CREATE INDEX IF NOT EXISTS idx_emails_delivered_to ON emails(account_id, delivered_to)", []).ok();
    // Mailbox filter's To/Cc fallback probes email_recipients by address.
    conn.execute("CREATE INDEX IF NOT EXISTS idx_email_recipients_email ON email_recipients(email)", []).ok();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database as it looked before logins existed: one account, one email,
    /// credentials keyed by the account id.
    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        crate::sync_state::init_sync_tables(&conn).unwrap();
        conn.execute(
            "INSERT INTO accounts (id, name, email, initials, color)
             VALUES ('work', 'Takashi', 'takashi.nakamoto@cortexist.com', 'TN', '#0078d4')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO emails (id, account_id, from_name, from_email, from_initials,
                                 from_color, subject, preview, body, date, folder)
             VALUES ('e1', 'work', 'A', 'a@x.com', 'A', '#000', 's', 'p', 'b', '2026-01-01', 'inbox')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO mail_server_settings (account_id, incoming_server, incoming_username)
             VALUES ('work', 'imap.cortexist.com', 'takashi')",
            [],
        )
        .unwrap();
        conn
    }

    #[test]
    fn calendar_rows_saved_under_a_mailbox_view_are_relinked_to_its_login() {
        let conn = legacy_db();
        migrate_extract_logins(&conn);

        // A second mailbox view sharing 'work''s login — the shape that made
        // the bug visible.
        conn.execute(
            "INSERT INTO accounts (id, name, email, initials, color, login_id)
             VALUES ('view2', 'Shaw', 'shaw@cortexist.com', 'S', '#e74856', 'work')",
            [],
        )
        .unwrap();
        // One event saved under the view id (wrong), one already under the
        // login (right, from CalDAV sync).
        conn.execute(
            "INSERT INTO calendar_events (id, account_id, title, start, end, color, is_all_day, calendar_id)
             VALUES ('ev-view', 'view2', 'Interview', '2026-09-24T16:00:00Z', '2026-09-24T17:00:00Z', '#000', 0, 'personal')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO calendar_events (id, account_id, title, start, end, color, is_all_day, calendar_id)
             VALUES ('ev-login', 'work', 'Standup', '2026-09-24T09:00:00Z', '2026-09-24T09:15:00Z', '#000', 0, 'personal')",
            [],
        )
        .unwrap();

        migrate_relink_calendar_logins(&conn);

        let owner: String = conn
            .query_row("SELECT account_id FROM calendar_events WHERE id = 'ev-view'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(owner, "work", "the view's event should move to its login");

        // Rows already keyed by login are left where they are, and a second
        // run changes nothing.
        migrate_relink_calendar_logins(&conn);
        let untouched: String = conn
            .query_row("SELECT account_id FROM calendar_events WHERE id = 'ev-login'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(untouched, "work");
        let still: String = conn
            .query_row("SELECT account_id FROM calendar_events WHERE id = 'ev-view'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(still, "work");
    }

    #[test]
    fn migration_seeds_a_login_per_account_without_moving_data() {
        let conn = legacy_db();
        migrate_extract_logins(&conn);

        // login.id == account.id is the whole trick: it makes every existing
        // `account_id` value already a valid login id.
        let login_id: String = conn
            .query_row("SELECT login_id FROM accounts WHERE id = 'work'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(login_id, "work");
        assert_eq!(
            1i64,
            conn.query_row("SELECT COUNT(*) FROM logins WHERE id = 'work'", [], |r| r.get::<_, i64>(0)).unwrap()
        );

        // Not one row moved: the email and the credentials still key to 'work',
        // which is now the login id.
        assert_eq!(
            1i64,
            conn.query_row("SELECT COUNT(*) FROM emails WHERE account_id = 'work'", [], |r| r.get::<_, i64>(0)).unwrap()
        );
        assert_eq!(
            1i64,
            conn.query_row("SELECT COUNT(*) FROM mail_server_settings WHERE account_id = 'work'", [], |r| r.get::<_, i64>(0)).unwrap()
        );
    }

    #[test]
    fn migration_is_idempotent_and_does_not_relink_shared_logins() {
        let conn = legacy_db();
        migrate_extract_logins(&conn);

        // A second account attaches to the first's login, as save_mail_settings
        // does on a credential match.
        conn.execute(
            "INSERT INTO accounts (id, name, email, initials, color, login_id)
             VALUES ('eng', 'Engineering', 'engineering@cortexist.com', 'E', '#107c10', 'work')",
            [],
        )
        .unwrap();

        // Re-running must not hand 'eng' a login of its own and strand it from
        // the shared data.
        migrate_extract_logins(&conn);
        run_migrations(&conn).ok();

        let eng_login: String = conn
            .query_row("SELECT login_id FROM accounts WHERE id = 'eng'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(eng_login, "work", "second run re-pointed a shared account");
        assert_eq!(
            0i64,
            conn.query_row("SELECT COUNT(*) FROM logins WHERE id = 'eng'", [], |r| r.get::<_, i64>(0)).unwrap(),
            "second run minted a login for a view-only account"
        );
    }

    /// A placeholder calendar holding events must survive; empty ones go, and a
    /// login left with nothing and no CalDAV gets its one local calendar.
    #[test]
    fn placeholder_calendars_with_events_are_kept() {
        let conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        crate::sync_state::init_sync_tables(&conn).unwrap();
        for login in ["kept", "bare"] {
            conn.execute("INSERT INTO logins (id) VALUES (?1)", [login]).unwrap();
            conn.execute(
                "INSERT INTO accounts (id, name, email, initials, color, login_id) VALUES (?1, ?1, 'a@example.org', 'A', '#000', ?1)",
                [login],
            ).unwrap();
            for slug in ["personal", "work", "birthdays", "holidays"] {
                conn.execute(
                    "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible) VALUES (?1, ?2, '', ?2, '#000', 1)",
                    [login, slug],
                ).unwrap();
            }
        }
        conn.execute(
            "INSERT INTO calendar_events (id, account_id, title, start, end, color, is_all_day, calendar_id)
             VALUES ('ev', 'kept', 'Dentist', '2026-01-01T09:00', '2026-01-01T10:00', '#000', 0, 'work')",
            [],
        ).unwrap();

        migrate_drop_placeholder_calendars(&conn);

        let urls = |login: &str| -> Vec<String> {
            let mut stmt = conn.prepare("SELECT collection_url FROM caldav_collection_state WHERE account_id = ?1 ORDER BY collection_url").unwrap();
            stmt.query_map([login], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
        };
        assert_eq!(urls("kept"), vec!["work"]);
        assert_eq!(urls("bare"), vec!["local"]);
    }
}

/// Check whether a sender is blocked for a given account.
/// Returns true if any block entry matches AND no allow entry matches.
/// Supports exact matches and wildcard domain entries (e.g. *@domain.com).
pub fn is_sender_blocked(conn: &Connection, sender: &str, account_id: &str) -> bool {
    let sender_lower = sender.to_lowercase();
    let domain = sender_lower.rsplit('@').next().unwrap_or("");

    // Check for an exact allow entry first — if found, sender is not blocked
    let exact_allow: bool = conn.query_row(
        "SELECT 1 FROM sender_blocklist WHERE email = ?1 AND account_id = ?2 AND list_type = 'allow'",
        params![sender_lower, account_id],
        |_| Ok(()),
    ).is_ok();
    if exact_allow {
        return false;
    }

    // Check for an exact block entry
    let exact_block: bool = conn.query_row(
        "SELECT 1 FROM sender_blocklist WHERE email = ?1 AND account_id = ?2 AND list_type = 'block'",
        params![sender_lower, account_id],
        |_| Ok(()),
    ).is_ok();
    if exact_block {
        return true;
    }

    // Check for a wildcard domain block (*@domain.com)
    let wildcard = format!("*@{}", domain);
    let domain_block: bool = conn.query_row(
        "SELECT 1 FROM sender_blocklist WHERE email = ?1 AND account_id = ?2 AND list_type = 'block'",
        params![wildcard, account_id],
        |_| Ok(()),
    ).is_ok();

    domain_block
}

/// Run data migrations on existing databases.
/// Schema columns are already baked into init_db / init_sync_tables CREATE TABLE statements,
/// so only data transforms belong here.
pub fn run_migrations(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('schema_version', '1')",
        [],
    )?;

    // Encrypt existing plaintext passwords (one-time, flagged)
    migrate_encrypt_passwords(conn);

    // Clear cached bodies with unresolved cid: references so they get re-fetched
    // with inline image resolution (one-time, flagged)
    migrate_cid_bodies(conn);

    // Add meeting_url column to calendar_events (idempotent)
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN meeting_url TEXT").ok();

    // Meeting invitations: who organised the event, and each attendee's answer (idempotent)
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN organizer_name TEXT").ok();
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN organizer_email TEXT").ok();
    conn.execute_batch("ALTER TABLE event_attendees ADD COLUMN partstat TEXT").ok();

    // The SEQUENCE of a meeting the user organises, raised on each change attendees must hear about (idempotent)
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN sequence INTEGER NOT NULL DEFAULT 0").ok();

    // The organiser's time zone, and the DTSTAMP that orders two copies of one SEQUENCE (idempotent)
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN source_tzid TEXT").ok();
    conn.execute_batch("ALTER TABLE calendar_events ADD COLUMN dtstamp TEXT").ok();

    // query_events looks up each event's resource and attendees; without these it is quadratic.
    conn.execute("CREATE INDEX IF NOT EXISTS idx_caldav_resource_event ON caldav_resource_state(account_id, event_id)", []).ok();
    conn.execute("CREATE INDEX IF NOT EXISTS idx_event_attendees_event ON event_attendees(event_id)", []).ok();

    // Invitation messages not yet delivered to some attendees, retried with the outbox.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS invitation_outbox (
            id         TEXT PRIMARY KEY,
            account_id TEXT NOT NULL,
            event_id   TEXT NOT NULL,
            title      TEXT NOT NULL DEFAULT '',
            kind       TEXT NOT NULL,
            from_email TEXT NOT NULL,
            pending    TEXT NOT NULL,
            raw        BLOB NOT NULL,
            copied     INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    ).ok();

    // The server's default calendar, where meeting requests are filed at sync (idempotent)
    conn.execute_batch("ALTER TABLE caldav_collection_state ADD COLUMN is_default INTEGER NOT NULL DEFAULT 0").ok();
    // Inbox messages already looked at for a meeting request, so a removed or declined one is not filed again.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS filed_meeting_requests (
            account_id TEXT NOT NULL,
            email_id   TEXT NOT NULL,
            PRIMARY KEY (account_id, email_id)
        )",
    ).ok();

    // The run of lines each sender ends their messages with, learned from stored mail; `basis` names
    // the messages it was learned from, so it is learned again once a newer one is stored.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sender_signatures (
            address TEXT PRIMARY KEY,
            basis   TEXT NOT NULL,
            tail    TEXT NOT NULL
        )",
    ).ok();

    // Messages with a winmail.dat are read again once, so they show as converted mail (one-time, flagged)
    migrate_winmail_bodies(conn);

    // Meetings stored before these columns are read again from the server once (one-time, flagged)
    migrate_calendar_refetch(conn);

    // Add auth_results column to emails (idempotent)
    conn.execute_batch("ALTER TABLE emails ADD COLUMN auth_results TEXT NOT NULL DEFAULT ''").ok();

    // Full header block of each synced message (idempotent) — read by the AI
    // spam / phishing / replyability judgments. Empty for mail synced before
    // this column existed.
    conn.execute_batch("ALTER TABLE emails ADD COLUMN raw_headers TEXT NOT NULL DEFAULT ''").ok();

    // Conversation headers (idempotent). When the columns are new, every
    // folder's envelopes are fetched again from its lowest stored UID, so
    // stored mail gains them and mail never stored is not downloaded whole.
    let thread_columns_added = conn
        .execute_batch("ALTER TABLE emails ADD COLUMN in_reply_to TEXT NOT NULL DEFAULT ''")
        .is_ok();
    conn.execute_batch("ALTER TABLE emails ADD COLUMN thread_refs TEXT NOT NULL DEFAULT ''").ok();
    let thread_columns_added = conn
        .execute_batch("ALTER TABLE emails ADD COLUMN thread_index TEXT NOT NULL DEFAULT ''")
        .is_ok() || thread_columns_added;
    // List-Unsubscribe (RFC 2369) and its One-Click flag (RFC 8058); stored mail gains them the same way.
    let unsubscribe_columns_added = conn
        .execute_batch("ALTER TABLE emails ADD COLUMN list_unsubscribe TEXT NOT NULL DEFAULT ''")
        .is_ok();
    conn.execute_batch("ALTER TABLE emails ADD COLUMN list_unsubscribe_post INTEGER NOT NULL DEFAULT 0").ok();
    if thread_columns_added || unsubscribe_columns_added {
        conn.execute(
            "UPDATE imap_folder_state SET uid_next = COALESCE(
                 (SELECT MIN(m.uid) FROM imap_uid_map m
                  WHERE m.account_id = imap_folder_state.account_id AND m.folder = imap_folder_state.folder),
                 uid_next)",
            [],
        ).ok();
    }

    // Attachment rows from an earlier extractor are listed again once (one-time, flagged)
    migrate_relist_attachments(conn);

    // Stored authentication summaries are read again from the stored headers (one-time, flagged)
    migrate_auth_results(conn);

    // Add message_id column to outbox_queue (idempotent) — used to reconcile
    // "sending"-state rows after a crash by searching the Sent folder.
    conn.execute_batch("ALTER TABLE outbox_queue ADD COLUMN message_id TEXT NOT NULL DEFAULT ''").ok();

    // Retry budget starts at the first failure, not at queue time: a laptop
    // closed with the mail still queued must get a real attempt on wake before
    // the message is given up on. reply_to_email_id lets the eventual success
    // (possibly a retry, possibly next launch) set \Answered on the original.
    conn.execute_batch("ALTER TABLE outbox_queue ADD COLUMN first_failed_at TEXT").ok();
    conn.execute_batch("ALTER TABLE outbox_queue ADD COLUMN reply_to_email_id TEXT").ok();
    // Delayed send: the row is not flushed before this moment (RFC 3339, UTC).
    conn.execute_batch("ALTER TABLE outbox_queue ADD COLUMN send_after TEXT").ok();

    // Add position column to accounts (idempotent) and seed it from rowid
    // so existing accounts keep their current insertion order.
    if conn
        .execute_batch("ALTER TABLE accounts ADD COLUMN position INTEGER NOT NULL DEFAULT 0")
        .is_ok()
    {
        conn.execute("UPDATE accounts SET position = rowid", []).ok();
    }

    // Copy scalar contact fields into new multi-value child tables (one-time, flagged)
    migrate_contacts_multivalue(conn);

    // Repair Gmail accounts: sync used to map \All (All Mail) to the local
    // "archive" folder, which caused every inbox row to get overwritten to
    // folder='archive' by the Message-ID dedup path. Restore those rows to
    // their original folder using imap_uid_map as the source of truth, then
    // drop the stale archive UID entries and reset archive sync state.
    migrate_repair_gmail_all_mail(conn);

    // Clear previews that are just preheader spacer residue so the viewport
    // prefetch re-fetches them with the improved extractor.
    migrate_clear_spacer_previews(conn);

    // Previews joined lines without a space ("HeiDa"); rebuild them from stored bodies.
    migrate_space_preview_line_breaks(conn);

    // Normalize double-escaped IMAP quoted-string labels stored before the
    // unescape fix.
    migrate_normalize_escaped_labels(conn);

    // Give every pre-existing account its own login (one-time, flagged).
    migrate_extract_logins(conn);

    // Re-key calendar rows that were written under a mailbox-view id instead
    // of its login id. Runs after migrate_extract_logins, which is what
    // establishes accounts.login_id.
    migrate_relink_calendar_logins(conn);

    // Placeholder calendars go; a login without CalDAV keeps one local calendar.
    migrate_drop_placeholder_calendars(conn);

    Ok(())
}

/// The one local calendar of a login without CalDAV. It is never pushed to a server.
pub fn insert_local_calendar(conn: &Connection, login_id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT OR IGNORE INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible, calendar_group)
         VALUES (?1, 'local', '', 'Calendar', '#0078d4', 1, 'my')",
        rusqlite::params![login_id],
    )
}

/// One-time: remove the four placeholder calendars an older database holds
/// for each account, keeping any that hold events, then give each login left
/// with no calendar and no CalDAV its one local calendar.
fn migrate_drop_placeholder_calendars(conn: &Connection) {
    let already = conn
        .query_row("SELECT value FROM settings WHERE key = 'placeholder_calendars_dropped'", [], |row| row.get::<_, String>(0))
        .map(|v| v == "1")
        .unwrap_or(false);
    if already {
        return;
    }

    let removed = conn.execute(
        "DELETE FROM caldav_collection_state
         WHERE collection_url IN ('personal', 'work', 'birthdays', 'holidays')
           AND NOT EXISTS (
               SELECT 1 FROM calendar_events e
               WHERE e.account_id = caldav_collection_state.account_id
                 AND e.calendar_id = caldav_collection_state.collection_url
           )",
        [],
    ).unwrap_or(0);

    let bare: Vec<String> = conn
        .prepare(
            "SELECT l.id FROM logins l
             WHERE NOT EXISTS (SELECT 1 FROM caldav_collection_state cs WHERE cs.account_id = l.id)
               AND NOT EXISTS (SELECT 1 FROM caldav_settings s WHERE s.account_id = l.id AND s.url != '')",
        )
        .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
        .unwrap_or_default();
    for login_id in &bare {
        insert_local_calendar(conn, login_id).ok();
    }

    log::info!(
        "migrate_drop_placeholder_calendars: removed {} empty placeholder calendar(s), added {} local calendar(s)",
        removed, bare.len()
    );
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('placeholder_calendars_dropped', '1')",
        [],
    ).ok();
}

/// Re-key calendar rows saved under an account id instead of its login id.
///
/// `save_calendar_event` used to write the caller's account id into
/// `calendar_events.account_id` and the `caldav_*_state` tables, which hold a
/// **login** id (see the module header). On a login with one mailbox the two
/// are the same value and nothing showed; on a login with several mailbox
/// views the rows landed under an id no query reads, so the events saved but
/// never appeared and their progress spinner never cleared.
///
/// Rows are moved to the owning login. Only accounts whose id differs from
/// their login id can be affected, so the update is a no-op on most installs,
/// and re-running it changes nothing.
fn migrate_relink_calendar_logins(conn: &Connection) {
    for table in ["calendar_events", "caldav_resource_state", "caldav_collection_state"] {
        conn.execute(
            &format!(
                "UPDATE {table}
                    SET account_id = (SELECT a.login_id FROM accounts a WHERE a.id = {table}.account_id)
                  WHERE account_id IN (
                      SELECT id FROM accounts WHERE login_id != '' AND login_id != id
                  )"
            ),
            [],
        ).ok();
    }
}

/// One-time: back-fill `logins` for databases created before logins existed.
///
/// Every account gets a login whose id **is its own account id**. That choice
/// is what makes this migration free: synced tables already store that value
/// in their `account_id` column, so they are correct as written and not one
/// row moves. Credentials also already live in `mail_server_settings` &co.
/// keyed by the same id, so they need no transform either.
///
/// Accounts only start *sharing* a login later, when matching credentials are
/// saved (see `login::attach_to_matching`).
fn migrate_extract_logins(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'logins_extracted'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    if conn
        .execute(
            "INSERT OR IGNORE INTO logins (id, created_at)
             SELECT id, datetime('now') FROM accounts",
            [],
        )
        .is_err()
    {
        return;
    }
    if conn
        .execute("UPDATE accounts SET login_id = id WHERE login_id = ''", [])
        .is_err()
    {
        return;
    }

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('logins_extracted', '1')",
        [],
    )
    .ok();
}

/// One-time: unescape IMAP quoted-string label values (e.g. `\\Important`
/// → `\Important`) that were stored before we applied the fix at ingest.
fn migrate_normalize_escaped_labels(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'labels_unescape_normalized'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    let rows: Vec<(String, String, String)> = {
        let mut stmt = match conn.prepare("SELECT account_id, email_id, label FROM email_labels") {
            Ok(s) => s,
            Err(_) => return,
        };
        stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    };

    let mut updated = 0usize;
    for (account_id, email_id, label) in rows {
        // Same logic as unescape_imap_quoted in imap_client.rs — kept
        // local so this migration doesn't depend on that module.
        if !label.contains('\\') { continue; }
        let mut fixed = String::with_capacity(label.len());
        let mut chars = label.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(&next) = chars.peek() {
                    if next == '\\' || next == '"' {
                        fixed.push(next);
                        chars.next();
                        continue;
                    }
                }
            }
            fixed.push(c);
        }
        if fixed == label { continue; }

        // DELETE old, INSERT new — can't UPDATE the PK column directly if
        // the normalized form collides with an existing row for the same
        // email_id (INSERT OR IGNORE handles that).
        conn.execute(
            "DELETE FROM email_labels WHERE email_id = ?1 AND label = ?2",
            rusqlite::params![email_id, label],
        ).ok();
        conn.execute(
            "INSERT OR IGNORE INTO email_labels (account_id, email_id, label) VALUES (?1, ?2, ?3)",
            rusqlite::params![account_id, email_id, fixed],
        ).ok();
        updated += 1;
    }

    log::info!("migrate_normalize_escaped_labels: normalized {} label row(s)", updated);

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('labels_unescape_normalized', '1')",
        [],
    ).ok();
}

/// One-time, per PC: rebuild the previews of messages with a stored body, so line breaks and block
/// boundaries read as spaces. Messages without a stored body keep their preview.
fn migrate_space_preview_line_breaks(conn: &Connection) {
    const FLAG: &str = "preview_line_breaks_spaced";
    if conn.query_row("SELECT value FROM settings WHERE key = ?1", [FLAG], |r| r.get::<_, String>(0)).is_ok_and(|v| v == "1") {
        return;
    }
    let rows: Vec<(String, String, String)> = conn
        .prepare("SELECT id, body, preview FROM emails WHERE body != '' AND preview != ''")
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()
        })
        .unwrap_or_default();
    let mut changed = 0usize;
    for (id, body, old) in rows {
        if let Some(new) = crate::imap_client::preview_of_html(&body) {
            if new != old && conn.execute("UPDATE emails SET preview = ?1 WHERE id = ?2", rusqlite::params![new, id]).is_ok() {
                changed += 1;
            }
        }
    }
    log::info!("migrate_space_preview_line_breaks: rebuilt {} preview(s)", changed);
    conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, '1')", [FLAG]).ok();
}

/// One-time: clear cached preview strings that contain fewer than three
/// alphanumeric characters. These are almost always hidden-preheader residue
/// (invisible spacers, punctuation) that the old extractor let through; the
/// new extractor skips them, and clearing the column lets the viewport
/// prefetch pull a fresh preview from the server on next view.
fn migrate_clear_spacer_previews(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'spacer_previews_cleared'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    let candidates: Vec<(String, String)> = {
        let mut stmt = match conn.prepare("SELECT id, preview FROM emails WHERE preview != ''") {
            Ok(s) => s,
            Err(_) => return,
        };
        stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map(|rows| rows.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    };

    let mut cleared = 0usize;
    for (id, preview) in candidates {
        let alnum = preview.chars().filter(|c| c.is_alphanumeric()).count();
        if alnum < 3 {
            if conn
                .execute(
                    "UPDATE emails SET preview = '' WHERE id = ?1",
                    rusqlite::params![id],
                )
                .is_ok()
            {
                cleared += 1;
            }
        }
    }

    log::info!("migrate_clear_spacer_previews: cleared {} preview(s)", cleared);

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('spacer_previews_cleared', '1')",
        [],
    ).ok();
}

/// One-time: undo the All-Mail → Archive folder mis-assignment.
fn migrate_repair_gmail_all_mail(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'gmail_all_mail_repaired'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    // For any email currently in 'archive' that also has a non-archive
    // imap_uid_map entry, move it back to the non-archive folder. Prefer
    // inbox, then sent/drafts/deleted/junk.
    conn.execute(
        "UPDATE emails
            SET folder = (
                SELECT folder FROM imap_uid_map
                 WHERE imap_uid_map.email_id   = emails.id
                   AND imap_uid_map.account_id = emails.account_id
                   AND imap_uid_map.folder    != 'archive'
                 ORDER BY CASE imap_uid_map.folder
                     WHEN 'inbox'   THEN 0
                     WHEN 'sent'    THEN 1
                     WHEN 'drafts'  THEN 2
                     WHEN 'deleted' THEN 3
                     WHEN 'junk'    THEN 4
                     ELSE 5 END
                 LIMIT 1
            )
          WHERE folder = 'archive'
            AND EXISTS (
                SELECT 1 FROM imap_uid_map
                 WHERE imap_uid_map.email_id   = emails.id
                   AND imap_uid_map.account_id = emails.account_id
                   AND imap_uid_map.folder    != 'archive'
            )",
        [],
    ).ok();

    // Drop the stale archive UID entries so the next sync doesn't trip over
    // them, and clear archive folder state so Gmail's All Mail (which we no
    // longer sync) doesn't leave orphaned state behind.
    conn.execute("DELETE FROM imap_uid_map     WHERE folder = 'archive'", []).ok();
    conn.execute("DELETE FROM imap_folder_state WHERE folder = 'archive'", []).ok();

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('gmail_all_mail_repaired', '1')",
        [],
    ).ok();
}

/// One-time: fan out legacy scalar contacts.email/phone/mobile/address into child tables.
fn migrate_contacts_multivalue(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'contacts_multivalue_migrated'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    let rows: Vec<(String, String, String, String, String)> = {
        let mut stmt = match conn.prepare(
            "SELECT id, COALESCE(email,''), COALESCE(phone,''), COALESCE(mobile,''), COALESCE(address,'') FROM contacts"
        ) {
            Ok(s) => s,
            Err(_) => return,
        };
        stmt.query_map([], |row| Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        )))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .collect()
    };

    for (cid, email, phone, mobile, address) in rows {
        // Skip if already populated (re-run safety)
        let has_children: i64 = conn.query_row(
            "SELECT (SELECT COUNT(*) FROM contact_emails WHERE contact_id = ?1) \
                  + (SELECT COUNT(*) FROM contact_phones WHERE contact_id = ?1) \
                  + (SELECT COUNT(*) FROM contact_addresses WHERE contact_id = ?1)",
            params![cid],
            |r| r.get(0),
        ).unwrap_or(0);
        if has_children > 0 {
            continue;
        }

        if !email.trim().is_empty() {
            conn.execute(
                "INSERT INTO contact_emails (id, contact_id, address, label, is_default, position) VALUES (?1, ?2, ?3, 'work', 1, 0)",
                params![format!("{}-e0", cid), cid, email.trim()],
            ).ok();
        }

        let mut phone_pos = 0i64;
        if !phone.trim().is_empty() {
            conn.execute(
                "INSERT INTO contact_phones (id, contact_id, number, label, subtypes, is_default, position) VALUES (?1, ?2, ?3, 'work', 'voice', 1, ?4)",
                params![format!("{}-p{}", cid, phone_pos), cid, phone.trim(), phone_pos],
            ).ok();
            phone_pos += 1;
        }
        if !mobile.trim().is_empty() {
            let is_default = if phone_pos == 0 { 1 } else { 0 };
            conn.execute(
                "INSERT INTO contact_phones (id, contact_id, number, label, subtypes, is_default, position) VALUES (?1, ?2, ?3, 'cell', 'voice', ?4, ?5)",
                params![format!("{}-p{}", cid, phone_pos), cid, mobile.trim(), is_default, phone_pos],
            ).ok();
        }

        if !address.trim().is_empty() {
            conn.execute(
                "INSERT INTO contact_addresses (id, contact_id, street, city, region, postal_code, country, label, is_default, position) VALUES (?1, ?2, ?3, '', '', '', '', 'home', 1, 0)",
                params![format!("{}-a0", cid), cid, address.trim()],
            ).ok();
        }
    }

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('contacts_multivalue_migrated', '1')",
        [],
    ).ok();
}

/// One-time: clear cached email bodies containing unresolved cid: references.
fn migrate_cid_bodies(conn: &Connection) {
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'cid_bodies_cleared'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    conn.execute(
        "UPDATE emails SET body = '' WHERE body LIKE '%cid:%' AND body != ''",
        [],
    ).ok();

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('cid_bodies_cleared', '1')",
        [],
    ).ok();
}

fn migrate_winmail_bodies(conn: &Connection) {
    let done = conn
        .query_row("SELECT value FROM settings WHERE key = 'winmail_bodies_cleared'", [], |row| row.get::<_, String>(0))
        .map(|v| v == "2")
        .unwrap_or(false);
    if done { return; }
    // Bodies converted by an earlier reader start with tnef::CONVERTED_MARK; read them again too.
    conn.execute(
        "UPDATE emails SET body = '' WHERE body LIKE '<!--simple-mail:winmail-converted-->%'
         OR id IN (SELECT email_id FROM email_attachments
         WHERE mime_type = 'application/ms-tnef' OR lower(filename) = 'winmail.dat')",
        [],
    ).ok();
    conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('winmail_bodies_cleared', '2')", []).ok();
}

/// One-time migration: every server calendar is read again on its next sync, so meetings stored
/// before the organiser, answer and SEQUENCE columns gain them and their text is stored unescaped.
/// The ctag gets a sentinel rather than '': an empty ctag marks a phantom collection for deletion.
fn migrate_calendar_refetch(conn: &Connection) {
    let done: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'calendar_refetched_for_organiser'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);
    if done {
        return;
    }
    conn.execute("UPDATE caldav_collection_state SET ctag = 'refetch' WHERE collection_url LIKE 'http%'", []).ok();
    conn.execute("UPDATE caldav_resource_state SET etag = '' WHERE resource_url LIKE 'http%'", []).ok();
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('calendar_refetched_for_organiser', '1')",
        [],
    ).ok();
}

/// One-time migration: the authentication summary of every message with stored headers is derived
/// again, so only the receiving server's results count. Messages stored without their headers keep
/// the summary they have.
fn migrate_auth_results(conn: &Connection) {
    let done = conn
        .query_row("SELECT value FROM settings WHERE key = 'auth_results_receiving_side'", [], |row| row.get::<_, String>(0))
        .is_ok_and(|v| v == "1");
    if done { return; }
    let rows: rusqlite::Result<Vec<(String, String, String)>> = conn
        .prepare(
            "SELECT e.id, e.raw_headers, COALESCE(m.incoming_server, l.incoming_server, '')
             FROM emails e
             LEFT JOIN mail_server_settings m ON m.account_id = e.account_id
             LEFT JOIN accounts a ON a.id = e.account_id
             LEFT JOIN mail_server_settings l ON l.account_id = a.login_id
             WHERE e.raw_headers != ''",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect();
            rows
        });
    let Ok(rows) = rows else { return };
    let Ok(tx) = conn.unchecked_transaction() else { return };
    for (id, headers, host) in &rows {
        let summary = crate::imap_client::extract_auth_results(headers, host);
        tx.execute("UPDATE emails SET auth_results = ?2 WHERE id = ?1", rusqlite::params![id, summary]).ok();
    }
    tx.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('auth_results_receiving_side', '1')", []).ok();
    if tx.commit().is_ok() {
        log::info!("migrate_auth_results: derived {} summaries again from stored headers", rows.len());
    }
}

/// One-time migration: attachment rows of messages holding a winmail.dat (listed whole, not its
/// files) or an image (the body may show it, which shifts every later index) are dropped, so the
/// next open lists them again (a message with has_attachment and no rows is fetched again).
fn migrate_relist_attachments(conn: &Connection) {
    let done: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'attachment_rows_relisted'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);
    if done {
        return;
    }
    conn.execute(
        "DELETE FROM email_attachments WHERE email_id IN
             (SELECT email_id FROM email_attachments
              WHERE lower(filename) = 'winmail.dat' OR lower(mime_type) LIKE 'image/%')",
        [],
    ).ok();
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('attachment_rows_relisted', '1')",
        [],
    ).ok();
}

/// One-time migration: encrypt any plaintext passwords still in the database.
/// Uses a settings flag to avoid re-running on every startup.
fn migrate_encrypt_passwords(conn: &Connection) {
    // Check if already migrated
    let already: bool = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'passwords_encrypted'",
            [],
            |row| row.get::<_, String>(0),
        )
        .map(|v| v == "1")
        .unwrap_or(false);

    if already {
        return;
    }

    // Encrypt mail_server_settings passwords
    if let Ok(mut stmt) = conn.prepare(
        "SELECT account_id, incoming_password, smtp_password FROM mail_server_settings"
    ) {
        let rows: Vec<(String, String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        for (id, inc_pw, smtp_pw) in rows {
            if let (Ok(enc_inc), Ok(enc_smtp)) = (
                crypto::encrypt_if_plaintext(&inc_pw),
                crypto::encrypt_if_plaintext(&smtp_pw),
            ) {
                conn.execute(
                    "UPDATE mail_server_settings SET incoming_password = ?1, smtp_password = ?2 WHERE account_id = ?3",
                    params![enc_inc, enc_smtp, id],
                ).ok();
            }
        }
    }

    // Encrypt caldav_settings passwords
    if let Ok(mut stmt) = conn.prepare("SELECT account_id, password FROM caldav_settings") {
        let rows: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        for (id, pw) in rows {
            if let Ok(enc) = crypto::encrypt_if_plaintext(&pw) {
                conn.execute(
                    "UPDATE caldav_settings SET password = ?1 WHERE account_id = ?2",
                    params![enc, id],
                ).ok();
            }
        }
    }

    // Encrypt carddav_settings passwords
    if let Ok(mut stmt) = conn.prepare("SELECT account_id, password FROM carddav_settings") {
        let rows: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        for (id, pw) in rows {
            if let Ok(enc) = crypto::encrypt_if_plaintext(&pw) {
                conn.execute(
                    "UPDATE carddav_settings SET password = ?1 WHERE account_id = ?2",
                    params![enc, id],
                ).ok();
            }
        }
    }

    // Encrypt dav_server_users passwords
    if let Ok(mut stmt) = conn.prepare("SELECT email, password FROM dav_server_users") {
        let rows: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        for (email, pw) in rows {
            if let Ok(enc) = crypto::encrypt_if_plaintext(&pw) {
                conn.execute(
                    "UPDATE dav_server_users SET password = ?1 WHERE email = ?2",
                    params![enc, email],
                ).ok();
            }
        }
    }

    // Mark migration complete
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('passwords_encrypted', '1')",
        [],
    ).ok();
}

/// Returns true if there's data already seeded.
#[cfg(debug_assertions)]
pub fn is_seeded(conn: &Connection) -> Result<bool> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
    Ok(count > 0)
}

/// Seed the database with all mock data.
/// All dates are relative to "today" so the demo always looks fresh.
#[cfg(debug_assertions)]
pub fn seed(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;

    // ── Date helper ──
    let today = Local::now().date_naive();
    let dt = |day_offset: i64, hour: u32, min: u32| -> String {
        let d = today + chrono::Duration::days(day_offset);
        format!("{}T{:02}:{:02}:00", d, hour, min)
    };
    let dt_allday = |day_offset: i64| -> String {
        let d = today + chrono::Duration::days(day_offset);
        format!("{}T00:00:00", d)
    };
    let dt_allday_end = |day_offset: i64| -> String {
        let d = today + chrono::Duration::days(day_offset);
        format!("{}T23:59:59", d)
    };

    // ── Helper macros ──
    macro_rules! insert_account {
        ($id:expr, $name:expr, $email:expr, $initials:expr, $color:expr, $avatar:expr) => {
            conn.execute(
                "INSERT INTO accounts (id, name, email, initials, color, avatar_url) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![$id, $name, $email, $initials, $color, $avatar as Option<&str>],
            )?;
        };
    }

    macro_rules! insert_folder {
        ($id:expr, $acct:expr, $name:expr, $icon:expr, $fav:expr) => {
            conn.execute(
                "INSERT INTO folders (id, account_id, name, icon, is_favorite) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![$id, $acct, $name, $icon, $fav as i32],
            )?;
        };
    }

    macro_rules! insert_contact {
        ($id:expr, $acct:expr, $name:expr, $email:expr, $initials:expr, $color:expr,
         $phone:expr, $mobile:expr, $job:expr, $dept:expr, $company:expr,
         $addr:expr, $bday:expr, $notes:expr, $fav:expr, $photo:expr) => {
            conn.execute(
                "INSERT INTO contacts (id, account_id, name, email, initials, color, phone, mobile, job_title, department, organization, address, birthday, notes, is_favorite, photo_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![$id, $acct, $name, $email, $initials, $color,
                    $phone as Option<&str>, $mobile as Option<&str>, $job as Option<&str>,
                    $dept as Option<&str>, $company as Option<&str>, $addr as Option<&str>,
                    $bday as Option<&str>, $notes as Option<&str>, $fav as i32,
                    $photo as Option<&str>],
            )?;
        };
    }

    macro_rules! insert_email {
        ($id:expr, $acct:expr, $fn:expr, $fe:expr, $fi:expr, $fc:expr,
         $subj:expr, $prev:expr, $body:expr, $date:expr,
         $read:expr, $star:expr, $attach:expr, $folder:expr,
         $recipients:expr) => {
            conn.execute(
                "INSERT INTO emails (id, account_id, from_name, from_email, from_initials, from_color, subject, preview, body, date, is_read, is_starred, has_attachment, folder)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![$id, $acct, $fn, $fe, $fi, $fc, $subj, $prev, $body, &$date,
                    $read as i32, $star as i32, $attach as i32, $folder],
            )?;
            for (rn, re, ri, rc) in $recipients.iter() {
                conn.execute(
                    "INSERT INTO email_recipients (email_id, name, email, initials, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![$id, rn, re, ri, rc],
                )?;
            }
        };
    }

    macro_rules! insert_cal_cat {
        ($id:expr, $acct:expr, $name:expr, $color:expr, $vis:expr) => {
            conn.execute(
                "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible) VALUES (?1, ?2, '', ?3, ?4, ?5)",
                params![$acct, $id, $name, $color, $vis as i32],
            )?;
        };
    }

    macro_rules! insert_event {
        ($id:expr, $acct:expr, $title:expr, $start:expr, $end:expr, $color:expr,
         $loc:expr, $desc:expr, $allday:expr, $calid:expr, $online:expr, $meeting_url:expr,
         $attendees:expr) => {
            conn.execute(
                "INSERT INTO calendar_events (id, account_id, title, start, end, color, location, description, is_all_day, calendar_id, is_online_meeting, meeting_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![$id, $acct, $title, &$start, &$end, $color,
                    $loc as Option<&str>, $desc as Option<&str>,
                    $allday as i32, $calid, $online as i32, $meeting_url as Option<&str>],
            )?;
            for (an, ae, ai, ac) in $attendees.iter() {
                conn.execute(
                    "INSERT INTO event_attendees (event_id, name, email, initials, color) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![$id, an, ae, ai, ac],
                )?;
            }
        };
    }

    // Default theme setting
    conn.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('theme', 'system')",
        [],
    )?;

    // ═══════════════════════════════════════════════════════
    //  ACCOUNT 1 — Work (Cortexist Inc.)
    // ═══════════════════════════════════════════════════════
    insert_account!("work", "Santoshi Nakamoto", "santoshi.nakamoto@cortexist.com", "AR", "#0078d4", Some("/avatars/santoshi-nakamoto.jpg"));

    // Folders
    insert_folder!("inbox",   "work", "Inbox",         "inbox",   true);
    insert_folder!("sent",    "work", "Sent Items",    "sent",    true);
    insert_folder!("drafts",  "work", "Drafts",        "drafts",  true);
    insert_folder!("deleted", "work", "Deleted Items", "deleted", false);
    insert_folder!("junk",    "work", "Junk Email",    "junk",    false);
    insert_folder!("archive", "work", "Archive",       "archive", false);

    // Contacts
    let no_str: Option<&str> = None;
    insert_contact!("c-1","work","Alex Johnson","alex.j@company.com","AJ","#00b7c3",
        Some("+1 (555) 234-5678"),no_str,Some("Engineering Lead"),Some("Engineering"),Some("Cortexist Inc."),no_str,no_str,no_str,true,Some("/avatars/alex-johnson.jpg"));
    insert_contact!("c-2","work","Roku Kaneshiro","roku.kaneshiro@company.com","DK","#da3b01",
        Some("+1 (555) 345-6789"),Some("+1 (555) 345-0000"),Some("VP of Finance"),Some("Finance"),Some("Cortexist Inc."),no_str,no_str,no_str,true,Some("/avatars/roku-kaneshiro.jpg"));
    insert_contact!("c-3","work","Emily Wang","emily.wang@company.com","EW","#8764b8",
        Some("+1 (555) 456-7890"),no_str,Some("Senior Designer"),Some("Design"),Some("Cortexist Inc."),no_str,no_str,no_str,true,no_str);
    insert_contact!("c-4","work","James Wilson","james.w@partner.com","JW","#986f0b",
        Some("+1 (555) 567-8901"),no_str,Some("Partner Relations"),no_str,Some("SyncSpace"),no_str,no_str,no_str,false,no_str);
    insert_contact!("c-5","work","Lisa Bergström","lisa.bergström@company.com","LP","#e3008c",
        Some("+1 (555) 678-9012"),Some("+1 (555) 678-0000"),Some("Product Manager"),Some("Product"),Some("Cortexist Inc."),no_str,Some("March 4"),no_str,true,Some("/avatars/lisa-bergstrom.jpg"));
    insert_contact!("c-6","work","Michael Torres","michael.t@company.com","MT","#498205",
        Some("+1 (555) 789-0123"),no_str,Some("Software Engineer"),Some("Engineering"),Some("Cortexist Inc."),no_str,no_str,no_str,false,no_str);
    insert_contact!("c-7","work","Rachel Adams","rachel.a@company.com","RA","#c239b3",
        Some("+1 (555) 890-1234"),no_str,Some("HR Business Partner"),Some("Human Resources"),Some("Cortexist Inc."),no_str,no_str,no_str,false,no_str);
    insert_contact!("c-8","work","Sara Chen","sara.chen@company.com","SC","#0078d4",
        Some("+1 (555) 123-4567"),Some("+1 (555) 123-0000"),Some("Product Director"),Some("Product"),Some("Cortexist Inc."),no_str,no_str,no_str,true,Some("/avatars/sara-chen.jpg"));
    insert_contact!("c-9","work","Tom Martinez","tom.m@company.com","TM","#107c10",
        Some("+1 (555) 901-2345"),no_str,Some("DevOps Engineer"),Some("Engineering"),Some("Cortexist Inc."),no_str,no_str,no_str,false,no_str);
    insert_contact!("c-10","work","Victoria Lee","victoria.l@company.com","VL","#7719aa",
        Some("+1 (555) 012-3456"),no_str,Some("QA Lead"),Some("Engineering"),Some("Cortexist Inc."),no_str,no_str,no_str,false,no_str);

    // Emails — dates relative to today
    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    let all_recip: Vec<(&str,&str,&str,&str)> = vec![("All Staff","all@company.com","AS","#c239b3")];

    insert_email!("1","work","Sara Chen","sara.chen@company.com","SC","#0078d4",
        "Product Roadmap Review",
        "Hi team, I wanted to share the updated roadmap for your review. Please take a look at the attached document and let me know if you have any questions…",
        "<p>Hi team,</p><p>I wanted to share the updated roadmap for your review. Please take a look at the attached document and let me know if you have any questions or concerns.</p><p><strong>Key highlights:</strong></p><ul><li>New mail client launch — next month</li><li>Calendar integration — following month</li><li>Mobile app beta — end of quarter</li></ul><p>Let's discuss in our Thursday meeting.</p><p>Best,<br/>Sara</p>",
        dt(0, 9, 30),false,true,true,"inbox",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("2","work","Michael Torres","michael.t@company.com","MT","#498205",
        "Team Lunch Friday 🍕",
        "Hey everyone! I'm organizing a team lunch this Friday at noon. We're thinking Italian — does that work for everyone?",
        "<p>Hey everyone!</p><p>I'm organizing a team lunch this Friday at noon. We're thinking Italian — does that work for everyone?</p><p><strong>Options:</strong></p><ol><li>Olive Garden (casual)</li><li>Carrabba's (slightly nicer)</li><li>Local pizza place (quick and easy)</li></ol><p>Reply with your preference by Wednesday!</p><p>Cheers,<br/>Michael</p>",
        dt(0, 8, 15),false,false,false,"inbox",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("3","work","Emily Wang","emily.wang@company.com","EW","#8764b8",
        "Design System v3.0 Update",
        "The new design system is ready for review. I've updated all components to use the new Fluent tokens and added dark mode support…",
        "<p>Hi all,</p><p>The new design system is ready for review. I've updated all components to use the new Fluent Design tokens and added comprehensive dark mode support.</p><p><strong>Changes include:</strong></p><ul><li>Updated color tokens to match Windows 11 Fluent Design</li><li>New spacing and typography scales</li><li>Dark mode for all 47 components</li><li>Improved accessibility (WCAG 2.1 AA compliance)</li></ul><p>Please review the Figma file linked in the project board and leave your feedback by EOW.</p><p>Thanks,<br/>Emily</p>",
        dt(-1, 16, 45),true,false,true,"inbox",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("4","work","Roku Kaneshiro","roku.kaneshiro@company.com","DK","#da3b01",
        "Re: Budget Approval for Q2",
        "Good news — the budget has been approved! We can proceed with the hiring plan and infrastructure upgrades as discussed…",
        "<p>Good news!</p><p>The budget has been approved! We can proceed with the hiring plan and infrastructure upgrades as discussed in last week's meeting.</p><p><strong>Approved items:</strong></p><ul><li>3 new engineering hires — $450K</li><li>Cloud infrastructure upgrade — $120K</li><li>Design tooling licenses — $30K</li><li>Team offsite Q2 — $25K</li></ul><p>I'll set up individual meetings to discuss timelines for each item.</p><p>Best,<br/>Takeshi</p>",
        dt(-1, 14, 20),true,true,true,"inbox",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("5","work","Alex Johnson","alex.j@company.com","AJ","#00b7c3",
        "Weekly Standup Notes",
        "Here are the notes from this week's standup. Action items are highlighted in bold. Please check your assignments…",
        "<p>Team,</p><p>Here are the notes from this week's standup:</p><p><strong>Completed:</strong></p><ul><li>Auth service migration to v2 — Alex</li><li>UI component library audit — Emily</li><li>Performance benchmarks — Sara</li></ul><p><strong>In Progress:</strong></p><ul><li>Mail client frontend — You</li><li>Calendar API integration — Michael</li><li>Database optimization — Takeshi</li></ul><p><strong>Blockers:</strong></p><ul><li>Need DevOps review for deployment pipeline changes</li></ul><p>Next standup: Monday at 10 AM.</p><p>— Alex</p>",
        dt(-2, 10, 0),false,false,false,"inbox",you_recip);

    insert_email!("6","work","HR Department","hr@company.com","HR","#c239b3",
        "Updated Remote Work Policy",
        "Please review the updated remote work policy that takes effect next month. Key changes include flexible core hours…",
        "<p>Dear Team,</p><p>Please review the updated remote work policy that takes effect next month.</p><p><strong>Key changes:</strong></p><ul><li><strong>Flexible core hours:</strong> 10 AM – 3 PM (previously 9 AM – 4 PM)</li><li><strong>Remote days:</strong> Up to 3 days per week (previously 2)</li><li><strong>Home office stipend:</strong> Increased to $1,000/year</li><li><strong>Quarterly in-person meetings:</strong> Required for all teams</li></ul><p>Please acknowledge receipt of this policy through the HR portal.</p><p>Questions? Reach out to your HR business partner.</p><p>Best regards,<br/>Human Resources</p>",
        dt(-3, 9, 0),true,false,true,"inbox",all_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("7","work","Lisa Bergström","lisa.bergström@company.com","LP","#e3008c",
        "Project Phoenix Kickoff",
        "Excited to announce the kickoff for Project Phoenix! This will be our flagship product. Meeting details inside…",
        "<p>Hi everyone,</p><p>Excited to announce the kickoff for <strong>Project Phoenix</strong>! This will be our flagship product initiative.</p><p><strong>Kickoff Meeting:</strong></p><ul><li>Date: Next week</li><li>Time: 2:00 PM – 4:00 PM</li><li>Location: Conference Room A / Teams Link</li></ul><p><strong>Agenda:</strong></p><ol><li>Project vision and goals (30 min)</li><li>Technical architecture overview (30 min)</li><li>Team structure and roles (20 min)</li><li>Timeline and milestones (20 min)</li><li>Q&A (20 min)</li></ol><p>Please come prepared with questions. Pre-reading materials are attached.</p><p>— Lisa</p>",
        dt(-4, 11, 30),true,true,false,"inbox",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("8","work","James Wilson","james.w@partner.com","JW","#986f0b",
        "Invitation: Product Demo",
        "You're invited to an exclusive demo of our new collaboration platform. We think it would be a great fit for your team…",
        "<p>Hello,</p><p>You're invited to an exclusive demo of our new collaboration platform, <strong>SyncSpace</strong>.</p><p>Based on your team's needs, we think SyncSpace would be a great fit for:</p><ul><li>Real-time document collaboration</li><li>Integrated project management</li><li>AI-powered meeting summaries</li><li>Cross-platform support (Windows, macOS, Linux, mobile)</li></ul><p><strong>Demo Details:</strong></p><ul><li>Date: Next week</li><li>Time: 11:00 AM EST</li><li>Duration: 45 minutes</li></ul><p>Looking forward to showing you what we've built!</p><p>Best,<br/>James Wilson<br/>Partner Relations, SyncSpace</p>",
        dt(-7, 15, 0),true,false,false,"inbox",you_recip);

    // Drafts
    let team_recip: Vec<(&str,&str,&str,&str)> = vec![("Team","team@company.com","TM","#498205")];
    insert_email!("9","work","You","you@company.com","YO","#0078d4",
        "Quarterly Report Draft",
        "Here's the draft of our quarterly report. Please review sections 2 and 3 which cover our product milestones…",
        "<p>Hi Team,</p><p>Here's the draft of our quarterly report. Please review sections 2 and 3 which cover our product milestones and financial projections.</p><p><em>[Draft in progress…]</em></p>",
        dt(-1, 17, 0),true,false,false,"drafts",team_recip);

    // Sent
    let sara_recip: Vec<(&str,&str,&str,&str)> = vec![("Sara Chen","sara.chen@company.com","SC","#0078d4")];
    insert_email!("10","work","You","you@company.com","YO","#0078d4",
        "Re: Product Roadmap Review",
        "Thanks Sara! I've reviewed the roadmap and everything looks great. Just a few suggestions on the timeline for the mobile…",
        "<p>Thanks Sara!</p><p>I've reviewed the roadmap and everything looks great. Just a few suggestions on the timeline for the mobile app beta — I think we might need an extra two weeks given the complexity of offline sync.</p><p>Let's discuss Thursday.</p><p>Best</p>",
        dt(0, 10, 0),true,false,false,"sent",sara_recip);

    let michael_recip: Vec<(&str,&str,&str,&str)> = vec![("Michael Torres","michael.t@company.com","MT","#498205")];
    insert_email!("11","work","You","you@company.com","YO","#0078d4",
        "Re: Team Lunch Friday",
        "Count me in! I'd vote for the local pizza place — quick and easy works best for me this week.",
        "<p>Count me in! I'd vote for the local pizza place — quick and easy works best for me this week.</p><p>See you Friday!</p>",
        dt(0, 8, 45),true,false,false,"sent",michael_recip);

    // Junk
    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("12","work","Prize Center","noreply@prizes-winner.biz","PC","#8a8a8a",
        "Congratulations! You have won!",
        "You have been selected as the winner of our exclusive giveaway. Click here to claim your $10,000 prize now before it expires…",
        "<p>🎉 CONGRATULATIONS! 🎉</p><p>You have been selected as the winner of our EXCLUSIVE giveaway!</p><p>Click below to claim your <strong>$10,000 prize</strong> now!</p><p><em>This is obviously spam.</em></p>",
        dt(-1, 6, 0),false,false,false,"junk",you_recip);

    let you_recip: Vec<(&str,&str,&str,&str)> = vec![("You","you@company.com","YO","#0078d4")];
    insert_email!("13","work","Deals Today","offers@deals-today.spam","DT","#8a8a8a",
        "URGENT: Limited time offer just for you!!!",
        "Don't miss this incredible deal! 90% OFF on everything. This offer expires in 24 hours. Act now or regret forever…",
        "<p>🔥 URGENT: LIMITED TIME OFFER 🔥</p><p>90% OFF EVERYTHING!!!</p><p>This offer expires in 24 hours.</p><p><em>Definitely spam.</em></p>",
        dt(-2, 4, 30),false,false,false,"junk",you_recip);

    // Calendar categories
    insert_cal_cat!("personal","work","Calendar","#0078d4",true);
    insert_cal_cat!("work","work","Work","#498205",true);
    insert_cal_cat!("birthdays","work","Birthdays","#e3008c",true);
    insert_cal_cat!("holidays","work","US Holidays","#da3b01",true);

    // Calendar events — dates relative to today
    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];

    insert_event!("evt-1","work","Weekly Standup",
        dt(-2, 10, 0), dt(-2, 10, 30),"#498205",
        Some("Conference Room B"),Some("Weekly team standup to discuss progress and blockers."),
        false,"work",true,Some("https://teams.microsoft.com/l/meetup-join/standup"),empty_att);

    let emily_att: Vec<(&str,&str,&str,&str)> = vec![("Emily Wang","emily.wang@company.com","EW","#8764b8")];
    insert_event!("evt-2","work","Design Review",
        dt(-2, 14, 0), dt(-2, 15, 30),"#0078d4",
        Some("Teams Meeting"),Some("Review the new design system components with Emily."),
        false,"personal",true,Some("https://teams.microsoft.com/l/meetup-join/design-review"),emily_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-3","work","Lunch with Michael",
        dt(-1, 12, 0), dt(-1, 13, 0),"#498205",
        Some("Café Uno"),None::<&str>,false,"work",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-4","work","1:1 with Roku Kaneshiro",
        dt(-1, 15, 0), dt(-1, 15, 30),"#498205",
        Some("Office 301"),Some("Discuss Q2 budget and hiring plan."),false,"work",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-5","work","Dentist Appointment",
        dt(0, 9, 0), dt(0, 10, 0),"#0078d4",
        Some("Downtown Dental"),None::<&str>,false,"personal",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-6","work","Sprint Planning",
        dt(0, 13, 0), dt(0, 14, 30),"#498205",
        Some("Conference Room A"),Some("Plan next sprint — prioritize backlog items."),false,"work",true,Some("https://teams.microsoft.com/l/meetup-join/sprint"),empty_att);

    let sara_att: Vec<(&str,&str,&str,&str)> = vec![("Sara Chen","sara.chen@company.com","SC","#0078d4")];
    insert_event!("evt-7","work","Product Roadmap Review",
        dt(1, 9, 30), dt(1, 11, 0),"#498205",
        Some("Conference Room A / Teams"),Some("Review roadmap with Sara Chen."),false,"work",true,Some("https://teams.microsoft.com/l/meetup-join/roadmap"),sara_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-8","work","Gym",
        dt(1, 17, 30), dt(1, 18, 30),"#0078d4",
        None::<&str>,None::<&str>,false,"personal",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-9","work","Team Lunch 🍕",
        dt(2, 12, 0), dt(2, 13, 0),"#498205",
        Some("Local Pizza Place"),Some("Friday team lunch organized by Michael."),false,"work",false,no_str,empty_att);

    let phoenix_att: Vec<(&str,&str,&str,&str)> = vec![
        ("Lisa Bergström","lisa.bergström@company.com","LP","#e3008c"),
        ("Sara Chen","sara.chen@company.com","SC","#0078d4"),
        ("Roku Kaneshiro","roku.kaneshiro@company.com","DK","#da3b01"),
    ];
    insert_event!("evt-10","work","Project Phoenix Kickoff",
        dt(5, 14, 0), dt(5, 16, 0),"#498205",
        Some("Conference Room A / Teams Link"),Some("Flagship product initiative kickoff meeting."),false,"work",true,Some("https://teams.microsoft.com/l/meetup-join/phoenix"),phoenix_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-11","work","Lisa Bergström's Birthday",
        dt_allday(0), dt_allday_end(0),"#e3008c",
        None::<&str>,None::<&str>,true,"birthdays",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("evt-12","work","Product Demo — SyncSpace",
        dt(7, 11, 0), dt(7, 11, 45),"#0078d4",
        Some("Online"),Some("Demo of SyncSpace collaboration platform by James Wilson."),false,"personal",true,Some("https://meet.syncspace.io/demo-session"),empty_att);

    // ═══════════════════════════════════════════════════════
    //  ACCOUNT 2 — Personal (Gmail)
    // ═══════════════════════════════════════════════════════
    insert_account!("personal", "Santoshi Nakamoto", "santoshi.nakamoto@gmail.com", "AR", "#498205", Some("/avatars/gmail.jpg"));

    insert_folder!("inbox",   "personal", "Inbox",         "inbox",   true);
    insert_folder!("sent",    "personal", "Sent Items",    "sent",    true);
    insert_folder!("drafts",  "personal", "Drafts",        "drafts",  true);
    insert_folder!("deleted", "personal", "Deleted Items", "deleted", false);
    insert_folder!("junk",    "personal", "Junk Email",    "junk",    false);
    insert_folder!("archive", "personal", "Archive",       "archive", false);

    // Personal emails
    let you_p: Vec<(&str,&str,&str,&str)> = vec![("You","santoshi.nakamoto@gmail.com","AR","#498205")];
    insert_email!("p1","personal","Mom","mom@gmail.com","MR","#e3008c",
        "Dinner this Sunday? 🍝",
        "Hi sweetheart! Your dad and I were thinking of having a family dinner this Sunday. Can you make it?",
        "<p>Hi sweetheart!</p><p>Your dad and I were thinking of having a family dinner this Sunday around 6 PM. I'm making your favorite lasagna! 🍝</p><p>Can you make it? Let me know if you're bringing anyone.</p><p>Love,<br/>Mom</p>",
        dt(0, 12, 0),false,true,false,"inbox",you_p);

    let you_p: Vec<(&str,&str,&str,&str)> = vec![("You","santoshi.nakamoto@gmail.com","AR","#498205")];
    insert_email!("p2","personal","Netflix","info@netflix.com","NF","#e50914",
        "New arrivals this week on Netflix",
        "Check out what's new this week — including the highly anticipated Season 3 of your favorite show!",
        "<p>Hi Alex,</p><p>Here's what's new this week on Netflix:</p><ul><li><strong>Cyber Drift: Season 3</strong> — The crew returns for their biggest heist yet</li><li><strong>Mountain Echo</strong> — Award-winning documentary</li><li><strong>Last Laugh</strong> — New stand-up comedy special</li></ul><p>Start watching today!</p>",
        dt(0, 6, 0),true,false,false,"inbox",you_p);

    let you_p: Vec<(&str,&str,&str,&str)> = vec![("You","santoshi.nakamoto@gmail.com","AR","#498205")];
    insert_email!("p3","personal","Jake Rivera","jake.r@gmail.com","JR","#00b7c3",
        "Road trip next month?",
        "Hey! I was thinking we could do a road trip to the mountains next month. What do you think?",
        "<p>Hey!</p><p>I was thinking we could do a road trip to the mountains next month. Maybe a long weekend?</p><p><strong>Ideas:</strong></p><ul><li>Blue Ridge Parkway</li><li>Shenandoah National Park</li><li>Great Smoky Mountains</li></ul><p>Let me know if you're in! 🏔️</p><p>— Jake</p>",
        dt(-1, 20, 30),false,false,false,"inbox",you_p);

    let you_p: Vec<(&str,&str,&str,&str)> = vec![("You","santoshi.nakamoto@gmail.com","AR","#498205")];
    insert_email!("p4","personal","Amazon","ship-confirm@amazon.com","AZ","#ff9900",
        "Your order has shipped! 📦",
        "Great news — your order #112-7429816 has shipped and is on its way. Expected delivery: in 2 days.",
        "<p>Hello Alex,</p><p>Great news! Your order has shipped.</p><p><strong>Order #112-7429816</strong></p><ul><li>Sony WH-1000XM5 Headphones</li><li>Expected delivery: <strong>in 2 days</strong></li></ul><p>Track your package in the Amazon app.</p>",
        dt(-1, 14, 0),true,false,false,"inbox",you_p);

    let you_p: Vec<(&str,&str,&str,&str)> = vec![("You","santoshi.nakamoto@gmail.com","AR","#498205")];
    insert_email!("p5","personal","Mia Chen","mia.c@gmail.com","MC","#8764b8",
        "Photos from last weekend 📸",
        "Here are the photos from the hiking trip! Some really great shots. Check out the album link…",
        "<p>Hey Alex!</p><p>Here are the photos from Saturday's hike. Some really great shots came out!</p><p>I uploaded them to Google Photos — here's the album link.</p><p>My favorites are the sunset ones from the summit. 🌅</p><p>— Mia</p>",
        dt(-2, 18, 0),true,true,true,"inbox",you_p);

    let jake_recip: Vec<(&str,&str,&str,&str)> = vec![("Jake Rivera","jake.r@gmail.com","JR","#00b7c3")];
    insert_email!("p6","personal","You","santoshi.nakamoto@gmail.com","AR","#498205",
        "Re: Road trip next month?",
        "I'm totally in! Shenandoah gets my vote. Let's start planning!",
        "<p>I'm totally in! Shenandoah gets my vote — the trails there are amazing in spring.</p><p>Let's start planning this weekend!</p>",
        dt(-1, 21, 0),true,false,false,"sent",jake_recip);

    // Personal calendar
    insert_cal_cat!("personal","personal","Personal","#498205",true);
    insert_cal_cat!("family","personal","Family","#e3008c",true);
    insert_cal_cat!("social","personal","Social","#00b7c3",true);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("pevt-1","personal","Family Dinner",
        dt(3, 18, 0), dt(3, 20, 0),"#e3008c",
        Some("Mom & Dad's house"),Some("Sunday family dinner — lasagna!"),false,"family",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("pevt-2","personal","Gym — Leg Day",
        dt(-1, 7, 0), dt(-1, 8, 0),"#498205",
        Some("FitZone Gym"),None::<&str>,false,"personal",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("pevt-3","personal","Movie Night with Mia",
        dt(2, 19, 0), dt(2, 22, 0),"#00b7c3",
        Some("AMC Theater"),None::<&str>,false,"social",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("pevt-4","personal","Car Service Appointment",
        dt(1, 8, 0), dt(1, 9, 30),"#498205",
        Some("AutoCare Express"),None::<&str>,false,"personal",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("pevt-5","personal","Jake's Birthday",
        dt_allday(7), dt_allday_end(7),"#e3008c",
        None::<&str>,None::<&str>,true,"family",false,no_str,empty_att);

    // Personal contacts
    insert_contact!("pc-1","personal","Mom (Maria Nakamoto)","mom@gmail.com","MR","#e3008c",
        Some("+1 (555) 100-1000"),Some("+1 (555) 100-1001"),no_str,no_str,no_str,no_str,no_str,Some("❤️"),true,Some("/avatars/mom.jpg"));
    insert_contact!("pc-2","personal","Jung-Jae Lee","jung-jae.lee@gmail.com","CR","#da3b01",
        Some("+1 (555) 100-2000"),no_str,no_str,no_str,no_str,no_str,no_str,no_str,true,no_str);
    insert_contact!("pc-3","personal","Jake Rivera","jake.r@gmail.com","JR","#00b7c3",
        Some("+1 (555) 200-3000"),Some("+1 (555) 200-3001"),no_str,no_str,no_str,no_str,Some("March 12"),Some("Brother"),true,no_str);
    insert_contact!("pc-4","personal","Mia Chen","mia.c@gmail.com","MC","#8764b8",
        Some("+1 (555) 300-4000"),no_str,no_str,no_str,no_str,no_str,no_str,no_str,true,no_str);
    insert_contact!("pc-5","personal","Dr. Patel","office@downtowndental.com","DP","#986f0b",
        Some("+1 (555) 400-5000"),no_str,Some("Dentist"),no_str,Some("Downtown Dental"),no_str,no_str,no_str,false,no_str);

    // ═══════════════════════════════════════════════════════
    //  ACCOUNT 3 — Side Project (Indie Dev)
    // ═══════════════════════════════════════════════════════
    insert_account!("side", "PixelForge", "alex@pixelforge.dev", "PF", "#7719aa", Some("/avatars/github.jpg"));

    insert_folder!("inbox",   "side", "Inbox",         "inbox",   true);
    insert_folder!("sent",    "side", "Sent Items",    "sent",    true);
    insert_folder!("drafts",  "side", "Drafts",        "drafts",  true);
    insert_folder!("deleted", "side", "Deleted Items", "deleted", false);
    insert_folder!("junk",    "side", "Junk Email",    "junk",    false);
    insert_folder!("archive", "side", "Archive",       "archive", false);

    // Side emails
    let you_s: Vec<(&str,&str,&str,&str)> = vec![("You","alex@pixelforge.dev","PF","#7719aa")];
    insert_email!("s1","side","GitHub","noreply@github.com","GH","#24292e",
        "[pixelforge/aurora] Issue #47: Dark mode flickers on startup",
        "New issue opened by @codemaster99: \"When launching the app in dark mode, there is a brief white flash before the theme applies…\"",
        "<p><strong>@codemaster99</strong> opened issue <strong>#47</strong> in <strong>pixelforge/aurora</strong>:</p><p>When launching the app in dark mode, there's a brief white flash before the theme applies. This happens on both Windows and macOS.</p><p><strong>Steps to reproduce:</strong></p><ol><li>Enable system dark mode</li><li>Launch Aurora</li><li>Observe brief white flash</li></ol><p><strong>Expected:</strong> App should launch directly in dark mode without flash.</p>",
        dt(0, 14, 0),false,true,false,"inbox",you_s);

    let you_s: Vec<(&str,&str,&str,&str)> = vec![("You","alex@pixelforge.dev","PF","#7719aa")];
    insert_email!("s2","side","Stripe","notifications@stripe.com","ST","#635bff",
        "Your monthly payout has been sent",
        "A payout of $1,284.50 has been initiated to your bank account ending in 4821. Expected arrival: in 2 days.",
        "<p>Hello PixelForge,</p><p>Your monthly payout has been processed:</p><ul><li><strong>Amount:</strong> $1,284.50</li><li><strong>Bank account:</strong> ****4821</li><li><strong>Expected arrival:</strong> in 2 days</li></ul><p>View your full payout details on the Stripe Dashboard.</p>",
        dt(-1, 9, 0),true,false,false,"inbox",you_s);

    let you_s: Vec<(&str,&str,&str,&str)> = vec![("You","alex@pixelforge.dev","PF","#7719aa")];
    insert_email!("s3","side","Nina Patel","nina@designcraft.io","NP","#e3008c",
        "Redesigned icons for Aurora v2 🎨",
        "Hey Alex! I finished the new icon set for Aurora v2. Attached is the full SVG pack — let me know what you think!",
        "<p>Hey Alex!</p><p>I finished the new icon set for Aurora v2. The pack includes:</p><ul><li>48 app icons (light + dark variants)</li><li>24 toolbar icons</li><li>12 status icons</li></ul><p>Attached as SVG. I also included a Figma link in the project channel.</p><p>Let me know what you think! 🎨</p><p>— Nina</p>",
        dt(-2, 15, 30),false,true,true,"inbox",you_s);

    let you_s: Vec<(&str,&str,&str,&str)> = vec![("You","alex@pixelforge.dev","PF","#7719aa")];
    insert_email!("s4","side","Product Hunt","noreply@producthunt.com","PH","#da552f",
        "🎉 Aurora is trending on Product Hunt!",
        "Congrats! Aurora has been featured and is currently #3 on Product Hunt with 342 upvotes!",
        "<p>🎉 Congratulations!</p><p><strong>Aurora</strong> by PixelForge is trending on Product Hunt!</p><ul><li><strong>Current rank:</strong> #3</li><li><strong>Upvotes:</strong> 342</li><li><strong>Comments:</strong> 28</li></ul><p>Keep engaging with the community — your launch is going great!</p>",
        dt(-3, 10, 0),true,true,false,"inbox",you_s);

    let nina_recip: Vec<(&str,&str,&str,&str)> = vec![("Nina Patel","nina@designcraft.io","NP","#e3008c")];
    insert_email!("s5","side","You","alex@pixelforge.dev","PF","#7719aa",
        "Re: Redesigned icons for Aurora v2 🎨",
        "These look incredible! I love the new toolbar set. A few tweaks on the status icons…",
        "<p>Nina, these look incredible!</p><p>I especially love the new toolbar set — the weight feels just right. A few notes on the status icons:</p><ul><li>The \"offline\" icon could use a bit more contrast</li><li>Love the \"syncing\" animation concept</li></ul><p>I'll push these into the dev branch this weekend. Thanks!</p>",
        dt(-2, 17, 0),true,false,false,"sent",nina_recip);

    // Side calendar
    insert_cal_cat!("dev","side","Development","#7719aa",true);
    insert_cal_cat!("marketing","side","Marketing","#da552f",true);
    insert_cal_cat!("meetings","side","Meetings","#0078d4",true);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("sevt-1","side","Aurora v2 Sprint",
        dt(-2, 9, 0), dt(-2, 12, 0),"#7719aa",
        None::<&str>,Some("Focus block: dark mode fix + new icon integration."),false,"dev",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("sevt-2","side","Call with Nina — Icon Review",
        dt(0, 14, 0), dt(0, 14, 30),"#0078d4",
        Some("Google Meet"),None::<&str>,false,"meetings",true,Some("https://meet.google.com/abc-defg-hij"),empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("sevt-3","side","Product Hunt Launch Day",
        dt_allday(-3), dt_allday_end(-3),"#da552f",
        None::<&str>,Some("Aurora launches on Product Hunt!"),true,"marketing",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("sevt-4","side","Write blog post: Aurora v2 roadmap",
        dt(2, 10, 0), dt(2, 12, 0),"#da552f",
        None::<&str>,None::<&str>,false,"marketing",false,no_str,empty_att);

    let empty_att: Vec<(&str,&str,&str,&str)> = vec![];
    insert_event!("sevt-5","side","Community AMA on Discord",
        dt(3, 16, 0), dt(3, 17, 0),"#0078d4",
        Some("Discord #general"),Some("Answer community questions about Aurora v2."),false,"meetings",false,no_str,empty_att);

    // Side contacts
    insert_contact!("sc-1","side","Nina Patel","nina@designcraft.io","NP","#e3008c",
        Some("+1 (555) 500-6000"),no_str,Some("Freelance Designer"),no_str,Some("DesignCraft"),no_str,no_str,no_str,true,Some("/avatars/nina-patel.jpg"));
    insert_contact!("sc-2","side","Ryan Kim","ryan@betatesters.co","RK","#00b7c3",
        no_str,no_str,Some("Beta Testing Lead"),no_str,Some("BetaTesters Co."),no_str,no_str,no_str,false,no_str);
    insert_contact!("sc-3","side","Stripe Support","support@stripe.com","SS","#635bff",
        no_str,no_str,no_str,no_str,Some("Stripe"),no_str,no_str,no_str,false,no_str);

    Ok(())
}
