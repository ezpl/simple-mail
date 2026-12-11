//! Settings sync on this PC: reading the configuration out of `mail.db` as records, writing merged records back,
//! the profiles this PC follows, export/import and the hidden IMAP folder.

use crate::settings_sync::{self as doc, Document, Record, Records};
use crate::{crypto, imap_client, login, sync_state, AppState};
use futures::TryStreamExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const FOLDER: &str = "Simple Mail Settings";
const ATTACHMENT: &str = "settings.smsync";
const PC_ID_KEY: &str = "settings_sync_pc_id";

/// Settings that describe this PC rather than the user: migration flags, the storage limit, offline downloads,
/// the last place open (account, folder, task list).
const PER_PC_SETTINGS: &[&str] = &[
    "schema_version", "storage_quota_bytes", "passwords_encrypted", "cid_bodies_cleared",
    "calendar_refetched_for_organiser", "attachment_rows_relisted", "contacts_multivalue_migrated",
    "gmail_all_mail_repaired", "spacer_previews_cleared", "labels_unescape_normalized", "preview_line_breaks_spaced",
    "logins_extracted", "placeholder_calendars_dropped", "winmail_bodies_cleared", "auth_results_receiving_side",
    "lastAccountId", "lastFolder",
    "tasks.selectedList",
    // Whole-window zoom depends on this PC's screen; message-text zoom travels.
    "windowZoom",
];

/// What the AI worked out per message, keyed by account and Message-ID: record prefix, table, time column.
/// Carried for the last `PER_MESSAGE_DAYS` days, at most `PER_MESSAGE_CAP` of each kind; never deleted through
/// the sync, since a verdict goes when its message goes.
const PER_MESSAGE: &[(&str, &str, &str)] =
    &[("aiClass:", "email_ai_classification", "classified_at"), ("replyVerdict:", "email_reply_verdict", "judged_at")];
const PER_MESSAGE_DAYS: i64 = 30;
const PER_MESSAGE_CAP: usize = 500;
/// A local change to per-message records alone waits until this long after this PC last wrote the document,
/// so a burst of classifications leads to one upload.
const HOLD_MINUTES: i64 = 30;
/// `pcFormat:<pc>` marks a PC that knows agent keys and per-message records; 0.32.0 does not, and records each
/// one it reads as deleted on its next sync.
const FORMAT: i64 = 2;
/// Records no PC deletes through the sync; a deletion read for one is dropped.
const NEVER_DELETED: &[&str] = &["aiClass:", "replyVerdict:", "pcFormat:"];

fn per_message(key: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    PER_MESSAGE.iter().find(|(p, _, _)| key.starts_with(p))
}

fn per_message_cutoff() -> String {
    (chrono::Utc::now() - chrono::Duration::days(PER_MESSAGE_DAYS)).to_rfc3339()
}

fn written_key(profile: &str) -> String {
    format!("settings_sync_written:{profile}")
}

/// True while this PC wrote the profile's document less than `HOLD_MINUTES` ago.
fn holding(conn: &Connection, profile: &str) -> Result<bool, String> {
    let at: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = ?1", [written_key(profile)], |r| r.get(0)).optional().map_err(s)?;
    Ok(at
        .and_then(|a| chrono::DateTime::parse_from_rfc3339(&a).ok())
        .is_some_and(|a| chrono::Utc::now().signed_duration_since(a) < chrono::Duration::minutes(HOLD_MINUTES)))
}

fn mark_written(conn: &Connection, profile: &str) -> Result<(), String> {
    conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)", params![written_key(profile), chrono::Utc::now().to_rfc3339()])
        .map_err(s)?;
    Ok(())
}

fn is_per_pc_setting(key: &str) -> bool {
    PER_PC_SETTINGS.contains(&key) || key.starts_with("offline_download_") || key.starts_with("settings_sync_")
        // Which folders are open in the tree, per account.
        || key.starts_with("folderTree.expanded:")
}

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_profiles (
            id                 TEXT PRIMARY KEY,
            name               TEXT NOT NULL DEFAULT '',
            slots              TEXT NOT NULL DEFAULT '[]',
            carrier_account_id TEXT NOT NULL DEFAULT '',
            uid_validity       INTEGER NOT NULL DEFAULT 0,
            uid_next           INTEGER NOT NULL DEFAULT 0,
            last_sync          TEXT,
            last_error         TEXT,
            folder             TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS sync_profile_accounts (
            profile_id TEXT NOT NULL,
            account_id TEXT NOT NULL,
            PRIMARY KEY (profile_id, account_id)
        );
        -- The record state last merged, per profile: a changed hash is a local change.
        CREATE TABLE IF NOT EXISTS sync_baseline (
            profile_id TEXT NOT NULL,
            key        TEXT NOT NULL,
            hash       TEXT NOT NULL,
            changed_at TEXT NOT NULL,
            pc         TEXT NOT NULL,
            deleted    INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (profile_id, key)
        );
        -- The computer name of each PC in the sync, so a change can be told by where it was made.
        CREATE TABLE IF NOT EXISTS sync_pc_names (
            pc   TEXT PRIMARY KEY,
            name TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS dav_server_users (
            email      TEXT PRIMARY KEY,
            password   TEXT NOT NULL,
            account_id TEXT NOT NULL,
            FOREIGN KEY (account_id) REFERENCES accounts(id) ON DELETE CASCADE
        );",
    )?;
    // Contact favourites by account and address: a contact arriving later from the server picks its star up,
    // and a star set or cleared on this PC is recorded for the sync.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS contact_favourites (
            account_id TEXT NOT NULL,
            email      TEXT NOT NULL,
            PRIMARY KEY (account_id, email)
        );
        CREATE TRIGGER IF NOT EXISTS contact_favourite_changed AFTER UPDATE OF is_favorite ON contacts
        WHEN COALESCE(NEW.email, '') != ''
        BEGIN
            INSERT OR IGNORE INTO contact_favourites (account_id, email) SELECT NEW.account_id, lower(NEW.email) WHERE NEW.is_favorite = 1;
            DELETE FROM contact_favourites WHERE NEW.is_favorite = 0 AND account_id = NEW.account_id AND email = lower(NEW.email);
        END;
        CREATE TRIGGER IF NOT EXISTS contact_favourite_added AFTER INSERT ON contacts
        WHEN NEW.is_favorite = 1 AND COALESCE(NEW.email, '') != ''
        BEGIN
            INSERT OR IGNORE INTO contact_favourites (account_id, email) VALUES (NEW.account_id, lower(NEW.email));
        END;
        CREATE TRIGGER IF NOT EXISTS contact_favourite_arrives AFTER INSERT ON contacts
        WHEN NEW.is_favorite = 0 AND EXISTS (SELECT 1 FROM contact_favourites f WHERE f.account_id = NEW.account_id AND f.email = lower(NEW.email))
        BEGIN
            UPDATE contacts SET is_favorite = 1 WHERE id = NEW.id;
        END;
        INSERT OR IGNORE INTO contact_favourites (account_id, email)
            SELECT account_id, lower(email) FROM contacts WHERE is_favorite = 1 AND COALESCE(email, '') != '';",
    )?;
    // Older databases lack the folder column; adding it a second time fails harmlessly.
    let _ = conn.execute("ALTER TABLE sync_profiles ADD COLUMN folder TEXT NOT NULL DEFAULT ''", []);
    // The passphrase, encrypted with this PC's key, so it can be shown again; '' when not kept.
    let _ = conn.execute("ALTER TABLE sync_profiles ADD COLUMN passphrase TEXT NOT NULL DEFAULT ''", []);
    Ok(())
}

fn pc_id(conn: &Connection) -> Result<String, String> {
    let existing: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [PC_ID_KEY], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", params![PC_ID_KEY, id])
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// This computer's name, as the settings sync shows it to the other PCs.
fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|n| n.trim().to_string())
        .unwrap_or_default()
}

fn key_name(profile: &str) -> String {
    format!("settings-sync-{profile}")
}

fn hash(v: &Value) -> String {
    let digest = Sha256::digest(v.to_string().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ── Reading the configuration as records ────────────────

fn rows<T>(conn: &Connection, sql: &str, p: impl rusqlite::Params, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, String> {
    let mut stmt = conn.prepare(sql).map_err(s)?;
    let out = stmt.query_map(p, f).map_err(s)?.collect::<rusqlite::Result<Vec<T>>>().map_err(s)?;
    Ok(out)
}

fn members(conn: &Connection, profile: &str) -> Result<Vec<String>, String> {
    rows(conn, "SELECT account_id FROM sync_profile_accounts WHERE profile_id = ?1", [profile], |r| r.get(0))
}

fn gather_account(conn: &Connection, id: &str) -> Result<Option<Value>, String> {
    let base = conn
        .query_row(
            "SELECT name, email, initials, color, avatar_url, alias, position, login_id, is_mailbox FROM accounts WHERE id = ?1",
            [id],
            |r| {
                Ok(json!({
                    "name": r.get::<_, String>(0)?,
                    "email": r.get::<_, String>(1)?,
                    "initials": r.get::<_, String>(2)?,
                    "color": r.get::<_, String>(3)?,
                    "avatarUrl": r.get::<_, Option<String>>(4)?,
                    "alias": r.get::<_, String>(5)?,
                    "position": r.get::<_, i64>(6)?,
                    "loginId": r.get::<_, String>(7)?,
                    "isMailbox": r.get::<_, i64>(8)? != 0,
                }))
            },
        )
        .optional()
        .map_err(s)?;
    let Some(mut v) = base else { return Ok(None) };
    let ai = conn
        .query_row(
            "SELECT junk_filter, priority_detect, external_access, reply_detect FROM account_ai_features WHERE account_id = ?1",
            [id],
            |r| Ok(json!([r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?])),
        )
        .optional()
        .map_err(s)?;
    v["ai"] = ai.unwrap_or(Value::Null);
    v["collections"] = json!(rows(conn, "SELECT kind, collection_url FROM account_collections WHERE account_id = ?1 ORDER BY kind, collection_url", [id], |r| {
        Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?]))
    })?);
    let mut dav = Vec::new();
    for (email, enc) in rows(conn, "SELECT email, password FROM dav_server_users WHERE account_id = ?1 ORDER BY email", [id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        dav.push(json!([email, crypto::decrypt_password(&enc)?]));
    }
    v["davUsers"] = json!(dav);
    Ok(Some(v))
}

fn gather_login(conn: &Connection, id: &str) -> Result<Value, String> {
    let lg = login::LoginId::new_unchecked(id);
    Ok(json!({
        "mail": sync_state::load_mail_settings(conn, &lg).map_err(s)?,
        "caldav": sync_state::load_caldav_settings(conn, &lg).map_err(s)?,
        "carddav": sync_state::load_carddav_settings(conn, &lg).map_err(s)?,
        "blocklist": rows(conn, "SELECT email, list_type, created_at FROM sender_blocklist WHERE account_id = ?1 ORDER BY email", [id], |r| {
            Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?]))
        })?,
        // Names and colours come from the server; the user's choice is which calendars show.
        "calendarsVisible": rows(conn, "SELECT collection_url, visible FROM caldav_collection_state WHERE account_id = ?1 AND collection_url LIKE 'http%' ORDER BY collection_url", [id], |r| {
            Ok(json!([r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0]))
        })?,
        "taskListsVisible": rows(conn, "SELECT url, visible FROM task_lists WHERE account_id = ?1 ORDER BY url", [id], |r| {
            Ok(json!([r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0]))
        })?,
    }))
}

