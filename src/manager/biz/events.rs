//! Events: expanding a series into occurrences with its edited/cancelled ones, and the ICS text.
//! Pure: no IO.

use chrono::{Duration, NaiveDate, NaiveTime, TimeZone};

use super::recurrence::Repeat;

#[derive(Debug, Clone, PartialEq)]
pub struct EventRow {
    pub id: String,
    pub org_id: String,
    pub calendar_id: String,
    pub title: String,
    pub note: String,
    pub location: String,
    pub all_day: bool,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub tz: String,
    pub repeat_rule: String,
    pub repeat_until: Option<NaiveDate>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One occurrence that was cancelled or edited on its own.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExceptionRow {
    pub event_id: String,
    pub occurrence_date: Option<NaiveDate>,
    pub cancelled: bool,
    pub title: Option<String>,
    pub note: Option<String>,
    pub location: Option<String>,
    pub all_day: Option<bool>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub occurrence_date: NaiveDate,
    pub title: String,
    pub location: String,
    pub all_day: bool,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub is_exception: bool,
}

/// Occurrences of one series a window may hold at most (a daily event over 400 days).
pub const MAX_INSTANCES: usize = 500;

fn overlaps(start: NaiveDate, end: NaiveDate, from: NaiveDate, to: NaiveDate) -> bool {
    start <= to && end >= from
}

fn base_instance(e: &EventRow, occ: NaiveDate) -> Instance {
    let len = e.end_date - e.start_date;
    Instance {
        occurrence_date: occ,
        title: e.title.clone(),
        location: e.location.clone(),
        all_day: e.all_day,
        start_date: occ,
        end_date: occ + len,
        start_time: e.start_time.clone(),
        end_time: e.end_time.clone(),
        is_exception: false,
    }
}

fn apply(mut i: Instance, x: &ExceptionRow) -> Instance {
    if let Some(v) = &x.title {
        i.title = v.clone();
    }
    if let Some(v) = &x.location {
        i.location = v.clone();
    }
    if let Some(v) = x.all_day {
        i.all_day = v;
    }
    if let Some(v) = x.start_date {
        i.start_date = v;
    }
    if let Some(v) = x.end_date {
        i.end_date = v;
    }
    if x.start_time.is_some() || x.end_time.is_some() || x.all_day == Some(true) {
        i.start_time = x.start_time.clone();
        i.end_time = x.end_time.clone();
    }
    i.is_exception = true;
    i
}

/// Dates of the series (by occurrence date) whose span may touch `[from, to]`.
pub fn series_dates(e: &EventRow, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let Some(repeat) = Repeat::parse(&e.repeat_rule).ok().flatten() else {
        return vec![e.start_date];
    };
    let len = e.end_date - e.start_date;
    let last = e.repeat_until.map_or(to, |u| u.min(to));
    let mut out = Vec::new();
    // First occurrence whose end reaches `from`.
    let mut cur = if e.start_date >= from - len {
        Some(e.start_date)
    } else {
        repeat.next_after(e.start_date, from - len - Duration::days(1))
    };
    while let Some(d) = cur {
        if d > last || out.len() >= MAX_INSTANCES {
            break;
        }
        out.push(d);
        cur = repeat.next_after(e.start_date, d);
    }
    out
}

/// Occurrences overlapping `[from, to]`, edits applied, cancelled ones dropped, sorted.
pub fn expand(
    e: &EventRow,
    exceptions: &[ExceptionRow],
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<Instance> {
    let by_date = |d: NaiveDate| exceptions.iter().find(|x| x.occurrence_date == Some(d));
    let mut out = Vec::new();
    let dates = series_dates(e, from, to);
    for &d in &dates {
        let inst = base_instance(e, d);
        let inst = match by_date(d) {
            Some(x) if x.cancelled => continue,
            Some(x) => apply(inst, x),
            None => inst,
        };
        if overlaps(inst.start_date, inst.end_date, from, to) {
            out.push(inst);
        }
    }
    // Edited occurrences moved into the window from outside it.
    let repeat = Repeat::parse(&e.repeat_rule).ok().flatten();
    for x in exceptions.iter().filter(|x| !x.cancelled) {
        let Some(occ) = x.occurrence_date else {
            continue;
        };
        if dates.contains(&occ) {
            continue;
        }
        let in_series = occ >= e.start_date
            && e.repeat_until.is_none_or(|u| occ <= u)
            && repeat
                .is_some_and(|r| r.next_after(e.start_date, occ - Duration::days(1)) == Some(occ));
        if !in_series {
            continue;
        }
        let inst = apply(base_instance(e, occ), x);
        if overlaps(inst.start_date, inst.end_date, from, to) {
            out.push(inst);
        }
    }
    out.sort_by(|a, b| {
        a.start_date
            .cmp(&b.start_date)
            .then_with(|| a.start_time.cmp(&b.start_time))
    });
    out
}

// -- ICS -------------------------------------------------------------------------------------

/// One VEVENT of the feed.
#[derive(Debug, Clone, PartialEq)]
pub struct IcsItem {
    pub uid: String,
    pub title: String,
    pub description: String,
    pub location: String,
    pub all_day: bool,
    pub start_date: NaiveDate,
    /// Inclusive.
    pub end_date: NaiveDate,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub tz: String,
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// RFC 5545 line folding at 75 octets, never inside a UTF-8 character.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in line.chars() {
        let n = ch.len_utf8();
        if count + n > 75 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(ch);
        count += n;
    }
    out
}

fn utc_stamp(date: NaiveDate, time: &str, tz: &str) -> Option<String> {
    let t = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    let zone: chrono_tz::Tz = tz.parse().unwrap_or(chrono_tz::Asia::Ho_Chi_Minh);
    let local = zone.from_local_datetime(&date.and_time(t)).earliest()?;
    Some(
        local
            .with_timezone(&chrono::Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string(),
    )
}

/// The whole calendar. `now` is the DTSTAMP (UTC "YYYYMMDDTHHMMSSZ").
pub fn ics(name: &str, items: &[IcsItem], now: &str) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Philandz//Planner//VI".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        "METHOD:PUBLISH".to_string(),
        format!("X-WR-CALNAME:{}", escape(name)),
        "X-WR-TIMEZONE:Asia/Ho_Chi_Minh".to_string(),
        "REFRESH-INTERVAL;VALUE=DURATION:PT1H".to_string(),
    ];
    for it in items {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", it.uid));
        lines.push(format!("DTSTAMP:{now}"));
        let timed = !it.all_day && it.start_time.as_deref().is_some_and(|t| !t.is_empty());
        let stamps = timed
            .then(|| {
                let s = utc_stamp(it.start_date, it.start_time.as_deref()?, &it.tz)?;
                let end_time = it.end_time.clone().filter(|t| !t.is_empty());
                let e = match end_time {
                    Some(et) => utc_stamp(it.end_date, &et, &it.tz)?,
                    None => s.clone(),
                };
                Some((s, e))
            })
            .flatten();
        match stamps {
            Some((s, e)) => {
                lines.push(format!("DTSTART:{s}"));
                lines.push(format!("DTEND:{e}"));
            }
            None => {
                lines.push(format!(
                    "DTSTART;VALUE=DATE:{}",
                    it.start_date.format("%Y%m%d")
                ));
                lines.push(format!(
                    "DTEND;VALUE=DATE:{}",
                    (it.end_date + Duration::days(1)).format("%Y%m%d")
                ));
            }
        }
        lines.push(format!("SUMMARY:{}", escape(&it.title)));
        if !it.location.is_empty() {
            lines.push(format!("LOCATION:{}", escape(&it.location)));
        }
        if !it.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape(&it.description)));
        }
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    lines
        .iter()
        .map(|l| fold(l))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::biz::lunar::tests::d;

    fn event(rule: &str, start: &str, end: &str) -> EventRow {
        EventRow {
            id: "e".into(),
            org_id: "o".into(),
            calendar_id: "c".into(),
            title: "Họp gia đình".into(),
            note: String::new(),
            location: String::new(),
            all_day: false,
            start_date: d(start),
            end_date: d(end),
            start_time: Some("19:00".into()),
            end_time: Some("20:00".into()),
            tz: "Asia/Ho_Chi_Minh".into(),
            repeat_rule: rule.into(),
            repeat_until: None,
            created_by: "u".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    fn dates(v: &[Instance]) -> Vec<NaiveDate> {
        v.iter().map(|i| i.start_date).collect()
    }

    #[test]
    fn one_off_and_multi_day() {
        let e = event("", "2026-12-24", "2026-12-26");
        assert_eq!(
            dates(&expand(&e, &[], d("2026-12-25"), d("2026-12-31"))),
            vec![d("2026-12-24")]
        );
        assert!(expand(&e, &[], d("2026-12-27"), d("2026-12-31")).is_empty());
    }

    #[test]
    fn weekly_series_with_until_and_exceptions() {
        let mut e = event("FREQ=WEEKLY", "2026-12-01", "2026-12-01");
        e.repeat_until = Some(d("2026-12-29"));
        let all = expand(&e, &[], d("2026-12-01"), d("2027-01-31"));
        assert_eq!(
            dates(&all),
            vec![
                d("2026-12-01"),
                d("2026-12-08"),
                d("2026-12-15"),
                d("2026-12-22"),
                d("2026-12-29")
            ]
        );

        let ex = vec![
            ExceptionRow {
                event_id: "e".into(),
                occurrence_date: Some(d("2026-12-08")),
                cancelled: true,
                ..Default::default()
            },
            ExceptionRow {
                event_id: "e".into(),
                occurrence_date: Some(d("2026-12-15")),
                start_date: Some(d("2026-12-16")),
                end_date: Some(d("2026-12-16")),
                start_time: Some("08:00".into()),
                end_time: Some("09:00".into()),
                title: Some("Họp (dời)".into()),
                ..Default::default()
            },
        ];
        let got = expand(&e, &ex, d("2026-12-01"), d("2026-12-31"));
        assert_eq!(
            dates(&got),
            vec![
                d("2026-12-01"),
                d("2026-12-16"),
                d("2026-12-22"),
                d("2026-12-29")
            ]
        );
        let moved = &got[1];
        assert!(moved.is_exception);
        assert_eq!(moved.occurrence_date, d("2026-12-15"));
        assert_eq!(moved.start_time.as_deref(), Some("08:00"));
        assert_eq!(moved.title, "Họp (dời)");

        // An occurrence moved into a window it was outside of.
        let only_16 = expand(&e, &ex, d("2026-12-16"), d("2026-12-16"));
        assert_eq!(dates(&only_16), vec![d("2026-12-16")]);
    }

    #[test]
    fn long_windows_start_near_from() {
        let e = event("FREQ=DAILY", "2020-01-01", "2020-01-01");
        let got = series_dates(&e, d("2026-12-01"), d("2026-12-03"));
        assert_eq!(got, vec![d("2026-12-01"), d("2026-12-02"), d("2026-12-03")]);
        let many = series_dates(&e, d("2026-01-01"), d("2027-12-31"));
        assert_eq!(many.len(), MAX_INSTANCES);
    }

    #[test]
    fn ics_is_valid_enough() {
        let items = vec![
            IcsItem {
                uid: "e-20261224@philandz".into(),
                title: "Giáng sinh, nhà ngoại; ăn tối".into(),
                description: "Dòng 1\nDòng 2".into(),
                location: String::new(),
                all_day: true,
                start_date: d("2026-12-24"),
                end_date: d("2026-12-25"),
                start_time: None,
                end_time: None,
                tz: "Asia/Ho_Chi_Minh".into(),
            },
            IcsItem {
                uid: "e2@philandz".into(),
                title: "Họp".repeat(40),
                description: String::new(),
                location: "Nhà".into(),
                all_day: false,
                start_date: d("2026-12-05"),
                end_date: d("2026-12-05"),
                start_time: Some("19:00".into()),
                end_time: Some("20:30".into()),
                tz: "Asia/Ho_Chi_Minh".into(),
            },
        ];
        let out = ics("Nhà mình", &items, "20261202T000000Z");
        assert!(out.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(out.contains("DTSTART;VALUE=DATE:20261224\r\nDTEND;VALUE=DATE:20261226"));
        assert!(out.contains("SUMMARY:Giáng sinh\\, nhà ngoại\\; ăn tối"));
        assert!(out.contains("DESCRIPTION:Dòng 1\\nDòng 2"));
        // 19:00 in Vietnam = 12:00 UTC
        assert!(out.contains("DTSTART:20261205T120000Z\r\nDTEND:20261205T133000Z"));
        for line in out.split("\r\n") {
            assert!(line.len() <= 75, "{line}");
        }
        assert!(out.ends_with("END:VCALENDAR\r\n"));
    }
}
