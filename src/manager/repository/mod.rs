//! All SQL of the planner service. Every query on org data filters by `org_id` (ADR-0001 §8):
//! callers pass the org they resolved for the caller, never one taken from a row alone.

use chrono::NaiveDate;
use philand_event::{MySqlOutbox, NotifyEvent};
use sqlx::{MySql, MySqlPool, Row, Transaction};

use crate::manager::biz::lunar::LunarMonth;

mod calendar;
mod items;
pub mod orphans;
mod tasks;
pub use calendar::{CalendarRow, IcsTokenRow};
pub use items::ItemRow;
pub use tasks::{ProjectRow, TaskRow, TaskView};

pub const ITEM_DATE: &str = "date";
pub const ITEM_TASK: &str = "task";

#[derive(Debug, Clone, PartialEq)]
pub struct DateRow {
    pub id: String,
    pub org_id: String,
    pub title: String,
    pub kind: String,
    pub calendar: String,
    pub solar_date: Option<NaiveDate>,
    pub lunar_year: i32,
    pub lunar_month: u32,
    pub lunar_day: u32,
    pub lunar_leap: bool,
    pub repeat_rule: String,
    pub leap_policy: String,
    pub note: String,
    pub contact_id: Option<String>,
    pub budget_id: Option<String>,
    pub category_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub version: i32,
    /// Days before each occurrence to remind, descending.
    pub remind_days_before: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContactRow {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub relation: String,
    pub phone: String,
    pub email: String,
    pub note: String,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct PlannerRepository {
    pool: MySqlPool,
}

const DATE_COLS: &str = "id, org_id, title, kind, calendar, solar_date, lunar_year, lunar_month, \
     lunar_day, lunar_leap, repeat_rule, leap_policy, COALESCE(note, '') AS note, contact_id, \
     budget_id, category_id, assignee_user_id, created_by, created_at, updated_at, version";

const CONTACT_COLS: &str = "id, org_id, name, relation, phone, email, COALESCE(note, '') AS note, \
     created_by, created_at, updated_at";

fn date_from_row(r: &sqlx::mysql::MySqlRow) -> Result<DateRow, sqlx::Error> {
    Ok(DateRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        title: r.try_get("title")?,
        kind: r.try_get("kind")?,
        calendar: r.try_get("calendar")?,
        solar_date: r.try_get("solar_date")?,
        lunar_year: r.try_get::<i16, _>("lunar_year")? as i32,
        lunar_month: r.try_get::<i8, _>("lunar_month")? as u32,
        lunar_day: r.try_get::<i8, _>("lunar_day")? as u32,
        lunar_leap: r.try_get::<bool, _>("lunar_leap")?,
        repeat_rule: r.try_get("repeat_rule")?,
        leap_policy: r.try_get("leap_policy")?,
        note: r.try_get("note")?,
        contact_id: r.try_get("contact_id")?,
        budget_id: r.try_get("budget_id")?,
        category_id: r.try_get("category_id")?,
        assignee_user_id: r.try_get("assignee_user_id")?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        version: r.try_get("version")?,
        remind_days_before: Vec::new(),
    })
}

fn contact_from_row(r: &sqlx::mysql::MySqlRow) -> Result<ContactRow, sqlx::Error> {
    Ok(ContactRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        relation: r.try_get("relation")?,
        phone: r.try_get("phone")?,
        email: r.try_get("email")?,
        note: r.try_get("note")?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

pub(crate) fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

impl PlannerRepository {
    /// Connects and applies migrations (`./migrations`).
    pub async fn new(database_url: &str) -> anyhow::Result<Self> {
        let pool = MySqlPool::connect(database_url).await?;
        philand_storage::migrate::run_idempotent(&pool, "./migrations").await?;
        Ok(Self { pool })
    }

    pub fn from_pool(pool: MySqlPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &MySqlPool {
        &self.pool
    }

    // -- lunar table -------------------------------------------------------------------------

    pub async fn load_lunar_months(&self) -> Result<Vec<LunarMonth>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT lunar_year, lunar_month, is_leap, start_date, days FROM planner_lunar_months",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(LunarMonth {
                    year: r.try_get::<i16, _>("lunar_year")? as i32,
                    month: r.try_get::<i8, _>("lunar_month")? as u32,
                    is_leap: r.try_get::<bool, _>("is_leap")?,
                    start: r.try_get("start_date")?,
                    days: r.try_get::<i8, _>("days")? as u32,
                })
            })
            .collect()
    }

    // -- dates -------------------------------------------------------------------------------

    /// Reminder rules of items, by item id, days descending.
    pub(crate) async fn reminder_rules(
        &self,
        item_type: &str,
        ids: &[&str],
    ) -> Result<std::collections::HashMap<String, Vec<i32>>, sqlx::Error> {
        let mut out: std::collections::HashMap<String, Vec<i32>> = Default::default();
        if ids.is_empty() {
            return Ok(out);
        }
        let sql = format!(
            "SELECT item_id, days_before FROM planner_reminder_rules \
             WHERE item_type = ? AND item_id IN ({}) ORDER BY days_before DESC",
            placeholders(ids.len())
        );
        let mut q = sqlx::query(&sql).bind(item_type);
        for id in ids {
            q = q.bind(*id);
        }
        for rec in q.fetch_all(&self.pool).await? {
            let id: String = rec.try_get("item_id")?;
            let days: i16 = rec.try_get("days_before")?;
            out.entry(id).or_default().push(days as i32);
        }
        Ok(out)
    }

    async fn attach_reminders(&self, rows: &mut [DateRow]) -> Result<(), sqlx::Error> {
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let mut rules = self.reminder_rules(ITEM_DATE, &ids).await?;
        for r in rows.iter_mut() {
            r.remind_days_before = rules.remove(&r.id).unwrap_or_default();
        }
        Ok(())
    }

    pub async fn list_dates(
        &self,
        org_id: &str,
        kind: Option<&str>,
        q: Option<&str>,
    ) -> Result<Vec<DateRow>, sqlx::Error> {
        let mut sql = format!(
            "SELECT {DATE_COLS} FROM planner_dates WHERE org_id = ? AND deleted_at IS NULL"
        );
        if kind.is_some() {
            sql.push_str(" AND kind = ?");
        }
        if q.is_some() {
            sql.push_str(" AND title LIKE ?");
        }
        sql.push_str(" ORDER BY title, id LIMIT 2000");
        let mut query = sqlx::query(&sql).bind(org_id);
        if let Some(k) = kind {
            query = query.bind(k);
        }
        if let Some(t) = q {
            let escaped = t
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            query = query.bind(format!("%{escaped}%"));
        }
        let mut rows = query
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(date_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        self.attach_reminders(&mut rows).await?;
        Ok(rows)
    }

    /// A date by id, whatever its org; the caller checks the org before using it.
    pub async fn find_date(&self, id: &str) -> Result<Option<DateRow>, sqlx::Error> {
        let row = sqlx::query(&format!(
            "SELECT {DATE_COLS} FROM planner_dates WHERE id = ? AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let mut rows = vec![date_from_row(&row)?];
        self.attach_reminders(&mut rows).await?;
        Ok(rows.pop())
    }

    pub(crate) async fn replace_reminders(
        tx: &mut Transaction<'_, MySql>,
        item_type: &str,
        item_id: &str,
        days: &[i32],
    ) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM planner_reminder_rules WHERE item_type = ? AND item_id = ?")
            .bind(item_type)
            .bind(item_id)
            .execute(&mut **tx)
            .await?;
        for d in days {
            sqlx::query(
                "INSERT INTO planner_reminder_rules (item_type, item_id, days_before) VALUES (?, ?, ?)",
            )
            .bind(item_type)
            .bind(item_id)
            .bind(*d as i16)
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    /// Inserts a date and its reminder rules inside the caller's transaction.
    pub(crate) async fn insert_date_tx(
        tx: &mut Transaction<'_, MySql>,
        d: &DateRow,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_dates (id, org_id, title, kind, calendar, solar_date, lunar_year, \
             lunar_month, lunar_day, lunar_leap, repeat_rule, leap_policy, note, contact_id, budget_id, \
             category_id, assignee_user_id, created_by, created_at, updated_at, version) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&d.id)
        .bind(&d.org_id)
        .bind(&d.title)
        .bind(&d.kind)
        .bind(&d.calendar)
        .bind(d.solar_date)
        .bind(d.lunar_year as i16)
        .bind(d.lunar_month as i8)
        .bind(d.lunar_day as i8)
        .bind(d.lunar_leap)
        .bind(&d.repeat_rule)
        .bind(&d.leap_policy)
        .bind(&d.note)
        .bind(&d.contact_id)
        .bind(&d.budget_id)
        .bind(&d.category_id)
        .bind(&d.assignee_user_id)
        .bind(&d.created_by)
        .bind(d.created_at)
        .bind(d.updated_at)
        .execute(&mut **tx)
        .await?;
        Self::replace_reminders(tx, ITEM_DATE, &d.id, &d.remind_days_before).await
    }

    pub async fn insert_date(&self, d: &DateRow) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        Self::insert_date_tx(&mut tx, d).await?;
        tx.commit().await
    }

    /// Replaces the editable fields. Returns false when the row is gone.
    pub async fn update_date(&self, d: &DateRow) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_dates SET title = ?, kind = ?, calendar = ?, solar_date = ?, lunar_year = ?, \
             lunar_month = ?, lunar_day = ?, lunar_leap = ?, repeat_rule = ?, leap_policy = ?, note = ?, \
             contact_id = ?, budget_id = ?, category_id = ?, assignee_user_id = ?, updated_at = ?, \
             version = version + 1 \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&d.title)
        .bind(&d.kind)
        .bind(&d.calendar)
        .bind(d.solar_date)
        .bind(d.lunar_year as i16)
        .bind(d.lunar_month as i8)
        .bind(d.lunar_day as i8)
        .bind(d.lunar_leap)
        .bind(&d.repeat_rule)
        .bind(&d.leap_policy)
        .bind(&d.note)
        .bind(&d.contact_id)
        .bind(&d.budget_id)
        .bind(&d.category_id)
        .bind(&d.assignee_user_id)
        .bind(d.updated_at)
        .bind(&d.id)
        .bind(&d.org_id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        Self::replace_reminders(&mut tx, ITEM_DATE, &d.id, &d.remind_days_before).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn delete_date(&self, org_id: &str, id: &str, now: i64) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE planner_dates SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(now)
        .bind(id)
        .bind(org_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Dates with at least one reminder rule, every org, keyset-paged by id (reminder sweep).
    pub async fn list_dates_with_reminders_after(
        &self,
        after_id: &str,
        limit: i64,
    ) -> Result<Vec<DateRow>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "SELECT {DATE_COLS} FROM planner_dates d WHERE d.deleted_at IS NULL AND d.id > ? \
             AND EXISTS (SELECT 1 FROM planner_reminder_rules r \
                         WHERE r.item_type = 'date' AND r.item_id = d.id) \
             ORDER BY d.id LIMIT ?"
        ))
        .bind(after_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        let mut rows = rows
            .iter()
            .map(date_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        self.attach_reminders(&mut rows).await?;
        Ok(rows)
    }

    /// Records the reminder and queues its notification in one transaction. Returns false (and
    /// queues nothing) when that reminder was already sent.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_reminder(
        &self,
        outbox: &MySqlOutbox,
        item_type: &str,
        item_id: &str,
        occurrence: NaiveDate,
        days_before: i32,
        event: &NotifyEvent,
        now: i64,
    ) -> anyhow::Result<bool> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "INSERT IGNORE INTO planner_reminder_sent \
             (item_type, item_id, occurrence_date, days_before, sent_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(item_type)
        .bind(item_id)
        .bind(occurrence)
        .bind(days_before as i16)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        outbox.enqueue_if_absent(&mut *tx, event).await?;
        tx.commit().await?;
        Ok(true)
    }

    // -- contacts ----------------------------------------------------------------------------

    pub async fn list_contacts(&self, org_id: &str) -> Result<Vec<ContactRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {CONTACT_COLS} FROM planner_contacts WHERE org_id = ? AND deleted_at IS NULL \
             ORDER BY name, id LIMIT 2000"
        ))
        .bind(org_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(contact_from_row)
        .collect()
    }

    /// A contact by id, whatever its org; the caller checks the org.
    pub async fn find_contact(&self, id: &str) -> Result<Option<ContactRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {CONTACT_COLS} FROM planner_contacts WHERE id = ? AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(contact_from_row)
        .transpose()
    }

    pub async fn contact_in_org(&self, org_id: &str, id: &str) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "SELECT 1 FROM planner_contacts WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await?
        .is_some())
    }

    pub async fn insert_contact(&self, c: &ContactRow) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_contacts (id, org_id, name, relation, phone, email, note, created_by, \
             created_at, updated_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&c.id)
        .bind(&c.org_id)
        .bind(&c.name)
        .bind(&c.relation)
        .bind(&c.phone)
        .bind(&c.email)
        .bind(&c.note)
        .bind(&c.created_by)
        .bind(c.created_at)
        .bind(c.updated_at)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn update_contact(&self, c: &ContactRow) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE planner_contacts SET name = ?, relation = ?, phone = ?, email = ?, note = ?, \
             updated_at = ?, version = version + 1 WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&c.name)
        .bind(&c.relation)
        .bind(&c.phone)
        .bind(&c.email)
        .bind(&c.note)
        .bind(c.updated_at)
        .bind(&c.id)
        .bind(&c.org_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Soft-deletes the contact and unlinks it from the org's dates.
    pub async fn delete_contact(
        &self,
        org_id: &str,
        id: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_contacts SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(now)
        .bind(id)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE planner_dates SET contact_id = NULL WHERE contact_id = ? AND org_id = ?",
        )
        .bind(id)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }
}