fn gather_ai(conn: &Connection) -> Result<Option<Value>, String> {
    let row = conn
        .query_row(
            "SELECT enabled, base_url, api_key_enc, classify_model, draft_model, max_tokens, temperature,
                    decision_base_url, decision_api_key_enc, decision_model FROM ai_config WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, f64>(6)?, r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?, r.get::<_, String>(9)?,
                ))
            },
        )
        .optional()
        .map_err(s)?;
    let Some((enabled, base_url, key, classify, draft, max_tokens, temperature, d_url, d_key, d_model)) = row else {
        return Ok(None);
    };
    Ok(Some(json!({
        "enabled": enabled != 0, "baseUrl": base_url, "apiKey": crypto::decrypt_password(&key)?,
        "classifyModel": classify, "draftModel": draft, "maxTokens": max_tokens, "temperature": temperature,
        "decisionBaseUrl": d_url, "decisionApiKey": crypto::decrypt_password(&d_key)?, "decisionModel": d_model,
    })))
}

/// Everything the profile carries, as it stands in `mail.db` now.
fn gather(conn: &Connection, profile: &str) -> Result<BTreeMap<String, Value>, String> {
    let mut out = BTreeMap::new();
    let (name, carrier): (String, String) = conn
        .query_row("SELECT name, carrier_account_id FROM sync_profiles WHERE id = ?1", [profile], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(s)?;
    out.insert("profile".to_string(), json!({ "name": name, "carrierAccountId": carrier }));
    conn.execute("INSERT OR REPLACE INTO sync_pc_names (pc, name) VALUES (?1, ?2)", params![pc_id(conn)?, computer_name()]).map_err(s)?;
    for (pc, pc_name) in rows(conn, "SELECT pc, name FROM sync_pc_names", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        out.insert(format!("pcName:{pc}"), Value::String(pc_name));
    }

    // Every other setting travels, the remembered image senders and domains (remoteImageSenders, remoteImageDomains) included.
    for (k, v) in rows(conn, "SELECT key, value FROM settings", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        if !is_per_pc_setting(&k) {
            out.insert(format!("setting:{k}"), Value::String(v));
        }
    }
    if let Some(ai) = gather_ai(conn)? {
        out.insert("ai".to_string(), ai);
    }
    // Star reminders follow the user, one record each so two PCs setting different ones both keep theirs.
    for (mid, due) in rows(conn, "SELECT message_id, due_at FROM star_reminders", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        out.insert(format!("reminder:{mid}"), Value::String(due));
    }
    let ignored: Vec<String> = rows(conn, "SELECT email FROM ignored_addresses ORDER BY email", [], |r| r.get(0))?;
    if !ignored.is_empty() {
        out.insert("ignoredAddresses".to_string(), json!(ignored));
    }
    // Contact favourites, by address: recently contacted addresses are not carried.
    for (acct, email) in rows(conn, "SELECT account_id, email FROM contact_favourites", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        out.insert(format!("favourite:{}", json!([acct, email])), Value::Bool(true));
    }
    // Mail rules, whole rows, so a column added later travels too.
    for (id, row) in table_rows(conn, "mail_rules", "id")? {
        out.insert(format!("mailRule:{id}"), row);
    }
    // What the AI sorting learns from: one record per sender choice, correction and hand-move count, so
    // entries made on different PCs all survive the merge.
    for (login, sender, priority, junk, at) in rows(conn, "SELECT account_id, sender, priority, junk, updated_at FROM sender_rules", [], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
    })? {
        out.insert(format!("senderRule:{}", json!([login, sender])), json!({ "priority": priority, "junk": junk, "updatedAt": at }));
    }
    for (id, login, sender, kind, at) in rows(conn, "SELECT id, account_id, sender, kind, at FROM sender_corrections", [], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
    })? {
        out.insert(format!("correction:{id}"), json!({ "login": login, "sender": sender, "kind": kind, "at": at }));
    }
    for (login, sender, folder, count, dismissed) in rows(conn, "SELECT account_id, sender, folder, count, dismissed FROM mail_rule_hand_moves", [], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?))
    })? {
        out.insert(format!("handMoves:{}", json!([login, sender, folder])), json!({ "count": count, "dismissed": dismissed != 0 }));
    }
    out.insert(format!("pcFormat:{}", pc_id(conn)?), json!(FORMAT));
    // Keys for AI agents: only the hash is stored, so the same key opens the agent server on every PC.
    for (id, label, sha, created) in rows(conn, "SELECT id, label, key_sha256, created_at FROM agent_api_keys", [], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
    })? {
        out.insert(format!("agentKey:{id}"), json!({ "label": label, "keySha256": sha, "createdAt": created }));
    }
    let cutoff = per_message_cutoff();
    for (prefix, table, at) in PER_MESSAGE {
        let sql = format!(
            "SELECT c.*, e.message_id AS message_id FROM {table} c JOIN emails e ON e.id = c.email_id
             WHERE e.message_id != '' AND c.{at} >= ?1 ORDER BY c.{at} DESC"
        );
        let mut n = 0;
        for mut row in objects(conn, &sql, [&cutoff])? {
            let id = json!([row.remove("account_id"), row.remove("message_id")]);
            row.remove("email_id");
            row.remove("seq");
            let key = format!("{prefix}{id}");
            if out.contains_key(&key) {
                continue;
            }
            out.insert(key, Value::Object(row));
            n += 1;
            if n >= PER_MESSAGE_CAP {
                break;
            }
        }
    }
    // The Google sign-in client lives in a file beside the app; a refresh token synced without it cannot be used.
    if let Some(text) = crate::google_oauth::client_config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        out.insert("googleClient".to_string(), Value::String(text));
    }
    let mut logins = std::collections::BTreeSet::new();
    for id in members(conn, profile)? {
        if let Some(acct) = gather_account(conn, &id)? {
            if let Some(lg) = acct["loginId"].as_str() {
                logins.insert(lg.to_string());
            }
            out.insert(format!("account:{id}"), acct);
        }
    }
    for lg in logins {
        out.insert(format!("login:{lg}"), gather_login(conn, &lg)?);
    }
    Ok(out)
}

struct Base {
    hash: String,
    changed_at: String,
    pc: String,
    deleted: bool,
}

fn load_baseline(conn: &Connection, profile: &str) -> Result<BTreeMap<String, Base>, String> {
    Ok(rows(conn, "SELECT key, hash, changed_at, pc, deleted FROM sync_baseline WHERE profile_id = ?1", [profile], |r| {
        Ok((r.get::<_, String>(0)?, Base { hash: r.get(1)?, changed_at: r.get(2)?, pc: r.get(3)?, deleted: r.get::<_, i64>(4)? != 0 }))
    })?
    .into_iter()
    .collect())
}

/// The local records with their change stamps; a record that differs from the baseline is stamped now, by this PC.
/// Returns whether anything changed locally.
fn stamp_local(conn: &Connection, profile: &str) -> Result<(Records, bool), String> {
    let me = pc_id(conn)?;
    let now = doc::now_stamp();
    let current = gather(conn, profile)?;
    let baseline = load_baseline(conn, profile)?;
    let hold = holding(conn, profile)?;
    let mut out = Records::new();
    let mut changed = false;
    for (k, v) in &current {
        // A new per-message record waits while the hold lasts; it is picked up again at the next step.
        if hold && per_message(k).is_some() && !baseline.contains_key(k) {
            continue;
        }
        let rec = match baseline.get(k) {
            Some(b) if !b.deleted && b.hash == hash(v) => Record { changed_at: b.changed_at.clone(), pc: b.pc.clone(), deleted: false, value: v.clone() },
            _ => {
                changed = true;
                Record { changed_at: now.clone(), pc: me.clone(), deleted: false, value: v.clone() }
            }
        };
        out.insert(k.clone(), rec);
    }
    for (k, b) in baseline {
        // A per-message record whose message is not here, or has aged out, is not a deletion; nor is another
        // PC's format mark.
        if current.contains_key(&k) || NEVER_DELETED.iter().any(|p| k.starts_with(p)) {
            continue;
        }
        let rec = if b.deleted {
            Record { changed_at: b.changed_at, pc: b.pc, deleted: true, value: Value::Null }
        } else {
            changed = true;
            Record { changed_at: now.clone(), pc: me.clone(), deleted: true, value: Value::Null }
        };
        out.insert(k, rec);
    }
    Ok((out, changed))
}

/// Every row of a table as a column-name object, keyed by its `key` column.
fn table_rows(conn: &Connection, table: &str, key: &str) -> Result<Vec<(String, Value)>, String> {
    let out = objects(conn, &format!("SELECT * FROM {table}"), [])?;
    Ok(out.into_iter().map(|o| (o.get(key).and_then(Value::as_str).unwrap_or("").to_string(), Value::Object(o))).collect())
}

/// Every row a query returns as a column-name object.
fn objects(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    let mut stmt = conn.prepare(sql).map_err(s)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(|n| n.to_string()).collect();
    let out = stmt
        .query_map(p, |r| {
            let mut obj = serde_json::Map::new();
            for (i, n) in names.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Integer(x) => json!(x),
                    rusqlite::types::ValueRef::Real(x) => json!(x),
                    rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    _ => Value::Null,
                };
                obj.insert(n.clone(), v);
            }
            Ok(obj)
        })
        .map_err(s)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(s)?;
    Ok(out)
}

/// Write a per-message record to each local copy of its message. `overwrite` false fills only a message that has
/// no verdict yet, such as one downloaded since the record arrived.
fn apply_per_message(conn: &Connection, table: &str, id: &str, v: &Value, overwrite: bool) -> Result<(), String> {
    let Ok([acct, mid]) = <[String; 2]>::try_from(key_parts(id)) else { return Ok(()) };
    let missing = format!("AND NOT EXISTS (SELECT 1 FROM {table} c WHERE c.email_id = e.id)");
    let sql = format!("SELECT e.id FROM emails e WHERE e.account_id = ?1 AND e.message_id = ?2 {}", if overwrite { "" } else { missing.as_str() });
    for email in rows(conn, &sql, params![acct, mid], |r| r.get::<_, String>(0))? {
        let mut row = v.clone();
        if let Some(o) = row.as_object_mut() {
            o.insert("email_id".into(), json!(email));
            o.insert("account_id".into(), json!(acct));
        }
        upsert_row(conn, table, &row)?;
    }
    Ok(())
}

