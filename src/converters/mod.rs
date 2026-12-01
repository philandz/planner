//! Repository rows ↔ proto messages.

use chrono::NaiveDate;

use crate::manager::biz::lunar::LunarDate;
use crate::manager::repository::{ContactRow, DateRow};
use crate::pb::service::planner as pb;

pub fn fmt_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn lunar_to_pb(l: LunarDate) -> pb::LunarDay {
    pb::LunarDay {
        year: l.year,
        month: l.month as i32,
        day: l.day as i32,
        is_leap: l.is_leap,
    }
}

/// `next` is filled by the caller (it needs the calendar and today).
pub fn date_to_pb(r: &DateRow, next: Option<pb::Occurrence>) -> pb::ImportantDate {
    let lunar = (r.calendar == "lunar").then_some(pb::LunarDay {
        year: r.lunar_year,
        month: r.lunar_month as i32,
        day: r.lunar_day as i32,
        is_leap: r.lunar_leap,
    });
    pb::ImportantDate {
        id: r.id.clone(),
        org_id: r.org_id.clone(),
        title: r.title.clone(),
        kind: r.kind.clone(),
        calendar: r.calendar.clone(),
        solar_date: r.solar_date.map(fmt_date).unwrap_or_default(),
        lunar,
        repeat: r.repeat_rule.clone(),
        leap_policy: r.leap_policy.clone(),
        note: r.note.clone(),
        contact_id: r.contact_id.clone().unwrap_or_default(),
        budget_id: r.budget_id.clone().unwrap_or_default(),
        category_id: r.category_id.clone().unwrap_or_default(),
        remind_days_before: r.remind_days_before.clone(),
        assignee_user_id: r.assignee_user_id.clone().unwrap_or_default(),
        created_by: r.created_by.clone(),
        created_at: r.created_at,
        updated_at: r.updated_at,
        next,
    }
}

pub fn contact_to_pb(c: &ContactRow) -> pb::Contact {
    pb::Contact {
        id: c.id.clone(),
        org_id: c.org_id.clone(),
        name: c.name.clone(),
        relation: c.relation.clone(),
        phone: c.phone.clone(),
        email: c.email.clone(),
        note: c.note.clone(),
        created_by: c.created_by.clone(),
        created_at: c.created_at,
        updated_at: c.updated_at,
    }
}
