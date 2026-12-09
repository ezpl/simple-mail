//! Time zones for written iCalendar data: the computer's IANA zone, local times in it, and the
//! VTIMEZONE that keeps a recurring meeting at the same local time across daylight-saving changes.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike};
use chrono_tz::{OffsetComponents, OffsetName, Tz};

/// The computer's IANA zone, when the system names one chrono-tz knows.
pub fn system_zone() -> Option<String> {
    let name = iana_time_zone::get_timezone().ok()?;
    resolve(&name).map(|_| name)
}

/// The zone for an IANA name, or None for a name the zone database lacks.
pub fn resolve(name: &str) -> Option<Tz> {
    name.parse::<Tz>().ok()
}

/// An ISO 8601 instant ("…Z", with an offset, or floating) as wall-clock time in `tz`.
/// A floating value is taken as already local.
pub fn local_time(iso: &str, tz: Tz) -> Option<NaiveDateTime> {
    let s = iso.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&tz).naive_local());
    }
    let core = s.split('.').next().unwrap_or(s).trim_end_matches('Z');
    NaiveDateTime::parse_from_str(core, "%Y-%m-%dT%H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(core, "%Y-%m-%dT%H:%M"))
        .ok()
        .or_else(|| NaiveDate::parse_from_str(&s[..10.min(s.len())], "%Y-%m-%d").ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap()))
}

/// UTC offset in seconds of `tz` at the UTC instant `utc`.
fn offset_at(tz: Tz, utc: NaiveDateTime) -> i32 {
    tz.offset_from_utc_datetime(&utc).fix().local_minus_utc()
}

/// One change of offset: the UTC instant and the offsets either side.
struct Transition {
    utc: NaiveDateTime,
    from: i32,
    to: i32,
}

/// Every offset change of `tz` from 1 January `from_year` to the end of `to_year`.
fn transitions(tz: Tz, from_year: i32, to_year: i32) -> Vec<Transition> {
    let mut out = Vec::new();
    let Some(mut day) = NaiveDate::from_ymd_opt(from_year, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)) else { return out };
    let Some(end) = NaiveDate::from_ymd_opt(to_year + 1, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)) else { return out };
    let mut prev = offset_at(tz, day);
    while day < end {
        let next = day + chrono::Duration::days(1);
        let off = offset_at(tz, next);
        if off != prev {
            // The change lies within this day: narrow it to the minute.
            let at = |m: i64| day + chrono::Duration::minutes(m);
            let (mut lo, mut hi) = (0i64, 24 * 60);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if offset_at(tz, at(mid)) == prev { lo = mid } else { hi = mid }
            }
            out.push(Transition { utc: at(hi), from: prev, to: off });
            prev = off;
        }
        day = next;
    }
    out
}

fn fmt_offset(secs: i32) -> String {
    let sign = if secs < 0 { '-' } else { '+' };
    let a = secs.abs();
    if a % 60 != 0 {
        format!("{}{:02}{:02}{:02}", sign, a / 3600, (a % 3600) / 60, a % 60)
    } else {
        format!("{}{:02}{:02}", sign, a / 3600, (a % 3600) / 60)
    }
}

/// RRULE BYDAY token for a date: "-1SU" for the last such weekday of its month, else "2SU" and so on.
fn byday_token(d: NaiveDate) -> String {
    let wd = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][d.weekday().num_days_from_monday() as usize];
    let next_month = if d.month() == 12 { NaiveDate::from_ymd_opt(d.year() + 1, 1, 1) } else { NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1) };
    let days_in_month = next_month.map(|n| (n - chrono::Duration::days(1)).day()).unwrap_or(31);
    if d.day() + 7 > days_in_month { format!("-1{}", wd) } else { format!("{}{}", (d.day() - 1) / 7 + 1, wd) }
}

/// A VTIMEZONE for `tzid` covering `from_year`..`to_year`: one yearly RRULE per kind where
/// every change follows it (and it keeps applying later), else one observance per change.
pub fn vtimezone(tzid: &str, from_year: i32, to_year: i32) -> Option<String> {
    let tz = resolve(tzid)?;
    let all = transitions(tz, from_year - 1, to_year.max(from_year));
    let mut out = format!("BEGIN:VTIMEZONE\r\nTZID:{}\r\n", tzid);

    if all.is_empty() {
        let at = NaiveDate::from_ymd_opt(from_year, 1, 1)?.and_hms_opt(0, 0, 0)?;
        let off = offset_at(tz, at);
        let name = tz.offset_from_utc_datetime(&at).abbreviation().map(str::to_string);
        out.push_str("BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\n");
        out.push_str(&format!("TZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\n", fmt_offset(off), fmt_offset(off)));
        if let Some(n) = name { out.push_str(&format!("TZNAME:{}\r\n", n)); }
        out.push_str("END:STANDARD\r\nEND:VTIMEZONE\r\n");
        return Some(out);
    }

    // Each change as (kind, local onset in the old offset, offsets, name, rule key).
    struct Obs { daylight: bool, onset: NaiveDateTime, from: i32, to: i32, name: Option<String>, key: String }
    let obs: Vec<Obs> = all.iter().map(|t| {
        let off = tz.offset_from_utc_datetime(&t.utc);
        let onset = t.utc + chrono::Duration::seconds(t.from as i64);
        let key = format!("{}|{}|{:02}{:02}|{}|{}", onset.month(), byday_token(onset.date()), onset.hour(), onset.minute(), t.from, t.to);
        Obs { daylight: !off.dst_offset().is_zero(), onset, from: t.from, to: t.to, name: off.abbreviation().map(str::to_string), key }
    }).collect();

    let ruled = [true, false].iter().all(|kind| {
        let mut keys = obs.iter().filter(|o| o.daylight == *kind).map(|o| &o.key);
        match keys.next() { Some(first) => keys.all(|k| k == first), None => true }
    });

    let write = |out: &mut String, o: &Obs, rrule: Option<String>| {
        let kind = if o.daylight { "DAYLIGHT" } else { "STANDARD" };
        out.push_str(&format!("BEGIN:{}\r\nDTSTART:{}\r\n", kind, o.onset.format("%Y%m%dT%H%M%S")));
        if let Some(r) = rrule { out.push_str(&format!("RRULE:{}\r\n", r)); }
        out.push_str(&format!("TZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\n", fmt_offset(o.from), fmt_offset(o.to)));
        if let Some(n) = &o.name { out.push_str(&format!("TZNAME:{}\r\n", n)); }
        out.push_str(&format!("END:{}\r\n", kind));
    };

    if ruled {
        for kind in [false, true] {
            if let Some(o) = obs.iter().find(|o| o.daylight == kind) {
                let rule = format!("FREQ=YEARLY;BYMONTH={};BYDAY={}", o.onset.month(), byday_token(o.onset.date()));
                write(&mut out, o, Some(rule));
            }
        }
    } else {
        for o in &obs { write(&mut out, o, None); }
    }
    out.push_str("END:VTIMEZONE\r\n");
    Some(out)
}