/// Write a row from `table_rows`, keeping only the columns this database has.
fn upsert_row(conn: &Connection, table: &str, row: &Value) -> Result<(), String> {
    let have: Vec<String> = rows(conn, "SELECT name FROM pragma_table_info(?1)", [table], |r| r.get(0))?;
    let cols: Vec<(&String, &Value)> = row.as_object().into_iter().flatten().filter(|(k, _)| have.contains(k)).collect();
    if cols.is_empty() {
        return Ok(());
    }
    let names = cols.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ");
    let marks = (1..=cols.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
    let values: Vec<rusqlite::types::Value> = cols
        .iter()
        .map(|(_, v)| match v {
            Value::Number(n) if n.is_i64() => rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
            Value::Number(n) => rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0)),
            Value::String(t) => rusqlite::types::Value::Text(t.clone()),
            Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
            _ => rusqlite::types::Value::Null,
        })
        .collect();
    conn.execute(&format!("INSERT OR REPLACE INTO {table} ({names}) VALUES ({marks})"), rusqlite::params_from_iter(values))
        .map_err(s)?;
    Ok(())
}

/// The parts of a record key written as a JSON array (`senderRule:["login","sender"]`).
fn key_parts(k: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(k).unwrap_or_default()
}

// ── Writing merged records back ─────────────────────────

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn apply_account(conn: &Connection, profile: &str, id: &str, v: &Value) -> Result<(), String> {
    let login_id = match str_of(v, "loginId") { "" => id, l => l };
    let exists: bool = conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(())).optional().map_err(s)?.is_some();
    let avatar = v.get("avatarUrl").and_then(Value::as_str);
    let position = v.get("position").and_then(Value::as_i64).unwrap_or(0);
    let is_mailbox = v.get("isMailbox").and_then(Value::as_bool).unwrap_or(false) as i64;
    if exists {
        conn.execute(
            "UPDATE accounts SET name=?2, email=?3, initials=?4, color=?5, avatar_url=?6, alias=?7, position=?8, is_mailbox=?9 WHERE id=?1",
            params![id, str_of(v, "name"), str_of(v, "email"), str_of(v, "initials"), str_of(v, "color"), avatar, str_of(v, "alias"), position, is_mailbox],
        )
        .map_err(s)?;
    } else {
        let new_login = conn.execute("INSERT OR IGNORE INTO logins (id, created_at) VALUES (?1, datetime('now'))", [login_id]).map_err(s)? > 0;
        conn.execute(
            "INSERT INTO accounts (id, name, email, initials, color, avatar_url, alias, position, login_id, is_mailbox) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, str_of(v, "name"), str_of(v, "email"), str_of(v, "initials"), str_of(v, "color"), avatar, str_of(v, "alias"), position, login_id, is_mailbox],
        )
        .map_err(s)?;
        // The login's rows belong to its anchor account, the one whose identifier the login carries.
        if new_login && login_id == id {
            crate::insert_login_defaults(conn, login_id)?;
        }
    }
    conn.execute("DELETE FROM account_ai_features WHERE account_id = ?1", [id]).map_err(s)?;
    if let Some(f) = v.get("ai").and_then(Value::as_array) {
        let flag = |i: usize| f.get(i).and_then(Value::as_i64).unwrap_or(0);
        conn.execute(
            "INSERT INTO account_ai_features (account_id, junk_filter, priority_detect, external_access, reply_detect) VALUES (?1,?2,?3,?4,?5)",
            params![id, flag(0), flag(1), flag(2), flag(3)],
        )
        .map_err(s)?;
    }
    conn.execute("DELETE FROM account_collections WHERE account_id = ?1", [id]).map_err(s)?;
    for c in v.get("collections").and_then(Value::as_array).into_iter().flatten() {
        conn.execute(
            "INSERT OR IGNORE INTO account_collections (account_id, kind, collection_url) VALUES (?1, ?2, ?3)",
            params![id, c[0].as_str().unwrap_or(""), c[1].as_str().unwrap_or("")],
        )
        .map_err(s)?;
    }
    conn.execute("DELETE FROM dav_server_users WHERE account_id = ?1", [id]).map_err(s)?;
    for u in v.get("davUsers").and_then(Value::as_array).into_iter().flatten() {
        conn.execute(
            "INSERT OR REPLACE INTO dav_server_users (email, password, account_id) VALUES (?1, ?2, ?3)",
            params![u[0].as_str().unwrap_or(""), crypto::encrypt_password(u[1].as_str().unwrap_or(""))?, id],
        )
        .map_err(s)?;
    }
    conn.execute("INSERT OR IGNORE INTO sync_profile_accounts (profile_id, account_id) VALUES (?1, ?2)", params![profile, id]).map_err(s)?;
    Ok(())
}

fn apply_login(conn: &Connection, id: &str, v: &Value) -> Result<(), String> {
    // The login's anchor account comes first; without it the rows below have nothing to belong to.
    if conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(())).optional().map_err(s)?.is_none() {
        return Ok(());
    }
    let lg = login::LoginId::new_unchecked(id);
    match serde_json::from_value::<Option<sync_state::MailServerSettings>>(v["mail"].clone()).map_err(s)? {
        Some(m) => {
            sync_state::save_mail_settings(conn, &lg, &m).map_err(s)?;
            sync_state::save_folder_roles(conn, &lg, &m.folder_roles).map_err(s)?;
        }
        None => { conn.execute("DELETE FROM mail_server_settings WHERE account_id = ?1", [id]).map_err(s)?; }
    }
    match serde_json::from_value::<Option<sync_state::DavSettings>>(v["caldav"].clone()).map_err(s)? {
        Some(d) => sync_state::save_caldav_settings(conn, &lg, &d).map_err(s)?,
        None => { conn.execute("DELETE FROM caldav_settings WHERE account_id = ?1", [id]).map_err(s)?; }
    }
    match serde_json::from_value::<Option<sync_state::DavSettings>>(v["carddav"].clone()).map_err(s)? {
        Some(d) => sync_state::save_carddav_settings(conn, &lg, &d).map_err(s)?,
        None => { conn.execute("DELETE FROM carddav_settings WHERE account_id = ?1", [id]).map_err(s)?; }
    }
    conn.execute("DELETE FROM sender_blocklist WHERE account_id = ?1", [id]).map_err(s)?;
    for b in v.get("blocklist").and_then(Value::as_array).into_iter().flatten() {
        conn.execute(
            "INSERT OR REPLACE INTO sender_blocklist (email, account_id, list_type, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![b[0].as_str().unwrap_or(""), id, b[1].as_str().unwrap_or("block"), b[2].as_str().unwrap_or("")],
        )
        .map_err(s)?;
    }
    for c in v.get("calendarsVisible").and_then(Value::as_array).into_iter().flatten() {
        // The 'refetch' ctag makes the next calendar sync read the calendar in full.
        conn.execute(
            "INSERT INTO caldav_collection_state (account_id, collection_url, ctag, display_name, color, visible, calendar_group)
             VALUES (?1, ?2, 'refetch', '', '#0078d4', ?3, 'my')
             ON CONFLICT(account_id, collection_url) DO UPDATE SET visible = excluded.visible",
            params![id, c[0].as_str().unwrap_or(""), c[1].as_bool().unwrap_or(true) as i64],
        )
        .map_err(s)?;
    }
    for t in v.get("taskListsVisible").and_then(Value::as_array).into_iter().flatten() {
        // An empty ctag makes the next task sync read the list in full and fill in its name and colour.
        conn.execute(
            "INSERT INTO task_lists (account_id, url, visible) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id, url) DO UPDATE SET visible = excluded.visible",
            params![id, t[0].as_str().unwrap_or(""), t[1].as_bool().unwrap_or(true) as i64],
        )
        .map_err(s)?;
    }
    Ok(())
}

fn apply_ai(conn: &Connection, v: &Value) -> Result<(), String> {
    conn.execute(
        "INSERT INTO ai_config (id, enabled, base_url, api_key_enc, classify_model, draft_model, max_tokens, temperature,
                                decision_base_url, decision_api_key_enc, decision_model)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(id) DO UPDATE SET enabled=?1, base_url=?2, api_key_enc=?3, classify_model=?4, draft_model=?5,
           max_tokens=?6, temperature=?7, decision_base_url=?8, decision_api_key_enc=?9, decision_model=?10",
        params![
            v["enabled"].as_bool().unwrap_or(false) as i64, str_of(v, "baseUrl"), crypto::encrypt_password(str_of(v, "apiKey"))?,
            str_of(v, "classifyModel"), str_of(v, "draftModel"), v["maxTokens"].as_i64().unwrap_or(1024),
            v["temperature"].as_f64().unwrap_or(0.2), str_of(v, "decisionBaseUrl"),
            crypto::encrypt_password(str_of(v, "decisionApiKey"))?, str_of(v, "decisionModel"),
        ],
    )
    .map_err(s)?;
    Ok(())
}

