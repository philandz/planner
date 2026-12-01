//! Input validation. Everything here is pure; biz adds the checks that need the database.

use chrono::NaiveDate;
use tonic::Status;

use crate::manager::biz::lunar::{LunarCalendar, LunarDate};
use crate::pb::service::planner as pb;

pub const KINDS: [&str; 11] = [
    "birthday",
    "death_anniversary",
    "anniversary",
    "holiday",
    "document_expiry",
    "contract",
    "warranty",
    "payment",
    "maturity",
    "domain",
    "other",
];
pub const MAX_REMINDERS: usize = 5;
pub const MAX_REMIND_DAYS: i32 = 365;

pub fn user_id_from_metadata(meta: &tonic::metadata::MetadataMap) -> Result<String, Status> {
    meta.get("x-user-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Status::unauthenticated("missing x-user-id metadata"))
}

pub fn id(field: &str, v: &str) -> Result<(), Status> {
    if v.is_empty() || v.len() > 36 {
        return Err(Status::invalid_argument(format!("{field} is required")));
    }
    Ok(())
}

fn optional_id(field: &str, v: &str) -> Result<Option<String>, Status> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(None);
    }
    if v.len() > 36 {
        return Err(Status::invalid_argument(format!("{field} is too long")));
    }
    Ok(Some(v.to_string()))
}

pub fn parse_date(field: &str, v: &str) -> Result<NaiveDate, Status> {
    NaiveDate::parse_from_str(v.trim(), "%Y-%m-%d")
        .map_err(|_| Status::invalid_argument(format!("{field} must be YYYY-MM-DD")))
}

fn text(field: &str, v: &str, max: usize, required: bool) -> Result<String, Status> {
    let v = v.trim();
    if required && v.is_empty() {
        return Err(Status::invalid_argument(format!("{field} is required")));
    }
    if v.chars().count() > max {
        return Err(Status::invalid_argument(format!(
            "{field} must be at most {max} characters"
        )));
    }
    Ok(v.to_string())
}

/// A date input, checked and normalised.
#[derive(Debug, Clone, PartialEq)]
pub struct DateFields {
    pub title: String,
    pub kind: String,
    pub calendar: String,
    pub solar_date: Option<NaiveDate>,
    pub lunar: LunarDate,
    pub repeat_rule: String,
    pub leap_policy: String,
    pub note: String,
    pub contact_id: Option<String>,
    pub budget_id: Option<String>,
    pub category_id: Option<String>,
    pub remind_days_before: Vec<i32>,
    pub assignee_user_id: Option<String>,
}

