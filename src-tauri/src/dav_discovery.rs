//! Finds a server's calendar and contacts addresses from the server address and one login (RFC 6764):
//! /.well-known/caldav and /.well-known/carddav, then current-user-principal, then the home sets.
//!
//! Only the host typed is contacted: a redirect or a returned address elsewhere than that host or one of its
//! subdomains is not followed, nor one over http unless the address typed was http. Redirects are followed by
//! hand, because an HTTP client turns a redirected PROPFIND into a GET.

use crate::caldav_client::{parse_single_href_prop, resolve_url};
use serde::Serialize;
use url::Url;

/// What the search found for one service: `status` is "found", "notFound" or "signInFailed".
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub status: &'static str,
    pub url: String,
}

#[derive(Serialize, Debug)]
pub struct Discovery {
    pub calendar: Found,
    pub contacts: Found,
}

/// One PROPFIND answer: status, Location header, body.
pub struct Reply {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
}

#[allow(async_fn_in_trait)]
pub trait Transport {
    /// One PROPFIND without following redirects; Err when the server cannot be reached.
    async fn propfind(&self, url: &str, depth: &str, body: &str) -> Result<Reply, String>;
}

#[derive(Clone, Copy)]
enum Service {
    Calendar,
    Contacts,
}

impl Service {
    fn well_known(self) -> &'static str {
        match self {
            Service::Calendar => ".well-known/caldav",
            Service::Contacts => ".well-known/carddav",
        }
    }
    fn home_prop(self) -> &'static str {
        match self {
            Service::Calendar => "calendar-home-set",
            Service::Contacts => "addressbook-home-set",
        }
    }
    fn home_body(self) -> &'static str {
        match self {
            Service::Calendar => r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#,
            Service::Contacts => r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:prop><card:addressbook-home-set/></d:prop></d:propfind>"#,
        }
    }
}

const PRINCIPAL_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;

/// The typed address as a URL: https when no scheme is given; only http and https.
pub fn parse_server(typed: &str) -> Result<Url, String> {
    let typed = typed.trim();
    let with_scheme = if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") };
    let url = Url::parse(&with_scheme).map_err(|_| format!("\"{typed}\" is not a server address."))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(format!("\"{typed}\" is not a server address."));
    }
    Ok(url)
}

/// The addresses discovery may contact: the typed host or a subdomain, over https (or http when typed so).
struct Scope {
    host: String,
    allow_http: bool,
}

impl Scope {
    fn allows(&self, url: &Url) -> bool {
        let scheme_ok = url.scheme() == "https" || (self.allow_http && url.scheme() == "http");
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        scheme_ok && (host == self.host || host.ends_with(&format!(".{}", self.host)))
    }
}

enum Failure {
    NotFound,
    SignInFailed,
}

/// A PROPFIND that follows up to five redirects inside the scope; returns the final address and answer.
async fn propfind_following<T: Transport>(t: &T, scope: &Scope, mut url: Url, depth: &str, body: &str) -> Result<(Url, Reply), Failure> {
    for _ in 0..5 {
        let reply = t.propfind(url.as_str(), depth, body).await.map_err(|_| Failure::NotFound)?;
        if (300..400).contains(&reply.status) {
            let next = reply.location.as_deref().and_then(|l| url.join(l).ok()).ok_or(Failure::NotFound)?;
            if !scope.allows(&next) {
                log::warn!("DAV discovery: not following a redirect from {url} to {next}");
                return Err(Failure::NotFound);
            }
            url = next;
            continue;
        }
        if reply.status == 401 || reply.status == 403 {
            return Err(Failure::SignInFailed);
        }
        return Ok((url, reply));
    }
    Err(Failure::NotFound)
}

/// A property's href from a 207 answer, resolved and inside the scope.
fn href_in(scope: &Scope, at: &Url, reply: &Reply, prop: &str) -> Option<Url> {
    if reply.status != 207 {
        return None;
    }
    let href = parse_single_href_prop(&reply.body, prop)?;
    let url = Url::parse(&resolve_url(at.as_str(), &href)).ok()?;
    scope.allows(&url).then_some(url)
}

async fn find<T: Transport>(t: &T, server: &Url, service: Service) -> Found {
    let scope = Scope { host: server.host_str().unwrap_or("").to_ascii_lowercase(), allow_http: server.scheme() == "http" };
    let mut base = server.clone();
    if !base.path().ends_with('/') {
        base.set_path(&format!("{}/", base.path()));
    }
    // The well-known address at the host, then the address typed, then Nextcloud's own DAV root under it.
    let mut candidates: Vec<Url> = Vec::new();
    for c in [server.join(&format!("/{}", service.well_known())), Ok(base.clone()), base.join("remote.php/dav/")].into_iter().flatten() {
        if !candidates.contains(&c) {
            candidates.push(c);
        }
    }
    let mut sign_in_failed = false;
    for candidate in candidates {
        let (at, reply) = match propfind_following(t, &scope, candidate, "0", PRINCIPAL_BODY).await {
            Ok(found) => found,
            Err(Failure::SignInFailed) => { sign_in_failed = true; continue; }
            Err(Failure::NotFound) => continue,
        };
        let Some(principal) = href_in(&scope, &at, &reply, "current-user-principal") else { continue };
        match propfind_following(t, &scope, principal, "0", service.home_body()).await {
            Ok((at, reply)) => {
                if let Some(home) = href_in(&scope, &at, &reply, service.home_prop()) {
                    return Found { status: "found", url: home.to_string() };
                }
            }
            Err(Failure::SignInFailed) => sign_in_failed = true,
            Err(Failure::NotFound) => {}
        }
    }
    Found { status: if sign_in_failed { "signInFailed" } else { "notFound" }, url: String::new() }
}