/// Write the records that differ from the local state, in an order the foreign keys accept.
fn apply(conn: &mut Connection, profile: &str, changed: &[(String, Record)]) -> Result<(), String> {
    let of = |prefix: &str, deleted: bool| -> Vec<(String, Value)> {
        changed
            .iter()
            .filter(|(k, r)| k.starts_with(prefix) && r.deleted == deleted)
            .map(|(k, r)| (k[prefix.len()..].to_string(), r.value.clone()))
            .collect()
    };
    let mut accounts = of("account:", false);
    accounts.sort_by_key(|(id, v)| str_of(v, "loginId") != id);
    for (id, v) in &accounts {
        apply_account(conn, profile, id, v)?;
    }
    for (id, v) in of("login:", false) {
        apply_login(conn, &id, &v)?;
    }
    for (id, _) in of("account:", true) {
        if conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [&id], |_| Ok(())).optional().map_err(s)?.is_some() {
            crate::remove_account_rows(conn, &id)?;
        }
        conn.execute("DELETE FROM sync_profile_accounts WHERE profile_id = ?1 AND account_id = ?2", params![profile, id]).map_err(s)?;
    }
    for (k, v) in of("setting:", false) {
        if !is_per_pc_setting(&k) {
            conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)", params![k, v.as_str().unwrap_or("")]).map_err(s)?;
        }
    }
    for (k, _) in of("setting:", true) {
        if !is_per_pc_setting(&k) {
            conn.execute("DELETE FROM settings WHERE key = ?1", [k]).map_err(s)?;
        }
    }
    for (mid, v) in of("reminder:", false) {
        crate::star_reminders::set(conn, &mid, Some(v.as_str().unwrap_or(""))).map_err(s)?;
    }
    for (mid, _) in of("reminder:", true) {
        crate::star_reminders::set(conn, &mid, None).map_err(s)?;
    }
    let me = pc_id(conn)?;
    for (pc, v) in of("pcName:", false) {
        if pc != me {
            conn.execute("INSERT OR REPLACE INTO sync_pc_names (pc, name) VALUES (?1, ?2)", params![pc, v.as_str().unwrap_or("")]).map_err(s)?;
        }
    }
    for (pc, _) in of("pcName:", true) {
        conn.execute("DELETE FROM sync_pc_names WHERE pc = ?1 AND pc != ?2", params![pc, me]).map_err(s)?;
    }
    for (k, _) in of("favourite:", false) {
        if let Ok([acct, email]) = <[String; 2]>::try_from(key_parts(&k)) {
            conn.execute("INSERT OR IGNORE INTO contact_favourites (account_id, email) VALUES (?1, ?2)", params![acct, email]).map_err(s)?;
            conn.execute("UPDATE contacts SET is_favorite = 1 WHERE account_id = ?1 AND lower(email) = ?2 AND is_favorite = 0", params![acct, email]).map_err(s)?;
        }
    }
    for (k, _) in of("favourite:", true) {
        if let Ok([acct, email]) = <[String; 2]>::try_from(key_parts(&k)) {
            conn.execute("UPDATE contacts SET is_favorite = 0 WHERE account_id = ?1 AND lower(email) = ?2 AND is_favorite = 1", params![acct, email]).map_err(s)?;
            conn.execute("DELETE FROM contact_favourites WHERE account_id = ?1 AND email = ?2", params![acct, email]).map_err(s)?;
        }
    }
    for (_, v) in of("mailRule:", false) {
        upsert_row(conn, "mail_rules", &v)?;
    }
    for (id, _) in of("mailRule:", true) {
        conn.execute("DELETE FROM mail_rules WHERE id = ?1", [id]).map_err(s)?;
    }
    for (k, v) in of("senderRule:", false) {
        let [login, sender] = <[String; 2]>::try_from(key_parts(&k)).map_err(|_| format!("bad sender rule key {k}"))?;
        conn.execute(
            "INSERT INTO sender_rules (id, account_id, sender, priority, junk, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id, sender) DO UPDATE SET priority = excluded.priority, junk = excluded.junk, updated_at = excluded.updated_at",
            params![uuid::Uuid::new_v4().to_string(), login, sender, str_of(&v, "priority"), str_of(&v, "junk"), str_of(&v, "updatedAt")],
        )
        .map_err(s)?;
    }
    for (k, _) in of("senderRule:", true) {
        if let Ok([login, sender]) = <[String; 2]>::try_from(key_parts(&k)) {
            conn.execute("DELETE FROM sender_rules WHERE account_id = ?1 AND sender = ?2", params![login, sender]).map_err(s)?;
        }
    }
    for (id, v) in of("correction:", false) {
        conn.execute(
            "INSERT OR REPLACE INTO sender_corrections (id, account_id, sender, kind, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, str_of(&v, "login"), str_of(&v, "sender"), str_of(&v, "kind"), str_of(&v, "at")],
        )
        .map_err(s)?;
    }
    for (id, _) in of("correction:", true) {
        conn.execute("DELETE FROM sender_corrections WHERE id = ?1", [id]).map_err(s)?;
    }
    // Each PC counts the moves made on it, so the higher count wins and a dismissal anywhere holds.
    for (k, v) in of("handMoves:", false) {
        let [login, sender, folder] = <[String; 3]>::try_from(key_parts(&k)).map_err(|_| format!("bad hand-move key {k}"))?;
        conn.execute(
            "INSERT INTO mail_rule_hand_moves (account_id, sender, folder, count, dismissed) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(account_id, sender, folder) DO UPDATE SET count = max(count, excluded.count), dismissed = max(dismissed, excluded.dismissed)",
            params![login, sender, folder, v["count"].as_i64().unwrap_or(0), v["dismissed"].as_bool().unwrap_or(false) as i64],
        )
        .map_err(s)?;
    }
    for (k, _) in of("handMoves:", true) {
        if let Ok([login, sender, folder]) = <[String; 3]>::try_from(key_parts(&k)) {
            conn.execute("DELETE FROM mail_rule_hand_moves WHERE account_id = ?1 AND sender = ?2 AND folder = ?3", params![login, sender, folder])
                .map_err(s)?;
        }
    }
    for (id, v) in of("agentKey:", false) {
        conn.execute(
            "INSERT OR IGNORE INTO agent_api_keys (id, label, key_sha256, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, str_of(&v, "label"), str_of(&v, "keySha256"), str_of(&v, "createdAt")],
        )
        .map_err(s)?;
        conn.execute("UPDATE agent_api_keys SET label = ?2 WHERE id = ?1", params![id, str_of(&v, "label")]).map_err(s)?;
    }
    for (id, _) in of("agentKey:", true) {
        conn.execute("DELETE FROM agent_api_keys WHERE id = ?1", [id]).map_err(s)?;
    }
    if let Some((_, v)) = changed.iter().find(|(k, r)| k == "ai" && !r.deleted) {
        apply_ai(conn, &v.value)?;
    }
    if let Some((_, r)) = changed.iter().find(|(k, _)| k == "ignoredAddresses") {
        conn.execute("DELETE FROM ignored_addresses", []).map_err(s)?;
        for e in r.value.as_array().into_iter().flatten() {
            conn.execute("INSERT OR IGNORE INTO ignored_addresses (email) VALUES (?1)", [e.as_str().unwrap_or("")]).map_err(s)?;
        }
    }
    if let Some((_, r)) = changed.iter().find(|(k, _)| k == "googleClient") {
        if let Some(path) = crate::google_oauth::client_config_path() {
            match r.value.as_str() {
                Some(text) if !r.deleted => {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir).map_err(s)?;
                    }
                    std::fs::write(&path, text).map_err(s)?;
                }
                _ => {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
    if let Some((_, v)) = changed.iter().find(|(k, r)| k == "profile" && !r.deleted) {
        conn.execute(
            "UPDATE sync_profiles SET name = ?2, carrier_account_id = ?3 WHERE id = ?1",
            params![profile, str_of(&v.value, "name"), str_of(&v.value, "carrierAccountId")],
        )
        .map_err(s)?;
    }
    Ok(())
}

/// A new PC takes the profile's account identifiers over: a local account with a profile account's address
/// but another identifier goes, and the profile's copy takes its place.
fn take_over_accounts(conn: &mut Connection, merged: &Records) -> Result<(), String> {
    for (k, r) in merged {
        let Some(id) = k.strip_prefix("account:") else { continue };
        if r.deleted {
            continue;
        }
        let email = str_of(&r.value, "email");
        let local: Vec<String> = rows(conn, "SELECT id FROM accounts WHERE lower(email) = lower(?1) AND id != ?2", params![email, id], |r| r.get(0))?;
        for other in local {
            crate::remove_account_rows(conn, &other)?;
        }
    }
    Ok(())
}

/// Compared by stamp, not value: a value read back from `mail.db` may be spelt differently from the copy merged.
fn same_stamp(a: &Record, b: &Record) -> bool {
    a.changed_at == b.changed_at && a.pc == b.pc && a.deleted == b.deleted
}

pub struct MergeOutcome {
    pub merged: Records,
    pub applied: bool,
    pub local_changed: bool,
    /// The documents read, less the deletions dropped: what the merge is compared against before writing, so a
    /// PC on an older version and this one do not rewrite the document in turn.
    pub kept: Vec<Records>,
}

/// Merge the local state with the documents read, write back what the merge changed, and record the new baseline.
/// A PC joining a profile takes the profile's state as it is.
/// Records 0.31.0 and older neither write nor keep: such a PC records each one it reads as deleted on its next
/// sync, which would wipe mail rules and the rest on every PC.
const NEWER_RECORDS: &[&str] = &[
    "mailRule:", "senderRule:", "correction:", "handMoves:", "favourite:", "pcName:",
    "setting:tasks.showCompleted", "setting:updates.check", "setting:updates.installAutomatically",
];

/// A deletion of a newer record by a PC that publishes no computer name (0.31.0 or older) is dropped, as is a
/// deletion of an agent key by a PC without a format mark (0.32.0 or older) and any deletion of a record no PC deletes.
fn drop_old_pc_deletions(local: &Records, remote: &[Records]) -> Vec<Records> {
    let all = || std::iter::once(local).chain(remote.iter()).flat_map(|r| r.iter());
    let named: std::collections::HashSet<&str> =
        all().filter(|(k, r)| !r.deleted && k.starts_with("pcName:")).map(|(k, _)| &k["pcName:".len()..]).collect();
    let formatted: std::collections::HashSet<&str> =
        all().filter(|(k, _)| k.starts_with("pcFormat:")).map(|(k, _)| &k["pcFormat:".len()..]).collect();
    let dropped = |k: &str, rec: &Record| {
        rec.deleted
            && ((!named.contains(rec.pc.as_str()) && NEWER_RECORDS.iter().any(|p| k.starts_with(p)))
                || (!formatted.contains(rec.pc.as_str()) && k.starts_with("agentKey:"))
                || NEVER_DELETED.iter().any(|p| k.starts_with(p)))
    };
    remote
        .iter()
        .map(|r| r.iter().filter(|(k, rec)| !dropped(k, rec)).map(|(k, rec)| (k.clone(), rec.clone())).collect())
        .collect()
}

fn merge_and_apply(conn: &mut Connection, profile: &str, remote: &[Records], joining: bool) -> Result<MergeOutcome, String> {
    let (local, local_changed) = if joining { (Records::new(), false) } else { stamp_local(conn, profile)? };
    let mut merged = local.clone();
    let kept = drop_old_pc_deletions(&local, remote);
    for r in &kept {
        doc::merge(&mut merged, r);
    }
    // A revoked agent key stays revoked: a deletion anywhere wins over the key, however stamped.
    for (k, r) in std::iter::once(&local).chain(kept.iter()).flat_map(|r| r.iter()) {
        if r.deleted && k.starts_with("agentKey:") && merged.get(k).is_some_and(|m| !m.deleted) {
            merged.insert(k.clone(), r.clone());
        }
    }
    // Per-message records past the window leave the document.
    let cutoff = per_message_cutoff();
    merged.retain(|k, r| match per_message(k) {
        Some((_, _, at)) => !r.deleted && r.value.get(*at).and_then(Value::as_str).is_some_and(|t| t >= cutoff.as_str()),
        None => true,
    });
    if joining {
        take_over_accounts(conn, &merged)?;
    }
    let changed: Vec<(String, Record)> = merged
        .iter()
        .filter(|(k, r)| !local.get(*k).is_some_and(|l| same_stamp(l, r)))
        .map(|(k, r)| (k.clone(), r.clone()))
        .collect();
    apply(conn, profile, &changed)?;
    let changed_keys: std::collections::HashSet<&str> = changed.iter().map(|(k, _)| k.as_str()).collect();
    for (k, r) in &merged {
        if let Some((prefix, table, _)) = per_message(k) {
            apply_per_message(conn, table, &k[prefix.len()..], &r.value, changed_keys.contains(k.as_str()))?;
        }
    }
    // Verdicts and format marks show without reloading the window.
    let applied = changed.iter().any(|(k, _)| per_message(k).is_none() && !k.starts_with("pcFormat:"));

    let after = gather(conn, profile)?;
    let tx = conn.transaction().map_err(s)?;
    tx.execute("DELETE FROM sync_baseline WHERE profile_id = ?1", [profile]).map_err(s)?;
    for (k, r) in &merged {
        let h = if r.deleted { String::new() } else { hash(after.get(k).unwrap_or(&r.value)) };
        tx.execute(
            "INSERT INTO sync_baseline (profile_id, key, hash, changed_at, pc, deleted) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![profile, k, h, r.changed_at, r.pc, r.deleted as i64],
        )
        .map_err(s)?;
    }
    tx.commit().map_err(s)?;
    Ok(MergeOutcome { merged, applied, local_changed, kept })
}

// ── Profiles ────────────────────────────────────────────

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    id: String,
    name: String,
    carrier_account_id: String,
    folder: String,
    account_ids: Vec<String>,
    last_sync: Option<String>,
    last_error: Option<String>,
    /// When the profile's settings last changed, on any PC, and that PC's computer name.
    last_change: Option<String>,
    last_change_pc: Option<String>,
}

