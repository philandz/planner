//! When an important date comes round (ADR-0003 §2, ADR-0004 §5). Pure: no IO.
//!
//! - Solar yearly: same day and month every year from the original date; 29/02 falls on 28/02
//!   in common years.
//! - Lunar yearly: same lunar day and month every lunar year. Day 30 in a 29-day month → day 29.
//!   Original in a regular month → the regular month; with `include_leap`, also the leap month
//!   of the same number when the year has one. Original in a leap month → that leap month in
//!   years that have it, the regular month otherwise.
//! - One-off: the date itself.
//! - Task repeats ([`Repeat`]): `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n`, counted from the
//!   first due date (anchor), so 31/01 monthly gives 28/02 then 31/03.

use chrono::{Datelike, Duration, Months, NaiveDate};

use super::lunar::{LunarCalendar, LunarDate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Solar {
        date: NaiveDate,
        yearly: bool,
    },
    Lunar {
        /// `year` is 0 when unknown (only allowed for yearly dates).
        date: LunarDate,
        yearly: bool,
        include_leap: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occ {
    pub date: NaiveDate,
    /// Years since the original date, when its year is known.
    pub years: Option<i32>,
    /// Extra occurrence in a leap month (`include_leap`).
    pub in_leap_month: bool,
}

/// Longest window [`occurrences`] accepts (a lunar year is at most 385 days).
pub const MAX_WINDOW_DAYS: i64 = 400;

fn solar_in_year(orig: NaiveDate, year: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, orig.month(), orig.day())
        .or_else(|| NaiveDate::from_ymd_opt(year, orig.month(), orig.day() - 1))
}

/// Occurrences with `from <= date <= to`, sorted. Dates the lunar table does not cover are
/// skipped. Windows longer than [`MAX_WINDOW_DAYS`] are cut to that length.
pub fn occurrences(rule: &Rule, cal: &LunarCalendar, from: NaiveDate, to: NaiveDate) -> Vec<Occ> {
    let to = to.min(from + Duration::days(MAX_WINDOW_DAYS));
    let mut out = Vec::new();
    match *rule {
        Rule::Solar {
            date,
            yearly: false,
        } => {
            if date >= from && date <= to {
                out.push(Occ {
                    date,
                    years: Some(0),
                    in_leap_month: false,
                });
            }
        }
        Rule::Solar { date, yearly: true } => {
            for y in from.year()..=to.year() {
                if y < date.year() {
                    continue;
                }
                if let Some(d) = solar_in_year(date, y) {
                    if d >= from && d <= to {
                        out.push(Occ {
                            date: d,
                            years: Some(y - date.year()),
                            in_leap_month: false,
                        });
                    }
                }
            }
        }
        Rule::Lunar {
            date,
            yearly: false,
            ..
        } => {
            if let Some(d) = cal.to_solar(date) {
                if d >= from && d <= to {
                    out.push(Occ {
                        date: d,
                        years: Some(0),
                        in_leap_month: false,
                    });
                }
            }
        }
        Rule::Lunar {
            date,
            yearly: true,
            include_leap,
        } => {
            // A solar window spans at most two lunar years (+1 for the year that starts late).
            for ly in (from.year() - 1)..=to.year() {
                if date.year != 0 && ly < date.year {
                    continue;
                }
                let years = (date.year != 0).then_some(ly - date.year);
                let has_leap = cal.leap_month(ly) == date.month;
                let mut push = |is_leap: bool, extra: bool| {
                    let want = LunarDate {
                        year: ly,
                        is_leap,
                        ..date
                    };
                    if let Some((d, _)) = cal.to_solar_clamped(want) {
                        if d >= from && d <= to {
                            out.push(Occ {
                                date: d,
                                years,
                                in_leap_month: extra,
                            });
                        }
                    }
                };
                if date.is_leap {
                    push(has_leap, false);
                } else {
                    push(false, false);
                    if include_leap && has_leap {
                        push(true, true);
                    }
                }
            }
            // The original day itself is not "a year later": drop occurrences before it.
            if date.year != 0 {
                if let Some(orig) = cal.to_solar_clamped(date).map(|(d, _)| d) {
                    out.retain(|o| o.date >= orig);
                }
            }
        }
    }
    out.sort_by_key(|o| o.date);
    out
}

/// The first occurrence on or after `today`.
pub fn next_on_or_after(rule: &Rule, cal: &LunarCalendar, today: NaiveDate) -> Option<Occ> {
    occurrences(rule, cal, today, today + Duration::days(MAX_WINDOW_DAYS))
        .into_iter()
        .next()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    pub freq: Freq,
    pub interval: u32,
}

pub const MAX_INTERVAL: u32 = 999;

impl Repeat {
    /// `""` → `None`. Accepts `FREQ=…` with an optional `INTERVAL=n` (1..=999), any order.
    pub fn parse(s: &str) -> Result<Option<Repeat>, String> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(None);
        }
        let mut freq = None;
        let mut interval = 1u32;
        for part in s.split(';').filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| format!("bad part {part:?}"))?;
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.trim().to_ascii_uppercase().as_str() {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        other => return Err(format!("unsupported FREQ {other}")),
                    })
                }
                "INTERVAL" => {
                    interval = v
                        .trim()
                        .parse()
                        .map_err(|_| format!("bad INTERVAL {v:?}"))?;
                    if !(1..=MAX_INTERVAL).contains(&interval) {
                        return Err(format!("INTERVAL must be 1-{MAX_INTERVAL}"));
                    }
                }
                other => return Err(format!("unsupported rule part {other}")),
            }
        }
        let freq = freq.ok_or("FREQ is required")?;
        Ok(Some(Repeat { freq, interval }))
    }

    pub fn to_rule(self) -> String {
        let f = match self.freq {
            Freq::Daily => "DAILY",
            Freq::Weekly => "WEEKLY",
            Freq::Monthly => "MONTHLY",
            Freq::Yearly => "YEARLY",
        };
        format!("FREQ={f};INTERVAL={}", self.interval)
    }

    /// The n-th date of the series (n = 0 is the anchor). Months clamp to the month's end.
    pub fn nth(self, anchor: NaiveDate, n: u32) -> Option<NaiveDate> {
        let k = n.checked_mul(self.interval)?;
        match self.freq {
            Freq::Daily => anchor.checked_add_signed(Duration::days(k as i64)),
            Freq::Weekly => anchor.checked_add_signed(Duration::weeks(k as i64)),
            Freq::Monthly => anchor.checked_add_months(Months::new(k)),
            Freq::Yearly => anchor.checked_add_months(Months::new(k.checked_mul(12)?)),
        }
    }

    /// First date of the series strictly after `after`.
    pub fn next_after(self, anchor: NaiveDate, after: NaiveDate) -> Option<NaiveDate> {
        if anchor > after {
            return Some(anchor);
        }
        let days = (after - anchor).num_days();
        // A count that is at most the answer, so the loop below runs a step or two.
        let unit = match self.freq {
            Freq::Daily => 1,
            Freq::Weekly => 7,
            Freq::Monthly => 31,
            Freq::Yearly => 366,
        } * self.interval as i64;
        let mut n = (days / unit).max(0) as u32;
        loop {
            let d = self.nth(anchor, n)?;
            if d > after {
                return Some(d);
            }
            n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::biz::lunar::tests::{d, sample};

    fn lunar(year: i32, month: u32, day: u32, is_leap: bool) -> LunarDate {
        LunarDate {
            year,
            month,
            day,
            is_leap,
        }
    }

    #[test]
    fn solar_yearly_keeps_the_anchor_and_counts_years() {
        let cal = sample();
        let r = Rule::Solar {
            date: d("1990-02-28"),
            yearly: true,
        };
        let next = next_on_or_after(&r, &cal, d("2020-03-01")).unwrap();
        assert_eq!(next.date, d("2021-02-28"));
        assert_eq!(next.years, Some(31));

        let leapday = Rule::Solar {
            date: d("2016-02-29"),
            yearly: true,
        };
        let occ = occurrences(&leapday, &cal, d("2019-02-01"), d("2020-03-01"));
        assert_eq!(
            occ.iter().map(|o| o.date).collect::<Vec<_>>(),
            vec![d("2019-02-28"), d("2020-02-29")]
        );
    }

    #[test]
    fn solar_one_off_and_not_before_the_original() {
        let cal = sample();
        let once = Rule::Solar {
            date: d("2020-06-01"),
            yearly: false,
        };
        assert_eq!(
            next_on_or_after(&once, &cal, d("2020-06-01"))
                .unwrap()
                .years,
            Some(0)
        );
        assert_eq!(next_on_or_after(&once, &cal, d("2020-06-02")), None);
        let future = Rule::Solar {
            date: d("2025-03-03"),
            yearly: true,
        };
        assert!(occurrences(&future, &cal, d("2020-01-01"), d("2020-12-31")).is_empty());
    }

    #[test]
    fn lunar_day_30_falls_back_to_29() {
        let cal = sample();
        // 30 tháng Giêng: 2020/1 has only 29 days, so the 29th.
        let r = Rule::Lunar {
            date: lunar(0, 1, 30, false),
            yearly: true,
            include_leap: false,
        };
        let occ = occurrences(&r, &cal, d("2020-01-01"), d("2020-12-31"));
        assert_eq!(occ.len(), 1);
        assert_eq!(occ[0].date, d("2020-02-22")); // 29/1/2020
        assert_eq!(occ[0].years, None);
    }

    #[test]
    fn lunar_leap_month_policies() {
        let cal = sample();
        let regular = Rule::Lunar {
            date: lunar(0, 4, 10, false),
            yearly: true,
            include_leap: false,
        };
        let occ = occurrences(&regular, &cal, d("2020-01-01"), d("2020-12-31"));
        assert_eq!(
            occ.iter().map(|o| o.date).collect::<Vec<_>>(),
            vec![d("2020-05-02")]
        );

        let both = Rule::Lunar {
            date: lunar(0, 4, 10, false),
            yearly: true,
            include_leap: true,
        };
        let occ = occurrences(&both, &cal, d("2020-01-01"), d("2020-12-31"));
        assert_eq!(
            occ.iter()
                .map(|o| (o.date, o.in_leap_month))
                .collect::<Vec<_>>(),
            vec![(d("2020-05-02"), false), (d("2020-06-01"), true),]
        );

        // Born in the leap 4th month: that month when the year has it.
        let born_leap = Rule::Lunar {
            date: lunar(2020, 4, 10, true),
            yearly: true,
            include_leap: false,
        };
        let occ = occurrences(&born_leap, &cal, d("2020-01-01"), d("2020-12-31"));
        assert_eq!(
            occ.iter().map(|o| (o.date, o.years)).collect::<Vec<_>>(),
            vec![(d("2020-06-01"), Some(0))]
        );
    }

    #[test]
    fn lunar_with_year_starts_at_the_original() {
        let cal = sample();
        let r = Rule::Lunar {
            date: lunar(2020, 6, 1, false),
            yearly: true,
            include_leap: false,
        };
        assert_eq!(
            next_on_or_after(&r, &cal, d("2020-01-01")).unwrap().date,
            d("2020-07-21")
        );
        let once = Rule::Lunar {
            date: lunar(2020, 6, 1, false),
            yearly: false,
            include_leap: false,
        };
        assert_eq!(next_on_or_after(&once, &cal, d("2020-07-22")), None);
    }

    #[test]
    fn windows_are_capped() {
        let cal = sample();
        let r = Rule::Solar {
            date: d("2000-01-01"),
            yearly: true,
        };
        assert_eq!(
            occurrences(&r, &cal, d("2000-01-01"), d("2100-01-01")).len(),
            2
        );
    }

    #[test]
    fn task_repeats_keep_the_anchor() {
        let monthly = Repeat::parse("FREQ=MONTHLY").unwrap().unwrap();
        let a = d("2026-01-31");
        assert_eq!(monthly.next_after(a, a), Some(d("2026-02-28")));
        assert_eq!(
            monthly.next_after(a, d("2026-02-28")),
            Some(d("2026-03-31"))
        );
        let biweekly = Repeat::parse("interval=2;freq=weekly").unwrap().unwrap();
        assert_eq!(biweekly.to_rule(), "FREQ=WEEKLY;INTERVAL=2");
        assert_eq!(
            biweekly.next_after(d("2026-12-01"), d("2026-12-20")),
            Some(d("2026-12-29"))
        );
        let yearly = Repeat::parse("FREQ=YEARLY").unwrap().unwrap();
        assert_eq!(
            yearly.next_after(d("2024-02-29"), d("2024-03-01")),
            Some(d("2025-02-28"))
        );
        let daily = Repeat::parse("FREQ=DAILY;INTERVAL=3").unwrap().unwrap();
        assert_eq!(
            daily.next_after(d("2026-12-01"), d("2026-11-01")),
            Some(d("2026-12-01"))
        );
        assert_eq!(
            daily.next_after(d("2026-12-01"), d("2026-12-05")),
            Some(d("2026-12-07"))
        );
    }

    #[test]
    fn task_repeat_rejects_junk() {
        assert_eq!(Repeat::parse("").unwrap(), None);
        for bad in [
            "FREQ=HOURLY",
            "INTERVAL=2",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=DAILY;BYDAY=MO",
            "nonsense",
        ] {
            assert!(Repeat::parse(bad).is_err(), "{bad}");
        }
    }
}
