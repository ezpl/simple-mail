//! caldav_client.rs — CalDAV sync engine.
//!
//! Design goals:
//!   • Discover calendars via PROPFIND on the principal URL
//!   • Use ctag (collection tag) to detect if anything changed
//!   • Use etag per resource for fine-grained delta sync
//!   • Parse iCalendar (VEVENT) into our CalendarEvent model
//!   • Efficient: skip unchanged collections, only fetch modified resources

use anyhow::{Result, Context, bail};
use quick_xml::events::Event as XmlEvent;
use quick_xml::reader::Reader;
use reqwest::Client;
use serde::Serialize;

// ── Public types ────────────────────────────────────────

/// A discovered CalDAV calendar collection.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    pub url: String,
    pub display_name: String,
    pub color: String,
    pub ctag: String,
    /// supported-calendar-component-set, such as VEVENT and VTODO; empty when the server does not say.
    pub components: Vec<String>,
    /// The server grants privileges on it, but not both writing and adding.
    pub read_only: bool,
}

impl CalendarInfo {
    /// A collection that names no component set is taken to hold anything.
    pub fn holds(&self, component: &str) -> bool {
        self.components.is_empty() || self.components.iter().any(|c| c.eq_ignore_ascii_case(component))
    }
}

/// A parsed calendar event from an iCalendar resource.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedEvent {
    pub uid: String,
    pub summary: String,
    pub dtstart: String,
    pub dtend: String,
    pub location: Option<String>,
    pub description: Option<String>,
    pub is_all_day: bool,
    pub organizer: Option<(String, String)>, // (name, email) of the account owner
    /// (name, email, role "required"/"optional", PARTSTAT such as "ACCEPTED" or "NEEDS-ACTION")
    pub attendees: Vec<(String, String, String, String)>,
    pub rrule: Option<String>,
    pub exdates: Option<Vec<String>>,  // exception dates, e.g. ["2026-04-15"]
    pub alert_minutes: Option<i32>,
    /// TZID the start time was written in, kept only so the UI can name the
    /// organiser's zone. `dtstart`/`dtend` are already resolved to UTC.
    pub source_tzid: Option<String>,
    /// RECURRENCE-ID: set on a VEVENT that changes one occurrence of a series.
    pub recurrence_id: Option<String>,
    /// SEQUENCE: the version of the meeting, raised by the organiser on each significant change.
    pub sequence: u32,
    /// DTSTAMP in UTC, which orders two copies of one SEQUENCE.
    pub dtstamp: Option<String>,
    pub resource_url: String,
    pub etag: String,
    /// On a series: the occurrences the file changes (RECURRENCE-ID), as JSON for the calendar to show.
    pub changed: Option<String>,
}

// ── HTTP helpers ────────────────────────────────────────

/// Whether two URLs share scheme, host and port; credentials are only sent where they do.
pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    match (reqwest::Url::parse(a), reqwest::Url::parse(b)) {
        (Ok(a), Ok(b)) => a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default(),
        _ => false,
    }
}

/// A server that stops answering fails the request instead of holding the sync forever; the read
/// timeout restarts with every chunk, so a large, slow REPORT still completes.
pub(crate) const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
pub(crate) const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

pub(crate) fn build_client() -> Result<Client> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .danger_accept_invalid_certs(false)
        .user_agent(crate::identity::http_user_agent())
        .build()
        .context("Failed to build HTTP client")
}

// ── Calendar discovery ──────────────────────────────────

/// Deduplicate calendars that are one calendar reached through two paths.
///
/// Some providers (Open-Xchange) expose each calendar through a native store and a CalDAV proxy, under
/// one display name. Two same-named collections are one calendar only when they hold the same event
/// UIDs; then the one that looks most active is kept. Same-named calendars with other content, or
/// whose content could not be read, are all kept.
async fn dedup_calendars_by_name(cals: Vec<CalendarInfo>, username: &str, password: &str) -> Vec<CalendarInfo> {
    let mut kept: Vec<CalendarInfo> = Vec::new();
    let mut uids: std::collections::HashMap<String, Option<std::collections::BTreeSet<String>>> = std::collections::HashMap::new();
    for cal in cals {
        let mut same = None;
        for (i, k) in kept.iter().enumerate() {
            if k.display_name.to_lowercase() != cal.display_name.to_lowercase() {
                continue;
            }
            for url in [&k.url, &cal.url] {
                if !uids.contains_key(url) {
                    uids.insert(url.clone(), collection_uids(url, username, password).await.ok());
                }
            }
            if matches!((&uids[&k.url], &uids[&cal.url]), (Some(x), Some(y)) if x == y) {
                same = Some(i);
                break;
            }
        }
        match same {
            Some(i) if ctag_activity_score(&cal.ctag) > ctag_activity_score(&kept[i].ctag) => {
                log::info!("CalDAV: \"{}\" at {} and {} hold the same events; keeping the second", cal.display_name, kept[i].url, cal.url);
                kept[i] = cal;
            }
            Some(i) => log::info!("CalDAV: \"{}\" at {} and {} hold the same events; keeping the first", cal.display_name, kept[i].url, cal.url),
            None => kept.push(cal),
        }
    }
    kept
}

/// The UIDs of every event in a collection, asking the server for the UID property only.
async fn collection_uids(collection_url: &str, username: &str, password: &str) -> Result<std::collections::BTreeSet<String>> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(collection_url, username, password).await?;
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <c:calendar-data><c:comp name="VCALENDAR"><c:comp name="VEVENT"><c:prop name="UID"/></c:comp></c:comp></c:calendar-data>
  </d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter>
</c:calendar-query>"#;
    let response = client
        .request(reqwest::Method::from_bytes(b"REPORT").unwrap(), collection_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body)
        .send()
        .await
        .context("CalDAV REPORT failed")?;
    if !response.status().is_success() {
        bail!("CalDAV REPORT returned status {}", response.status());
    }
    Ok(parse_multiget_raw(&response.text().await?, collection_url)?
        .iter()
        .flat_map(|(_, _, data)| data.lines().filter_map(|l| l.trim_end().strip_prefix("UID:").map(str::to_string)).collect::<Vec<_>>())
        .collect())
}

/// Score a ctag to estimate collection activity.  Higher = more likely to be
/// the "real" collection.
fn ctag_activity_score(ctag: &str) -> u8 {
    if ctag.is_empty() { return 0; }
    // A ctag like "53-1745339646826" (timestamp suffix != 0) means there are
    // real changes. A ctag ending in "-0" typically means empty / never written.
    if let Some(suffix) = ctag.rsplit('-').next() {
        if suffix == "0" { return 1; }
    }
    2
}

/// Discover CalDAV calendars using the RFC 6764 / RFC 4791 four-step flow:
/// 1. HEAD /.well-known/caldav  → follow redirect to find the context path
/// 2. PROPFIND Depth:0          → current-user-principal
/// 3. PROPFIND Depth:0          → calendar-home-set
/// 4. PROPFIND Depth:1          → list calendar collections
/// Returns (home_set_url, calendars, default_calendar_url).
/// The home-set URL is needed for MKCALENDAR.
/// The default_calendar_url (from RFC 6638 schedule-default-calendar-URL) identifies
/// the provider's default calendar independent of display name.
pub async fn discover_calendars(
    base_url: &str,
    username: &str,
    password: &str,
) -> Result<(String, Vec<CalendarInfo>, Option<String>)> {
    log::info!("CalDAV: discovering calendars at {}", base_url);

    let principal_url = find_caldav_principal(base_url, username, password).await?;
    log::info!("CalDAV: principal URL = {}", principal_url);

    let (home_url, default_cal_url) = find_calendar_home_set(&principal_url, username, password).await?;
    log::info!("CalDAV: calendar home set = {}", home_url);

    let raw_cals = list_calendar_collections(&home_url, username, password).await?;
    log::info!("CalDAV: found {} raw calendar(s)", raw_cals.len());
    for c in &raw_cals {
        log::info!("CalDAV:   \"{}\" url={} ctag={}", c.display_name, c.url, c.ctag);
    }

    // Deduplicate calendars with the same display name.
    // Some providers (e.g. Open-Xchange) expose each calendar through both a
    // native path and a CalDAV proxy, resulting in two collections with
    // identical display names.  We keep the one that looks most active.
    let raw_count = raw_cals.len();
    let cals = dedup_calendars_by_name(raw_cals, username, password).await;
    if cals.len() != raw_count {
        log::info!("CalDAV: after dedup: {} calendar(s)", cals.len());
    }

    Ok((home_url, cals, default_cal_url))
}

