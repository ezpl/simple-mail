//! Sign-in with Google (OAuth 2.0 for installed apps: browser, loopback redirect, PKCE).
//! The refresh token is stored in the password fields behind TOKEN_PREFIX, encrypted like a password.
//! Client ID and secret: ~/.cortexist/mail/google-oauth-client.json (keys clientId and clientSecret) when
//! present, else the registration compiled in at build time.

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

/// Mail over IMAP and SMTP, the calendars over CalDAV and the contacts over CardDAV.
const SCOPES: &str = "https://mail.google.com/ https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/contacts";

/// Marks a password field that holds a Google refresh token.
pub const TOKEN_PREFIX: &str = "google-oauth:";

/// Stable phrase in the error for an expired or revoked sign-in; the
/// frontend offers to sign in again when it sees it.
pub const EXPIRED_MARKER: &str = "Google sign-in has expired";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientConfig {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}

pub(crate) fn client_config_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(std::path::PathBuf::from(home).join(".cortexist").join("mail").join("google-oauth-client.json"))
}

/// The registration compiled into this build, from GOOGLE_OAUTH_CLIENT_ID and GOOGLE_OAUTH_CLIENT_SECRET at build time.
fn built_in_client() -> Option<ClientConfig> {
    let id = option_env!("GOOGLE_OAUTH_CLIENT_ID").unwrap_or("").trim();
    if id.is_empty() {
        return None;
    }
    Some(ClientConfig { client_id: id.to_string(), client_secret: option_env!("GOOGLE_OAUTH_CLIENT_SECRET").unwrap_or("").trim().to_string() })
}

/// The data-folder file when present, else the built-in registration.
fn client_config() -> Result<ClientConfig> {
    let path = client_config_path().ok_or_else(|| anyhow!("No home folder to read the Google client from"))?;
    if !path.exists() {
        if let Some(cfg) = built_in_client() {
            return Ok(cfg);
        }
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("Sign-in with Google is not set up: {} is missing", path.display()))?;
    let cfg: ClientConfig = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid JSON with clientId and clientSecret", path.display()))?;
    if cfg.client_id.trim().is_empty() {
        bail!("Sign-in with Google is not set up: clientId in {} is empty", path.display());
    }
    Ok(cfg)
}

/// True when a Google client is configured, so the sign-in button can be offered.
pub fn is_configured() -> bool {
    client_config().is_ok()
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// PKCE S256 challenge for a verifier (RFC 7636 §4.2).
fn pkce_challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

fn random_token() -> String {
    let bytes: [u8; 32] = rand::random();
    b64url(&bytes)
}

/// The SASL XOAUTH2 initial response, before base64 (Google's XOAUTH2 protocol page).
pub fn xoauth2_response(user: &str, access_token: &str) -> String {
    format!("user={}\x01auth=Bearer {}\x01\x01", user, access_token)
}

#[derive(serde::Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    #[serde(default)]
    refresh_token: Option<String>,
}

/// The display name on the primary send-as address in Gmail's settings (covered by the mail scope);
/// empty when Gmail holds none or the request fails.
async fn gmail_display_name(access_token: &str) -> String {
    let Ok(client) = reqwest::Client::builder().user_agent(crate::identity::http_user_agent()).build() else { return String::new() };
    let Ok(resp) = client
        .get("https://gmail.googleapis.com/gmail/v1/users/me/settings/sendAs")
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return String::new();
    };
    let Ok(body) = resp.error_for_status().map(|r| r.json::<serde_json::Value>()) else { return String::new() };
    let Ok(body) = body.await else { return String::new() };
    body["sendAs"]
        .as_array()
        .and_then(|list| list.iter().find(|s| s["isPrimary"].as_bool() == Some(true)))
        .and_then(|s| s["displayName"].as_str())
        .map(|n| n.trim().to_string())
        .unwrap_or_default()
}

