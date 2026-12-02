//! Repository rows ↔ proto messages.

use chrono::NaiveDate;

use crate::manager::biz::lunar::LunarDate;
use crate::manager::repository::{ContactRow, DateRow, ItemRow, ProjectRow, TaskRow};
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

pub fn task_to_pb(t: &TaskRow) -> pb::Task {
    pb::Task {
        id: t.id.clone(),
        org_id: t.org_id.clone(),
        project_id: t.project_id.clone().unwrap_or_default(),
        parent_id: t.parent_id.clone().unwrap_or_default(),
        title: t.title.clone(),
        note: t.note.clone(),
        status: t.status.clone(),
        priority: t.priority,
        due_date: t.due_date.map(fmt_date).unwrap_or_default(),
        due_time: t.due_time.clone().unwrap_or_default(),
        tz: t.tz.clone(),
        repeat: t.repeat_rule.clone(),
        estimate_minutes: t.estimate_minutes,
        date_id: t.date_id.clone().unwrap_or_default(),
        budget_id: t.budget_id.clone().unwrap_or_default(),
        assignee_user_id: t.assignee_user_id.clone().unwrap_or_default(),
        remind_days_before: t.remind_days_before.clone(),
        sort_order: t.sort_order,
        completed_at: t.completed_at.unwrap_or(0),
        completed_by: t.completed_by.clone().unwrap_or_default(),
        created_by: t.created_by.clone(),
        created_at: t.created_at,
        updated_at: t.updated_at,
        subtask_count: t.subtask_count,
        subtask_done: t.subtask_done,
    }
}

pub fn project_to_pb(p: &ProjectRow) -> pb::Project {
    pb::Project {
        id: p.id.clone(),
        org_id: p.org_id.clone(),
        name: p.name.clone(),
        color: p.color.clone(),
        note: p.note.clone(),
        budget_id: p.budget_id.clone().unwrap_or_default(),
        archived: p.archived,
        open_count: p.open_count,
        done_count: p.done_count,
        created_by: p.created_by.clone(),
        created_at: p.created_at,
        updated_at: p.updated_at,
    }
}

pub fn item_to_pb(it: &ItemRow) -> pb::Item {
    let date = |d: Option<NaiveDate>| d.map(fmt_date).unwrap_or_default();
    pb::Item {
        id: it.id.clone(),
        org_id: it.org_id.clone(),
        name: it.name.clone(),
        category: it.category.clone(),
        location: it.location.clone(),
        purchase_date: date(it.purchase_date),
        price: it.price,
        currency: it.currency.clone(),
        warranty_until: date(it.warranty_until),
        warranty_date_id: it.warranty_date_id.clone().unwrap_or_default(),
        maintenance_repeat: it.maintenance_repeat.clone(),
        maintenance_task_id: it.maintenance_task_id.clone().unwrap_or_default(),
        maintenance_due: date(it.maintenance_due),
        budget_id: it.budget_id.clone().unwrap_or_default(),
        entry_id: it.entry_id.clone().unwrap_or_default(),
        note: it.note.clone(),
        created_by: it.created_by.clone(),
        created_at: it.created_at,
        updated_at: it.updated_at,
    }
}