/// Locate the CalDAV principal URL for the authenticated user.
/// Tries /.well-known/caldav (following redirects) then the base URL itself.
async fn find_caldav_principal(base_url: &str, username: &str, password: &str) -> Result<String> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(base_url, username, password).await?;

    // HEAD /.well-known/caldav — reqwest follows 301/302 redirects and returns the final URL.
    let well_known = format!("{}/.well-known/caldav", base_url.trim_end_matches('/'));
    let context_url = match client.head(&well_known).header("Authorization", &auth).send().await {
        Ok(r) if same_origin(r.url().as_str(), base_url) => r.url().to_string(),
        _ => base_url.to_string(),
    };

    // PROPFIND Depth:0 for current-user-principal
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop><d:current-user-principal/></d:prop>
</d:propfind>"#;

    for candidate in &[context_url.as_str(), base_url] {
        let resp = client
            .request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), *candidate)
            .header("Authorization", &auth)
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body)
            .send()
            .await;

        if let Ok(r) = resp {
            let final_url = r.url().to_string();
            if r.status().as_u16() == 207 {
                let text = r.text().await.unwrap_or_default();
                if let Some(href) = parse_single_href_prop(&text, "current-user-principal") {
                    return Ok(resolve_url(&final_url, &href));
                }
                // 207 but no principal — the context_url itself is likely the principal
                return Ok(final_url);
            }
        }
    }

    // Fallback: use base URL as principal
    Ok(base_url.to_string())
}

/// Find the calendar-home-set href from a principal URL.
/// Returns (calendar_home_set_url, Option<default_calendar_url>).
async fn find_calendar_home_set(principal_url: &str, username: &str, password: &str) -> Result<(String, Option<String>)> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(principal_url, username, password).await?;

    // Fetch both calendar-home-set and schedule-default-calendar-URL in one PROPFIND.
    // schedule-default-calendar-URL (RFC 6638) is the most reliable way to
    // identify the provider's default calendar, independent of display name.
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <c:calendar-home-set/>
    <c:schedule-default-calendar-URL/>
  </d:prop>
</d:propfind>"#;

    let resp = client
        .request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), principal_url)
        .header("Authorization", &auth)
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body)
        .send()
        .await
        .context("CalDAV PROPFIND for calendar-home-set failed")?;

    let final_url = resp.url().to_string();
    let text = resp.text().await?;

    let home_url = if let Some(href) = parse_single_href_prop(&text, "calendar-home-set") {
        resolve_url(&final_url, &href)
    } else {
        principal_url.to_string()
    };

    let default_cal_url = parse_single_href_prop(&text, "schedule-default-calendar-URL")
        .map(|href| resolve_url(&final_url, &href));

    if let Some(ref url) = default_cal_url {
        log::info!("CalDAV: schedule-default-calendar-URL = {}", url);
    }

    Ok((home_url, default_cal_url))
}

/// List all calendar collections under a home-set URL (Depth:1 PROPFIND).
pub async fn list_calendar_collections(home_url: &str, username: &str, password: &str) -> Result<Vec<CalendarInfo>> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(home_url, username, password).await?;

    let propfind_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <cs:getctag/>
    <ic:calendar-color/>
    <c:supported-calendar-component-set/>
    <d:current-user-privilege-set/>
  </d:prop>
</d:propfind>"#;

    let response = client
        .request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), home_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(propfind_body)
        .send()
        .await
        .context("CalDAV PROPFIND calendar list failed")?;

    let status = response.status();
    if !status.is_success() && status.as_u16() != 207 {
        bail!("CalDAV PROPFIND returned status {}", status);
    }

    let body = response.text().await?;
    parse_calendar_propfind(&body, home_url)
}

/// Extract the first `<d:href>` value nested inside a named property.
/// Works for `current-user-principal`, `calendar-home-set`, `addressbook-home-set`, etc.
pub(crate) fn parse_single_href_prop(xml: &str, prop_name: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut in_target = false;
    let mut in_href = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(ref e)) | Ok(XmlEvent::Empty(ref e)) => {
                let local = local_name(e.name().as_ref());
                if local == prop_name { in_target = true; }
                else if in_target && local == "href" { in_href = true; }
            }
            Ok(XmlEvent::Text(ref e)) if in_href => {
                let text = e.unescape().unwrap_or_default().to_string();
                if !text.trim().is_empty() { return Some(text.trim().to_string()); }
            }
            Ok(XmlEvent::End(ref e)) => {
                let local = local_name(e.name().as_ref());
                if local == prop_name { in_target = false; }
                else if local == "href" { in_href = false; }
            }
            Ok(XmlEvent::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    None
}

