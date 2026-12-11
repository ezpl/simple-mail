//! Client identity strings sent to mail / DAV servers.
//!
//! One place to bump product name, vendor, or support URL. Version is read
//! from Cargo.toml at compile time so `cargo set-version` flows through.

pub const PRODUCT_NAME: &str = "Simple Mail";
pub const PRODUCT_TOKEN: &str = "SimpleMail";
pub const BUNDLE_ID: &str = "xyz.z00z.simple-mail";
pub const VENDOR: &str = "Espen Laget";
pub const SUPPORT_URL: &str = "https://github.com/ezpl/simple-mail";

pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `SimpleMail/0.8.2 (+https://github.com/ezpl/simple-mail; xyz.z00z.simple-mail)`
pub fn http_user_agent() -> String {
    format!("{}/{} (+{}; {})", PRODUCT_TOKEN, version(), SUPPORT_URL, BUNDLE_ID)
}

/// `Simple Mail 0.8.2` — for outgoing mail's User-Agent: header.
pub fn mail_user_agent() -> String {
    format!("{} {}", PRODUCT_NAME, version())
}

/// Key/value pairs for IMAP ID (RFC 2971). Strings only; server echoes back.
pub fn imap_id_fields() -> Vec<(&'static str, String)> {
    vec![
        ("name",        PRODUCT_NAME.to_string()),
        ("version",     version().to_string()),
        ("vendor",      VENDOR.to_string()),
        ("support-url", SUPPORT_URL.to_string()),
        ("os",          std::env::consts::OS.to_string()),
    ]
}