pub fn date_input(
    input: Option<&pb::ImportantDateInput>,
    cal: &LunarCalendar,
) -> Result<DateFields, Status> {
    let i = input.ok_or_else(|| Status::invalid_argument("date is required"))?;
    let title = text("title", &i.title, 200, true)?;
    if !KINDS.contains(&i.kind.as_str()) {
        return Err(Status::invalid_argument("kind is not supported"));
    }
    let repeat_rule = match i.repeat.as_str() {
        "" | "yearly" => "yearly",
        "none" => "none",
        _ => return Err(Status::invalid_argument("repeat must be none or yearly")),
    }
    .to_string();
    let (first, last) = cal.range();

    let (calendar, solar_date, lunar, leap_policy) = match i.calendar.as_str() {
        "" | "solar" => {
            let d = parse_date("solar_date", &i.solar_date)?;
            if d < first || d > last {
                return Err(Status::invalid_argument(format!(
                    "solar_date must be between {first} and {last}"
                )));
            }
            let lunar = cal.to_lunar(d).expect("in range");
            ("solar", Some(d), lunar, "normal")
        }
        "lunar" => {
            let l = i
                .lunar
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("lunar is required"))?;
            if !(1..=12).contains(&l.month) || !(1..=30).contains(&l.day) {
                return Err(Status::invalid_argument(
                    "lunar month must be 1-12 and day 1-30",
                ));
            }
            let lunar = LunarDate {
                year: l.year,
                month: l.month as u32,
                day: l.day as u32,
                is_leap: l.is_leap,
            };
            let solar = if l.year == 0 {
                if repeat_rule == "none" {
                    return Err(Status::invalid_argument(
                        "a one-off lunar date needs its year",
                    ));
                }
                None
            } else {
                // The original day must exist: its year, its (leap) month, its day.
                Some(cal.to_solar(lunar).ok_or_else(|| {
                    Status::invalid_argument(
                        "that lunar day does not exist (check the year, leap month and day)",
                    )
                })?)
            };
            let policy = match i.leap_policy.as_str() {
                "" | "normal" => "normal",
                "include_leap" => "include_leap",
                _ => {
                    return Err(Status::invalid_argument(
                        "leap_policy must be normal or include_leap",
                    ))
                }
            };
            ("lunar", solar, lunar, policy)
        }
        _ => return Err(Status::invalid_argument("calendar must be solar or lunar")),
    };

    let mut remind: Vec<i32> = i.remind_days_before.clone();
    if remind.iter().any(|d| !(0..=MAX_REMIND_DAYS).contains(d)) {
        return Err(Status::invalid_argument(format!(
            "remind_days_before values must be 0-{MAX_REMIND_DAYS}"
        )));
    }
    remind.sort_unstable_by(|a, b| b.cmp(a));
    remind.dedup();
    if remind.len() > MAX_REMINDERS {
        return Err(Status::invalid_argument(format!(
            "at most {MAX_REMINDERS} reminders"
        )));
    }

    Ok(DateFields {
        title,
        kind: i.kind.clone(),
        calendar: calendar.to_string(),
        solar_date,
        lunar,
        repeat_rule,
        leap_policy: leap_policy.to_string(),
        note: text("note", &i.note, 2000, false)?,
        contact_id: optional_id("contact_id", &i.contact_id)?,
        budget_id: optional_id("budget_id", &i.budget_id)?,
        category_id: optional_id("category_id", &i.category_id)?,
        remind_days_before: remind,
        assignee_user_id: optional_id("assignee_user_id", &i.assignee_user_id)?,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContactFields {
    pub name: String,
    pub relation: String,
    pub phone: String,
    pub email: String,
    pub note: String,
}

pub fn contact_input(input: Option<&pb::ContactInput>) -> Result<ContactFields, Status> {
    let c = input.ok_or_else(|| Status::invalid_argument("contact is required"))?;
    let email = text("email", &c.email, 160, false)?;
    if !email.is_empty() && (!email.contains('@') || email.contains(char::is_whitespace)) {
        return Err(Status::invalid_argument("email is not valid"));
    }
    Ok(ContactFields {
        name: text("name", &c.name, 120, true)?,
        relation: text("relation", &c.relation, 60, false)?,
        phone: text("phone", &c.phone, 32, false)?,
        email,
        note: text("note", &c.note, 2000, false)?,
    })
}

/// `from..=to`, at most [`crate::manager::biz::recurrence::MAX_WINDOW_DAYS`] days.
pub fn window(from: &str, to: &str) -> Result<(NaiveDate, NaiveDate), Status> {
    let f = parse_date("from", from)?;
    let t = parse_date("to", to)?;
    if t < f {
        return Err(Status::invalid_argument("to must not be before from"));
    }
    if (t - f).num_days() > crate::manager::biz::recurrence::MAX_WINDOW_DAYS {
        return Err(Status::invalid_argument(
            "the window is limited to 400 days",
        ));
    }
    Ok((f, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::biz::lunar::tests::{d, sample};

    fn input() -> pb::ImportantDateInput {
        pb::ImportantDateInput {
            title: "  Sinh nhật mẹ ".into(),
            kind: "birthday".into(),
            calendar: "solar".into(),
            solar_date: "2020-06-01".into(),
            remind_days_before: vec![1, 7, 7, 0],
            ..Default::default()
        }
    }

    #[test]
    fn normalises_a_solar_date() {
        let f = date_input(Some(&input()), &sample()).unwrap();
        assert_eq!(f.title, "Sinh nhật mẹ");
        assert_eq!(f.repeat_rule, "yearly");
        assert_eq!(f.solar_date, Some(d("2020-06-01")));
        assert_eq!(f.lunar.month, 4); // 1/6/2020 = 10/4 nhuận
        assert!(f.lunar.is_leap);
        assert_eq!(f.remind_days_before, vec![7, 1, 0]);
    }

    #[test]
    fn checks_lunar_input() {
        let cal = sample();
        let mut i = input();
        i.calendar = "lunar".into();
        i.lunar = Some(pb::LunarDay {
            year: 0,
            month: 1,
            day: 30,
            is_leap: false,
        });
        assert!(date_input(Some(&i), &cal).unwrap().solar_date.is_none());

        // 2020/1 has 29 days: with the year known, day 30 does not exist.
        i.lunar = Some(pb::LunarDay {
            year: 2020,
            month: 1,
            day: 30,
            is_leap: false,
        });
        assert!(date_input(Some(&i), &cal).is_err());

        i.lunar = Some(pb::LunarDay {
            year: 2020,
            month: 4,
            day: 10,
            is_leap: true,
        });
        assert_eq!(
            date_input(Some(&i), &cal).unwrap().solar_date,
            Some(d("2020-06-01"))
        );

        i.lunar = Some(pb::LunarDay {
            year: 0,
            month: 4,
            day: 10,
            is_leap: false,
        });
        i.repeat = "none".into();
        assert!(date_input(Some(&i), &cal).is_err());
    }

    #[test]
    fn rejects_bad_values() {
        let cal = sample();
        for f in [
            |i: &mut pb::ImportantDateInput| i.kind = "party".into(),
            |i: &mut pb::ImportantDateInput| i.title = " ".into(),
            |i: &mut pb::ImportantDateInput| i.solar_date = "1/6/2020".into(),
            |i: &mut pb::ImportantDateInput| i.solar_date = "1800-01-01".into(),
            |i: &mut pb::ImportantDateInput| i.remind_days_before = vec![400],
            |i: &mut pb::ImportantDateInput| i.remind_days_before = vec![1, 2, 3, 4, 5, 6],
            |i: &mut pb::ImportantDateInput| i.calendar = "hijri".into(),
        ] {
            let mut i = input();
            f(&mut i);
            assert!(date_input(Some(&i), &cal).is_err(), "{i:?}");
        }
    }

    #[test]
    fn windows() {
        assert!(window("2026-01-01", "2026-12-31").is_ok());
        assert!(window("2026-01-01", "2027-03-01").is_err());
        assert!(window("2026-02-01", "2026-01-01").is_err());
    }
}