/// Parse PROPFIND multistatus response to extract calendar collections.
fn parse_calendar_propfind(xml: &str, base_url: &str) -> Result<Vec<CalendarInfo>> {
    let mut calendars = Vec::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut in_response = false;
    let mut in_prop = false;
    let mut current_href = String::new();
    let mut current_name = String::new();
    let mut current_ctag = String::new();
    let mut current_color = String::new();
    let mut current_components: Vec<String> = Vec::new();
    let mut is_calendar = false;
    let (mut has_privileges, mut can_write, mut can_bind) = (false, false, false);
    let mut current_tag = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(ref e)) | Ok(XmlEvent::Empty(ref e)) => {
                let local = local_name(e.name().as_ref());
                current_tag = local.clone();

                match local.as_str() {
                    "response" => {
                        in_response = true;
                        current_href.clear();
                        current_name.clear();
                        current_ctag.clear();
                        current_color.clear();
                        current_components.clear();
                        is_calendar = false;
                        (has_privileges, can_write, can_bind) = (false, false, false);
                    }
                    "privilege" => has_privileges = true,
                    "all" | "write" if has_privileges => (can_write, can_bind) = (true, true),
                    "write-content" if has_privileges => can_write = true,
                    "bind" if has_privileges => can_bind = true,
                    "prop" => in_prop = true,
                    "calendar" if in_prop => is_calendar = true,
                    "comp" if in_prop => {
                        if let Some(name) = e.try_get_attribute("name").ok().flatten() {
                            current_components.push(String::from_utf8_lossy(&name.value).to_string());
                        }
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Text(ref e)) if in_response => {
                let text = e.unescape().unwrap_or_default().to_string();
                match current_tag.as_str() {
                    "href" => current_href = text,
                    "displayname" if in_prop => current_name = text,
                    "getctag" if in_prop => current_ctag = text,
                    "calendar-color" if in_prop => current_color = text,
                    _ => {}
                }
            }
            Ok(XmlEvent::End(ref e)) => {
                let local = local_name(e.name().as_ref());
                match local.as_str() {
                    "response" => {
                        if in_response && is_calendar && !current_href.is_empty() {
                            let url = resolve_url(base_url, &current_href);
                            let color = normalize_color(&current_color);
                            calendars.push(CalendarInfo {
                                url,
                                display_name: if current_name.is_empty() { "Calendar".to_string() } else { current_name.clone() },
                                color,
                                ctag: current_ctag.clone(),
                                components: current_components.clone(),
                                read_only: has_privileges && !(can_write && can_bind),
                            });
                        }
                        in_response = false;
                    }
                    "prop" => in_prop = false,
                    _ => {}
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(e) => {
                log::warn!("CalDAV XML parse error: {}", e);
                break;
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(calendars)
}

// ── Delta sync via ctag/etag ────────────────────────────

/// Sync a single calendar collection using ctag/etag delta strategy.
///
/// 1. Check if ctag changed (if not, skip entirely)
/// 2. REPORT to get all resource URLs + etags
/// 3. Compare with stored etags to find new/changed/deleted resources
/// 4. Fetch only changed/new iCalendar data
pub async fn sync_calendar(
    calendar_url: &str,
    username: &str,
    password: &str,
    known_etags: &[(String, String, String)],
    known_ctag: &str,
    current_ctag: &str,
) -> Result<(Vec<ParsedEvent>, Vec<ParsedEvent>, Vec<String>)> {
    // If ctag hasn't changed, no sync needed
    if known_ctag == current_ctag && !known_ctag.is_empty() {
        log::info!("CalDAV: calendar ctag unchanged ({}), skipping sync", known_ctag);
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }

    log::info!("CalDAV: syncing calendar {} (ctag {} -> {})", calendar_url, known_ctag, current_ctag);
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(calendar_url, username, password).await?;

    // Step 1: REPORT to get all etags
    let report_body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VEVENT"/>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#;

    let response = client
        .request(reqwest::Method::from_bytes(b"REPORT").unwrap(), calendar_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(report_body)
        .send()
        .await
        .context("CalDAV REPORT failed")?;

    // An error reply lists no events; read as the calendar's contents it would delete them all.
    if !response.status().is_success() {
        bail!("CalDAV REPORT returned status {}", response.status());
    }
    let body = response.text().await?;
    let server_etags = parse_etag_report(&body, calendar_url)?;

    // Step 2: Build known etag map from provided data
    let known_map: std::collections::HashMap<String, (String, String)> = known_etags
        .iter()
        .map(|(url, etag, eid)| (url.clone(), (etag.clone(), eid.clone())))
        .collect();

    let server_map: std::collections::HashMap<String, String> = server_etags
        .iter()
        .map(|(url, etag)| (url.clone(), etag.clone()))
        .collect();

    // Step 3: Determine new, changed, deleted
    let mut to_fetch: Vec<String> = Vec::new();
    let mut is_update: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (url, etag) in &server_etags {
        match known_map.get(url) {
            None => to_fetch.push(url.clone()), // New
            Some((old_etag, _)) if old_etag != etag => {
                to_fetch.push(url.clone()); // Changed
                is_update.insert(url.clone());
            }
            _ => {} // Unchanged
        }
    }

    let deleted: Vec<String> = known_map.keys()
        .filter(|url| !server_map.contains_key(*url))
        .cloned()
        .collect();

    // Step 4: Fetch changed/new resources via calendar-multiget
    let mut new_events = Vec::new();
    let mut updated_events = Vec::new();

    if !to_fetch.is_empty() {
        let events = fetch_events_multiget(calendar_url, username, password, &to_fetch).await?;
        for event in events {
            if is_update.contains(&event.resource_url) {
                updated_events.push(event);
            } else {
                new_events.push(event);
            }
        }
    }

    log::info!(
        "CalDAV: sync result — {} new, {} updated, {} deleted (fetched {})",
        new_events.len(), updated_events.len(), deleted.len(), to_fetch.len()
    );

    Ok((new_events, updated_events, deleted))
}

/// Fetch multiple events at once using calendar-multiget REPORT.
async fn fetch_events_multiget(
    calendar_url: &str,
    username: &str,
    password: &str,
    resource_urls: &[String],
) -> Result<Vec<ParsedEvent>> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(calendar_url, username, password).await?;

    let hrefs: String = resource_urls
        .iter()
        .map(|u| format!("<d:href>{}</d:href>", u))
        .collect::<Vec<_>>()
        .join("\n    ");

    let multiget_body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  {}
</c:calendar-multiget>"#,
        hrefs
    );

    let response = client
        .request(reqwest::Method::from_bytes(b"REPORT").unwrap(), calendar_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(multiget_body)
        .send()
        .await
        .context("CalDAV multiget failed")?;

    if !response.status().is_success() {
        bail!("CalDAV multiget returned status {}", response.status());
    }
    let body = response.text().await?;
    parse_multiget_response(&body, calendar_url)
}

// ── iCalendar parsing ───────────────────────────────────

/// Parse iCalendar data (VCALENDAR/VEVENT) into our event model: the first
/// event that is not a change to one occurrence, carrying the changes, else the first event.
fn parse_ical_event(ical_data: &str, resource_url: &str, etag: &str) -> Option<ParsedEvent> {
    let mut all = parse_ical_events(ical_data, resource_url, etag);
    let at = all.iter().position(|e| e.recurrence_id.is_none()).unwrap_or(0);
    if all.is_empty() {
        return None;
    }
    let mut event = all.swap_remove(at);
    if event.recurrence_id.is_none() {
        event.changed = changed_occurrences(&all, &event.uid);
    }
    Some(event)
}

/// The occurrences of series `uid` that other VEVENTs change: the original local date, and the changed
/// start, end, title and place, as JSON.
fn changed_occurrences(events: &[ParsedEvent], uid: &str) -> Option<String> {
    let list: Vec<serde_json::Value> = events
        .iter()
        .filter(|e| e.uid == uid)
        .filter_map(|e| {
            let rid = e.recurrence_id.as_deref()?;
            let date = if rid.ends_with('Z') {
                chrono::NaiveDateTime::parse_from_str(rid, "%Y-%m-%dT%H:%M:%SZ").ok()?.and_utc().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()
            } else {
                rid.get(..10)?.to_string()
            };
            Some(serde_json::json!({ "date": date, "start": e.dtstart, "end": e.dtend, "title": e.summary, "location": e.location }))
        })
        .collect();
    (!list.is_empty()).then(|| serde_json::Value::from(list).to_string())
}

/// Every VEVENT with a UID in the data, in file order. Unknown properties are
/// ignored; nothing is fetched (ATTACH and URL values stay unread text).
pub fn parse_ical_events(ical_data: &str, resource_url: &str, etag: &str) -> Vec<ParsedEvent> {
    use ical::parser::ical::IcalParser;

    let mut out = Vec::new();
    let parser = IcalParser::new(ical_data.as_bytes());
    for calendar in parser {
        let calendar = match calendar {
            Ok(c) => c,
            Err(_) => continue,
        };
        // The file's own VTIMEZONE blocks are what turn a TZID on DTSTART into
        // a real offset; collect them before reading the events.
        let zones = parse_timezones(&calendar);
        for event in &calendar.events {
            let mut uid = String::new();
            let mut summary = String::new();
            let mut dtstart = String::new();
            let mut dtend = String::new();
            let mut location = None;
            let mut description = None;
            let mut is_all_day = false;
            let mut organizer: Option<(String, String)> = None;
            let mut attendees = Vec::new();
            let mut rrule: Option<String> = None;
            let mut exdates: Vec<String> = Vec::new();
            let mut alert_minutes: Option<i32> = None;
            let mut source_tzid: Option<String> = None;
            let mut recurrence_id: Option<String> = None;
            let mut sequence: u32 = 0;
            let mut dtstamp: Option<String> = None;
            let mut duration: Option<i32> = None;
            let mut malformed: Option<String> = None;

            for alarm in &event.alarms {
                for prop in &alarm.properties {
                    if prop.name == "TRIGGER" {
                        if let Some(ref val) = prop.value {
                            alert_minutes = parse_trigger_to_minutes(val);
                        }
                    }
                }
                if alert_minutes.is_some() { break; } // use first alarm only
            }

            for prop in &event.properties {
                match prop.name.as_str() {
                    "UID" => uid = prop.value.clone().unwrap_or_default(),
                    "SEQUENCE" => sequence = prop.value.as_deref().and_then(|v| v.trim().parse().ok()).unwrap_or(0),
                    "SUMMARY" => summary = ical_unescape(&prop.value.clone().unwrap_or_default()),
                    "DTSTART" => {
                        let val = prop.value.clone().unwrap_or_default();
                        // Check if it's a date-only value (all-day event) — by value format or VALUE=DATE param
                        let has_value_date = prop.params.as_ref()
                            .and_then(|p| p.iter().find(|(k, _)| k == "VALUE"))
                            .map(|(_, v)| v.iter().any(|s| s == "DATE"))
                            .unwrap_or(false);
                        if has_value_date || (val.len() == 8 && val.chars().all(|c| c.is_ascii_digit())) {
                            is_all_day = true;
                        }
                        source_tzid = tzid_param(prop);
                        match normalize_ical_datetime(&val, source_tzid.as_deref(), &zones) {
                            Some(v) => dtstart = v,
                            None => malformed = Some(val),
                        }
                    }
                    "DTSTAMP" => dtstamp = prop.value.as_deref().and_then(normalize_ical_date).filter(|v| !v.is_empty()),
                    // Minutes; read with the trigger parser, which returns a duration negated.
                    "DURATION" => duration = prop.value.as_deref().and_then(parse_trigger_to_minutes).map(|m| -m),
                    "DTEND" => {
                        let val = prop.value.clone().unwrap_or_default();
                        match normalize_ical_datetime(&val, tzid_param(prop).as_deref(), &zones) {
                            Some(v) => dtend = v,
                            None => malformed = Some(val),
                        }
                    }
                    "LOCATION" => location = prop.value.as_deref().filter(|s| !s.is_empty()).map(ical_unescape),
                    "DESCRIPTION" => description = prop.value.as_deref().filter(|s| !s.is_empty()).map(ical_unescape),
                    "RRULE" => {
                        rrule = prop.value.clone().filter(|s| !s.is_empty());
                    }
                    "RECURRENCE-ID" => {
                        let val = prop.value.clone().unwrap_or_default();
                        match normalize_ical_datetime(&val, tzid_param(prop).as_deref(), &zones) {
                            Some(v) => recurrence_id = Some(v),
                            None => malformed = Some(val),
                        }
                    }
                    "EXDATE" => {
                        if let Some(ref val) = prop.value {
                            let tzid = tzid_param(prop);
                            for part in val.split(',') {
                                // Compared with the occurrence's local date, so a UTC or zoned value is read in local time.
                                match normalize_ical_datetime(part.trim(), tzid.as_deref(), &zones) {
                                    Some(d) if d.ends_with('Z') => match chrono::NaiveDateTime::parse_from_str(&d, "%Y-%m-%dT%H:%M:%SZ") {
                                        Ok(t) => exdates.push(t.and_utc().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()),
                                        Err(_) => malformed = Some(part.to_string()),
                                    },
                                    Some(d) if d.len() >= 10 => exdates.push(d[..10].to_string()),
                                    Some(_) => {}
                                    None => malformed = Some(part.to_string()),
                                }
                            }
                        }
                    }
                    "ORGANIZER" => {
                        let org_email = strip_mailto(prop.value.as_deref().unwrap_or_default());
                        let org_name = prop.params.as_ref()
                            .and_then(|p| p.iter().find(|(k, _)| k == "CN"))
                            .map(|(_, v)| v.join(","))
                            .unwrap_or_else(|| org_email.clone());
                        organizer = Some((org_name, org_email));
                    }
                    "ATTENDEE" => {
                        let email = strip_mailto(prop.value.as_deref().unwrap_or_default());
                        let name = prop.params.as_ref()
                            .and_then(|p| p.iter().find(|(k, _)| k == "CN"))
                            .map(|(_, v)| v.join(","))
                            .unwrap_or_else(|| email.clone());
                        // ROLE=OPT-PARTICIPANT → optional, everything else → required
                        let role_raw = prop.params.as_ref()
                            .and_then(|p| p.iter().find(|(k, _)| k == "ROLE"))
                            .map(|(_, v)| v.join(","))
                            .unwrap_or_default();
                        let role = if role_raw.to_uppercase() == "OPT-PARTICIPANT" {
                            "optional".to_string()
                        } else {
                            "required".to_string()
                        };
                        let partstat = prop.params.as_ref()
                            .and_then(|p| p.iter().find(|(k, _)| k == "PARTSTAT"))
                            .map(|(_, v)| v.join(",").trim().to_uppercase())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "NEEDS-ACTION".to_string());
                        attendees.push((name, email, role, partstat));
                    }
                    _ => {}
                }
            }

            if let Some(bad) = malformed {
                log::warn!("Skipping calendar entry {} in {}: malformed date {:?}", uid, resource_url, bad);
                continue;
            }

            // No DTEND: the end follows from DURATION, else one day for a date and none for a time (RFC 5545 §3.6.1).
            if dtend.is_empty() && !dtstart.is_empty() {
                let minutes = duration.unwrap_or(if is_all_day { 1440 } else { 0 });
                dtend = add_minutes(&dtstart, minutes).unwrap_or_default();
            }

            if !uid.is_empty() {
                out.push(ParsedEvent {
                    uid,
                    summary,
                    dtstart,
                    dtend,
                    location,
                    description,
                    is_all_day,
                    organizer,
                    attendees,
                    rrule,
                    exdates: if exdates.is_empty() { None } else { Some(exdates) },
                    alert_minutes,
                    source_tzid,
                    recurrence_id,
                    changed: None,
                    sequence,
                    dtstamp,
                    resource_url: resource_url.to_string(),
                    etag: etag.to_string(),
                });
            }
        }
    }
    out
}

// ── Time zones ──────────────────────────────────────────
//
// A DTSTART like `DTSTART;TZID=Eastern Standard Time:20260916T140000` is a
// wall-clock reading in the organiser's zone, not ours. Dropping the TZID and
// storing the digits as-is makes the app show 2 PM to a reader anywhere on
// earth, which is wrong everywhere except the organiser's desk — and wrong
// silently, which is how a meeting gets missed.
//
// The offsets are taken from the VTIMEZONE block the sender ships in the same
// file rather than from a zone database, so this works for Outlook's Windows
// zone names ("Eastern Standard Time") and IANA names alike, without either a
// name mapping table or a tz-data dependency.

/// One observance of a VTIMEZONE — its STANDARD or DAYLIGHT block.
#[derive(Debug, Clone)]
struct Observance {
    /// The UTC offset this observance puts the zone on, in seconds (TZOFFSETTO).
    offset_secs: i32,
    /// Wall-clock time of day the switch happens, from the observance's DTSTART.
    switch_time: chrono::NaiveTime,
    /// Month the switch recurs in (RRULE BYMONTH).
    month: Option<u32>,
    /// Weekday and ordinal from RRULE BYDAY: (Sunday, 2) for "2SU", (Sunday, -1) for "-1SU".
    weekday: Option<(chrono::Weekday, i32)>,
    /// The observance's own DTSTART, used when it carries no RRULE.
    start: Option<chrono::NaiveDateTime>,
}

/// The observances of one VTIMEZONE, collected under its TZID.
#[derive(Debug, Clone, Default)]
struct TimeZoneDef {
    standard: Option<Observance>,
    daylight: Option<Observance>,
}

impl TimeZoneDef {
    /// The UTC offset in effect at `local`, a wall-clock time in this zone.
    ///
    /// Zones that never switch carry a single observance and answer directly.
    /// For the rest, both observances' switch instants are computed for
    /// `local`'s year and the one before it, and the most recent switch at or
    /// before `local` wins — which gets the southern hemisphere (where DST
    /// spans new year) right without a hemisphere special case.
    fn offset_at(&self, local: chrono::NaiveDateTime) -> i32 {
        match (&self.standard, &self.daylight) {
            (Some(std), None) => std.offset_secs,
            (None, Some(dst)) => dst.offset_secs,
            (None, None) => 0,
            (Some(std), Some(dst)) => {
                let year = chrono::Datelike::year(&local);
                let mut best: Option<(chrono::NaiveDateTime, i32)> = None;
                for obs in [std, dst] {
                    for y in [year - 1, year] {
                        let Some(at) = obs.switch_instant(y) else { continue };
                        if at <= local && best.map_or(true, |(b, _)| at > b) {
                            best = Some((at, obs.offset_secs));
                        }
                    }
                }
                // Before every computed switch (a date far in the past): the
                // observance that would come second in the year is the one in
                // effect leading up to the first switch.
                best.map(|(_, off)| off).unwrap_or_else(|| {
                    match (std.switch_instant(year), dst.switch_instant(year)) {
                        (Some(s), Some(d)) if s < d => dst.offset_secs,
                        _ => std.offset_secs,
                    }
                })
            }
        }
    }
}

impl Observance {
    /// The wall-clock instant this observance takes effect in `year`.
    fn switch_instant(&self, year: i32) -> Option<chrono::NaiveDateTime> {
        match (self.month, self.weekday) {
            (Some(month), Some((weekday, nth))) => {
                nth_weekday_of_month(year, month, weekday, nth).map(|d| d.and_time(self.switch_time))
            }
            // No recurrence rule: the observance applies from its own DTSTART on.
            _ => self.start,
        }
    }
}

/// The `nth` `weekday` of `month`, counting from the end when `nth` is negative.
///
/// An `nth` past the end of the month clamps to the last matching day, which is
/// how "5SU" is written in the wild when "last Sunday" is meant.
fn nth_weekday_of_month(year: i32, month: u32, weekday: chrono::Weekday, nth: i32) -> Option<chrono::NaiveDate> {
    use chrono::Datelike;

    let first = chrono::NaiveDate::from_ymd_opt(year, month, 1)?;
    let mut days: Vec<chrono::NaiveDate> = Vec::with_capacity(5);
    let mut day = first;
    while day.month() == month {
        if day.weekday() == weekday {
            days.push(day);
        }
        day = day.succ_opt()?;
    }
    if days.is_empty() {
        return None;
    }
    if nth < 0 {
        let from_end = (-nth) as usize;
        days.get(days.len().saturating_sub(from_end)).copied()
    } else {
        let idx = (nth.max(1) as usize - 1).min(days.len() - 1);
        days.get(idx).copied()
    }
}

/// Parse a TZOFFSETFROM/TZOFFSETTO value ("-0500", "+0800", "-050000") into seconds.
fn parse_utc_offset(val: &str) -> Option<i32> {
    let val = val.trim();
    let (sign, digits) = match val.as_bytes().first()? {
        b'-' => (-1, &val[1..]),
        b'+' => (1, &val[1..]),
        _ => (1, val),
    };
    if digits.len() < 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let minutes: i32 = digits[2..4].parse().ok()?;
    let seconds: i32 = if digits.len() >= 6 { digits[4..6].parse().ok()? } else { 0 };
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// Parse an RRULE BYDAY token: "2SU" → (Sunday, 2), "-1SU" → (Sunday, -1), "SU" → (Sunday, 1).
fn parse_byday(token: &str) -> Option<(chrono::Weekday, i32)> {
    use chrono::Weekday::*;

    let token = token.trim().to_uppercase();
    let split = token.len().checked_sub(2)?;
    let (ordinal, day) = token.split_at(split);
    let weekday = match day {
        "SU" => Sun, "MO" => Mon, "TU" => Tue, "WE" => Wed,
        "TH" => Thu, "FR" => Fri, "SA" => Sat,
        _ => return None,
    };
    let nth = if ordinal.is_empty() { 1 } else { ordinal.parse().ok()? };
    Some((weekday, nth))
}

/// Read a VTIMEZONE observance (its STANDARD or DAYLIGHT block).
fn parse_observance(properties: &[ical::property::Property]) -> Option<Observance> {
    let mut offset_secs = None;
    let mut switch_time = chrono::NaiveTime::from_hms_opt(2, 0, 0)?;
    let mut month = None;
    let mut weekday = None;
    let mut start = None;

    for prop in properties {
        let Some(value) = prop.value.as_deref() else { continue };
        match prop.name.as_str() {
            "TZOFFSETTO" => offset_secs = parse_utc_offset(value),
            "DTSTART" => {
                // Local time in the zone, never UTC — RFC 5545 forbids a
                // trailing Z here, so it parses as a naive datetime.
                if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(value.trim(), "%Y%m%dT%H%M%S") {
                    switch_time = chrono::NaiveDateTime::time(&dt);
                    start = Some(dt);
                }
            }
            "RRULE" => {
                for part in value.split(';') {
                    let (key, val) = part.split_once('=').unwrap_or((part, ""));
                    match key.trim().to_uppercase().as_str() {
                        "BYMONTH" => month = val.trim().parse::<u32>().ok().filter(|m| (1..=12).contains(m)),
                        "BYDAY" => weekday = parse_byday(val),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    Some(Observance { offset_secs: offset_secs?, switch_time, month, weekday, start })
}

/// Collect every VTIMEZONE in the file, keyed by TZID.
fn parse_timezones(calendar: &ical::parser::ical::component::IcalCalendar) -> std::collections::HashMap<String, TimeZoneDef> {
    use ical::parser::ical::component::IcalTimeZoneTransitionType;

    let mut zones = std::collections::HashMap::new();
    for tz in &calendar.timezones {
        let Some(tzid) = tz.properties.iter()
            .find(|p| p.name == "TZID")
            .and_then(|p| p.value.as_deref())
            .map(unquote_param)
        else { continue };

        let mut def = TimeZoneDef::default();
        for transition in &tz.transitions {
            let Some(obs) = parse_observance(&transition.properties) else { continue };
            match transition.transition {
                IcalTimeZoneTransitionType::STANDARD => def.standard = Some(obs),
                IcalTimeZoneTransitionType::DAYLIGHT => def.daylight = Some(obs),
            }
        }
        if def.standard.is_some() || def.daylight.is_some() {
            zones.insert(tzid, def);
        }
    }
    zones
}

/// Strip the quotes iCalendar allows around a parameter value.
fn unquote_param(val: &str) -> String {
    val.trim().trim_matches('"').to_string()
}

/// The TZID parameter of a property, unquoted.
/// An ISO time as parsed here ("…T10:00:00", with or without "Z") moved by `minutes`, in the same form.
fn add_minutes(iso: &str, minutes: i32) -> Option<String> {
    let utc = iso.ends_with('Z');
    let t = chrono::NaiveDateTime::parse_from_str(iso.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").ok()?;
    let moved = t + chrono::Duration::minutes(minutes as i64);
    Some(format!("{}{}", moved.format("%Y-%m-%dT%H:%M:%S"), if utc { "Z" } else { "" }))
}

/// A cal-address without its scheme; URI schemes are case-insensitive (RFC 3986 §3.1).
fn strip_mailto(v: &str) -> String {
    let v = v.trim();
    match v.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("mailto:") => v[7..].trim().to_string(),
        _ => v.to_string(),
    }
}

fn tzid_param(prop: &ical::property::Property) -> Option<String> {
    prop.params.as_ref()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("TZID"))
        .map(|(_, v)| unquote_param(&v.join(",")))
        .filter(|s| !s.is_empty())
}

/// Normalize a DTSTART/DTEND value to ISO 8601, resolving `tzid` to UTC.
///
/// A value that is already UTC, or has no zone to resolve, falls through to
/// [`normalize_ical_date`] unchanged. All-day dates stay floating: "the 16th"
/// means the same calendar day whoever reads it.
fn normalize_ical_datetime(
    val: &str,
    tzid: Option<&str>,
    zones: &std::collections::HashMap<String, TimeZoneDef>,
) -> Option<String> {
    let clean = val.trim();
    if clean.ends_with('Z') || clean.len() < 15 {
        return normalize_ical_date(clean);
    }

    let Some(zone) = tzid.and_then(|id| zones.get(id)) else {
        // No VTIMEZONE to resolve the name against — keep the wall clock
        // reading rather than inventing an offset for it.
        return normalize_ical_date(clean);
    };

    let Ok(local) = chrono::NaiveDateTime::parse_from_str(clean, "%Y%m%dT%H%M%S") else {
        return normalize_ical_date(clean);
    };

    let utc = local - chrono::Duration::seconds(zone.offset_at(local) as i64);
    Some(utc.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// Normalize iCalendar date formats to ISO 8601; None for a non-ASCII value,
/// which the byte slicing below cannot cut safely.
fn normalize_ical_date(val: &str) -> Option<String> {
    // "20260310T140000Z" → "2026-03-10T14:00:00Z"
    // "20260310" → "2026-03-10T00:00:00"
    let clean = val.trim();
    if !clean.is_ascii() {
        return None;
    }
    Some(if clean.len() >= 15 {
        format!(
            "{}-{}-{}T{}:{}:{}{}",
            &clean[0..4], &clean[4..6], &clean[6..8],
            &clean[9..11], &clean[11..13], &clean[13..15],
            if clean.ends_with('Z') { "Z" } else { "" }
        )
    } else if clean.len() >= 8 {
        format!("{}-{}-{}T00:00:00", &clean[0..4], &clean[4..6], &clean[6..8])
    } else {
        clean.to_string()
    })
}

// ── XML response parsers ────────────────────────────────

pub(crate) fn parse_etag_report(xml: &str, base_url: &str) -> Result<Vec<(String, String)>> {
    let mut results = Vec::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut in_response = false;
    let mut current_href = String::new();
    let mut current_etag = String::new();
    let mut current_tag = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(ref e)) => {
                let local = local_name(e.name().as_ref());
                current_tag = local.clone();
                if local == "response" {
                    in_response = true;
                    current_href.clear();
                    current_etag.clear();
                }
            }
            Ok(XmlEvent::Text(ref e)) if in_response => {
                let text = e.unescape().unwrap_or_default().to_string();
                match current_tag.as_str() {
                    "href" => current_href = text,
                    "getetag" => current_etag = text.trim_matches('"').to_string(),
                    _ => {}
                }
            }
            Ok(XmlEvent::End(ref e)) => {
                if local_name(e.name().as_ref()) == "response" && in_response {
                    if !current_href.is_empty() && !current_etag.is_empty() {
                        let url = resolve_url(base_url, &current_href);
                        results.push((url, current_etag.clone()));
                    }
                    in_response = false;
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    Ok(results)
}

fn parse_multiget_response(xml: &str, base_url: &str) -> Result<Vec<ParsedEvent>> {
    Ok(parse_multiget_raw(xml, base_url)?
        .into_iter()
        .filter_map(|(url, etag, data)| parse_ical_event(&data, &url, &etag))
        .collect())
}

/// Each resource in a multiget reply as (url, etag, calendar data).
fn parse_multiget_raw(xml: &str, base_url: &str) -> Result<Vec<(String, String, String)>> {
    let mut events = Vec::new();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut in_response = false;
    let mut current_href = String::new();
    let mut current_etag = String::new();
    let mut current_cal_data = String::new();
    let mut current_tag = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XmlEvent::Start(ref e)) => {
                let local = local_name(e.name().as_ref());
                current_tag = local.clone();
                if local == "response" {
                    in_response = true;
                    current_href.clear();
                    current_etag.clear();
                    current_cal_data.clear();
                }
            }
            Ok(XmlEvent::Text(ref e)) if in_response => {
                let text = e.unescape().unwrap_or_default().to_string();
                match current_tag.as_str() {
                    "href" => current_href = text,
                    "getetag" => current_etag = text.trim_matches('"').to_string(),
                    "calendar-data" => current_cal_data = text,
                    _ => {}
                }
            }
            Ok(XmlEvent::End(ref e)) => {
                if local_name(e.name().as_ref()) == "response" && in_response {
                    if !current_cal_data.is_empty() {
                        let url = resolve_url(base_url, &current_href);
                        events.push((url, current_etag.clone(), current_cal_data.clone()));
                    }
                    in_response = false;
                }
            }
            Ok(XmlEvent::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    Ok(events)
}

// ── Event creation/update via PUT ───────────────────────

/// Create or update a calendar event on the server via PUT.
pub async fn put_event(
    calendar_url: &str,
    username: &str,
    password: &str,
    event: &ParsedEvent,
) -> Result<String> {
    let resource_url = if event.resource_url.is_empty() {
        format!("{}{}.ics", calendar_url.trim_end_matches('/'), format!("/{}", event.uid))
    } else {
        event.resource_url.clone()
    };
    let mut ical = build_ical_event(event);
    // Changed single occurrences (RECURRENCE-ID) are shown, not stored as events; rewriting the series keeps them on the server.
    if event.rrule.is_some() && !event.resource_url.is_empty() {
        if let Ok(found) = multiget_raw(calendar_url, username, password, &[resource_url.clone()]).await {
            if let Some((_, _, old)) = found.first() {
                ical = keep_overrides(&ical, old);
            }
        }
    }
    put_ical(&resource_url, username, password, ical).await
}

/// `new` with the occurrence overrides of `old` added, and any VTIMEZONE they need that `new` lacks.
fn keep_overrides(new: &str, old: &str) -> String {
    let mut extra = String::new();
    let mut block: Vec<&str> = Vec::new();
    for line in old.lines() {
        if line == "BEGIN:VEVENT" || line == "BEGIN:VTIMEZONE" {
            block.clear();
        }
        block.push(line);
        let keep = match line {
            "END:VEVENT" => block.iter().any(|l| l.starts_with("RECURRENCE-ID")),
            "END:VTIMEZONE" => block.iter().any(|l| l.starts_with("TZID:") && !new.contains(&format!("\r\n{l}\r\n"))),
            _ => false,
        };
        if keep {
            extra.extend(block.iter().map(|l| format!("{l}\r\n")));
        }
    }
    match (extra.is_empty(), new.rfind("END:VCALENDAR")) {
        (false, Some(at)) => format!("{}{}{}", &new[..at], extra, &new[at..]),
        _ => new.to_string(),
    }
}

/// One iCalendar resource and its etag.
pub async fn get_ical(resource_url: &str, username: &str, password: &str) -> Result<(String, String)> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(resource_url, username, password).await?;
    let response = client.get(resource_url).header("Authorization", &auth).send().await.context("CalDAV GET failed")?;
    if !response.status().is_success() {
        bail!("CalDAV GET returned {}", response.status());
    }
    let etag = response.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or("").trim_matches('"').to_string();
    Ok((response.text().await.context("CalDAV GET failed")?, etag))
}

/// PUT a resource only while it is still the version with `etag`.
pub async fn put_ical_if_match(resource_url: &str, username: &str, password: &str, ical: String, etag: &str) -> Result<()> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(resource_url, username, password).await?;
    let mut req = client
        .put(resource_url)
        .header("Authorization", &auth)
        .header("Content-Type", "text/calendar; charset=utf-8")
        .body(ical);
    if !etag.is_empty() {
        req = req.header("If-Match", format!("\"{etag}\""));
    }
    let response = req.send().await.context("CalDAV PUT failed")?;
    if !response.status().is_success() {
        bail!("CalDAV PUT returned {}", response.status());
    }
    Ok(())
}

/// PUT one iCalendar resource; returns the server's new etag.
pub async fn put_ical(resource_url: &str, username: &str, password: &str, ical: String) -> Result<String> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(resource_url, username, password).await?;

    let req = client
        .put(resource_url)
        .header("Authorization", &auth)
        .header("Content-Type", "text/calendar; charset=utf-8")
        .body(ical);

    // No If-Match — unconditional overwrite. ETags are only useful for
    // multi-user conflict detection; for a single-user app they cause stale-ETag
    // 409/412 errors when the server's stored ETag diverges from our cached copy.

    let response = req.send().await.context("CalDAV PUT failed")?;

    if !response.status().is_success() && response.status().as_u16() != 201 && response.status().as_u16() != 204 {
        bail!("CalDAV PUT returned {}", response.status());
    }

    let new_etag = response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim_matches('"')
        .to_string();

    Ok(new_etag)
}

/// Every resource holding `component` (VEVENT, VTODO) in a collection, as (url, etag).
pub async fn report_etags(collection_url: &str, username: &str, password: &str, component: &str) -> Result<Vec<(String, String)>> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(collection_url, username, password).await?;
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="{component}"/>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#
    );
    let response = client
        .request(reqwest::Method::from_bytes(b"REPORT").unwrap(), collection_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body)
        .send()
        .await
        .context("CalDAV REPORT failed")?;
    // An error reply lists nothing; read as the collection's contents it would delete everything.
    if !response.status().is_success() {
        bail!("CalDAV REPORT returned status {}", response.status());
    }
    parse_etag_report(&response.text().await?, collection_url)
}

/// Fetch resources by URL, as (url, etag, calendar data).
pub async fn multiget_raw(collection_url: &str, username: &str, password: &str, resource_urls: &[String]) -> Result<Vec<(String, String, String)>> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(collection_url, username, password).await?;
    let hrefs: String = resource_urls.iter().map(|u| format!("<d:href>{}</d:href>", u)).collect::<Vec<_>>().join("\n    ");
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  {hrefs}
</c:calendar-multiget>"#
    );
    let response = client
        .request(reqwest::Method::from_bytes(b"REPORT").unwrap(), collection_url)
        .header("Authorization", &auth)
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body)
        .send()
        .await
        .context("CalDAV multiget failed")?;
    if !response.status().is_success() {
        bail!("CalDAV multiget returned status {}", response.status());
    }
    parse_multiget_raw(&response.text().await?, collection_url)
}

/// Delete a calendar event on the server via DELETE.
pub async fn delete_event(
    resource_url: &str,
    username: &str,
    password: &str,
    _etag: &str,
) -> Result<()> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(resource_url, username, password).await?;

    let req = client
        .delete(resource_url)
        .header("Authorization", &auth);

    // No If-Match — unconditional delete, same reasoning as PUT.

    let response = req.send().await.context("CalDAV DELETE failed")?;

    if !response.status().is_success() && response.status().as_u16() != 204 {
        bail!("CalDAV DELETE returned {}", response.status());
    }

    Ok(())
}

/// RFC 5545 §3.3.11 TEXT escaping, so a value cannot end its line or add properties.
pub(crate) fn ical_text(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace(['\r', '\n'], "\\n")
}

/// Reverse of `ical_text`; the ical crate hands TEXT values over still escaped.
pub(crate) fn ical_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// RFC 5545 §3.2 parameter value, quoted when it holds `;`, `:` or `,`.
/// A DQUOTE or control character has no escape there and is dropped.
fn ical_param(s: &str) -> String {
    let clean: String = s.chars().filter(|c| *c != '"' && !c.is_control()).collect();
    if clean.contains([';', ':', ',']) { format!("\"{}\"", clean) } else { clean }
}

/// A mailto address has no escape mechanism; control characters are dropped.
fn ical_addr(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// A PARTSTAT value safe to write: one of the RFC 5545 tokens, else NEEDS-ACTION.
pub fn ical_partstat(s: &str) -> &'static str {
    match s.trim().to_uppercase().as_str() {
        "ACCEPTED" => "ACCEPTED",
        "DECLINED" => "DECLINED",
        "TENTATIVE" => "TENTATIVE",
        "DELEGATED" => "DELEGATED",
        _ => "NEEDS-ACTION",
    }
}

/// Build an iCalendar VCALENDAR/VEVENT string from our event model, as stored on CalDAV.
fn build_ical_event(event: &ParsedEvent) -> String {
    build_ical(event, None, true)
}

/// Local wall-clock reading of an ISO value: in `tz` when known, else in the computer's zone.
fn local_reading(iso: &str, tz: Option<chrono_tz::Tz>) -> Option<chrono::NaiveDateTime> {
    match tz {
        Some(tz) => crate::ical_zone::local_time(iso, tz),
        None => match chrono::DateTime::parse_from_rfc3339(iso.trim()) {
            Ok(dt) => Some(dt.with_timezone(&chrono::Local).naive_local()),
            Err(_) => crate::ical_zone::local_time(iso, chrono_tz::UTC),
        },
    }
}

/// An all-day event's first day and its exclusive end day. The form sends local midnight as
/// UTC and the last day's 23:59, a synced event floating midnights; both read as local dates.
pub(crate) fn all_day_dates(event: &ParsedEvent, tz: Option<chrono_tz::Tz>) -> Option<(chrono::NaiveDate, chrono::NaiveDate)> {
    use chrono::Timelike;
    let start = local_reading(&event.dtstart, tz)?.date();
    let end = local_reading(&event.dtend, tz).map(|e| {
        if e.hour() == 0 && e.minute() == 0 { e.date() } else { e.date() + chrono::Duration::days(1) }
    });
    let end = end.filter(|e| *e > start).unwrap_or(start + chrono::Duration::days(1));
    Some((start, end))
}

/// Last year a recurrence rule reaches, for the VTIMEZONE range: its UNTIL, else a year on.
fn rrule_last_year(rule: &str, start_year: i32) -> i32 {
    rule.split(';')
        .find_map(|p| p.strip_prefix("UNTIL="))
        .and_then(|u| u.get(..4)?.parse().ok())
        .unwrap_or(start_year + 1)
        .max(start_year)
}

/// The iCalendar data for an event. `method` (REQUEST or CANCEL) makes it an iTIP message for
/// attendees, which never carries the organiser's own reminder; `with_alarm` keeps it otherwise.
pub fn build_ical(event: &ParsedEvent, method: Option<&str>, with_alarm: bool) -> String {
    let zone_name = event.source_tzid.clone()
        .filter(|z| crate::ical_zone::resolve(z).is_some())
        .or_else(crate::ical_zone::system_zone);
    let tz = zone_name.as_deref().and_then(crate::ical_zone::resolve);
    let rule = event.rrule.clone().filter(|r| !r.is_empty());
    // A recurring timed event keeps its wall-clock time across daylight-saving changes only when
    // written in its zone; a one-off event is written in UTC, which every client reads alike.
    let local_zone = if !event.is_all_day && rule.is_some() { zone_name.as_deref().zip(tz) } else { None };
    let start_local = local_zone.and_then(|(_, tz)| crate::ical_zone::local_time(&event.dtstart, tz));
    let end_local = local_zone.and_then(|(_, tz)| crate::ical_zone::local_time(&event.dtend, tz));

    let mut ical = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mail//CalDAV//EN\r\n");
    if let Some(m) = method {
        ical.push_str(&format!("METHOD:{}\r\n", m));
    }
    if let (Some((name, _)), Some(start)) = (local_zone, start_local) {
        use chrono::Datelike;
        let last = rrule_last_year(rule.as_deref().unwrap_or(""), start.year());
        if let Some(v) = crate::ical_zone::vtimezone(name, start.year(), last) {
            ical.push_str(&v);
        }
    }
    ical.push_str("BEGIN:VEVENT\r\n");
    ical.push_str(&format!("UID:{}\r\n", event.uid));
    ical.push_str(&format!("SEQUENCE:{}\r\n", event.sequence));
    ical.push_str(&format!("SUMMARY:{}\r\n", ical_text(&event.summary)));

    let mut start_time_of_day: Option<String> = None;
    if event.is_all_day {
        if let Some((s, e)) = all_day_dates(event, tz) {
            ical.push_str(&format!("DTSTART;VALUE=DATE:{}\r\n", s.format("%Y%m%d")));
            ical.push_str(&format!("DTEND;VALUE=DATE:{}\r\n", e.format("%Y%m%d")));
        }
    } else if let (Some((name, _)), Some(s)) = (local_zone, start_local) {
        ical.push_str(&format!("DTSTART;TZID={}:{}\r\n", name, s.format("%Y%m%dT%H%M%S")));
        if let Some(e) = end_local {
            ical.push_str(&format!("DTEND;TZID={}:{}\r\n", name, e.format("%Y%m%dT%H%M%S")));
        }
        start_time_of_day = Some(s.format("T%H%M%S").to_string());
    } else {
        let ds = compact_ical_datetime(&event.dtstart);
        ical.push_str(&format!("DTSTART:{}\r\n", ds));
        ical.push_str(&format!("DTEND:{}\r\n", compact_ical_datetime(&event.dtend)));
        start_time_of_day = ds.find('T').map(|i| ds[i..].to_string());
    }

    if let Some(ref loc) = event.location {
        ical.push_str(&format!("LOCATION:{}\r\n", ical_text(loc)));
    }
    if let Some(ref desc) = event.description {
        ical.push_str(&format!("DESCRIPTION:{}\r\n", ical_text(desc)));
    }
    if let Some((ref org_name, ref org_email)) = event.organizer {
        ical.push_str(&format!("ORGANIZER;CN={}:mailto:{}\r\n", ical_param(org_name), ical_addr(org_email)));
    }
    for (name, email, role, partstat) in &event.attendees {
        let role_param = if role == "optional" { "OPT-PARTICIPANT" } else { "REQ-PARTICIPANT" };
        let partstat = ical_partstat(partstat);
        let rsvp = if partstat == "NEEDS-ACTION" { ";RSVP=TRUE" } else { "" };
        ical.push_str(&format!("ATTENDEE;ROLE={};PARTSTAT={}{};CN={}:mailto:{}\r\n", role_param, partstat, rsvp, ical_param(name), ical_addr(email)));
    }
    if let Some(ref rule) = rule {
        ical.push_str(&format!("RRULE:{}\r\n", rule));
    }
    // An excluded date matches an occurrence only when it carries that occurrence's own start.
    if let Some(ref exdates) = event.exdates {
        for exd in exdates {
            let compact = exd.get(..10).unwrap_or(exd).replace('-', "");
            if event.is_all_day {
                ical.push_str(&format!("EXDATE;VALUE=DATE:{}\r\n", compact));
            } else if let Some((name, _)) = local_zone {
                ical.push_str(&format!("EXDATE;TZID={}:{}{}\r\n", name, compact, start_time_of_day.as_deref().unwrap_or("T000000")));
            } else {
                ical.push_str(&format!("EXDATE:{}{}\r\n", compact, start_time_of_day.as_deref().unwrap_or("T000000Z")));
            }
        }
    }
    if method == Some("CANCEL") {
        ical.push_str("STATUS:CANCELLED\r\n");
    }
    if let (true, Some(mins)) = (with_alarm && method.is_none(), event.alert_minutes) {
        ical.push_str("BEGIN:VALARM\r\n");
        if mins == 0 {
            ical.push_str("TRIGGER:PT0S\r\n");
        } else {
            ical.push_str(&format!("TRIGGER:-PT{}M\r\n", mins));
        }
        ical.push_str("ACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nEND:VALARM\r\n");
    }
    ical.push_str(&format!("DTSTAMP:{}Z\r\n", chrono::Utc::now().format("%Y%m%dT%H%M%S")));
    ical.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    ical
}

/// Compact an ISO datetime string to iCalendar format, stripping sub-second precision.
/// "2026-03-30T14:00:00.000Z" → "20260330T140000Z"
fn compact_ical_datetime(s: &str) -> String {
    let s = s.replace('-', "").replace(':', "");
    if let Some(dot) = s.find('.') {
        let tz = s[dot + 1..].find(|c: char| c == 'Z' || c == '+' || c == '-')
            .map(|p| dot + 1 + p)
            .unwrap_or(s.len());
        format!("{}{}", &s[..dot], &s[tz..])
    } else {
        s
    }
}

// ── Utilities ───────────────────────────────────────────

/// Get the local name from a potentially namespaced XML tag.
pub(crate) fn local_name(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name).to_string();
    s.rsplit(':').next().unwrap_or(&s).to_string()
}

/// Resolve a potentially relative href against a base URL.
pub(crate) fn resolve_url(base_url: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if let Ok(base) = url::Url::parse(base_url) {
        if let Ok(resolved) = base.join(href) {
            return resolved.to_string();
        }
    }
    // Fallback: simple concatenation
    format!("{}{}", base_url.trim_end_matches('/'), href)
}

/// Parse an iCalendar TRIGGER duration (e.g. `-PT15M`, `PT1H`, `PT0S`, `-P1D`)
/// into the app's `alert_minutes` convention: **positive = minutes before the
/// event** (see `eventAlerts.ts`, which subtracts `alertMinutes * 60000` from
/// the event start). A leading `-` on the RFC 5545 duration means "before",
/// so it maps to a positive value; unsigned / `+` means "after" and maps to
/// a negative value.
fn parse_trigger_to_minutes(val: &str) -> Option<i32> {
    let s = val.trim();
    let negative = s.starts_with('-');
    let s = s.trim_start_matches('-').trim_start_matches('+');
    if !s.starts_with('P') { return None; }
    let s = &s[1..]; // strip 'P'
    let mut total = 0i32;
    let mut num_buf = String::new();
    let mut in_time = false;
    for c in s.chars() {
        if c == 'T' { in_time = true; continue; }
        if c.is_ascii_digit() { num_buf.push(c); continue; }
        let n: i32 = num_buf.parse().unwrap_or(0);
        num_buf.clear();
        match c {
            'D' => total += n * 1440,
            'H' if in_time => total += n * 60,
            'M' if in_time => total += n,
            'S' if in_time => {} // ignore seconds
            'W' => total += n * 10080,
            _ => {}
        }
    }
    Some(if negative { total } else { -total })
}

/// Normalize CalDAV color values (may be #RRGGBBAA or other formats).
fn normalize_color(color: &str) -> String {
    let c = color.trim();
    if c.is_empty() {
        return "#0078d4".to_string();
    }
    // Strip alpha channel if present (#RRGGBBAA → #RRGGBB)
    if c.len() == 9 && c.starts_with('#') && c.is_ascii() {
        return c[..7].to_string();
    }
    c.to_string()
}

/// Test CalDAV connection. Returns Ok(()) if authentication succeeds.
pub async fn test_connection(url: &str, username: &str, password: &str) -> Result<()> {
    let client = build_client()?;
    let auth = crate::google_oauth::dav_authorisation(url, username, password).await?;

    let response = client
        .request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), url)
        .header("Authorization", &auth)
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#)
        .send()
        .await
        .context("CalDAV connection failed")?;

    if response.status().is_success() || response.status().as_u16() == 207 {
        Ok(())
    } else {
        bail!("CalDAV returned status {}", response.status())
    }
}