fn slots_of(conn: &Connection, profile: &str) -> Result<Vec<Value>, String> {
    let raw: String = conn.query_row("SELECT slots FROM sync_profiles WHERE id = ?1", [profile], |r| r.get(0)).map_err(s)?;
    serde_json::from_str(&raw).map_err(s)
}

fn doc_key(profile: &str) -> Result<[u8; 32], String> {
    crypto::load_named_key(&key_name(profile))?.ok_or_else(|| "this PC no longer holds the key for this profile".to_string())
}

/// Follow a profile opened with its passphrase, taking its state over.
fn join(conn: &mut Connection, document: &Document, key: &[u8; 32], remote: &[Records], carrier: &str, passphrase: &str) -> Result<(), String> {
    let name = document.records.get("profile").map(|r| str_of(&r.value, "name").to_string()).unwrap_or_default();
    crypto::store_named_key(&key_name(&document.profile), key)?;
    conn.execute(
        "INSERT OR REPLACE INTO sync_profiles (id, name, slots, carrier_account_id, passphrase) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![document.profile, name, serde_json::to_string(&document.slots).map_err(s)?, carrier, crypto::encrypt_password(passphrase)?],
    )
    .map_err(s)?;
    merge_and_apply(conn, &document.profile, remote, true)?;
    Ok(())
}

fn followed(conn: &Connection, profile: &str) -> Result<bool, String> {
    Ok(conn.query_row("SELECT 1 FROM sync_profiles WHERE id = ?1", [profile], |_| Ok(())).optional().map_err(s)?.is_some())
}

// ── The hidden IMAP folder ──────────────────────────────

fn carrier_settings(db: &Arc<Mutex<Connection>>, account_id: &str) -> Result<sync_state::MailServerSettings, String> {
    let conn = db.lock().map_err(s)?;
    let lg = login::resolve(&conn, account_id).map_err(s)?;
    sync_state::load_mail_settings(&conn, &lg).map_err(s)?.ok_or_else(|| "the account has no mail server settings".to_string())
}

struct Blob {
    uid: u32,
    bytes: Vec<u8>,
    /// The machine that wrote the copy, from its plaintext header; None for copies from older versions.
    pc: Option<String>,
    /// When the copy was written: the explicit header, else the Date header.
    updated: Option<chrono::DateTime<chrono::Utc>>,
}

/// A header of a raw message, unfolded; the name is matched without regard to case.
fn raw_header(raw: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(raw).replace("\r\n", "\n");
    let head = text.split("\n\n").next()?.replace("\n ", " ").replace("\n\t", " ");
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

/// A header value safe on one line: control characters dropped, at most 63 characters, printable ASCII kept as it
/// is and anything else as RFC 2047 UTF-8 encoded words of at most 45 bytes each.
fn header_value(v: &str) -> String {
    use base64::Engine;
    let clean: String = v.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(63).collect();
    if clean.chars().all(|c| c.is_ascii_graphic() || c == ' ') && !clean.contains("=?") {
        return clean;
    }
    let mut words = Vec::new();
    let mut chunk = String::new();
    for c in clean.chars() {
        if chunk.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut chunk));
        }
        chunk.push(c);
    }
    words.push(chunk);
    words.iter().map(|w| format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(w))).collect::<Vec<_>>().join(" ")
}

/// The reverse of `header_value`, with control characters dropped again.
fn decode_header_value(v: &str) -> String {
    use base64::Engine;
    let text = if v.starts_with("=?") {
        let bytes: Vec<u8> = v
            .split_whitespace()
            .filter_map(|w| {
                let (head, data) = w.strip_suffix("?=")?.rsplit_once('?')?;
                head.to_ascii_lowercase().ends_with("?b").then_some(())?;
                base64::engine::general_purpose::STANDARD.decode(data).ok()
            })
            .flatten()
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    } else {
        v.to_string()
    };
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

fn attachment_of(raw: &[u8]) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(raw);
    (0..).map_while(|i| imap_client::extract_attachment_bytes(&text, i)).find(|(name, _)| name == ATTACHMENT).map(|(_, b)| b)
}

/// Select the folder, creating it unsubscribed when it is missing and `create` is set, and read every settings
/// message in it. A missing folder that is not created reads as empty.
async fn read_folder(session: &mut imap_client::ImapSession, create: bool) -> Result<(u32, u32, Vec<Blob>), String> {
    let mailbox = match session.select(FOLDER).await {
        Ok(m) => m,
        Err(_) if !create => return Ok((0, 0, Vec::new())),
        Err(_) => {
            session.create(FOLDER).await.map_err(|e| format!("could not create the folder {FOLDER}: {e}"))?;
            session.select(FOLDER).await.map_err(s)?
        }
    };
    let mut blobs = Vec::new();
    if mailbox.exists > 0 {
        let fetches: Vec<_> = session.uid_fetch("1:*", "(UID BODY.PEEK[])").await.map_err(s)?.try_collect().await.map_err(s)?;
        for f in &fetches {
            if let (Some(uid), Some(body)) = (f.uid, f.body()) {
                if let Some(bytes) = attachment_of(body) {
                    let pc = raw_header(body, "X-Simple-Mail-PC").map(|v| decode_header_value(&v)).filter(|v| !v.is_empty());
                    let updated = raw_header(body, "X-Simple-Mail-Updated")
                        .and_then(|v| chrono::DateTime::parse_from_rfc3339(&v).ok())
                        .or_else(|| raw_header(body, "Date").and_then(|v| chrono::DateTime::parse_from_rfc2822(&v).ok()))
                        .map(|d| d.with_timezone(&chrono::Utc));
                    blobs.push(Blob { uid, bytes, pc, updated });
                }
            }
        }
    }
    Ok((mailbox.uid_validity.unwrap_or(0), mailbox.uid_next.unwrap_or(0), blobs))
}

fn message(address: &str, profile: &str, file: &[u8]) -> Vec<u8> {
    use base64::Engine;
    let boundary = format!("sm-{}", uuid::Uuid::new_v4().simple());
    let encoded = base64::engine::general_purpose::STANDARD.encode(file);
    let wrapped: Vec<&str> = encoded.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    let domain = address.rsplit('@').next().unwrap_or("localhost");
    let now = chrono::Utc::now();
    // In clear text, so a PC without the passphrase can say where and when the settings were last written.
    let pc = header_value(&crate::regional::machine_name());
    let pc = if pc.is_empty() { String::new() } else { format!("X-Simple-Mail-PC: {pc}\r\n") };
    format!(
        "From: <{address}>\r\nTo: <{address}>\r\nSubject: Simple Mail settings - do not delete\r\nDate: {date}\r\n\
         Message-ID: <{id}@{domain}>\r\nMIME-Version: 1.0\r\nX-Simple-Mail-Sync: 1\r\nX-Simple-Mail-Profile: {profile}\r\n\
         {pc}X-Simple-Mail-Updated: {updated}\r\n\
         Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n\
         --{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n\
         Simple Mail keeps its encrypted settings in this message so that other PCs can follow them. \
         Deleting it is harmless; the next PC to sync writes it again.\r\n\r\n\
         --{boundary}\r\nContent-Type: application/octet-stream; name=\"{ATTACHMENT}\"\r\n\
         Content-Disposition: attachment; filename=\"{ATTACHMENT}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n\
         {body}\r\n--{boundary}--\r\n",
        date = now.to_rfc2822(),
        updated = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        id = uuid::Uuid::new_v4(),
        body = wrapped.join("\r\n"),
    )
    .into_bytes()
}

/// One sync step for a profile on its carrier account: read every copy, merge, write one copy, then delete the
/// copies read. Skipped when neither the folder nor the local state changed. Returns whether anything was applied here.
async fn run_profile(db: &Arc<Mutex<Connection>>, profile: &str) -> Result<bool, String> {
    let (carrier, uid_validity, uid_next, folder) = {
        let conn = db.lock().map_err(s)?;
        conn.query_row("SELECT carrier_account_id, uid_validity, uid_next, folder FROM sync_profiles WHERE id = ?1", [profile], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32, r.get::<_, i64>(2)? as u32, r.get::<_, String>(3)?))
        })
        .map_err(s)?
    };
    if carrier.is_empty() {
        if folder.is_empty() {
            return Ok(false);
        }
        let key = doc_key(profile)?;
        let mut conn = db.lock().map_err(s)?;
        let applied = run_folder(&mut conn, profile, &key, std::path::Path::new(&folder))?;
        conn.execute("UPDATE sync_profiles SET last_sync = datetime('now'), last_error = NULL WHERE id = ?1", [profile]).map_err(s)?;
        return Ok(applied);
    }
    let key = doc_key(profile)?;
    let settings = carrier_settings(db, &carrier)?;
    let address = {
        let conn = db.lock().map_err(s)?;
        conn.query_row("SELECT email FROM accounts WHERE id = ?1", [&carrier], |r| r.get::<_, String>(0)).map_err(s)?
    };
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;

    let local_changed = {
        let conn = db.lock().map_err(s)?;
        stamp_local(&conn, profile)?.1
    };
    let status = session.status(FOLDER, "(UIDNEXT UIDVALIDITY)").await.ok();
    let unchanged = status.as_ref().is_some_and(|m| m.uid_next == Some(uid_next) && m.uid_validity == Some(uid_validity));
    if unchanged && !local_changed {
        let _ = session.logout().await;
        // Nothing to merge is still a completed sync.
        let conn = db.lock().map_err(s)?;
        conn.execute("UPDATE sync_profiles SET last_sync = datetime('now'), last_error = NULL WHERE id = ?1", [profile]).map_err(s)?;
        return Ok(false);
    }

    let (_, _, blobs) = read_folder(&mut session, true).await?;
    let mine: Vec<&Blob> = blobs.iter().filter(|b| doc::profile_of(&b.bytes).ok().as_deref() == Some(profile)).collect();
    let mut remote = Vec::new();
    let mut read: Vec<u32> = Vec::new();
    for b in &mine {
        match doc::open(&b.bytes, &key) {
            Ok(d) => {
                remote.push(d.records);
                read.push(b.uid);
            }
            Err(e) => log::warn!("settings sync: copy {} of profile {} unreadable: {}", b.uid, profile, e),
        }
    }
    let (outcome, slots) = {
        let mut conn = db.lock().map_err(s)?;
        (merge_and_apply(&mut conn, profile, &remote, false)?, slots_of(&conn, profile)?)
    };
    let needs_write = outcome.local_changed
        || remote.len() != 1
        || outcome.kept[0].len() != outcome.merged.len()
        || outcome.merged.iter().any(|(k, r)| !outcome.kept[0].get(k).is_some_and(|x| same_stamp(x, r)));
    if needs_write {
        let file = doc::seal(&Document { profile: profile.to_string(), slots, records: outcome.merged }, &key)?;
        imap_client::append_to_mailbox(&mut session, FOLDER, &message(&address, profile, &file), "(\\Seen)")
            .await
            .map_err(|e| format!("{e:#}"))?;
        // Only the copies that opened are deleted; an unreadable one stays for a build that can read it.
        imap_client::delete_messages(&mut session, FOLDER, &read).await.map_err(|e| format!("{e:#}"))?;
    }
    let after = session.status(FOLDER, "(UIDNEXT UIDVALIDITY)").await.map_err(s)?;
    let _ = session.logout().await;
    let conn = db.lock().map_err(s)?;
    conn.execute(
        "UPDATE sync_profiles SET uid_validity = ?2, uid_next = ?3, last_sync = datetime('now'), last_error = NULL WHERE id = ?1",
        params![profile, after.uid_validity.unwrap_or(0), after.uid_next.unwrap_or(0)],
    )
    .map_err(s)?;
    if needs_write {
        mark_written(&conn, profile)?;
    }
    Ok(outcome.applied)
}

