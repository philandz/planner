//! When an important date comes round (ADR-0003 §2, ADR-0004 §5). Pure: no IO.
//!
//! - Solar yearly: same day and month every year from the original date; 29/02 falls on 28/02
//!   in common years.
//! - Lunar yearly: same lunar day and month every lunar year. Day 30 in a 29-day month → day 29.
//!   Original in a regular month → the regular month; with `include_leap`, also the leap month
//!   of the same number when the year has one. Original in a leap month → that leap month in
//!   years that have it, the regular month otherwise.
//! - One-off: the date itself.

use chrono::{Datelike, Duration, NaiveDate};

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
}
