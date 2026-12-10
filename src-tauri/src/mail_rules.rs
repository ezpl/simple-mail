//! mail_rules.rs — Mail rules the owner writes: criteria on From, To and Subject (all must match), or a
//! criterion in plain words judged by the AI service, with an action of move to a folder, delete (to
//! Deleted) or junk.
//!
//! Rules run on new Inbox mail after each sync and before AI sorting, top-down, the first match winning.
//! New mail is mail this module has not seen: every message is seen once, so mail moved back by hand is
//! never moved again, and a message a rule moved is recorded and never moved by a rule again, Run now
//! included. A failed or uncertain AI answer stops the evaluation of that message: nothing moves.
//! Moves go through `mail_service`; nothing here records a sender correction.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::ai_config::{self, AiConfig};
use crate::decision_client::{DecisionClient, Question};
use crate::llm_client::{ChatMessage, ChatOptions, HttpLlmClient, LlmClient};
use crate::{events, mail_service};

/// Hand moves of one sender to one folder after which a rule is suggested.
const SUGGEST_AFTER: i64 = 3;
/// Decision-model probability at or above which a plain-words criterion matches, and at or below
/// `1 - AI_P` it does not; between, the answer is uncertain and nothing moves.
const AI_P: f64 = 0.85;
/// Body characters sent to the AI service with a plain-words criterion.
const SNIPPET_CHARS: i64 = 500;
/// New messages evaluated per run; the rest wait for the next sync.
const BATCH_CAP: i64 = 50;

pub fn init_tables(conn: &Connection) -> rusqlite::Result<()> {
    let fresh: bool = conn
        .query_row("SELECT COUNT(*) = 0 FROM sqlite_master WHERE type = 'table' AND name = 'mail_rule_seen'", [], |r| r.get(0))?;
    conn.execute_batch(
        "
        -- account_id: an app account id, '' for every account. action: 'move' | 'delete' | 'junk'.
        CREATE TABLE IF NOT EXISTS mail_rules (
            id               TEXT PRIMARY KEY,
            position         INTEGER NOT NULL DEFAULT 0,
            enabled          INTEGER NOT NULL DEFAULT 1,
            account_id       TEXT NOT NULL DEFAULT '',
            name             TEXT NOT NULL DEFAULT '',
            from_contains    TEXT NOT NULL DEFAULT '',
            to_contains      TEXT NOT NULL DEFAULT '',
            subject_contains TEXT NOT NULL DEFAULT '',
            ai_criterion     TEXT NOT NULL DEFAULT '',
            action           TEXT NOT NULL,
            target_folder    TEXT NOT NULL DEFAULT ''
        );
        -- Every message the rules have looked at, so each is judged once.
        CREATE TABLE IF NOT EXISTS mail_rule_seen (email_id TEXT PRIMARY KEY);
        -- Every message a rule moved; such a message is never moved by a rule again.
        CREATE TABLE IF NOT EXISTS mail_rule_moves (
            email_id TEXT PRIMARY KEY,
            rule_id  TEXT NOT NULL,
            ai       INTEGER NOT NULL DEFAULT 0,
            folder   TEXT NOT NULL,
            at       TEXT NOT NULL
        );
        -- Hand moves per account, sender and folder, counted towards a rule suggestion.
        CREATE TABLE IF NOT EXISTS mail_rule_hand_moves (
            account_id TEXT NOT NULL,
            sender     TEXT NOT NULL,
            folder     TEXT NOT NULL,
            count      INTEGER NOT NULL DEFAULT 0,
            dismissed  INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (account_id, sender, folder)
        );
        ",
    )?;
    // Mail already stored when rules first exist is existing mail: Run now reaches it, the sync does not.
    // Mark as read with the action; off by default.
    conn.execute("ALTER TABLE mail_rules ADD COLUMN mark_read INTEGER NOT NULL DEFAULT 0", []).ok();
    if fresh {
        conn.execute("INSERT OR IGNORE INTO mail_rule_seen (email_id) SELECT id FROM emails", [])?;
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    pub id: String,
    pub position: i64,
    pub enabled: bool,
    /// An app account id; '' applies to every account.
    pub account_id: String,
    pub name: String,
    pub from_contains: String,
    pub to_contains: String,
    pub subject_contains: String,
    /// A criterion in plain words, judged by the AI service; '' for none.
    pub ai_criterion: String,
    /// 'move' | 'delete' | 'junk'
    pub action: String,
    /// Local folder id for 'move'.
    pub target_folder: String,
    /// Mark the message read as part of the action, on the server too.
    #[serde(default)]
    pub mark_read: bool,
}

impl MailRule {
    /// The folder the action moves to.
    pub fn target(&self) -> &str {
        match self.action.as_str() {
            "delete" => "deleted",
            "junk" => "junk",
            _ => &self.target_folder,
        }
    }

    fn uses_ai(&self) -> bool {
        !self.ai_criterion.trim().is_empty()
    }

    fn applies_to(&self, account_id: &str) -> bool {
        self.enabled && (self.account_id.is_empty() || self.account_id == account_id)
    }

    /// Whether the rule can be saved: a criterion, a known action and a folder for a move. A move for every
    /// account goes to the folder of that id in each account that has one.
    pub fn check(&self) -> Result<(), String> {
        let plain = [&self.from_contains, &self.to_contains, &self.subject_contains];
        if plain.iter().all(|c| c.trim().is_empty()) && !self.uses_ai() {
            return Err("a rule needs at least one criterion".into());
        }
        match self.action.as_str() {
            "delete" | "junk" => Ok(()),
            "move" if self.target_folder.is_empty() || ["inbox", "deleted", "junk"].contains(&self.target_folder.as_str()) => {
                Err("a move needs a folder".into())
            }
            "move" => Ok(()),
            _ => Err("unknown action".into()),
        }
    }
}

/// What a rule is matched against.
#[derive(Debug, Clone, Default)]
pub struct Message {
    pub id: String,
    pub from_name: String,
    pub from_email: String,
    /// `To` addresses and names.
    pub to: Vec<String>,
    pub subject: String,
    pub snippet: String,
    /// The sender's learned junk choice: 'junk' | 'not_junk' | ''.
    pub sender_junk: String,
}

fn contains(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.trim().to_lowercase())
}

