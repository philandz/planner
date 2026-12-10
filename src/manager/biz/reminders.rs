//! Reminders for important dates (ADR-0003 §5).
//!
//! A sweep runs at start-up and then daily. For each date with reminder rules it finds the
//! occurrences that a rule points at today, allowing [`CATCH_UP_DAYS`] of lateness (service down,
//! date added late). Each reminder is written to `planner_reminder_sent` in the same transaction
//! as its outbox event, so it is sent exactly once whatever the restarts or replicas.

use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, TimeZone, Utc};
use chrono_tz::Asia::Ho_Chi_Minh;
use philand_event::{
    deterministic_event_id, MySqlOutbox, NotifyCategory, NotifyEvent, NotifySeverity,
};
use serde_json::json;

use super::dates::rule_of;
use super::lunar::LunarCalendar;
use super::recurrence;
use super::PlannerBiz;
use crate::converters::fmt_date;
use crate::manager::repository::{DateRow, TaskRow, ITEM_DATE, ITEM_TASK};

/// A reminder may go out up to this many days late, as long as the occurrence is still ahead.
pub const CATCH_UP_DAYS: i64 = 3;
const PAGE: i64 = 200;
const SOURCE: &str = "planner";
pub const EVENT_TYPE: &str = "planner.date_upcoming";
pub const TASK_EVENT_TYPE: &str = "planner.task_due";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Due {
    pub occurrence: NaiveDate,
    pub days_before: i32,
    pub years: Option<i32>,
}

/// Reminders of one date due today. Pure.
pub fn plan(row: &DateRow, cal: &LunarCalendar, today: NaiveDate) -> Vec<Due> {
    let Some(rule) = rule_of(row) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &n in &row.remind_days_before {
        let target = today + ChronoDuration::days(n as i64);
        let from = (target - ChronoDuration::days(CATCH_UP_DAYS)).max(today);
        for o in recurrence::occurrences(&rule, cal, from, target) {
            out.push(Due {
                occurrence: o.date,
                days_before: n,
                years: o.years,
            });
        }
    }
    out
}

/// Reminders of one open task due today: the due date is its only occurrence. Pure.
pub fn plan_task(row: &TaskRow, today: NaiveDate) -> Vec<Due> {
    let Some(due) = row.due_date.filter(|_| row.status == "open") else {
        return Vec::new();
    };
    row.remind_days_before
        .iter()
        .filter(|&&n| {
            let target = today + ChronoDuration::days(n as i64);
            let from = (target - ChronoDuration::days(CATCH_UP_DAYS)).max(today);
            due >= from && due <= target
        })
        .map(|&n| Due {
            occurrence: due,
            days_before: n,
            years: None,
        })
        .collect()
}

pub fn task_event_for(row: &TaskRow, d: &Due, today: NaiveDate, recipient: &str) -> NotifyEvent {
    let days = (d.occurrence - today).num_days();
    let date = fmt_date(d.occurrence);
    let key = format!("planner:task:{}:{date}:d{}", row.id, d.days_before);
    let fallback = if days == 0 {
        format!("Due today: {}", row.title)
    } else {
        format!("Due in {days} days ({date}): {}", row.title)
    };
    NotifyEvent::new(
        SOURCE,
        TASK_EVENT_TYPE,
        NotifyCategory::Reminder,
        vec![recipient.to_string()],
        fallback,
    )
    .event_id(deterministic_event_id(&key))
    .severity(if days == 0 {
        NotifySeverity::Warning
    } else {
        NotifySeverity::Info
    })
    .org(&row.org_id)
    .params(json!({
        "title": row.title,
        "date": date,
        "time": row.due_time.clone().unwrap_or_default(),
        "days": days,
    }))
    .link(format!("/tasks?focus={}", row.id))
    .dedup_key(key)
}

pub fn dedup_key(date_id: &str, d: &Due) -> String {
    format!(
        "planner:date:{date_id}:{}:d{}",
        fmt_date(d.occurrence),
        d.days_before
    )
}