/// Finds the calendar and the contacts address of the server at `server`.
pub async fn discover<T: Transport>(t: &T, server: &Url) -> Discovery {
    Discovery { calendar: find(t, server, Service::Calendar).await, contacts: find(t, server, Service::Contacts).await }
}

/// The network transport: one login header, no automatic redirects.
pub struct Http {
    client: reqwest::Client,
    auth: String,
}

impl Http {
    pub fn new(auth: String) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(crate::identity::http_user_agent())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Http { client, auth })
    }
}

impl Transport for Http {
    async fn propfind(&self, url: &str, depth: &str, body: &str) -> Result<Reply, String> {
        let r = self
            .client
            .request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), url)
            .header("Authorization", &self.auth)
            .header("Depth", depth)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        let location = r.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).map(str::to_string);
        Ok(Reply { status, location, body: r.text().await.unwrap_or_default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Canned answers by address; anything else is a 404. Records every address asked.
    struct Canned {
        replies: HashMap<&'static str, (u16, Option<&'static str>, &'static str)>,
        asked: RefCell<Vec<String>>,
    }

    impl Transport for Canned {
        async fn propfind(&self, url: &str, _depth: &str, _body: &str) -> Result<Reply, String> {
            self.asked.borrow_mut().push(url.to_string());
            let (status, location, body) = self.replies.get(url).copied().unwrap_or((404, None, ""));
            Ok(Reply { status, location: location.map(str::to_string), body: body.to_string() })
        }
    }

    const PRINCIPAL: &str = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/x/</d:href><d:propstat><d:prop><d:current-user-principal><d:href>PRINCIPAL</d:href></d:current-user-principal></d:prop></d:propstat></d:response></d:multistatus>"#;

    fn homes(calendars: &str, contacts: &str) -> String {
        format!(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav"><d:response><d:href>/p/</d:href><d:propstat><d:prop><c:calendar-home-set><d:href>{calendars}</d:href></c:calendar-home-set><card:addressbook-home-set><d:href>{contacts}</d:href></card:addressbook-home-set></d:prop></d:propstat></d:response></d:multistatus>"#
        )
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    fn run(server: &str, replies: Vec<(&'static str, (u16, Option<&'static str>, &'static str))>) -> (Discovery, Vec<String>) {
        let t = Canned { replies: replies.into_iter().collect(), asked: RefCell::new(Vec::new()) };
        let found = futures::executor::block_on(discover(&t, &parse_server(server).unwrap()));
        (found, t.asked.into_inner())
    }

    #[test]
    fn nextcloud_at_the_host_root_through_well_known() {
        let principal = leak(PRINCIPAL.replace("PRINCIPAL", "/remote.php/dav/principals/users/espen/"));
        let home = leak(homes("/remote.php/dav/calendars/espen/", "/remote.php/dav/addressbooks/users/espen/"));
        let (found, _) = run("cloud.example.org", vec![
            ("https://cloud.example.org/.well-known/caldav", (301, Some("/remote.php/dav/"), "")),
            ("https://cloud.example.org/.well-known/carddav", (301, Some("https://cloud.example.org/remote.php/dav/"), "")),
            ("https://cloud.example.org/remote.php/dav/", (207, None, principal)),
            ("https://cloud.example.org/remote.php/dav/principals/users/espen/", (207, None, home)),
        ]);
        assert_eq!(found.calendar, Found { status: "found", url: "https://cloud.example.org/remote.php/dav/calendars/espen/".into() });
        assert_eq!(found.contacts, Found { status: "found", url: "https://cloud.example.org/remote.php/dav/addressbooks/users/espen/".into() });
    }

    #[test]
    fn nextcloud_in_a_subfolder_without_well_known() {
        let principal = leak(PRINCIPAL.replace("PRINCIPAL", "/nextcloud/remote.php/dav/principals/users/espen/"));
        let home = leak(homes("/nextcloud/remote.php/dav/calendars/espen/", "/nextcloud/remote.php/dav/addressbooks/users/espen/"));
        let (found, _) = run("https://example.org/nextcloud", vec![
            ("https://example.org/nextcloud/", (302, Some("/nextcloud/login"), "")),
            ("https://example.org/nextcloud/login", (200, None, "<html></html>")),
            ("https://example.org/nextcloud/remote.php/dav/", (207, None, principal)),
            ("https://example.org/nextcloud/remote.php/dav/principals/users/espen/", (207, None, home)),
        ]);
        assert_eq!(found.calendar.url, "https://example.org/nextcloud/remote.php/dav/calendars/espen/");
        assert_eq!(found.contacts.url, "https://example.org/nextcloud/remote.php/dav/addressbooks/users/espen/");
    }

    #[test]
    fn no_redirect_to_another_host_or_to_http() {
        let (found, asked) = run("example.org", vec![
            ("https://example.org/.well-known/caldav", (301, Some("https://elsewhere.example/dav/"), "")),
            ("https://example.org/.well-known/carddav", (301, Some("http://example.org/dav/"), "")),
        ]);
        assert_eq!(found.calendar.status, "notFound");
        assert_eq!(found.contacts.status, "notFound");
        assert!(asked.iter().all(|u| u.starts_with("https://example.org/")), "asked {asked:?}");
    }

    #[test]
    fn a_refused_login_is_reported() {
        let (found, _) = run("example.org", vec![
            ("https://example.org/.well-known/caldav", (401, None, "")),
            ("https://example.org/.well-known/carddav", (401, None, "")),
        ]);
        assert_eq!(found.calendar.status, "signInFailed");
        assert_eq!(found.contacts.status, "signInFailed");
    }
}
