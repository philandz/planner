//! Vietnamese lunar calendar by table lookup (ADR-0004). The table (`planner_lunar_months`) is
//! generated and reviewed offline by `tools/lunar`; this module never computes astronomy.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LunarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub is_leap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LunarMonth {
    pub year: i32,
    pub month: u32,
    pub is_leap: bool,
    pub start: NaiveDate,
    pub days: u32,
}

impl LunarMonth {
    pub fn end_exclusive(&self) -> NaiveDate {
        self.start + Duration::days(self.days as i64)
    }
}

#[derive(Debug, Clone)]
pub struct LunarCalendar {
    months: Vec<LunarMonth>,
    by_key: HashMap<(i32, u32, bool), usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TableError {
    Empty,
    Gap(NaiveDate),
    BadMonth(i32, u32),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "lunar month table is empty"),
            Self::Gap(d) => write!(f, "lunar month table has a gap or overlap at {d}"),
            Self::BadMonth(y, m) => write!(f, "invalid lunar month {y}/{m}"),
        }
    }
}

impl std::error::Error for TableError {}

impl LunarCalendar {
    /// Builds the calendar; months must cover a continuous range without gaps.
    pub fn from_months(mut months: Vec<LunarMonth>) -> Result<Self, TableError> {
        if months.is_empty() {
            return Err(TableError::Empty);
        }
        months.sort_by_key(|m| m.start);
        let mut by_key = HashMap::with_capacity(months.len());
        for (i, m) in months.iter().enumerate() {
            if !(1..=12).contains(&m.month) || !(29..=30).contains(&m.days) {
                return Err(TableError::BadMonth(m.year, m.month));
            }
            if i > 0 && months[i - 1].end_exclusive() != m.start {
                return Err(TableError::Gap(m.start));
            }
            by_key.insert((m.year, m.month, m.is_leap), i);
        }
        Ok(Self { months, by_key })
    }

    /// First and last solar day covered.
    pub fn range(&self) -> (NaiveDate, NaiveDate) {
        let last = self.months.last().expect("non-empty");
        (
            self.months[0].start,
            last.end_exclusive() - Duration::days(1),
        )
    }

    pub fn month(&self, year: i32, month: u32, is_leap: bool) -> Option<&LunarMonth> {
        self.by_key
            .get(&(year, month, is_leap))
            .map(|i| &self.months[*i])
    }

    /// The leap month of a lunar year, 0 if none.
    pub fn leap_month(&self, year: i32) -> u32 {
        (1..=12)
            .find(|m| self.by_key.contains_key(&(year, *m, true)))
            .unwrap_or(0)
    }

    pub fn to_lunar(&self, date: NaiveDate) -> Option<LunarDate> {
        let i = self.months.partition_point(|m| m.start <= date);
        if i == 0 {
            return None;
        }
        let m = &self.months[i - 1];
        if date >= m.end_exclusive() {
            return None;
        }
        Some(LunarDate {
            year: m.year,
            month: m.month,
            day: (date - m.start).num_days() as u32 + 1,
            is_leap: m.is_leap,
        })
    }

    /// Exact conversion: `None` if the month does not exist or the day is past its end.
    pub fn to_solar(&self, d: LunarDate) -> Option<NaiveDate> {
        let m = self.month(d.year, d.month, d.is_leap)?;
        if d.day == 0 || d.day > m.days {
            return None;
        }
        Some(m.start + Duration::days(d.day as i64 - 1))
    }

    /// Like [`Self::to_solar`] but day 30 of a 29-day month becomes day 29 (ADR-0004 §5).
    pub fn to_solar_clamped(&self, d: LunarDate) -> Option<(NaiveDate, LunarDate)> {
        let m = self.month(d.year, d.month, d.is_leap)?;
        if d.day == 0 {
            return None;
        }
        let day = d.day.min(m.days);
        Some((
            m.start + Duration::days(day as i64 - 1),
            LunarDate { day, ..d },
        ))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// Lunar 2019/12 .. 2021/1, copied from the generated seed (2020 has a leap 4th month).
    pub fn sample() -> LunarCalendar {
        let rows = [
            (2019, 12, false, "2019-12-26", 30),
            (2020, 1, false, "2020-01-25", 29),
            (2020, 2, false, "2020-02-23", 30),
            (2020, 3, false, "2020-03-24", 30),
            (2020, 4, false, "2020-04-23", 30),
            (2020, 4, true, "2020-05-23", 29),
            (2020, 5, false, "2020-06-21", 30),
            (2020, 6, false, "2020-07-21", 29),
            (2020, 7, false, "2020-08-19", 29),
            (2020, 8, false, "2020-09-17", 30),
            (2020, 9, false, "2020-10-17", 29),
            (2020, 10, false, "2020-11-15", 29),
            (2020, 11, false, "2020-12-14", 30),
            (2020, 12, false, "2021-01-13", 30),
            (2021, 1, false, "2021-02-12", 29),
        ];
        LunarCalendar::from_months(
            rows.iter()
                .map(|(y, m, l, s, n)| LunarMonth {
                    year: *y,
                    month: *m,
                    is_leap: *l,
                    start: d(s),
                    days: *n,
                })
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn converts_both_ways() {
        let c = sample();
        let l = c.to_lunar(d("2020-05-23")).unwrap();
        assert_eq!(
            l,
            LunarDate {
                year: 2020,
                month: 4,
                day: 1,
                is_leap: true
            }
        );
        assert_eq!(c.to_solar(l), Some(d("2020-05-23")));
        assert_eq!(c.to_lunar(d("2021-02-11")).unwrap().day, 30);
        assert_eq!(c.leap_month(2020), 4);
        assert_eq!(c.leap_month(2021), 0);
    }

    #[test]
    fn out_of_range_and_missing_days() {
        let c = sample();
        assert_eq!(c.to_lunar(d("2019-12-25")), None);
        assert_eq!(c.to_lunar(d("2021-03-13")), None);
        // 2020/1 has 29 days
        let day30 = LunarDate {
            year: 2020,
            month: 1,
            day: 30,
            is_leap: false,
        };
        assert_eq!(c.to_solar(day30), None);
        assert_eq!(c.to_solar_clamped(day30).unwrap().0, d("2020-02-22"));
        assert_eq!(
            c.to_solar(LunarDate {
                year: 2021,
                month: 4,
                day: 1,
                is_leap: true
            }),
            None
        );
    }

    #[test]
    fn rejects_gaps() {
        let mut months: Vec<LunarMonth> = sample().months;
        months.remove(3);
        assert!(matches!(
            LunarCalendar::from_months(months),
            Err(TableError::Gap(_))
        ));
    }
}