// ── A folder kept alike by a file sync client ───────────

/// The profile's file is `<stem>.smsync`; a conflict copy keeps the stem and the extension
/// (Nextcloud "… (conflicted copy …).smsync", Syncthing "….sync-conflict-….smsync").
fn folder_stem(profile: &str) -> String {
    format!("simple-mail-settings-{profile}")
}

/// One sync step through a folder: read the profile's file and every conflict copy, merge, write the file anew
/// through a temporary file and a rename, then delete the copies merged. A file that cannot be read or opened yet
/// (locked, or still arriving) stops the step with nothing written or deleted; the next sync tries again.
fn run_folder(conn: &mut Connection, profile: &str, key: &[u8; 32], folder: &std::path::Path) -> Result<bool, String> {
    let entries = std::fs::read_dir(folder).map_err(|e| format!("the folder {} cannot be read: {e}", folder.display()))?;
    let stem = folder_stem(profile);
    let main = folder.join(format!("{stem}.smsync"));
    let (mut remote, mut copies, mut unreadable) = (Vec::new(), Vec::new(), Vec::new());
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&stem) || !name.ends_with(".smsync") {
            continue;
        }
        match std::fs::read(entry.path()).map_err(s).and_then(|b| doc::open(&b, key)) {
            Ok(d) if d.profile == profile => {
                remote.push(d.records);
                if entry.path() != main {
                    copies.push(entry.path());
                }
            }
            _ => unreadable.push(name),
        }
    }
    if !unreadable.is_empty() {
        return Err(format!("not readable yet, tried again at the next sync: {}", unreadable.join(", ")));
    }
    let outcome = merge_and_apply(conn, profile, &remote, false)?;
    let needs_write = outcome.local_changed
        || remote.len() != 1
        || !copies.is_empty()
        || outcome.kept[0].len() != outcome.merged.len()
        || outcome.merged.iter().any(|(k, r)| !outcome.kept[0].get(k).is_some_and(|x| same_stamp(x, r)));
    if needs_write {
        let file = doc::seal(&Document { profile: profile.to_string(), slots: slots_of(conn, profile)?, records: outcome.merged }, key)?;
        let part = folder.join(format!("{stem}.{}.part", uuid::Uuid::new_v4().simple()));
        let written = (|| {
            use std::io::Write;
            let mut f = std::fs::File::create(&part)?;
            f.write_all(&file)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&part, &main)
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            return Err(format!("could not write {}: {e}", main.display()));
        }
        // The new file holds what the copies held; a copy that will not go is merged again next time.
        for c in copies {
            let _ = std::fs::remove_file(c);
        }
        mark_written(conn, profile)?;
    }
    Ok(outcome.applied)
}

// ── Commands ────────────────────────────────────────────

#[tauri::command]
pub fn settings_sync_profiles(state: tauri::State<'_, AppState>) -> Result<Vec<ProfileView>, String> {
    let conn = state.db.lock().map_err(s)?;
    let list = rows(&conn, "SELECT id, name, carrier_account_id, folder, last_sync, last_error FROM sync_profiles ORDER BY name", [], |r| {
        Ok(ProfileView { id: r.get(0)?, name: r.get(1)?, carrier_account_id: r.get(2)?, folder: r.get(3)?, account_ids: Vec::new(), last_sync: r.get(4)?, last_error: r.get(5)?, last_change: None, last_change_pc: None })
    })?;
    list.into_iter()
        .map(|mut p| {
            p.account_ids = members(&conn, &p.id)?;
            if let Some((at, name)) = conn
                .query_row(
                    "SELECT b.changed_at, COALESCE(n.name, '') FROM sync_baseline b LEFT JOIN sync_pc_names n ON n.pc = b.pc
                     WHERE b.profile_id = ?1 ORDER BY b.changed_at DESC LIMIT 1",
                    [&p.id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()
                .map_err(s)?
            {
                p.last_change = Some(at);
                p.last_change_pc = Some(name);
            }
            Ok(p)
        })
        .collect()
}

#[tauri::command]
pub async fn settings_sync_create_profile(
    state: tauri::State<'_, AppState>,
    name: String,
    passphrase: String,
    account_ids: Vec<String>,
    carrier_account_id: String,
) -> Result<String, String> {
    let id = uuid::Uuid::new_v4().to_string();
    let key = doc::random_key();
    let kept = crypto::encrypt_password(&passphrase)?;
    let slot = {
        let (id, pass) = (id.clone(), passphrase);
        tokio::task::spawn_blocking(move || doc::passphrase_slot(&key, &id, &pass, doc::PASSPHRASE_KDF)).await.map_err(s)??
    };
    crypto::store_named_key(&key_name(&id), &key)?;
    let conn = state.db.lock().map_err(s)?;
    conn.execute(
        "INSERT INTO sync_profiles (id, name, slots, carrier_account_id, passphrase) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, name.trim(), serde_json::to_string(&vec![slot]).map_err(s)?, carrier_account_id, kept],
    )
    .map_err(s)?;
    for a in &account_ids {
        conn.execute("INSERT OR IGNORE INTO sync_profile_accounts (profile_id, account_id) VALUES (?1, ?2)", params![id, a]).map_err(s)?;
    }
    Ok(id)
}

/// The passphrase of a profile this PC follows; '' when this PC does not keep it.
#[tauri::command]
pub fn settings_sync_passphrase(state: tauri::State<'_, AppState>, profile_id: String) -> Result<String, String> {
    let conn = state.db.lock().map_err(s)?;
    let kept: String = conn.query_row("SELECT passphrase FROM sync_profiles WHERE id = ?1", [&profile_id], |r| r.get(0)).map_err(s)?;
    crypto::decrypt_password(&kept)
}

#[tauri::command]
pub fn settings_sync_add_account(state: tauri::State<'_, AppState>, profile_id: String, account_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(s)?;
    conn.execute("INSERT OR IGNORE INTO sync_profile_accounts (profile_id, account_id) VALUES (?1, ?2)", params![profile_id, account_id]).map_err(s)?;
    Ok(())
}

#[tauri::command]
pub fn settings_sync_set_carrier(state: tauri::State<'_, AppState>, profile_id: String, account_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(s)?;
    conn.execute(
        "UPDATE sync_profiles SET carrier_account_id = ?2, folder = '', uid_validity = 0, uid_next = 0, last_error = NULL WHERE id = ?1",
        params![profile_id, account_id],
    )
    .map_err(s)?;
    Ok(())
}

/// Carry the profile in a file in `folder`, which a file sync client such as Nextcloud keeps alike on every PC.
#[tauri::command]
pub fn settings_sync_set_folder(state: tauri::State<'_, AppState>, profile_id: String, folder: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(s)?;
    conn.execute(
        "UPDATE sync_profiles SET folder = ?2, carrier_account_id = '', last_error = NULL WHERE id = ?1",
        params![profile_id, folder],
    )
    .map_err(s)?;
    Ok(())
}

/// Stop following a profile on this PC. Nothing is removed from the accounts or from other PCs.
#[tauri::command]
pub fn settings_sync_forget(state: tauri::State<'_, AppState>, profile_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(s)?;
    for t in ["sync_profiles WHERE id", "sync_profile_accounts WHERE profile_id", "sync_baseline WHERE profile_id"] {
        conn.execute(&format!("DELETE FROM {t} = ?1"), [&profile_id]).map_err(s)?;
    }
    crypto::delete_named_key(&key_name(&profile_id));
    Ok(())
}

#[tauri::command]
pub fn settings_sync_export(state: tauri::State<'_, AppState>, profile_id: String, path: String) -> Result<(), String> {
    let key = doc_key(&profile_id)?;
    let file = {
        let mut conn = state.db.lock().map_err(s)?;
        let outcome = merge_and_apply(&mut conn, &profile_id, &[], false)?;
        doc::seal(&Document { profile: profile_id.clone(), slots: slots_of(&conn, &profile_id)?, records: outcome.merged }, &key)?
    };
    std::fs::write(&path, file).map_err(|e| format!("could not write {path}: {e}"))
}

/// Merge a settings file. A profile this PC does not follow yet needs its passphrase and is then followed.
/// Returns the profile's name.
#[tauri::command]
pub async fn settings_sync_import(
    state: tauri::State<'_, AppState>,
    path: String,
    passphrase: String,
) -> Result<String, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?;
    let profile = doc::profile_of(&bytes)?;
    let known = {
        let conn = state.db.lock().map_err(s)?;
        followed(&conn, &profile)?
    };
    let key = if known {
        doc_key(&profile)?
    } else {
        let (b, p) = (bytes.clone(), passphrase.clone());
        tokio::task::spawn_blocking(move || doc::unlock(&b, &p)).await.map_err(s)??.ok_or("the passphrase does not open this file")?
    };
    let document = doc::open(&bytes, &key)?;
    {
        let mut conn = state.db.lock().map_err(s)?;
        let remote = [document.records.clone()];
        if known {
            merge_and_apply(&mut conn, &profile, &remote, false)?;
        } else {
            join(&mut conn, &document, &key, &remote, "", &passphrase)?;
            let path = std::path::Path::new(&path);
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&folder_stem(&profile))) {
                // A file from a sync folder: the profile goes on travelling through that folder.
                let folder = path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                conn.execute("UPDATE sync_profiles SET folder = ?2 WHERE id = ?1", params![profile, folder]).map_err(s)?;
            } else if let Some(carrier) = document.records.get("profile").map(|r| str_of(&r.value, "carrierAccountId").to_string()) {
                // The carrier named in the file is followed when that account came along.
                conn.execute("UPDATE sync_profiles SET carrier_account_id = ?2 WHERE id = ?1", params![profile, carrier]).map_err(s)?;
            }
        }
    }
    crate::reload_dav_server_users(&state);
    let conn = state.db.lock().map_err(s)?;
    conn.query_row("SELECT name FROM sync_profiles WHERE id = ?1", [&profile], |r| r.get(0)).map_err(s)
}

