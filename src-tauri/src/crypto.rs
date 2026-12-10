//! crypto.rs — AES-256-GCM encryption for stored passwords.
//!
//! The master key is stored in the OS credential store (Windows Credential Manager,
//! macOS Keychain, Linux Secret Service) via the `keyring` crate.
//! Each encrypted value is stored as base64( nonce[12] || ciphertext || tag[16] ).

use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use aes_gcm::aead::Aead;
use base64::Engine;
use rand::RngExt;
use std::sync::Mutex;

/// The credential-store service; a separate instance (SIMPLE_MAIL_DATA_DIR) keeps its keys apart from the real ones.
fn service_name() -> String {
    match crate::separate_data_dir() {
        Some(dir) => format!("cortexist-mail:{}", dir.display()),
        None => "cortexist-mail".to_string(),
    }
}
const KEY_ENTRY: &str = "master-encryption-key";

/// Cached master key (loaded once per process).
static MASTER_KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);

/// Explain a keyring failure in terms of what the user can do about it.
///
/// Worth the words because this is the one failure that reaches ordinary users.
/// A Linux desktop with no Secret Service provider — minimal WM setups, headless
/// sessions, containers — fails one of two ways, and the underlying text for
/// both is opaque D-Bus wording that reads like a bug in this app:
///
/// * nothing implements `org.freedesktop.secrets` ⇒ *"The name is not activatable"*
/// * a provider is running but has no unlocked default keyring ⇒ *"no result found"*
///
/// The second is the sharper trap: the store answers, so this is **not** a
/// `NoEntry`, and the first-run branch below never gets to create a key.
fn keyring_unavailable(e: &keyring::Error) -> String {
    format!(
        "could not reach the OS credential store ({e}). \
         Mail passwords are encrypted with a key kept there, so they cannot be \
         saved without it. On Linux, install and run a Secret Service provider \
         (for example gnome-keyring), and make sure a login keyring exists and \
         is unlocked."
    )
}

/// Get or create the 256-bit master key from the OS keyring.
fn get_master_key() -> Result<[u8; 32], String> {
    let mut guard = MASTER_KEY.lock().map_err(|e| format!("lock error: {e}"))?;
    if let Some(key) = *guard {
        return Ok(key);
    }

    let entry = keyring::Entry::new(&service_name(), KEY_ENTRY)
        .map_err(|e| keyring_unavailable(&e))?;

    let key = match entry.get_password() {
        Ok(b64_key) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&b64_key)
                .map_err(|e| format!("failed to decode master key: {e}"))?;
            if bytes.len() != 32 {
                return Err(format!("stored master key has wrong length: {}", bytes.len()));
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            key
        }
        Err(keyring::Error::NoEntry) => {
            // First run: generate a new key
            let mut key = [0u8; 32];
            rand::rng().fill(&mut key);
            let b64 = base64::engine::general_purpose::STANDARD.encode(&key);
            entry.set_password(&b64)
                .map_err(|e| keyring_unavailable(&e))?;
            key
        }
        Err(e) => return Err(keyring_unavailable(&e)),
    };

    *guard = Some(key);
    Ok(key)
}

/// Encrypt a plaintext password. Returns base64( nonce || ciphertext+tag ).
pub fn encrypt_password(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let key = get_master_key()?;
    let cipher = Aes256Gcm::new(&key.into());

    let mut nonce_bytes = [0u8; 12];
    rand::rng().fill(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("encryption failed: {e}"))?;

    // nonce (12) + ciphertext + tag (16)
    let mut blob = Vec::with_capacity(12 + ciphertext.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ciphertext);

    Ok(base64::engine::general_purpose::STANDARD.encode(&blob))
}

/// Decrypt a base64-encoded blob back to plaintext.
pub fn decrypt_password(encoded: &str) -> Result<String, String> {
    if encoded.is_empty() {
        return Ok(String::new());
    }
    let key = get_master_key()?;
    let cipher = Aes256Gcm::new(&key.into());

    let blob = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| format!("base64 decode failed: {e}"))?;

    if blob.len() < 12 + 16 {
        return Err("encrypted blob too short".into());
    }

    let nonce = Nonce::from_slice(&blob[..12]);
    let ciphertext = &blob[12..];

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| "decryption failed — wrong key or corrupted data".to_string())?;

    String::from_utf8(plaintext).map_err(|e| format!("decrypted data is not valid UTF-8: {e}"))
}

/// Check if a string looks like it's already encrypted (valid base64 of sufficient length).
/// Plaintext passwords typically don't produce valid base64 of 40+ chars with correct structure.
pub fn is_encrypted(value: &str) -> bool {
    if value.is_empty() {
        return true; // empty is "encrypted" (no-op)
    }
    // Minimum: 12 (nonce) + 1 (data) + 16 (tag) = 29 bytes → ~40 base64 chars
    if value.len() < 40 {
        return false;
    }
    // Must be valid base64 that decodes to at least 28 bytes
    match base64::engine::general_purpose::STANDARD.decode(value) {
        Ok(blob) => blob.len() >= 28,
        Err(_) => false,
    }
}

/// Encrypt a password only if it isn't already encrypted.
/// Used during migration to avoid double-encrypting.
pub fn encrypt_if_plaintext(value: &str) -> Result<String, String> {
    if value.is_empty() || is_encrypted(value) {
        return Ok(value.to_string());
    }
    encrypt_password(value)
}

fn named_entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(&service_name(), name).map_err(|e| keyring_unavailable(&e))
}

/// Keep a 256-bit key in the OS credential store under its own entry.
pub fn store_named_key(name: &str, key: &[u8; 32]) -> Result<(), String> {
    named_entry(name)?
        .set_password(&base64::engine::general_purpose::STANDARD.encode(key))
        .map_err(|e| keyring_unavailable(&e))
}

pub fn load_named_key(name: &str) -> Result<Option<[u8; 32]>, String> {
    match named_entry(name)?.get_password() {
        Ok(b64) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&b64)
                .map_err(|e| format!("failed to decode stored key: {e}"))?;
            Ok(Some(bytes.try_into().map_err(|_| "stored key has wrong length".to_string())?))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(keyring_unavailable(&e)),
    }
}

pub fn delete_named_key(name: &str) {
    if let Ok(entry) = named_entry(name) {
        entry.delete_credential().ok();
    }
}
