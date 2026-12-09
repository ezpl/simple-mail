//! Separate windows for a message, an .eml file or a new message, and the mailto: and .eml
//! arguments Windows hands the app once it is registered as a mail client.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, Window};

/// What each open window was asked to show, until its page takes it.
#[derive(Default)]
pub struct MailWindowRequests(Mutex<HashMap<String, serde_json::Value>>);

#[tauri::command]
pub async fn open_mail_window(app: AppHandle, requests: State<'_, MailWindowRequests>, request: serde_json::Value) -> Result<(), String> {
    let label = format!("mail-{}", uuid::Uuid::new_v4().simple());
    requests.0.lock().map_err(|e| e.to_string())?.insert(label.clone(), request);
    WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("window".into()))
        .title("Mail")
        .inner_size(900.0, 760.0)
        .min_inner_size(480.0, 400.0)
        // Ctrl with + / - / wheel is the app's own message-text and window zoom (src/lib/zoom.svelte.ts).
        .zoom_hotkeys_enabled(false)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The calling window's request; a second call returns nothing.
#[tauri::command]
pub fn take_mail_window_request(window: Window, requests: State<'_, MailWindowRequests>) -> Option<serde_json::Value> {
    requests.0.lock().ok()?.remove(window.label())
}

/// The mailto: link or .eml file named on the command line at start, if any.
#[tauri::command]
pub fn launch_mail_arg() -> Option<String> {
    mail_arg(std::env::args().skip(1))
}

/// The first argument that is a mailto: link or names an existing .eml file.
pub fn mail_arg(args: impl Iterator<Item = String>) -> Option<String> {
    args.into_iter().find(|a| {
        let lower = a.to_lowercase();
        lower.starts_with("mailto:") || (lower.ends_with(".eml") && std::path::Path::new(a).is_file())
    })
}

/// A second launch with a mailto: link or an .eml file brings the main window forward and opens it.
pub fn open_mail_arg(app: &AppHandle, args: Vec<String>) {
    if let Some(arg) = mail_arg(args.into_iter()) {
        let _ = tauri::Emitter::emit_to(app, "main", "mail:open-arg", arg);
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_focus();
        }
    }
}

#[derive(Serialize)]
pub struct EmlAddress {
    name: String,
    email: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmlMessage {
    from: EmlAddress,
    to: Vec<EmlAddress>,
    cc: Vec<EmlAddress>,
    subject: String,
    date: String,
    body: String,
    preview: String,
    message_id: String,
}

#[tauri::command]
pub fn read_eml_file(path: String) -> Result<EmlMessage, String> {
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&bytes);
    let msg = mail_parser::MessageParser::default().parse(bytes.as_slice()).ok_or("Not an e-mail message")?;
    let addr = |a: &mail_parser::Addr<'_>| EmlAddress {
        name: a.name().map(|n| n.trim().to_string()).unwrap_or_default(),
        email: a.address().map(|e| e.trim().to_string()).unwrap_or_default(),
    };
    let list = |a: Option<&mail_parser::Address<'_>>| a.map(|a| a.iter().map(addr).collect()).unwrap_or_default();
    Ok(EmlMessage {
        from: msg.from().and_then(|a| a.first()).map(addr).unwrap_or(EmlAddress { name: String::new(), email: String::new() }),
        to: list(msg.to()),
        cc: list(msg.cc()),
        subject: msg.subject().map(|s| s.trim().to_string()).unwrap_or_default(),
        date: msg.date().map(|d| d.to_rfc3339()).unwrap_or_default(),
        body: crate::imap_client::extract_html_body(&raw),
        preview: crate::imap_client::extract_preview(&raw),
        message_id: msg.message_id().map(|m| format!("<{m}>")).unwrap_or_default(),
    })
}