#[derive(serde::Deserialize)]
struct TokenError {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

async fn token_request(form: &[(&str, &str)]) -> Result<TokenResponse> {
    let resp = reqwest::Client::builder()
        .user_agent(crate::identity::http_user_agent())
        .build()?
        .post(TOKEN_ENDPOINT)
        .form(form)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .context("Google token request failed")?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if status.is_success() {
        return serde_json::from_str(&body).context("Google token response was not understood");
    }
    match serde_json::from_str::<TokenError>(&body) {
        Ok(e) if e.error == "invalid_grant" => bail!("{}: sign in to Google again ({})", EXPIRED_MARKER, e.error_description.unwrap_or(e.error)),
        Ok(e) => bail!("Google refused the token request: {} {}", e.error, e.error_description.unwrap_or_default()),
        Err(_) => bail!("Google token request returned {}", status),
    }
}

/// Run the browser sign-in; returns the value to store in the password fields and Gmail's display name.
pub async fn sign_in(login_hint: &str, open_browser: impl FnOnce(&str) -> Result<()>) -> Result<(String, String)> {
    let cfg = client_config()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.context("Could not open the sign-in listener")?;
    let redirect_uri = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let verifier = random_token();
    let state = random_token();

    let mut url = url::Url::parse(AUTH_ENDPOINT)?;
    url.query_pairs_mut()
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPES)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state);
    if !login_hint.trim().is_empty() {
        url.query_pairs_mut().append_pair("login_hint", login_hint.trim());
    }
    open_browser(url.as_str())?;

    let code = tokio::time::timeout(Duration::from_secs(300), receive_code(&listener, &state))
        .await
        .map_err(|_| anyhow!("Sign-in with Google was not completed within five minutes"))??;

    let tokens = token_request(&[
        ("client_id", cfg.client_id.as_str()),
        ("client_secret", cfg.client_secret.as_str()),
        ("code", code.as_str()),
        ("code_verifier", verifier.as_str()),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri.as_str()),
    ])
    .await?;
    let refresh = tokens.refresh_token.ok_or_else(|| anyhow!("Google returned no refresh token"))?;
    cache_access_token(&refresh, &tokens.access_token, tokens.expires_in);
    let name = gmail_display_name(&tokens.access_token).await;
    Ok((format!("{}{}", TOKEN_PREFIX, refresh), name))
}

/// Wait for Google's redirect, answer the browser, and return the code.
async fn receive_code(listener: &tokio::net::TcpListener, expected_state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let Some(target) = request.lines().next().and_then(|l| l.split_whitespace().nth(1)) else { continue };
        let Some(outcome) = parse_redirect(target, expected_state) else {
            // A favicon or other stray request: not the redirect.
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        };
        let page = match &outcome {
            Ok(_) => "Signed in. Return to Simple Mail; this tab can be closed.",
            Err(_) => "Sign-in did not complete. Return to Simple Mail.",
        };
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            page.len(), page
        );
        let _ = stream.write_all(reply.as_bytes()).await;
        return outcome;
    }
}

/// Read code and state from the redirect's request target. None when the
/// request is not a redirect at all.
fn parse_redirect(target: &str, expected_state: &str) -> Option<Result<String>> {
    let url = url::Url::parse(&format!("http://127.0.0.1{}", target)).ok()?;
    let pairs: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if let Some(err) = pairs.get("error") {
        return Some(Err(anyhow!("Google sign-in was refused: {}", err)));
    }
    let code = pairs.get("code")?;
    if pairs.get("state").map(String::as_str) != Some(expected_state) {
        return Some(Err(anyhow!("Google sign-in answered with a different state; try again")));
    }
    Some(Ok(code.clone()))
}

static ACCESS_TOKENS: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);

fn cache_access_token(refresh: &str, access: &str, expires_in: u64) {
    // A minute of margin so a token never expires mid-connection.
    let until = Instant::now() + Duration::from_secs(expires_in.saturating_sub(60));
    let mut guard = ACCESS_TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(refresh.to_string(), (access.to_string(), until));
}