/// The From, To and Subject criteria, all that are filled in, match. A rule with none matches nothing
/// here; a plain-words rule is judged after this.
pub fn plain_match(rule: &MailRule, m: &Message) -> bool {
    let from = rule.from_contains.trim();
    let to = rule.to_contains.trim();
    let subject = rule.subject_contains.trim();
    if from.is_empty() && to.is_empty() && subject.is_empty() && !rule.uses_ai() {
        return false;
    }
    (from.is_empty() || contains(&m.from_email, from) || contains(&m.from_name, from))
        && (to.is_empty() || m.to.iter().any(|t| contains(t, to)))
        && (subject.is_empty() || contains(&m.subject, subject))
}

/// The AI service's answer to a plain-words criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiAnswer {
    Yes,
    No,
    /// Uncertain, refused or failed.
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Move by this rule.
    Move(String),
    /// No rule matches.
    Leave,
    /// This plain-words rule needs the AI service's answer before anything is decided.
    Ask(String),
    /// An AI answer was uncertain or failed: nothing moves.
    Stop,
}

/// First match wins, top-down. `rules` are in order; `answers` holds the AI answers already given. A rule
/// whose junk action the owner has already ruled out for this sender ('not_junk') is passed over.
pub fn decide(rules: &[MailRule], account_id: &str, m: &Message, answers: &HashMap<String, AiAnswer>) -> Outcome {
    for r in rules.iter().filter(|r| r.applies_to(account_id)) {
        if r.action == "junk" && m.sender_junk == "not_junk" {
            continue;
        }
        if !plain_match(r, m) {
            continue;
        }
        if !r.uses_ai() {
            return Outcome::Move(r.id.clone());
        }
        match answers.get(&r.id) {
            None => return Outcome::Ask(r.id.clone()),
            Some(AiAnswer::Yes) => return Outcome::Move(r.id.clone()),
            Some(AiAnswer::No) => continue,
            Some(AiAnswer::Unsure) => return Outcome::Stop,
        }
    }
    Outcome::Leave
}

// ── Storage ─────────────────────────────────────────────

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<MailRule>> {
    let mut stmt = conn.prepare(
        "SELECT id, position, enabled, account_id, name, from_contains, to_contains, subject_contains,
                ai_criterion, action, target_folder, mark_read FROM mail_rules ORDER BY position, rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(MailRule {
            id: r.get(0)?,
            position: r.get(1)?,
            enabled: r.get::<_, i64>(2)? != 0,
            account_id: r.get(3)?,
            name: r.get(4)?,
            from_contains: r.get(5)?,
            to_contains: r.get(6)?,
            subject_contains: r.get(7)?,
            ai_criterion: r.get(8)?,
            action: r.get(9)?,
            target_folder: r.get(10)?,
            mark_read: r.get::<_, i64>(11)? != 0,
        })
    })?;
    rows.collect()
}