// ── Public wrappers for DAV server ──────────────────────

pub fn parse_ical_event_public(ical_data: &str, resource_url: &str, etag: &str) -> Option<ParsedEvent> {
    parse_ical_event(ical_data, resource_url, etag)
}

pub fn build_ical_event_public(event: &ParsedEvent) -> String {
    build_ical_event(event)
}

/// Build an iTIP reply (RFC 5546 METHOD:REPLY) — an RSVP to `event`'s organiser.
///
/// A reply carries only the one attendee who is answering, with their
/// `PARTSTAT`. The `UID` and `SEQUENCE` are copied from the invitation so the
/// organiser's calendar can match the answer to the right meeting and ignore
/// an answer to a superseded version of it.
pub fn build_imip_reply(
    event: &ParsedEvent,
    sequence: u32,
    attendee_name: &str,
    attendee_email: &str,
    partstat: &str,
    comment: &str,
) -> String {
    let mut ical = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Mail//CalDAV//EN\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\n");
    ical.push_str(&format!("UID:{}\r\n", event.uid));
    ical.push_str(&format!("SEQUENCE:{}\r\n", sequence));
    ical.push_str(&format!("DTSTAMP:{}Z\r\n", chrono::Utc::now().format("%Y%m%dT%H%M%S")));

    if let Some((ref org_name, ref org_email)) = event.organizer {
        ical.push_str(&format!("ORGANIZER;CN={}:mailto:{}\r\n", ical_param(org_name), ical_addr(org_email)));
    }
    ical.push_str(&format!(
        "ATTENDEE;CN={};PARTSTAT={}:mailto:{}\r\n",
        ical_param(attendee_name), partstat, ical_addr(attendee_email)
    ));

    // An answer to one occurrence names it, so the organiser records it for that occurrence only.
    if let Some(rid) = event.recurrence_id.as_deref() {
        let compact = compact_ical_datetime(rid);
        if event.is_all_day {
            ical.push_str(&format!("RECURRENCE-ID;VALUE=DATE:{}\r\n", compact.get(..8).unwrap_or(&compact)));
        } else {
            ical.push_str(&format!("RECURRENCE-ID:{}\r\n", compact));
        }
    }

    // The times are echoed back so a calendar that never saw the request can
    // still place the reply; they are written in UTC, which needs no VTIMEZONE.
    // An all-day date is the local one, as `build_ical` writes it.
    if event.is_all_day {
        if let Some((day, _)) = all_day_dates(event, None) {
            ical.push_str(&format!("DTSTART;VALUE=DATE:{}\r\n", day.format("%Y%m%d")));
        }
    } else {
        ical.push_str(&format!("DTSTART:{}\r\n", compact_ical_datetime(&event.dtstart)));
        if !event.dtend.is_empty() {
            ical.push_str(&format!("DTEND:{}\r\n", compact_ical_datetime(&event.dtend)));
        }
    }

    ical.push_str(&format!("SUMMARY:{}\r\n", ical_text(&event.summary)));
    if !comment.is_empty() {
        ical.push_str(&format!("COMMENT:{}\r\n", ical_text(comment)));
    }
    ical.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    ical
}