/// A valid access token for a stored password value that carries [`TOKEN_PREFIX`].
async fn access_token(stored: &str) -> Result<String> {
    let refresh = stored.strip_prefix(TOKEN_PREFIX).ok_or_else(|| anyhow!("Not a Google sign-in"))?;
    {
        let guard = ACCESS_TOKENS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((token, until)) = guard.as_ref().and_then(|m| m.get(refresh)) {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
    }
    let cfg = client_config()?;
    let tokens = token_request(&[
        ("client_id", cfg.client_id.as_str()),
        ("client_secret", cfg.client_secret.as_str()),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
    ])
    .await?;
    cache_access_token(refresh, &tokens.access_token, tokens.expires_in);
    Ok(tokens.access_token)
}

/// Google's mail, calendar and contacts hosts: the only ones a Google token goes to.
pub fn is_google_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    host == "apidata.googleusercontent.com"
        || ["gmail.com", "googlemail.com", "google.com", "googleapis.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// A valid access token for a stored Google sign-in, for a connection to `host`.
pub async fn access_token_for(host: &str, stored: &str) -> Result<String> {
    if !is_google_host(host) {
        bail!("The Google sign-in is sent only to Google's servers, not to {}; enter the password for this server", host.trim());
    }
    access_token(stored).await
}

/// The Authorization header for a DAV request to `url`: a Google bearer token (HTTPS to Google only) or Basic.
pub async fn dav_authorisation(url: &str, username: &str, password: &str) -> Result<String> {
    if password.starts_with(TOKEN_PREFIX) {
        let parsed = url::Url::parse(url).with_context(|| format!("Not a valid server address: {}", url))?;
        if parsed.scheme() != "https" {
            bail!("The Google sign-in is sent only over HTTPS, not to {}", url);
        }
        return Ok(format!("Bearer {}", access_token_for(parsed.host_str().unwrap_or(""), password).await?));
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", username, password));
    Ok(format!("Basic {}", encoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7636 appendix B: a wrong challenge makes Google refuse every sign-in.
    #[test]
    fn pkce_challenge_matches_rfc_7636() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    /// The listener must take the code only with the state it sent.
    #[test]
    fn redirect_needs_matching_state() {
        assert_eq!(parse_redirect("/?state=s1&code=abc", "s1").unwrap().unwrap(), "abc");
        assert!(parse_redirect("/?state=other&code=abc", "s1").unwrap().is_err());
        assert!(parse_redirect("/?error=access_denied&state=s1", "s1").unwrap().is_err());
        assert!(parse_redirect("/favicon.ico", "s1").is_none());
    }

    /// Google's own example on its XOAUTH2 protocol page; a different string
    /// makes every IMAP sign-in fail.
    #[test]
    fn xoauth2_matches_google_example() {
        let raw = xoauth2_response("someuser@example.com", "ya29.vF9dft4qmTc2Nvb3RlckBhdHRhdmlzdGEuY29tCg");
        assert_eq!(
            base64::engine::general_purpose::STANDARD.encode(raw),
            "dXNlcj1zb21ldXNlckBleGFtcGxlLmNvbQFhdXRoPUJlYXJlciB5YTI5LnZGOWRmdDRxbVRjMk52YjNSbGNrQmhkSFJoZG1semRHRXVZMjl0Q2cBAQ=="
        );
    }

    /// The browser's redirect over a real loopback socket: a stray request is
    /// skipped, the redirect's code is returned and the browser gets a page.
    #[tokio::test]
    async fn loopback_receives_code() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let browser = tokio::spawn(async move {
            let mut replies = Vec::new();
            for path in ["/favicon.ico", "/?state=s1&code=c0de"] {
                let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
                s.write_all(format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", path).as_bytes()).await.unwrap();
                let mut reply = String::new();
                s.read_to_string(&mut reply).await.unwrap();
                replies.push(reply);
            }
            replies
        });
        assert_eq!(receive_code(&listener, "s1").await.unwrap(), "c0de");
        let replies = browser.await.unwrap();
        assert!(replies[0].starts_with("HTTP/1.1 404"));
        assert!(replies[1].starts_with("HTTP/1.1 200") && replies[1].contains("Signed in"));
    }
}