pub fn event_for(row: &DateRow, d: &Due, today: NaiveDate, recipient: &str) -> NotifyEvent {
    let days = (d.occurrence - today).num_days();
    let date = fmt_date(d.occurrence);
    let key = dedup_key(&row.id, d);
    let fallback = if days == 0 {
        format!("Today: {}", row.title)
    } else {
        format!("In {days} days ({date}): {}", row.title)
    };
    NotifyEvent::new(
        SOURCE,
        EVENT_TYPE,
        NotifyCategory::Reminder,
        vec![recipient.to_string()],
        fallback,
    )
    .event_id(deterministic_event_id(&key))
    .severity(if days == 0 {
        NotifySeverity::Warning
    } else {
        NotifySeverity::Info
    })
    .org(&row.org_id)
    .params(json!({
        "title": row.title,
        "kind": row.kind,
        "calendar": row.calendar,
        "date": date,
        "days": days,
        "years": d.years.unwrap_or(0),
    }))
    .link(format!("/dates?focus={}", row.id))
    .dedup_key(key)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SweepStats {
    pub dates: u32,
    pub tasks: u32,
    pub enqueued: u32,
    pub already_sent: u32,
    pub no_recipient: u32,
    pub module_off: u32,
}

impl PlannerBiz {
    /// Who gets an item's reminders: the person in charge, else the creator, if still a member.
    async fn recipient(
        &self,
        org_id: &str,
        assignee: Option<&str>,
        created_by: &str,
    ) -> anyhow::Result<Option<String>> {
        for user in [assignee, Some(created_by)].into_iter().flatten() {
            if self.orgs.role(user, org_id).await?.is_member() {
                return Ok(Some(user.to_string()));
            }
        }
        Ok(None)
    }

    /// One pass over every date with reminders. Safe to run any number of times.
    pub async fn sweep_reminders(
        &self,
        outbox: &MySqlOutbox,
        today: NaiveDate,
    ) -> anyhow::Result<SweepStats> {
        let mut stats = SweepStats::default();
        let mut after = String::new();
        loop {
            let page = self
                .repo
                .list_dates_with_reminders_after(&after, PAGE)
                .await?;
            let Some(last) = page.last() else { break };
            after = last.id.clone();
            for row in page {
                stats.dates += 1;
                let due = plan(&row, &self.cal, today);
                if due.is_empty() {
                    continue;
                }
                if !self.orgs.module_enabled(&row.org_id, super::MODULE).await? {
                    stats.module_off += due.len() as u32;
                    continue;
                }
                let Some(user) = self
                    .recipient(
                        &row.org_id,
                        row.assignee_user_id.as_deref(),
                        &row.created_by,
                    )
                    .await?
                else {
                    stats.no_recipient += due.len() as u32;
                    continue;
                };
                for d in due {
                    let ev = event_for(&row, &d, today, &user);
                    if self
                        .repo
                        .record_reminder(
                            outbox,
                            ITEM_DATE,
                            &row.id,
                            d.occurrence,
                            d.days_before,
                            &ev,
                            self.now_ts(),
                        )
                        .await?
                    {
                        stats.enqueued += 1;
                    } else {
                        stats.already_sent += 1;
                    }
                }
            }
        }

        let mut after = String::new();
        loop {
            let page = self
                .repo
                .list_tasks_with_reminders_after(&after, PAGE)
                .await?;
            let Some(last) = page.last() else { break };
            after = last.id.clone();
            for row in page {
                stats.tasks += 1;
                let due = plan_task(&row, today);
                if due.is_empty() {
                    continue;
                }
                if !self.orgs.module_enabled(&row.org_id, super::MODULE).await? {
                    stats.module_off += due.len() as u32;
                    continue;
                }
                let Some(user) = self
                    .recipient(
                        &row.org_id,
                        row.assignee_user_id.as_deref(),
                        &row.created_by,
                    )
                    .await?
                else {
                    stats.no_recipient += due.len() as u32;
                    continue;
                };
                for d in due {
                    let ev = task_event_for(&row, &d, today, &user);
                    if self
                        .repo
                        .record_reminder(
                            outbox,
                            ITEM_TASK,
                            &row.id,
                            d.occurrence,
                            d.days_before,
                            &ev,
                            self.now_ts(),
                        )
                        .await?
                    {
                        stats.enqueued += 1;
                    } else {
                        stats.already_sent += 1;
                    }
                }
            }
        }
        Ok(stats)
    }
}

/// Delay until the next `hour:00` Asia/Ho_Chi_Minh strictly after `now`.
pub fn delay_until_next_run(now: DateTime<Utc>, hour: u32) -> Duration {
    let local = now.with_timezone(&Ho_Chi_Minh);
    let mut day = local.date_naive();
    loop {
        if let Some(t) = Ho_Chi_Minh
            .from_local_datetime(&day.and_hms_opt(hour.min(23), 0, 0).expect("valid time"))
            .earliest()
        {
            let t = t.with_timezone(&Utc);
            if t > now {
                return (t - now).to_std().unwrap_or(Duration::from_secs(60));
            }
        }
        day += ChronoDuration::days(1);
    }
}

/// Sweeps once shortly after start-up, then daily at `hour` (Asia/Ho_Chi_Minh).
pub async fn run_daily(biz: std::sync::Arc<PlannerBiz>, outbox: MySqlOutbox, hour: u32) {
    let mut wait = Duration::from_secs(30);
    loop {
        tokio::time::sleep(wait).await;
        let today = biz.today();
        match biz.sweep_reminders(&outbox, today).await {
            Ok(s) => tracing::info!(
                dates = s.dates,
                tasks = s.tasks,
                enqueued = s.enqueued,
                already_sent = s.already_sent,
                no_recipient = s.no_recipient,
                module_off = s.module_off,
                "planner reminders sweep done"
            ),
            Err(e) => tracing::error!("planner reminders sweep failed: {e:#}"),
        }
        wait = delay_until_next_run(Utc::now(), hour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::biz::lunar::tests::{d, sample};

    fn row(rule_days: Vec<i32>) -> DateRow {
        DateRow {
            id: "d1".into(),
            org_id: "o1".into(),
            title: "Giỗ ông".into(),
            kind: "death_anniversary".into(),
            calendar: "lunar".into(),
            solar_date: None,
            lunar_year: 0,
            lunar_month: 4,
            lunar_day: 10,
            lunar_leap: false,
            repeat_rule: "yearly".into(),
            leap_policy: "include_leap".into(),
            note: String::new(),
            contact_id: None,
            budget_id: None,
            category_id: None,
            assignee_user_id: Some("u1".into()),
            created_by: "u1".into(),
            created_at: 0,
            updated_at: 0,
            version: 1,
            remind_days_before: rule_days,
        }
    }

    #[test]
    fn due_on_the_day_and_with_catch_up() {
        let cal = sample();
        // Occurrences 2020-05-02 (4/10) and 2020-06-01 (4N/10).
        let r = row(vec![7, 0]);
        assert_eq!(
            plan(&r, &cal, d("2020-04-25")),
            vec![Due {
                occurrence: d("2020-05-02"),
                days_before: 7,
                years: None
            }]
        );
        // Two days late for the 7-day reminder: still sent.
        assert_eq!(plan(&r, &cal, d("2020-04-27")).len(), 1);
        // Four days late: dropped.
        assert!(plan(&r, &cal, d("2020-04-29")).is_empty());
        assert_eq!(
            plan(&r, &cal, d("2020-06-01")),
            vec![Due {
                occurrence: d("2020-06-01"),
                days_before: 0,
                years: None
            }]
        );
    }

    #[test]
    fn events_are_deterministic() {
        let cal = sample();
        let r = row(vec![0]);
        let due = plan(&r, &cal, d("2020-05-02"))[0];
        let a = event_for(&r, &due, d("2020-05-02"), "u1");
        let b = event_for(&r, &due, d("2020-05-02"), "u1");
        assert_eq!(a.event_id, b.event_id);
        assert_eq!(
            a.dedup_key.as_deref(),
            Some("planner:date:d1:2020-05-02:d0")
        );
        assert_eq!(a.params["days"], 0);
        assert_eq!(a.link.as_deref(), Some("/dates?focus=d1"));
    }

    #[test]
    fn task_reminders() {
        let mut t = crate::manager::repository::TaskRow {
            id: "t".into(),
            org_id: "o".into(),
            project_id: None,
            parent_id: None,
            title: "Gia hạn hộ chiếu".into(),
            note: String::new(),
            status: "open".into(),
            priority: 0,
            due_date: Some(d("2026-12-10")),
            due_time: Some("09:00".into()),
            tz: "Asia/Ho_Chi_Minh".into(),
            repeat_rule: String::new(),
            repeat_anchor: None,
            next_task_id: None,
            estimate_minutes: 0,
            date_id: None,
            budget_id: None,
            assignee_user_id: None,
            sort_order: 0,
            completed_at: None,
            completed_by: None,
            created_by: "u".into(),
            created_at: 0,
            updated_at: 0,
            remind_days_before: vec![7, 0],
            subtask_count: 0,
            subtask_done: 0,
        };
        assert_eq!(plan_task(&t, d("2026-12-03")).len(), 1);
        assert_eq!(plan_task(&t, d("2026-12-05")).len(), 1); // 2 days late
        assert!(plan_task(&t, d("2026-12-07")).is_empty());
        let due = plan_task(&t, d("2026-12-10"));
        assert_eq!(due[0].days_before, 0);
        let ev = task_event_for(&t, &due[0], d("2026-12-10"), "u");
        assert_eq!(
            ev.dedup_key.as_deref(),
            Some("planner:task:t:2026-12-10:d0")
        );
        assert_eq!(ev.params["time"], "09:00");
        t.status = "done".into();
        assert!(plan_task(&t, d("2026-12-10")).is_empty());
    }

    #[test]
    fn next_run_is_in_the_future() {
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 0, 30, 0).unwrap(); // 07:30 in Vietnam
        let wait = delay_until_next_run(now, 7);
        assert_eq!(wait.as_secs(), (23 * 60 + 30) * 60);
    }
}