/// Insert or update a rule; a new rule goes last. Returns its id.
pub fn save(conn: &Connection, rule: &MailRule) -> Result<String, String> {
    rule.check()?;
    let id = if rule.id.is_empty() { uuid::Uuid::new_v4().to_string() } else { rule.id.clone() };
    let exists: bool = conn
        .query_row("SELECT 1 FROM mail_rules WHERE id = ?1", [&id], |_| Ok(true))
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(false);
    if exists {
        conn.execute(
            "UPDATE mail_rules SET enabled = ?2, account_id = ?3, name = ?4, from_contains = ?5, to_contains = ?6,
               subject_contains = ?7, ai_criterion = ?8, action = ?9, target_folder = ?10, mark_read = ?11 WHERE id = ?1",
            params![id, rule.enabled as i64, rule.account_id, rule.name, rule.from_contains, rule.to_contains,
                    rule.subject_contains, rule.ai_criterion, rule.action, rule.target_folder, rule.mark_read as i64],
        )
    } else {
        conn.execute(
            "INSERT INTO mail_rules (id, position, enabled, account_id, name, from_contains, to_contains,
               subject_contains, ai_criterion, action, target_folder, mark_read)
             VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM mail_rules), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![id, rule.enabled as i64, rule.account_id, rule.name, rule.from_contains, rule.to_contains,
                    rule.subject_contains, rule.ai_criterion, rule.action, rule.target_folder, rule.mark_read as i64],
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn remove(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM mail_rules WHERE id = ?1", [id]).map(|_| ())
}

/// Store the order: each id's position is its index.
pub fn reorder(conn: &Connection, ids: &[String]) -> rusqlite::Result<()> {
    for (i, id) in ids.iter().enumerate() {
        conn.execute("UPDATE mail_rules SET position = ?2 WHERE id = ?1", params![id, i as i64])?;
    }
    Ok(())
}

pub fn set_enabled(conn: &Connection, id: &str, enabled: bool) -> rusqlite::Result<()> {
    conn.execute("UPDATE mail_rules SET enabled = ?2 WHERE id = ?1", params![id, enabled as i64]).map(|_| ())
}

/// How each listed message was moved: 'rule', 'ai_rule' or 'ai_code' (code_expiry.rs).
pub fn moved_marks(conn: &Connection, in_view: &str, p: &[&dyn rusqlite::ToSql]) -> HashMap<String, String> {
    let sql = format!(
        "SELECT email_id, CASE WHEN ai = 1 THEN 'ai_rule' ELSE 'rule' END FROM mail_rule_moves WHERE email_id IN {in_view}
         UNION ALL SELECT email_id, 'ai_code' FROM code_expiry WHERE state = 'moved' AND email_id IN {in_view}"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return HashMap::new() };
    let Ok(rows) = stmt.query_map(p, |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else {
        return HashMap::new();
    };
    rows.filter_map(|r| r.ok()).collect()
}

fn record_move(conn: &Connection, email_id: &str, rule: &MailRule) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO mail_rule_moves (email_id, rule_id, ai, folder, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![email_id, rule.id, rule.uses_ai() as i64, rule.target(), chrono::Utc::now().to_rfc3339()],
    )
    .map(|_| ())
}

/// Inbox messages visible to `account_id`, with what the rules match on. `only_new` picks those the rules
/// have not seen; otherwise every Inbox message. Messages a rule moved before and messages sorted by hand are
/// left out either way.
fn inbox_messages(conn: &Connection, account_id: &str, only_new: bool, limit: i64) -> Result<Vec<Message>, String> {
    let view = crate::login::view_of(conn, account_id).map_err(|e| e.to_string())?;
    let login_id = view.login.as_str().to_string();
    let sql = format!(
        "SELECT id, from_name, from_email, subject, substr(COALESCE(NULLIF(preview, ''), body, ''), 1, ?3),
                (SELECT group_concat(r.name || ' <' || r.email || '>', char(31)) FROM email_recipients r
                  WHERE r.email_id = emails.id AND r.type = 'to'),
                COALESCE((SELECT s.junk FROM sender_rules s WHERE s.account_id = emails.account_id
                            AND s.sender = lower(emails.from_email)), '')
         FROM emails
         WHERE account_id = ?1 AND folder = 'inbox' AND is_focused_manual = 0
           AND NOT EXISTS (SELECT 1 FROM mail_rule_moves m WHERE m.email_id = emails.id)
           {}{}
         ORDER BY date DESC LIMIT ?2",
        if only_new { "AND NOT EXISTS (SELECT 1 FROM mail_rule_seen s WHERE s.email_id = emails.id)" } else { "" },
        crate::login::mailbox_clause(view.mailbox.as_deref(), 4),
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut p: Vec<&dyn rusqlite::ToSql> = vec![&login_id, &limit, &SNIPPET_CHARS];
    if let Some(addr) = view.mailbox.as_ref() {
        p.push(addr);
    }
    let rows = stmt
        .query_map(p.as_slice(), |r| {
            Ok(Message {
                id: r.get(0)?,
                from_name: r.get(1)?,
                from_email: r.get(2)?,
                subject: r.get(3)?,
                snippet: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                to: r.get::<_, Option<String>>(5)?.unwrap_or_default().split('\u{1f}').map(str::to_string).collect(),
                sender_junk: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())
}

/// Every message of the login not yet seen, in any folder.
fn unseen_ids(conn: &Connection, account_id: &str) -> Result<Vec<String>, String> {
    let login = crate::login::resolve(conn, account_id).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id FROM emails WHERE account_id = ?1 AND NOT EXISTS (SELECT 1 FROM mail_rule_seen s WHERE s.email_id = emails.id)")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([login.as_str()], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())
}

fn mark_seen(conn: &Connection, ids: &[String]) {
    for id in ids {
        conn.execute("INSERT OR IGNORE INTO mail_rule_seen (email_id) VALUES (?1)", [id]).ok();
    }
}

/// AI is configured and switched on.
pub fn ai_available(cfg: &AiConfig) -> bool {
    cfg.enabled && cfg.can_decide()
}

// ── The AI service ──────────────────────────────────────

#[derive(Serialize)]
struct CriterionState<'a> {
    sender: String,
    recipients: String,
    subject: &'a str,
    summary: String,
}

const CRITERION_SYSTEM: &str = "\
You decide whether an email meets a condition the recipient wrote in plain words. \
Answer only when the email clearly meets or clearly does not meet the condition; otherwise answer unsure. \
Respond with ONLY a JSON object: {\"answer\":\"yes\"} or {\"answer\":\"no\"} or {\"answer\":\"unsure\"}.";

/// Ask the AI service whether `m` meets `criterion`. Never errs: a failure is `Unsure`.
async fn ask_ai(cfg: &AiConfig, criterion: &str, m: &Message) -> AiAnswer {
    let state = CriterionState {
        sender: format!("{} <{}>", m.from_name, m.from_email),
        recipients: m.to.join(", "),
        subject: &m.subject,
        summary: m.snippet.replace('\n', " "),
    };
    if cfg.has_decision_model() {
        let Ok(client) = DecisionClient::new(cfg.decision_url(), &cfg.decision_api_key, &cfg.decision_model) else {
            return AiAnswer::Unsure;
        };
        let mut q = HashMap::new();
        q.insert(
            "meets".to_string(),
            Question::noul(
                format!("Does this email meet the recipient's condition: \"{}\"?", criterion.trim()),
                "The email clearly meets the condition.",
                "The email does not meet the condition.",
            ),
        );
        return match client.ask_nouls(&state, &q).await {
            Ok(p) => match p.get("meets").copied() {
                Some(x) if x >= AI_P => AiAnswer::Yes,
                Some(x) if x <= 1.0 - AI_P => AiAnswer::No,
                _ => AiAnswer::Unsure,
            },
            Err(_) => AiAnswer::Unsure,
        };
    }
    let Ok(client) = HttpLlmClient::new(&cfg.base_url, &cfg.api_key) else { return AiAnswer::Unsure };
    let user = format!(
        "Condition: {}\n\nFrom: {}\nTo: {}\nSubject: {}\nPreview: {}",
        criterion.trim(), state.sender, state.recipients, state.subject, state.summary
    );
    let opts = ChatOptions { model: cfg.classify_model.clone(), max_tokens: 32, temperature: 0.0, json: true };
    match client.complete(&[ChatMessage::system(CRITERION_SYSTEM), ChatMessage::user(user)], &opts).await {
        Ok(raw) => parse_answer(&raw),
        Err(_) => AiAnswer::Unsure,
    }
}

fn parse_answer(raw: &str) -> AiAnswer {
    #[derive(Deserialize)]
    struct A {
        answer: String,
    }
    let s = raw.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    match serde_json::from_str::<A>(s).map(|a| a.answer.to_ascii_lowercase()) {
        Ok(a) if a == "yes" => AiAnswer::Yes,
        Ok(a) if a == "no" => AiAnswer::No,
        _ => AiAnswer::Unsure,
    }
}

/// Decide one message, asking the AI service only when a plain-words rule is reached. Returns the rule that
/// moves it, if any.
async fn evaluate(cfg: &AiConfig, ai_on: bool, rules: &[MailRule], account_id: &str, m: &Message) -> Option<MailRule> {
    let mut answers = HashMap::new();
    loop {
        match decide(rules, account_id, m, &answers) {
            Outcome::Move(id) => return rules.iter().find(|r| r.id == id).cloned(),
            Outcome::Leave | Outcome::Stop => return None,
            Outcome::Ask(id) => {
                let rule = rules.iter().find(|r| r.id == id)?;
                let answer = if ai_on { ask_ai(cfg, &rule.ai_criterion, m).await } else { AiAnswer::Unsure };
                answers.insert(id, answer);
            }
        }
    }
}

// ── Running ─────────────────────────────────────────────

/// Whether the rule's move has somewhere to go in this account: a rule for every account passes over an
/// account whose folder tree lacks its folder.
fn has_target(conn: &Connection, rule: &MailRule, account_id: &str) -> bool {
    if rule.action != "move" || !rule.account_id.is_empty() {
        return true;
    }
    let Ok(login) = crate::login::resolve(conn, account_id) else { return false };
    conn.query_row("SELECT 1 FROM folders WHERE account_id = ?1 AND id = ?2", rusqlite::params![login.as_str(), rule.target_folder], |_| Ok(()))
        .optional()
        .ok()
        .flatten()
        .is_some()
}

/// Run the rules on the account's new Inbox mail. Called after each sync, before AI sorting. Returns how many
/// messages were moved.
pub async fn run_on_new_mail(db: &Arc<Mutex<Connection>>, app: &AppHandle, account_id: &str) -> Result<usize, String> {
    let (rules, cfg, unseen, messages) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let rules: Vec<MailRule> = list(&conn).map_err(|e| e.to_string())?.into_iter().filter(|r| has_target(&conn, r, account_id)).collect();
        let cfg = ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?;
        let unseen = unseen_ids(&conn, account_id)?;
        let messages = if rules.iter().any(|r| r.applies_to(account_id)) {
            inbox_messages(&conn, account_id, true, BATCH_CAP)?
        } else {
            Vec::new()
        };
        (rules, cfg, unseen, messages)
    };
    let ai_on = ai_available(&cfg);
    let state = app.state::<crate::AppState>();
    let mut moved = 0;
    let mut judged = Vec::new();
    for m in &messages {
        let rule = evaluate(&cfg, ai_on, &rules, account_id, m).await;
        judged.push(m.id.clone());
        let Some(rule) = rule else { continue };
        {
            let conn = db.lock().map_err(|e| e.to_string())?;
            record_move(&conn, &m.id, &rule).map_err(|e| e.to_string())?;
        }
        if rule.mark_read {
            mark_read(db, app, account_id, std::slice::from_ref(&m.id)).await;
        }
        match mail_service::move_email(db, app, state.next_seq(), account_id, &m.id, rule.target()) {
            Ok(()) => {
                moved += 1;
                events::emit_email_auto_moved(app, account_id, &m.id, if rule.uses_ai() { "ai_rule" } else { "rule" });
            }
            Err(e) => log::error!("mail rules [{}]: move failed for {}: {}", account_id, m.id, e),
        }
    }
    // Messages past the batch cap stay unseen for the next run; everything else is now seen.
    let conn = db.lock().map_err(|e| e.to_string())?;
    let capped = messages.len() as i64 >= BATCH_CAP;
    if capped {
        let waiting: std::collections::HashSet<String> = inbox_messages(&conn, account_id, true, i64::MAX)?
            .into_iter().map(|m| m.id).filter(|id| !judged.contains(id)).collect();
        let done: Vec<String> = unseen.into_iter().filter(|id| !waiting.contains(id)).collect();
        mark_seen(&conn, &done);
    } else {
        mark_seen(&conn, &unseen);
    }
    Ok(moved)
}

/// How many messages Run now asks the AI service about at most, newest first per account.
const RUN_NOW_AI_CAP: usize = 100;

/// Inbox messages of every account the rule applies to that its plain criteria let through now; a
/// plain-words criterion is still to be asked. Returns (account id, message id) pairs.
pub fn preview(conn: &Connection, rule: &MailRule, account_ids: &[String]) -> Result<Vec<(String, String)>, String> {
    Ok(candidates(conn, rule, account_ids)?.into_iter().map(|(a, m)| (a, m.id)).collect())
}

fn candidates(conn: &Connection, rule: &MailRule, account_ids: &[String]) -> Result<Vec<(String, Message)>, String> {
    let mut out: Vec<(String, Message)> = Vec::new();
    let mut logins = std::collections::HashSet::new();
    for a in account_ids.iter().filter(|a| (rule.account_id.is_empty() || **a == rule.account_id) && has_target(conn, rule, a)) {
        let view = crate::login::view_of(conn, a).map_err(|e| e.to_string())?;
        // Accounts on one login without a mailbox filter see the same mail; count it once.
        if view.mailbox.is_none() && !logins.insert(view.login.as_str().to_string()) {
            continue;
        }
        let single = [MailRule { enabled: true, ..rule.clone() }];
        for m in inbox_messages(conn, a, false, i64::MAX)? {
            if out.iter().any(|(_, o)| o.id == m.id) {
                continue;
            }
            if let Outcome::Move(_) | Outcome::Ask(_) = decide(&single, a, &m, &HashMap::new()) {
                out.push((a.clone(), m));
            }
        }
    }
    Ok(out)
}

/// The messages a saved rule would move now: the plain criteria, then the plain-words criterion asked of the
/// AI service for at most RUN_NOW_AI_CAP of them. Returns (account id, message id) pairs.
pub async fn find(db: &Arc<Mutex<Connection>>, rule: &MailRule, account_ids: &[String]) -> Result<Vec<(String, String)>, String> {
    let (found, cfg) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        (candidates(&conn, rule, account_ids)?, ai_config::load_ai_config(&conn).map_err(|e| e.to_string())?)
    };
    if !rule.uses_ai() {
        return Ok(found.into_iter().map(|(a, m)| (a, m.id)).collect());
    }
    if !ai_available(&cfg) {
        return Err("the AI service is not set up".into());
    }
    let mut out = Vec::new();
    for (a, m) in found.into_iter().take(RUN_NOW_AI_CAP) {
        if ask_ai(&cfg, &rule.ai_criterion, &m).await == AiAnswer::Yes {
            out.push((a, m.id));
        }
    }
    Ok(out)
}

/// Move the messages `find` counted (`chosen`), re-checked against the rule's plain criteria as it is now; the
/// AI answers given for the count stand. Returns how many moved.
pub async fn run_now(db: &Arc<Mutex<Connection>>, app: &AppHandle, rule_id: &str, account_ids: &[String], chosen: &[String]) -> Result<usize, String> {
    let (rule, found) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let rule = list(&conn).map_err(|e| e.to_string())?.into_iter().find(|r| r.id == rule_id).ok_or("rule not found")?;
        let found: Vec<(String, String)> = preview(&conn, &rule, account_ids)?.into_iter().filter(|(_, id)| chosen.contains(id)).collect();
        (rule, found)
    };
    let mut by_account: HashMap<String, Vec<String>> = HashMap::new();
    for (a, id) in found {
        by_account.entry(a).or_default().push(id);
    }
    let state = app.state::<crate::AppState>();
    let mut moved = 0;
    for (account, ids) in by_account {
        {
            let conn = db.lock().map_err(|e| e.to_string())?;
            for id in &ids {
                record_move(&conn, id, &rule).map_err(|e| e.to_string())?;
            }
        }
        if rule.mark_read {
            mark_read(db, app, &account, &ids).await;
        }
        let result = mail_service::move_emails(db, &account, &ids, rule.target()).await;
        // Tell the views where each message is now, moved or not.
        let conn = db.lock().map_err(|e| e.to_string())?;
        for id in &ids {
            let folder: Option<String> = conn.query_row("SELECT folder FROM emails WHERE id = ?1", [id], |r| r.get(0)).optional().ok().flatten();
            let Some(folder) = folder else { continue };
            if folder == rule.target() {
                moved += 1;
                events::emit_email_auto_moved(app, &account, id, if rule.uses_ai() { "ai_rule" } else { "rule" });
            } else {
                conn.execute("DELETE FROM mail_rule_moves WHERE email_id = ?1", [id]).ok();
            }
            events::emit_email_folder_changed(app, &account, id, &folder, state.next_seq());
        }
        result?;
    }
    Ok(moved)
}

/// Mark messages read before they move (a move keeps the server flag). A failure is logged and the move goes on.
async fn mark_read(db: &Arc<Mutex<Connection>>, app: &AppHandle, account_id: &str, ids: &[String]) {
    if let Err(e) = mail_service::set_read_many(db, account_id, ids, true).await {
        log::warn!("mail rules [{}]: marking read failed: {}", account_id, e);
    }
    let state = app.state::<crate::AppState>();
    for id in ids {
        events::emit_email_flag_changed(app, account_id, id, "read", true, state.next_seq());
    }
}

// ── Suggestions ─────────────────────────────────────────

/// A sender moved by hand to one folder often enough to suggest a rule.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub account_id: String,
    pub sender: String,
    pub folder: String,
}

/// Count hand moves from the Inbox to an ordinary folder, per sender.
pub fn record_hand_moves(conn: &Connection, account_id: &str, ids: &[String], target: &str) {
    if ["inbox", "deleted", "junk", "drafts", "sent", "outbox", "archive"].contains(&target) {
        return;
    }
    for id in ids {
        let sender: Option<String> = conn
            .query_row("SELECT lower(from_email) FROM emails WHERE id = ?1 AND folder = 'inbox'", [id], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        let Some(sender) = sender.filter(|s| !s.is_empty()) else { continue };
        conn.execute(
            "INSERT INTO mail_rule_hand_moves (account_id, sender, folder, count) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT (account_id, sender, folder) DO UPDATE SET count = count + 1",
            params![account_id, sender, target],
        )
        .ok();
    }
}

/// The first pending suggestion for the account: enough hand moves, not dismissed, and no rule doing it.
pub fn suggestion(conn: &Connection, account_id: &str) -> rusqlite::Result<Option<Suggestion>> {
    conn.query_row(
        "SELECT h.sender, h.folder FROM mail_rule_hand_moves h
         WHERE h.account_id = ?1 AND h.count >= ?2 AND h.dismissed = 0
           AND NOT EXISTS (SELECT 1 FROM mail_rules r WHERE r.action = 'move' AND r.target_folder = h.folder
                             AND r.account_id = h.account_id AND lower(r.from_contains) = h.sender)
         ORDER BY h.count DESC LIMIT 1",
        params![account_id, SUGGEST_AFTER],
        |r| Ok(Suggestion { account_id: account_id.to_string(), sender: r.get(0)?, folder: r.get(1)? }),
    )
    .optional()
}

pub fn dismiss(conn: &Connection, account_id: &str, sender: &str, folder: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE mail_rule_hand_moves SET dismissed = 1 WHERE account_id = ?1 AND sender = ?2 AND folder = ?3",
        params![account_id, sender, folder],
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, from: &str, action: &str) -> MailRule {
        MailRule { id: id.into(), enabled: true, from_contains: from.into(), action: action.into(), ..Default::default() }
    }

    fn msg() -> Message {
        Message {
            id: "m1".into(),
            from_name: "Shop News".into(),
            from_email: "news@shop.example".into(),
            to: vec!["Owner <owner@example.com>".into()],
            subject: "Weekly offers".into(),
            ..Default::default()
        }
    }

    #[test]
    fn every_filled_criterion_must_match() {
        let mut r = rule("a", "SHOP.example", "delete");
        assert!(plain_match(&r, &msg()));
        r.subject_contains = "invoice".into();
        assert!(!plain_match(&r, &msg()), "From matches but Subject does not");
        r.subject_contains = "offers".into();
        r.to_contains = "someone-else".into();
        assert!(!plain_match(&r, &msg()), "To must match too");
        let empty = MailRule { action: "delete".into(), enabled: true, ..Default::default() };
        assert!(!plain_match(&empty, &msg()), "a rule without criteria matches nothing");
    }

    #[test]
    fn first_enabled_match_wins_and_scope_is_kept() {
        let mut off = rule("off", "shop", "delete");
        off.enabled = false;
        let mut other = rule("other", "shop", "delete");
        other.account_id = "acc-2".into();
        let rules = [off, other, rule("first", "shop", "junk"), rule("second", "news", "delete")];
        assert_eq!(decide(&rules, "acc-1", &msg(), &HashMap::new()), Outcome::Move("first".into()));
        assert_eq!(decide(&rules[..2], "acc-1", &msg(), &HashMap::new()), Outcome::Leave);
    }

    #[test]
    fn a_junk_rule_never_overrides_a_hand_not_junk() {
        let rules = [rule("j", "shop", "junk"), rule("d", "shop", "delete")];
        let m = Message { sender_junk: "not_junk".into(), ..msg() };
        assert_eq!(decide(&rules, "acc-1", &m, &HashMap::new()), Outcome::Move("d".into()));
    }

    #[test]
    fn an_uncertain_or_failed_ai_answer_moves_nothing() {
        let mut ai = rule("ai", "", "delete");
        ai.ai_criterion = "newsletters".into();
        let rules = [ai, rule("later", "shop", "junk")];
        let mut answers = HashMap::new();
        assert_eq!(decide(&rules, "acc-1", &msg(), &answers), Outcome::Ask("ai".into()));
        answers.insert("ai".to_string(), AiAnswer::Unsure);
        assert_eq!(decide(&rules, "acc-1", &msg(), &answers), Outcome::Stop, "a lower rule must not win over an unanswered one");
        answers.insert("ai".to_string(), AiAnswer::No);
        assert_eq!(decide(&rules, "acc-1", &msg(), &answers), Outcome::Move("later".into()));
        assert_eq!(parse_answer("not json"), AiAnswer::Unsure);
        assert_eq!(parse_answer("{\"answer\":\"unsure\"}"), AiAnswer::Unsure);
    }

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE accounts (id TEXT PRIMARY KEY, email TEXT NOT NULL, login_id TEXT NOT NULL, is_mailbox INTEGER NOT NULL DEFAULT 0);
             INSERT INTO accounts VALUES ('acc-1', 'owner@example.com', 'acc-1', 0);
             CREATE TABLE emails (id TEXT PRIMARY KEY, account_id TEXT, from_name TEXT, from_email TEXT, subject TEXT,
               preview TEXT, body TEXT, folder TEXT, date TEXT, is_focused_manual INTEGER DEFAULT 0);
             CREATE TABLE email_recipients (email_id TEXT, name TEXT, email TEXT, type TEXT);
             CREATE TABLE sender_rules (account_id TEXT, sender TEXT, priority TEXT, junk TEXT);
             INSERT INTO emails VALUES ('old', 'acc-1', 'Shop', 'news@shop.example', 'Offers', '', '', 'inbox', '2026-01-01', 0);",
        )
        .unwrap();
        init_tables(&conn).unwrap();
        conn
    }

    #[test]
    fn a_message_is_judged_once_and_never_moved_twice() {
        let conn = db();
        assert!(inbox_messages(&conn, "acc-1", true, 10).unwrap().is_empty(), "mail stored before rules existed is not new");
        conn.execute("INSERT INTO emails VALUES ('new', 'acc-1', 'Shop', 'news@shop.example', 'Offers', '', '', 'inbox', '2026-02-01', 0)", []).unwrap();
        let ids: Vec<String> = inbox_messages(&conn, "acc-1", true, 10).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["new"]);
        mark_seen(&conn, &unseen_ids(&conn, "acc-1").unwrap());
        assert!(inbox_messages(&conn, "acc-1", true, 10).unwrap().is_empty(), "seen mail moved back by hand is not new again");

        let r = rule("r", "shop", "delete");
        conn.execute("INSERT INTO mail_rules (id, action, from_contains) VALUES ('r', 'delete', 'shop')", []).unwrap();
        assert_eq!(preview(&conn, &r, &["acc-1".to_string()]).unwrap().len(), 2);
        record_move(&conn, "new", &r).unwrap();
        let left = preview(&conn, &r, &["acc-1".to_string()]).unwrap();
        assert_eq!(left, [("acc-1".to_string(), "old".to_string())], "a message a rule moved is never moved by a rule again");
        conn.execute("UPDATE emails SET is_focused_manual = 1 WHERE id = 'old'", []).unwrap();
        assert!(preview(&conn, &r, &["acc-1".to_string()]).unwrap().is_empty(), "a message sorted by hand is left alone");
    }
}
