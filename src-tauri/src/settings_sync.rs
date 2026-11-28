//! Encrypted settings document: a clear JSON header line (key slots, nonce) authenticating a base64 AES-256-GCM payload.
//! Unknown slot types are skipped, which leaves room for a pairing-code slot.
//! Records carry change time and PC; the newer wins and a deletion is a record.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: &str = "simple-mail-sync";
pub const VERSION: u32 = 1;

/// Argon2id cost of a passphrase slot: 64 MiB, 3 passes, 1 lane.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

pub const PASSPHRASE_KDF: KdfParams = KdfParams { memory_kib: 64 * 1024, passes: 3, lanes: 1 };

/// One record of the document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// UTC, `yyyy-MM-ddTHH:mm:ss.fffZ`, so the text orders like the time.
    pub changed_at: String,
    pub pc: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub value: serde_json::Value,
}

pub type Records = BTreeMap<String, Record>;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Header {
    format: String,
    version: u32,
    profile: String,
    slots: Vec<serde_json::Value>,
    nonce: String,
}

/// An opened document: the profile it belongs to, its key slots (kept so a
/// rewrite carries them over) and its records.
#[derive(Debug, Clone)]
pub struct Document {
    pub profile: String,
    pub slots: Vec<serde_json::Value>,
    pub records: Records,
}

pub fn now_stamp() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    rand::rng().fill(&mut key);
    key
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::rng().fill(&mut b);
    b
}

fn derive(passphrase: &str, salt: &[u8], p: KdfParams) -> Result<[u8; 32], String> {
    let params = argon2::Params::new(p.memory_kib, p.passes, p.lanes, Some(32)).map_err(|e| e.to_string())?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    argon.hash_password_into(passphrase.as_bytes(), salt, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// A passphrase slot wrapping `doc_key` for `profile`.
pub fn passphrase_slot(doc_key: &[u8; 32], profile: &str, passphrase: &str, p: KdfParams) -> Result<serde_json::Value, String> {
    let salt = random_bytes::<16>();
    let nonce = random_bytes::<12>();
    let wrap = derive(passphrase, &salt, p)?;
    let wrapped = Aes256Gcm::new(&wrap.into())
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: doc_key, aad: profile.as_bytes() })
        .map_err(|e| format!("wrapping the key failed: {e}"))?;
    Ok(serde_json::json!({
        "type": "passphrase",
        "kdf": "argon2id",
        "memoryKib": p.memory_kib,
        "passes": p.passes,
        "lanes": p.lanes,
        "salt": B64.encode(salt),
        "nonce": B64.encode(nonce),
        "key": B64.encode(wrapped),
    }))
}

fn unwrap_passphrase_slot(slot: &serde_json::Value, profile: &str, passphrase: &str) -> Option<[u8; 32]> {
    if slot.get("type")?.as_str()? != "passphrase" || slot.get("kdf")?.as_str()? != "argon2id" {
        return None;
    }
    let num = |k: &str| slot.get(k).and_then(|v| v.as_u64()).map(|v| v as u32);
    let p = KdfParams { memory_kib: num("memoryKib")?, passes: num("passes")?, lanes: num("lanes")? };
    let bytes = |k: &str| slot.get(k).and_then(|v| v.as_str()).and_then(|s| B64.decode(s).ok());
    let (salt, nonce, wrapped) = (bytes("salt")?, bytes("nonce")?, bytes("key")?);
    if nonce.len() != 12 {
        return None;
    }
    let wrap = derive(passphrase, &salt, p).ok()?;
    let key = Aes256Gcm::new(&wrap.into())
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: &wrapped, aad: profile.as_bytes() })
        .ok()?;
    key.try_into().ok()
}

fn split(bytes: &[u8]) -> Result<(&[u8], Header, Vec<u8>), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not a settings file".to_string())?;
    let (head, body) = text.split_once('\n').ok_or("not a settings file")?;
    let header: Header = serde_json::from_str(head).map_err(|_| "not a settings file".to_string())?;
    if header.format != FORMAT {
        return Err("not a settings file".into());
    }
    if header.version > VERSION {
        return Err("the settings file was written by a newer version of the app".into());
    }
    let payload = B64.decode(body.trim()).map_err(|_| "the settings file is damaged".to_string())?;
    Ok((head.as_bytes(), header, payload))
}

/// The profile id in a document's clear header.
pub fn profile_of(bytes: &[u8]) -> Result<String, String> {
    Ok(split(bytes)?.1.profile)
}

/// The document key, when `passphrase` opens any passphrase slot.
pub fn unlock(bytes: &[u8], passphrase: &str) -> Result<Option<[u8; 32]>, String> {
    let (_, header, _) = split(bytes)?;
    Ok(header.slots.iter().find_map(|s| unwrap_passphrase_slot(s, &header.profile, passphrase)))
}