/// On a new PC: look in an account's settings folder and follow every profile the passphrase opens.
/// Returns the names of the profiles opened.
#[tauri::command]
pub async fn settings_sync_discover(
    state: tauri::State<'_, AppState>,
    account_id: String,
    passphrase: String,
) -> Result<Vec<String>, String> {
    let db = state.db.clone();
    let settings = carrier_settings(&db, &account_id)?;
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let (_, _, blobs) = read_folder(&mut session, true).await?;
    let _ = session.logout().await;
    let address = {
        let conn = db.lock().map_err(s)?;
        conn.query_row("SELECT lower(email) FROM accounts WHERE id = ?1", [&account_id], |r| r.get::<_, String>(0)).map_err(s)?
    };

    let mut by_profile: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    for b in blobs {
        if let Ok(p) = doc::profile_of(&b.bytes) {
            by_profile.entry(p).or_default().push(b.bytes);
        }
    }
    let mut opened = Vec::new();
    for (profile, copies) in by_profile {
        let known = {
            let conn = db.lock().map_err(s)?;
            followed(&conn, &profile)?
        };
        let (first, pass) = (copies[0].clone(), passphrase.clone());
        let Some(key) = tokio::task::spawn_blocking(move || doc::unlock(&first, &pass)).await.map_err(s)?? else { continue };
        if known {
            // A followed profile opened again keeps its passphrase on this PC from now on.
            let conn = db.lock().map_err(s)?;
            conn.execute("UPDATE sync_profiles SET passphrase = ?2 WHERE id = ?1", params![profile, crypto::encrypt_password(&passphrase)?]).map_err(s)?;
            opened.push(conn.query_row("SELECT name FROM sync_profiles WHERE id = ?1", [&profile], |r| r.get(0)).map_err(s)?);
            continue;
        }
        let docs: Vec<Document> = copies.iter().filter_map(|c| doc::open(c, &key).ok()).collect();
        let Some(document) = docs.first() else { continue };
        let remote: Vec<Records> = docs.iter().map(|d| d.records.clone()).collect();
        let mut conn = db.lock().map_err(s)?;
        // The account typed in by hand is replaced by the profile's copy; the carrier follows it by address.
        let carrier = remote
            .iter()
            .flat_map(|r| r.iter())
            .find(|(k, r)| k.starts_with("account:") && !r.deleted && str_of(&r.value, "email").to_lowercase() == address)
            .map(|(k, _)| k["account:".len()..].to_string())
            .unwrap_or_else(|| account_id.clone());
        join(&mut conn, document, &key, &remote, &carrier, &passphrase)?;
        conn.execute("UPDATE sync_profiles SET carrier_account_id = ?2 WHERE id = ?1", params![profile, carrier]).map_err(s)?;
        opened.push(conn.query_row("SELECT name FROM sync_profiles WHERE id = ?1", [&profile], |r| r.get(0)).map_err(s)?);
    }
    crate::reload_dav_server_users(&state);
    Ok(opened)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredProfile {
    profile_id: String,
    followed: bool,
    /// The machine that wrote the newest copy; None when unknown.
    pc: Option<String>,
    /// When the newest copy was written, RFC 3339 in UTC.
    updated: Option<String>,
}

/// The profiles stored in an account's settings folder, read from the plaintext headers without a passphrase.
/// The profile name is encrypted and so not part of the answer. The folder is not created when missing.
#[tauri::command]
pub async fn settings_sync_stored(state: tauri::State<'_, AppState>, account_id: String) -> Result<Vec<StoredProfile>, String> {
    let db = state.db.clone();
    let settings = carrier_settings(&db, &account_id)?;
    let mut session = imap_client::connect(&settings).await.map_err(|e| format!("{e:#}"))?;
    let (_, _, blobs) = read_folder(&mut session, false).await?;
    let _ = session.logout().await;
    let mut newest: BTreeMap<String, (Option<chrono::DateTime<chrono::Utc>>, Option<String>)> = BTreeMap::new();
    for b in blobs {
        let Ok(profile) = doc::profile_of(&b.bytes) else { continue };
        let entry = newest.entry(profile).or_insert((None, None));
        if b.updated >= entry.0 {
            *entry = (b.updated, b.pc);
        }
    }
    let conn = db.lock().map_err(s)?;
    newest
        .into_iter()
        .map(|(profile, (updated, pc))| {
            Ok(StoredProfile { followed: followed(&conn, &profile)?, profile_id: profile, pc, updated: updated.map(|d| d.to_rfc3339()) })
        })
        .collect()
}

/// One sync step for every followed profile with a carrier account: at start-up, after each scheduled mail sync
/// and on request. Returns whether another PC's changes were applied, which the window answers by reloading.
#[tauri::command]
pub async fn settings_sync_run(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    let db = state.db.clone();
    let profiles: Vec<String> = {
        let conn = db.lock().map_err(s)?;
        rows(&conn, "SELECT id FROM sync_profiles WHERE carrier_account_id != '' OR folder != ''", [], |r| r.get(0))?
    };
    let mut any = false;
    for p in profiles {
        match run_profile(&db, &p).await {
            Ok(applied) => any |= applied,
            Err(e) => {
                log::warn!("settings sync of profile {p} failed: {e}");
                if let Ok(conn) = db.lock() {
                    conn.execute("UPDATE sync_profiles SET last_error = ?2 WHERE id = ?1", params![p, e]).ok();
                }
            }
        }
    }
    if any {
        crate::reload_dav_server_users(&state);
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        crate::init_schema(&conn).unwrap();
        conn.execute("INSERT INTO sync_profiles (id, name) VALUES ('p', 'Personal')", []).unwrap();
        conn
    }

    /// Columns the sync carries. Every row of `settings` travels unless `PER_PC_SETTINGS` names its key.
    const SYNCED: &[&str] = &[
        "settings.*", "ai_config.*", "ignored_addresses.*", "sender_blocklist.*", "account_ai_features.*",
        "account_collections.*", "dav_server_users.*", "mail_server_settings.*", "caldav_settings.*", "carddav_settings.*",
        "accounts.*", "logins.id", "caldav_collection_state.account_id", "caldav_collection_state.collection_url",
        "caldav_collection_state.visible", "task_lists.account_id", "task_lists.url", "task_lists.visible",
        "star_reminders.*", "mail_rules.*", "sender_rules.account_id", "sender_rules.sender", "sender_rules.priority",
        "sender_rules.junk", "sender_rules.updated_at", "sender_corrections.*", "mail_rule_hand_moves.*", "sync_pc_names.*", "contact_favourites.*",
        // Whole rows, by account and Message-ID, for the last 30 days.
        "email_ai_classification.*", "email_reply_verdict.*",
        "agent_api_keys.id", "agent_api_keys.label", "agent_api_keys.key_sha256", "agent_api_keys.created_at",
    ];

    /// Columns that stay on this PC, each with the reason.
    const PER_PC: &[(&str, &str)] = &[
        ("logins.created_at", "when this PC first stored the login"),
        ("sync_profiles.*", "which profiles this PC follows and its IMAP read position"),
        ("sync_profile_accounts.*", "which accounts this PC has put into each profile"),
        ("sync_baseline.*", "the last state this PC merged, compared against to find local changes"),
        ("agent_api_keys.last_used_at", "when an agent last used the key on this PC"),
        ("sender_rules.id", "row key on this PC; the record is keyed by login and sender"),
        ("ai_run_status.*", "this PC's last AI sorting run"),
        ("caldav_collection_state.ctag", "server sync position"),
        ("caldav_collection_state.last_sync", "server sync position"),
        ("caldav_collection_state.display_name", "read from the server"),
        ("caldav_collection_state.color", "read from the server"),
        ("caldav_collection_state.calendar_group", "read from the server"),
        ("caldav_collection_state.is_default", "read from the server"),
        ("caldav_collection_state.read_only", "read from the server"),
        ("task_lists.name", "read from the server"),
        ("task_lists.color", "read from the server"),
        ("task_lists.ctag", "server sync position"),
        ("folders.*", "read from the server"),
        ("imap_folder_state.*", "server sync position"),
        ("imap_uid_map.*", "server sync position"),
        ("caldav_resource_state.*", "server sync position"),
        ("carddav_collection_state.*", "read from the server"),
        ("carddav_resource_state.*", "server sync position"),
    ];

    /// Mail, contacts, calendar entries, tasks and other per-message state: these come from the servers or stay behind.
    const DATA: &[&str] = &[
        "emails", "email_recipients", "email_attachments", "email_labels", "calendar_events", "event_attendees",
        "contacts", "contact_emails", "contact_phones", "contact_addresses", "contact_lists", "contact_list_members",
        "tasks", "outbox_queue", "invitation_outbox", "filed_meeting_requests",
        "sender_signatures", "mail_rule_seen", "mail_rule_moves", "code_expiry",
        "invite_reply_seen", "meeting_repair_seen", "calendar_readings", "event_mail_links",
    ];

    /// A new table or column is a setting until someone decides otherwise: it must be carried, or named
    /// per-PC with its reason, or named as data. This test fails until one of the three is done, and fails
    /// for a table created anywhere in the source but outside `init_schema`.
    #[test]
    fn every_stored_column_is_synced_or_named_per_pc_or_data() {
        let conn = Connection::open_in_memory().unwrap();
        crate::init_schema(&conn).unwrap();

        let tables: Vec<String> = rows(&conn, "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'", [], |r| r.get(0)).unwrap();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let marker = "CREATE TABLE IF NOT EXISTS ";
        let mut outside = Vec::new();
        for f in std::fs::read_dir(&src).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap_or_default();
            for part in text.split(marker).skip(1) {
                let name: String = part.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !name.is_empty() && !tables.contains(&name) {
                    outside.push(format!("{name} ({})", f.file_name().to_string_lossy()));
                }
            }
        }
        assert!(outside.is_empty(), "create these tables in init_schema, so this test sees them: {outside:?}");

        let mut unclassified = Vec::new();
        for t in tables {
            let columns: Vec<String> = rows(&conn, "SELECT name FROM pragma_table_info(?1)", [&t], |r| r.get(0)).unwrap();
            for c in columns {
                let known = |name: &str| name == format!("{t}.{c}") || name == format!("{t}.*");
                if !(SYNCED.iter().any(|n| known(n)) || PER_PC.iter().any(|(n, _)| known(n)) || DATA.contains(&t.as_str())) {
                    unclassified.push(format!("{t}.{c}"));
                }
            }
        }
        assert!(unclassified.is_empty(), "carry these in the settings sync, or name them in PER_PC or DATA: {unclassified:?}");
    }

    #[test]
    fn ignored_senders_and_task_list_visibility_reach_a_new_pc() {
        let mut here = db();
        here.execute_batch(
            "INSERT INTO accounts (id, name, email, initials, color, login_id) VALUES ('a', 'Home', 'me@example.org', 'H', '#000', 'a');
             INSERT INTO logins (id) VALUES ('a');
             INSERT INTO sync_profile_accounts (profile_id, account_id) VALUES ('p', 'a');
             INSERT INTO ignored_addresses (email) VALUES ('noise@example.org');
             INSERT INTO task_lists (account_id, url, visible) VALUES ('a', 'https://dav.example.org/tasks/', 0);
             INSERT INTO mail_rules (id, name, from_contains, action, target_folder, mark_read) VALUES ('r1', 'News', 'news@', 'move', 'News', 1);
             INSERT INTO sender_rules (id, account_id, sender, junk) VALUES ('x', 'a', 'spam@example.org', 'junk');
             INSERT INTO sender_corrections (id, account_id, sender, kind) VALUES ('c1', 'a', 'spam@example.org', 'junk');
             INSERT INTO mail_rule_hand_moves (account_id, sender, folder, count) VALUES ('a', 'shop@example.org', 'Shop', 3);
             INSERT INTO contacts (id, account_id, name, email, initials, color, is_favorite) VALUES ('k1', 'a', 'Kim', 'Kim@example.org', 'K', '#000', 1);",
        )
        .unwrap();
        let mut sent = merge_and_apply(&mut here, "p", &[], false).unwrap().merged;
        // The Google client file is this machine's real one; the test leaves it alone.
        sent.remove("googleClient");

        let mut there = db();
        there.execute("INSERT INTO mail_rule_hand_moves (account_id, sender, folder, count, dismissed) VALUES ('a', 'shop@example.org', 'Shop', 5, 1)", []).unwrap();
        merge_and_apply(&mut there, "p", &[sent], true).unwrap();
        let rule: (String, i64) = there.query_row("SELECT target_folder, mark_read FROM mail_rules WHERE id = 'r1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(rule, ("News".to_string(), 1), "a mail rule arrives whole");
        let junk: String = there.query_row("SELECT junk FROM sender_rules WHERE account_id = 'a' AND sender = 'spam@example.org'", [], |r| r.get(0)).unwrap();
        assert_eq!(junk, "junk");
        let corrections: i64 = there.query_row("SELECT COUNT(*) FROM sender_corrections WHERE id = 'c1'", [], |r| r.get(0)).unwrap();
        assert_eq!(corrections, 1);
        let moves: (i64, i64) = there.query_row("SELECT count, dismissed FROM mail_rule_hand_moves", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(moves, (5, 1), "the higher hand-move count and a dismissal both hold");
        there.execute("INSERT INTO contacts (id, account_id, name, email, initials, color) VALUES ('k9', 'a', 'Kim', 'kim@example.org', 'K', '#000')", []).unwrap();
        let star: i64 = there.query_row("SELECT is_favorite FROM contacts WHERE id = 'k9'", [], |r| r.get(0)).unwrap();
        assert_eq!(star, 1, "a favourite contact arriving later from the server is a favourite");
        let ignored: String = there.query_row("SELECT email FROM ignored_addresses", [], |r| r.get(0)).unwrap();
        assert_eq!(ignored, "noise@example.org");
        let visible: i64 = there.query_row("SELECT visible FROM task_lists WHERE url = 'https://dav.example.org/tasks/'", [], |r| r.get(0)).unwrap();
        assert_eq!(visible, 0, "a hidden task list stays hidden");
    }

    #[test]
    fn verdicts_follow_the_message_id_and_a_revoked_agent_key_stays_revoked() {
        let account = "INSERT INTO accounts (id, name, email, initials, color, login_id) VALUES ('a', 'Home', 'me@example.org', 'H', '#000', 'a');
             INSERT INTO logins (id) VALUES ('a');
             INSERT INTO sync_profile_accounts (profile_id, account_id) VALUES ('p', 'a');";
        let mail = |id: &str| format!(
            "INSERT INTO emails (id, account_id, from_name, from_email, from_initials, from_color, subject, preview, body, date, folder, message_id)
             VALUES ('{id}', 'a', 'N', 'n@example.org', 'N', '#000', 's', 'p', 'b', '2026-12-01', 'inbox', '<m1@example.org>');"
        );
        let now = chrono::Utc::now().to_rfc3339();
        let mut here = db();
        here.execute_batch(&format!("{account}{}", mail("e1"))).unwrap();
        here.execute("INSERT INTO email_ai_classification (email_id, account_id, is_junk, reason, classified_at) VALUES ('e1', 'a', 1, 'spam', ?1)", [&now]).unwrap();
        here.execute("INSERT INTO email_reply_verdict (email_id, account_id, no_reply, judged_at) VALUES ('e1', 'a', 1, ?1)", [&now]).unwrap();
        here.execute_batch("INSERT INTO agent_api_keys (id, label, key_sha256, created_at) VALUES ('k1', 'Claude', 'h1', 't'), ('k2', 'Other', 'h2', 't');").unwrap();
        let mut sent = merge_and_apply(&mut here, "p", &[], false).unwrap().merged;
        sent.remove("googleClient");

        let mut there = db();
        there.execute_batch(&format!("{account}{}", mail("e9"))).unwrap();
        merge_and_apply(&mut there, "p", &[sent.clone()], true).unwrap();
        let junk: i64 = there.query_row("SELECT is_junk FROM email_ai_classification WHERE email_id = 'e9'", [], |r| r.get(0)).unwrap();
        assert_eq!(junk, 1, "the classification lands on the same message under its local id");
        let verdicts: i64 = there.query_row("SELECT COUNT(*) FROM email_reply_verdict WHERE email_id = 'e9'", [], |r| r.get(0)).unwrap();
        assert_eq!(verdicts, 1);

        // k1 revoked on a newer PC, stamped before the key: the revocation still wins. k2 and the classification
        // deleted by a PC without a format mark (0.32.0, which drops what it does not know): both stay.
        let gone = |pc: &str, at: &str| Record { changed_at: at.into(), pc: pc.into(), deleted: true, value: Value::Null };
        let mut remote = sent;
        remote.insert("pcFormat:new".into(), Record { changed_at: "2000-01-01T00:00:00.000Z".into(), pc: "new".into(), deleted: false, value: json!(FORMAT) });
        remote.insert("pcName:old".into(), Record { changed_at: "2000-01-01T00:00:00.000Z".into(), pc: "old".into(), deleted: false, value: "OLD".into() });
        remote.insert("agentKey:k1".into(), gone("new", "2000-01-01T00:00:00.000Z"));
        remote.insert("agentKey:k2".into(), gone("old", "2999-01-01T00:00:00.000Z"));
        let class_key = remote.keys().find(|k| k.starts_with("aiClass:")).unwrap().clone();
        remote.insert(class_key, gone("old", "2999-01-01T00:00:00.000Z"));
        merge_and_apply(&mut there, "p", &[remote.clone()], false).unwrap();
        let keys: Vec<String> = rows(&there, "SELECT id FROM agent_api_keys ORDER BY id", [], |r| r.get(0)).unwrap();
        assert_eq!(keys, ["k2"], "a revoked key is gone; a key an older version dropped is kept");
        assert!(merge_and_apply(&mut there, "p", &[remote], false).unwrap().merged["agentKey:k1"].deleted, "the revocation stays in the document");
        let junk: i64 = there.query_row("SELECT COUNT(*) FROM email_ai_classification", [], |r| r.get(0)).unwrap();
        assert_eq!(junk, 1);
    }

    #[test]
    fn a_newer_remote_setting_is_written_and_a_remote_deletion_removes_the_local_one() {
        let mut conn = db();
        conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('theme', 'dark'), ('locale', 'nb')", []).unwrap();
        merge_and_apply(&mut conn, "p", &[], false).unwrap();

        let mut remote = Records::new();
        let later = "2999-01-01T00:00:00.000Z";
        remote.insert("setting:theme".into(), Record { changed_at: later.into(), pc: "other".into(), deleted: false, value: "light".into() });
        remote.insert("setting:locale".into(), Record { changed_at: later.into(), pc: "other".into(), deleted: true, value: Value::Null });
        remote.insert("setting:accentColor".into(), Record { changed_at: "2000-01-01T00:00:00.000Z".into(), pc: "other".into(), deleted: false, value: "red".into() });
        let out = merge_and_apply(&mut conn, "p", &[remote], false).unwrap();
        assert!(out.applied);

        let get = |k: &str| conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get::<_, String>(0)).optional().unwrap();
        assert_eq!(get("theme").as_deref(), Some("light"));
        assert_eq!(get("locale"), None, "the newer deletion removes the setting");
        assert_eq!(get("accentColor").as_deref(), Some("red"), "a record only the other PC has arrives");
        // A second pass finds nothing new to do.
        assert!(!merge_and_apply(&mut conn, "p", &[out.merged], false).unwrap().local_changed);
        conn.execute("INSERT INTO mail_rules (id, action) VALUES ('r1', 'move')", []).unwrap();
        merge_and_apply(&mut conn, "p", &[], false).unwrap();
        let old_pc = Records::from([("mailRule:r1".to_string(), Record { changed_at: later.into(), pc: "old".into(), deleted: true, value: Value::Null })]);
        merge_and_apply(&mut conn, "p", &[old_pc], false).unwrap();
        let rules: i64 = conn.query_row("SELECT COUNT(*) FROM mail_rules", [], |r| r.get(0)).unwrap();
        assert_eq!(rules, 1, "a PC on 0.31.0 or older cannot delete a mail rule it does not know");
    }

    #[test]
    fn a_folder_merges_conflict_copies_into_one_file_and_waits_for_a_half_written_one() {
        let dir = std::env::temp_dir().join(format!("sm-sync-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = doc::random_key();
        let mut conn = db();
        conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('theme', 'dark')", []).unwrap();
        let later = |v: &str| Record { changed_at: "2999-01-01T00:00:00.000Z".into(), pc: "other".into(), deleted: false, value: v.into() };
        let sealed = |k: &str, v: &str| doc::seal(&Document { profile: "p".into(), slots: Vec::new(), records: Records::from([(k.to_string(), later(v))]) }, &key).unwrap();
        let stem = folder_stem("p");
        let main = dir.join(format!("{stem}.smsync"));
        let conflict = dir.join(format!("{stem} (conflicted copy 2026-12-10 120000).smsync"));
        let half = dir.join(format!("{stem}.sync-conflict-20261210.smsync"));
        std::fs::write(&main, sealed("setting:locale", "nb")).unwrap();
        std::fs::write(&conflict, sealed("setting:accentColor", "red")).unwrap();
        let whole = sealed("setting:fontSize", "large");
        std::fs::write(&half, &whole[..whole.len() / 2]).unwrap();

        assert!(run_folder(&mut conn, "p", &key, &dir).is_err(), "a half-written copy stops the step");
        assert!(conflict.exists() && half.exists(), "nothing is deleted while a copy cannot be read");
        std::fs::write(&half, &whole).unwrap();
        assert!(run_folder(&mut conn, "p", &key, &dir).unwrap());

        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, [format!("{stem}.smsync")], "the copies merged are gone and no temporary file is left");
        let merged = doc::open(&std::fs::read(&main).unwrap(), &key).unwrap().records;
        for k in ["setting:theme", "setting:locale", "setting:accentColor", "setting:fontSize"] {
            assert!(merged.contains_key(k), "{k} survives the merge");
        }
        assert!(!run_folder(&mut conn, "p", &key, &dir).unwrap(), "a second step finds nothing new");
        std::fs::remove_dir_all(&dir).ok();
    }
}