/// Build an iMIP message (METHOD:REQUEST or CANCEL) for attendees, without the organiser's reminder.
pub fn build_imip(event: &ParsedEvent, method: &str) -> String {
    build_ical(event, Some(method), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An all-day meeting keeps its local date; a removed occurrence carries the series' local start.
    #[test]
    fn all_day_date_and_exdate_basis() {
        let mut e = ParsedEvent {
            uid: "u".into(), summary: "s".into(), location: None, description: None, organizer: None,
            dtstart: "2026-12-03T23:00:00.000Z".into(), dtend: "2026-12-04T22:59:00.000Z".into(), is_all_day: true,
            attendees: vec![], rrule: None, exdates: None, alert_minutes: None, source_tzid: Some("Europe/Oslo".into()), dtstamp: None,
            recurrence_id: None, changed: None, sequence: 0, resource_url: String::new(), etag: String::new(),
        };
        assert!(build_imip(&e, "REQUEST").contains("DTSTART;VALUE=DATE:20261204\r\nDTEND;VALUE=DATE:20261205\r\n"));
        e.is_all_day = false;
        e.dtstart = "2026-12-03T09:00:00.000Z".into();
        e.rrule = Some("FREQ=WEEKLY".into());
        e.exdates = Some(vec!["2026-12-10".into()]);
        assert!(build_imip(&e, "REQUEST").contains("EXDATE;TZID=Europe/Oslo:20261210T100000\r\n"));
    }

    /// A date cut inside a multi-byte character drops that entry and keeps the rest.
    #[test]
    fn malformed_date_skips_only_its_entry() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
            BEGIN:VEVENT\r\nUID:bad\r\nDTSTART:2026031\u{e9}\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:good\r\nDTSTART:20260310T140000Z\r\nEND:VEVENT\r\n\
            END:VCALENDAR\r\n";
        let uids: Vec<_> = parse_ical_events(ics, "", "").into_iter().map(|e| e.uid).collect();
        assert_eq!(uids, vec!["good"]);
    }

    #[test]
    fn a_rewritten_series_keeps_its_changed_occurrences() {
        let new = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let old = "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Oslo\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Oslo:20261210T090000\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let kept = keep_overrides(new, old);
        assert_eq!(parse_ical_events(&kept, "", "").len(), 2);
        assert!(kept.contains("TZID:Europe/Oslo\r\n") && kept.contains("RRULE:FREQ=WEEKLY") && !kept.contains("FREQ=DAILY"));
    }

    /// A series read from a server carries its changed occurrence: the original date and the changed time and title.
    #[test]
    fn a_series_carries_its_changed_occurrences() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nDTSTART;VALUE=DATE:20261201\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Daily\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;VALUE=DATE:20261210\r\nDTSTART;VALUE=DATE:20261211\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let e = parse_ical_event(ics, "", "").unwrap();
        let changed: serde_json::Value = serde_json::from_str(e.changed.as_deref().unwrap()).unwrap();
        assert_eq!((e.summary.as_str(), changed[0]["date"].as_str(), changed[0]["title"].as_str()), ("Daily", Some("2026-12-10"), Some("Moved")));
        assert!(changed[0]["start"].as_str().unwrap().starts_with("2026-12-11"));
    }
}