pub fn open(bytes: &[u8], doc_key: &[u8; 32]) -> Result<Document, String> {
    let (aad, header, payload) = split(bytes)?;
    let nonce = B64.decode(&header.nonce).map_err(|_| "the settings file is damaged".to_string())?;
    if nonce.len() != 12 {
        return Err("the settings file is damaged".into());
    }
    let plain = Aes256Gcm::new(doc_key.into())
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: &payload, aad })
        .map_err(|_| "the settings file could not be decrypted".to_string())?;
    let records: Records = serde_json::from_slice(&plain).map_err(|e| format!("the settings file is damaged: {e}"))?;
    Ok(Document { profile: header.profile, slots: header.slots, records })
}

pub fn seal(doc: &Document, doc_key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let nonce = random_bytes::<12>();
    let header = Header {
        format: FORMAT.into(),
        version: VERSION,
        profile: doc.profile.clone(),
        slots: doc.slots.clone(),
        nonce: B64.encode(nonce),
    };
    let head = serde_json::to_string(&header).map_err(|e| e.to_string())?;
    let plain = serde_json::to_vec(&doc.records).map_err(|e| e.to_string())?;
    let cipher = Aes256Gcm::new(doc_key.into())
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: &plain, aad: head.as_bytes() })
        .map_err(|e| format!("encryption failed: {e}"))?;
    let mut out = head.into_bytes();
    out.push(b'\n');
    out.extend_from_slice(B64.encode(cipher).as_bytes());
    out.push(b'\n');
    Ok(out)
}

/// True when `a` is the newer record. Equal times fall to the PC id, so every
/// PC picks the same winner.
fn newer(a: &Record, b: &Record) -> bool {
    (a.changed_at.as_str(), a.pc.as_str()) > (b.changed_at.as_str(), b.pc.as_str())
}

/// Merge `other` into `into`, keeping the newer copy of each record.
pub fn merge(into: &mut Records, other: &Records) {
    for (key, rec) in other {
        match into.get(key) {
            Some(mine) if !newer(rec, mine) => {}
            _ => {
                into.insert(key.clone(), rec.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Light cost keeps the test quick; the production cost is a parameter.
    const FAST: KdfParams = KdfParams { memory_kib: 64, passes: 1, lanes: 1 };

    fn rec(at: &str, pc: &str, deleted: bool, value: serde_json::Value) -> Record {
        Record { changed_at: at.into(), pc: pc.into(), deleted, value }
    }

    #[test]
    fn wrong_passphrase_does_not_open_the_document() {
        let key = random_key();
        let profile = "4f7c0f5e-profile".to_string();
        let slot = passphrase_slot(&key, &profile, "correct horse battery staple", FAST).unwrap();
        let mut records = Records::new();
        records.insert("setting:theme".into(), rec("2026-11-27T10:00:00.000Z", "pc-a", false, "dark".into()));
        let bytes = seal(&Document { profile, slots: vec![slot], records: records.clone() }, &key).unwrap();

        assert_eq!(unlock(&bytes, "correct horse battery stapler").unwrap(), None);
        let opened = unlock(&bytes, "correct horse battery staple").unwrap().expect("right passphrase opens it");
        assert_eq!(open(&bytes, &opened).unwrap().records, records);
        assert!(open(&bytes, &random_key()).is_err(), "another key must not decrypt the payload");
    }

    #[test]
    fn merge_keeps_the_newest_record_and_honours_deletions() {
        let mut mine = Records::new();
        mine.insert("setting:theme".into(), rec("2026-11-27T10:00:00.000Z", "pc-a", false, "dark".into()));
        mine.insert("account:x".into(), rec("2026-11-27T09:00:00.000Z", "pc-a", false, serde_json::json!({"name": "Work"})));
        mine.insert("setting:locale".into(), rec("2026-11-27T12:00:00.000Z", "pc-a", false, "nb".into()));

        let mut theirs = Records::new();
        theirs.insert("setting:theme".into(), rec("2026-11-27T11:00:00.000Z", "pc-b", false, "light".into()));
        theirs.insert("account:x".into(), rec("2026-11-27T09:30:00.000Z", "pc-b", true, serde_json::Value::Null));
        theirs.insert("setting:locale".into(), rec("2026-11-27T08:00:00.000Z", "pc-b", false, "en".into()));

        merge(&mut mine, &theirs);
        assert_eq!(mine["setting:theme"].value, "light", "the newer change wins");
        assert!(mine["account:x"].deleted, "a newer deletion removes the older record");
        assert_eq!(mine["setting:locale"].value, "nb", "an older change does not win");

        // An older copy of the account does not bring it back.
        let mut stale = Records::new();
        stale.insert("account:x".into(), rec("2026-11-27T09:00:00.000Z", "pc-c", false, serde_json::json!({"name": "Work"})));
        merge(&mut mine, &stale);
        assert!(mine["account:x"].deleted);
    }
}
