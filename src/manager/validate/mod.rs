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

/// A task input, checked and normalised.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskFields {
    pub title: String,
    pub note: String,
    pub project_id: Option<String>,
    pub parent_id: Option<String>,
    pub priority: i32,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub repeat: Option<crate::manager::biz::recurrence::Repeat>,
    pub estimate_minutes: i32,
    pub date_id: Option<String>,
    pub budget_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub remind_days_before: Vec<i32>,
}

fn reminders(days: &[i32]) -> Result<Vec<i32>, Status> {
    let mut remind: Vec<i32> = days.to_vec();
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
    Ok(remind)
}

pub fn task_input(input: Option<&pb::TaskInput>) -> Result<TaskFields, Status> {
    let i = input.ok_or_else(|| Status::invalid_argument("task is required"))?;
    let due_date = if i.due_date.trim().is_empty() {
        None
    } else {
        let d = parse_date("due_date", &i.due_date)?;
        if !(2000..=2199).contains(&chrono::Datelike::year(&d)) {
            return Err(Status::invalid_argument(
                "due_date must be between 2000 and 2199",
            ));
        }
        Some(d)
    };
    let due_time = match i.due_time.trim() {
        "" => None,
        t => {
            chrono::NaiveTime::parse_from_str(t, "%H:%M")
                .map_err(|_| Status::invalid_argument("due_time must be HH:MM"))?;
            if due_date.is_none() {
                return Err(Status::invalid_argument("due_time needs a due_date"));
            }
            Some(t.to_string())
        }
    };
    let repeat = crate::manager::biz::recurrence::Repeat::parse(&i.repeat)
        .map_err(|e| Status::invalid_argument(format!("repeat: {e}")))?;
    if repeat.is_some() && due_date.is_none() {
        return Err(Status::invalid_argument(
            "a repeating task needs a due_date",
        ));
    }
    let remind = reminders(&i.remind_days_before)?;
    if !remind.is_empty() && due_date.is_none() {
        return Err(Status::invalid_argument("reminders need a due_date"));
    }
    if !(0..=3).contains(&i.priority) {
        return Err(Status::invalid_argument("priority must be 0-3"));
    }
    if !(0..=10_000).contains(&i.estimate_minutes) {
        return Err(Status::invalid_argument("estimate_minutes must be 0-10000"));
    }
    Ok(TaskFields {
        title: text("title", &i.title, 300, true)?,
        note: text("note", &i.note, 5000, false)?,
        project_id: optional_id("project_id", &i.project_id)?,
        parent_id: optional_id("parent_id", &i.parent_id)?,
        priority: i.priority,
        due_date,
        due_time,
        repeat,
        estimate_minutes: i.estimate_minutes,
        date_id: optional_id("date_id", &i.date_id)?,
        budget_id: optional_id("budget_id", &i.budget_id)?,
        assignee_user_id: optional_id("assignee_user_id", &i.assignee_user_id)?,
        remind_days_before: remind,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectFields {
    pub name: String,
    pub color: String,
    pub note: String,
    pub budget_id: Option<String>,
    pub archived: bool,
}

pub fn project_input(input: Option<&pb::ProjectInput>) -> Result<ProjectFields, Status> {
    let p = input.ok_or_else(|| Status::invalid_argument("project is required"))?;
    let color = p.color.trim().to_string();
    let hex = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !color.is_empty() && !hex {
        return Err(Status::invalid_argument("color must be #RRGGBB"));
    }
    Ok(ProjectFields {
        name: text("name", &p.name, 120, true)?,
        color,
        note: text("note", &p.note, 2000, false)?,
        budget_id: optional_id("budget_id", &p.budget_id)?,
        archived: p.archived,
    })
}

/// An event input, checked and normalised.
#[derive(Debug, Clone, PartialEq)]
pub struct EventFields {
    pub calendar_id: Option<String>,
    pub title: String,
    pub note: String,
    pub location: String,
    pub all_day: bool,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub repeat: Option<crate::manager::biz::recurrence::Repeat>,
    pub repeat_until: Option<NaiveDate>,
}

/// Longest single event (a trip, a holiday).
pub const MAX_EVENT_DAYS: i64 = 90;

pub fn event_input(input: Option<&pb::EventInput>) -> Result<EventFields, Status> {
    let i = input.ok_or_else(|| Status::invalid_argument("event is required"))?;
    let start_date = parse_date("start_date", &i.start_date)?;
    if !(2000..=2199).contains(&chrono::Datelike::year(&start_date)) {
        return Err(Status::invalid_argument(
            "start_date must be between 2000 and 2199",
        ));
    }
    let end_date = if i.end_date.trim().is_empty() {
        start_date
    } else {
        parse_date("end_date", &i.end_date)?
    };
    if end_date < start_date {
        return Err(Status::invalid_argument(
            "end_date must not be before start_date",
        ));
    }
    if (end_date - start_date).num_days() > MAX_EVENT_DAYS {
        return Err(Status::invalid_argument(format!(
            "an event lasts at most {MAX_EVENT_DAYS} days"
        )));
    }
    let time = |field: &str, v: &str| -> Result<Option<String>, Status> {
        match v.trim() {
            "" => Ok(None),
            t => chrono::NaiveTime::parse_from_str(t, "%H:%M")
                .map(|_| Some(t.to_string()))
                .map_err(|_| Status::invalid_argument(format!("{field} must be HH:MM"))),
        }
    };
    let (start_time, end_time) = if i.all_day {
        (None, None)
    } else {
        let s = time("start_time", &i.start_time)?
            .ok_or_else(|| Status::invalid_argument("a timed event needs start_time"))?;
        let e = time("end_time", &i.end_time)?.unwrap_or_else(|| s.clone());
        if end_date == start_date && e < s {
            return Err(Status::invalid_argument(
                "end_time must not be before start_time",
            ));
        }
        (Some(s), Some(e))
    };
    let repeat = crate::manager::biz::recurrence::Repeat::parse(&i.repeat)
        .map_err(|e| Status::invalid_argument(format!("repeat: {e}")))?;
    let repeat_until = match (repeat, i.repeat_until.trim()) {
        (_, "") => None,
        (None, _) => return Err(Status::invalid_argument("repeat_until needs a repeat")),
        (Some(_), u) => {
            let u = parse_date("repeat_until", u)?;
            if u < start_date {
                return Err(Status::invalid_argument(
                    "repeat_until must not be before start_date",
                ));
            }
            Some(u)
        }
    };
    Ok(EventFields {
        calendar_id: optional_id("calendar_id", &i.calendar_id)?,
        title: text("title", &i.title, 300, true)?,
        note: text("note", &i.note, 5000, false)?,
        location: text("location", &i.location, 300, false)?,
        all_day: i.all_day,
        start_date,
        end_date,
        start_time,
        end_time,
        repeat,
        repeat_until,
    })
}

pub fn calendar_input(input: Option<&pb::CalendarInput>) -> Result<(String, String), Status> {
    let c = input.ok_or_else(|| Status::invalid_argument("calendar is required"))?;
    let p = project_input(Some(&pb::ProjectInput {
        name: c.name.clone(),
        color: c.color.clone(),
        ..Default::default()
    }))?;
    Ok((p.name, p.color))
}

pub const ITEM_CATEGORIES: [&str; 6] = [
    "electronics",
    "appliance",
    "vehicle",
    "furniture",
    "document",
    "other",
];

/// An inventory item input, checked and normalised (Life OS M7.4).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemFields {
    pub name: String,
    pub category: String,
    pub location: String,
    pub purchase_date: Option<NaiveDate>,
    pub price: f64,
    pub currency: String,
    pub warranty_until: Option<NaiveDate>,
    pub maintenance_repeat: String,
    pub maintenance_start: Option<NaiveDate>,
    pub budget_id: Option<String>,
    pub entry_id: Option<String>,
    pub note: String,
}

fn optional_date(field: &str, v: &str) -> Result<Option<NaiveDate>, Status> {
    if v.trim().is_empty() {
        Ok(None)
    } else {
        parse_date(field, v).map(Some)
    }
}

pub fn item_input(input: Option<&pb::ItemInput>) -> Result<ItemFields, Status> {
    let it = input.ok_or_else(|| Status::invalid_argument("item is required"))?;
    let category = if it.category.trim().is_empty() {
        "other"
    } else {
        it.category.trim()
    };
    if !ITEM_CATEGORIES.contains(&category) {
        return Err(Status::invalid_argument("unknown category"));
    }
    if !it.price.is_finite() || it.price < 0.0 || it.price > 1e15 {
        return Err(Status::invalid_argument("price must be a positive number"));
    }
    let currency = if it.currency.trim().is_empty() {
        "VND".to_string()
    } else {
        it.currency.trim().to_ascii_uppercase()
    };
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(Status::invalid_argument("currency must be a 3-letter code"));
    }
    let repeat = it.maintenance_repeat.trim().to_string();
    crate::manager::biz::recurrence::Repeat::parse(&repeat)
        .map_err(|e| Status::invalid_argument(format!("maintenance_repeat: {e}")))?;
    if repeat.len() > 60 {
        return Err(Status::invalid_argument("maintenance_repeat is too long"));
    }
    Ok(ItemFields {
        name: text("name", &it.name, 200, true)?,
        category: category.to_string(),
        location: text("location", &it.location, 120, false)?,
        purchase_date: optional_date("purchase_date", &it.purchase_date)?,
        price: it.price,
        currency,
        warranty_until: optional_date("warranty_until", &it.warranty_until)?,
        maintenance_repeat: repeat,
        maintenance_start: optional_date("maintenance_start", &it.maintenance_start)?,
        budget_id: optional_id("budget_id", &it.budget_id)?,
        entry_id: optional_id("entry_id", &it.entry_id)?,
        note: text("note", &it.note, 2000, false)?,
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
    fn task_inputs() {
        let ok = pb::TaskInput {
            title: " Mua hoa ".into(),
            due_date: "2026-12-05".into(),
            due_time: "08:30".into(),
            repeat: "freq=weekly".into(),
            remind_days_before: vec![0, 1],
            priority: 2,
            ..Default::default()
        };
        let f = task_input(Some(&ok)).unwrap();
        assert_eq!(f.title, "Mua hoa");
        assert_eq!(f.repeat.unwrap().to_rule(), "FREQ=WEEKLY;INTERVAL=1");
        assert_eq!(f.remind_days_before, vec![1, 0]);
        for bad in [
            pb::TaskInput {
                title: "x".into(),
                due_time: "08:30".into(),
                ..Default::default()
            },
            pb::TaskInput {
                title: "x".into(),
                repeat: "FREQ=DAILY".into(),
                ..Default::default()
            },
            pb::TaskInput {
                title: "x".into(),
                remind_days_before: vec![0],
                ..Default::default()
            },
            pb::TaskInput {
                title: "x".into(),
                priority: 4,
                ..Default::default()
            },
            pb::TaskInput {
                title: "x".into(),
                due_date: "2026-12-05".into(),
                due_time: "25:00".into(),
                ..Default::default()
            },
            pb::TaskInput {
                title: "".into(),
                ..Default::default()
            },
        ] {
            assert!(task_input(Some(&bad)).is_err(), "{bad:?}");
        }
        assert!(project_input(Some(&pb::ProjectInput {
            name: "Nhà".into(),
            color: "#12ab9F".into(),
            ..Default::default()
        }))
        .is_ok());
        assert!(project_input(Some(&pb::ProjectInput {
            name: "Nhà".into(),
            color: "red".into(),
            ..Default::default()
        }))
        .is_err());
    }

    #[test]
    fn event_inputs() {
        let base = pb::EventInput {
            title: "Họp".into(),
            start_date: "2026-12-05".into(),
            start_time: "19:00".into(),
            end_time: "20:00".into(),
            repeat: "FREQ=WEEKLY".into(),
            repeat_until: "2027-03-01".into(),
            ..Default::default()
        };
        let f = event_input(Some(&base)).unwrap();
        assert_eq!(f.end_date, f.start_date);
        assert_eq!(f.end_time.as_deref(), Some("20:00"));
        let all_day = event_input(Some(&pb::EventInput {
            all_day: true,
            ..base.clone()
        }))
        .unwrap();
        assert_eq!(all_day.start_time, None);
        for bad in [
            pb::EventInput {
                start_time: "".into(),
                ..base.clone()
            },
            pb::EventInput {
                end_time: "18:00".into(),
                ..base.clone()
            },
            pb::EventInput {
                end_date: "2026-12-04".into(),
                ..base.clone()
            },
            pb::EventInput {
                end_date: "2027-06-01".into(),
                ..base.clone()
            },
            pb::EventInput {
                repeat: "".into(),
                ..base.clone()
            },
            pb::EventInput {
                repeat_until: "2026-12-01".into(),
                ..base.clone()
            },
            pb::EventInput {
                title: " ".into(),
                ..base.clone()
            },
        ] {
            assert!(event_input(Some(&bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn windows() {
        assert!(window("2026-01-01", "2026-12-31").is_ok());
        assert!(window("2026-01-01", "2027-03-01").is_err());
        assert!(window("2026-02-01", "2026-01-01").is_err());
    }

    #[test]
    fn item_inputs() {
        let ok = pb::ItemInput {
            name: " Tủ lạnh ".into(),
            category: "appliance".into(),
            price: 12_990_000.0,
            currency: "vnd".into(),
            warranty_until: "2028-12-02".into(),
            maintenance_repeat: "FREQ=MONTHLY;INTERVAL=6".into(),
            ..Default::default()
        };
        let f = item_input(Some(&ok)).unwrap();
        assert_eq!((f.name.as_str(), f.currency.as_str()), ("Tủ lạnh", "VND"));
        assert_eq!(f.warranty_until, NaiveDate::from_ymd_opt(2028, 12, 2));
        for bad in [
            pb::ItemInput {
                name: "".into(),
                ..ok.clone()
            },
            pb::ItemInput {
                category: "pet".into(),
                ..ok.clone()
            },
            pb::ItemInput {
                price: -1.0,
                ..ok.clone()
            },
            pb::ItemInput {
                currency: "dong".into(),
                ..ok.clone()
            },
            pb::ItemInput {
                warranty_until: "2/12/2028".into(),
                ..ok.clone()
            },
            pb::ItemInput {
                maintenance_repeat: "FREQ=HOURLY".into(),
                ..ok.clone()
            },
        ] {
            assert!(item_input(Some(&bad)).is_err(), "{bad:?}");
        }
    }
}
