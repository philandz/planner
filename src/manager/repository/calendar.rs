//! SQL for calendars, events, edited occurrences and ICS tokens (Life OS M4).

use chrono::NaiveDate;
use sqlx::Row;

use super::PlannerRepository;
use crate::manager::biz::events::{EventRow, ExceptionRow};

#[derive(Debug, Clone, PartialEq)]
pub struct CalendarRow {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub color: String,
    pub is_default: bool,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IcsTokenRow {
    pub id: String,
    pub org_id: String,
    pub user_id: String,
    pub label: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

const CAL_COLS: &str =
    "id, org_id, name, color, default_for IS NOT NULL AS is_default, created_by, created_at, updated_at";
const EVENT_COLS: &str = "id, org_id, calendar_id, title, COALESCE(note, '') AS note, location, all_day, \
     start_date, end_date, start_time, end_time, tz, repeat_rule, repeat_until, created_by, created_at, updated_at";
const EXC_COLS: &str =
    "event_id, occurrence_date, cancelled, title, note, location, all_day, start_date, \
     end_date, start_time, end_time";

fn cal_from_row(r: &sqlx::mysql::MySqlRow) -> Result<CalendarRow, sqlx::Error> {
    Ok(CalendarRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        color: r.try_get("color")?,
        is_default: r.try_get::<i64, _>("is_default")? != 0,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

fn event_from_row(r: &sqlx::mysql::MySqlRow) -> Result<EventRow, sqlx::Error> {
    Ok(EventRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        calendar_id: r.try_get("calendar_id")?,
        title: r.try_get("title")?,
        note: r.try_get("note")?,
        location: r.try_get("location")?,
        all_day: r.try_get::<bool, _>("all_day")?,
        start_date: r.try_get("start_date")?,
        end_date: r.try_get("end_date")?,
        start_time: r.try_get("start_time")?,
        end_time: r.try_get("end_time")?,
        tz: r.try_get("tz")?,
        repeat_rule: r.try_get("repeat_rule")?,
        repeat_until: r.try_get("repeat_until")?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

fn exc_from_row(r: &sqlx::mysql::MySqlRow) -> Result<ExceptionRow, sqlx::Error> {
    Ok(ExceptionRow {
        event_id: r.try_get("event_id")?,
        occurrence_date: Some(r.try_get("occurrence_date")?),
        cancelled: r.try_get::<bool, _>("cancelled")?,
        title: r.try_get("title")?,
        note: r.try_get("note")?,
        location: r.try_get("location")?,
        all_day: r.try_get::<Option<bool>, _>("all_day")?,
        start_date: r.try_get("start_date")?,
        end_date: r.try_get("end_date")?,
        start_time: r.try_get("start_time")?,
        end_time: r.try_get("end_time")?,
    })
}

async fn insert_event_with<'c, E>(exec: E, e: &EventRow) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'c, Database = sqlx::MySql>,
{
    sqlx::query(
        "INSERT INTO planner_events (id, org_id, calendar_id, title, note, location, all_day, start_date, \
         end_date, start_time, end_time, tz, repeat_rule, repeat_until, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&e.id)
    .bind(&e.org_id)
    .bind(&e.calendar_id)
    .bind(&e.title)
    .bind(&e.note)
    .bind(&e.location)
    .bind(e.all_day)
    .bind(e.start_date)
    .bind(e.end_date)
    .bind(&e.start_time)
    .bind(&e.end_time)
    .bind(&e.tz)
    .bind(&e.repeat_rule)
    .bind(e.repeat_until)
    .bind(&e.created_by)
    .bind(e.created_at)
    .bind(e.updated_at)
    .execute(exec)
    .await
    .map(|_| ())
}

impl PlannerRepository {
    // -- calendars ---------------------------------------------------------------------------

    pub async fn list_calendars(&self, org_id: &str) -> Result<Vec<CalendarRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {CAL_COLS} FROM planner_calendars WHERE org_id = ? AND deleted_at IS NULL \
             ORDER BY default_for IS NULL, name, id"
        ))
        .bind(org_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(cal_from_row)
        .collect()
    }

    /// Creates the org's default calendar unless it exists (safe under races).
    pub async fn ensure_default_calendar(&self, c: &CalendarRow) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT IGNORE INTO planner_calendars (id, org_id, name, color, default_for, created_by, \
             created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&c.id)
        .bind(&c.org_id)
        .bind(&c.name)
        .bind(&c.color)
        .bind(&c.org_id)
        .bind(&c.created_by)
        .bind(c.created_at)
        .bind(c.updated_at)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn find_calendar(&self, id: &str) -> Result<Option<CalendarRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {CAL_COLS} FROM planner_calendars WHERE id = ? AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(cal_from_row)
        .transpose()
    }

    pub async fn insert_calendar(&self, c: &CalendarRow) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_calendars (id, org_id, name, color, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&c.id)
        .bind(&c.org_id)
        .bind(&c.name)
        .bind(&c.color)
        .bind(&c.created_by)
        .bind(c.created_at)
        .bind(c.updated_at)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn update_calendar(&self, c: &CalendarRow) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "UPDATE planner_calendars SET name = ?, color = ?, updated_at = ?, version = version + 1 \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&c.name)
        .bind(&c.color)
        .bind(c.updated_at)
        .bind(&c.id)
        .bind(&c.org_id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    /// Soft-deletes a calendar; its events move to `move_to` (the default calendar).
    pub async fn delete_calendar(
        &self,
        org_id: &str,
        id: &str,
        move_to: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_calendars SET deleted_at = ?, updated_at = ? \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL AND default_for IS NULL",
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
            "UPDATE planner_events SET calendar_id = ? WHERE calendar_id = ? AND org_id = ?",
        )
        .bind(move_to)
        .bind(id)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    // -- events ------------------------------------------------------------------------------

    /// Events whose series may touch `[from, to]`.
    pub async fn list_events(
        &self,
        org_id: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<EventRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {EVENT_COLS} FROM planner_events WHERE org_id = ? AND deleted_at IS NULL \
             AND start_date <= ? AND (end_date >= ? OR (repeat_rule <> '' AND (repeat_until IS NULL OR repeat_until >= ?))) \
             ORDER BY start_date, id LIMIT 5000"
        ))
        .bind(org_id)
        .bind(to)
        .bind(from)
        .bind(from)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(event_from_row)
        .collect()
    }

    pub async fn find_event(&self, id: &str) -> Result<Option<EventRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {EVENT_COLS} FROM planner_events WHERE id = ? AND deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(event_from_row)
        .transpose()
    }

    pub async fn exceptions_for(
        &self,
        event_ids: &[&str],
    ) -> Result<Vec<ExceptionRow>, sqlx::Error> {
        if event_ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT {EXC_COLS} FROM planner_event_exceptions WHERE event_id IN ({})",
            super::placeholders(event_ids.len())
        );
        let mut q = sqlx::query(&sql);
        for id in event_ids {
            q = q.bind(*id);
        }
        q.fetch_all(&self.pool)
            .await?
            .iter()
            .map(exc_from_row)
            .collect()
    }

    pub async fn insert_event(&self, e: &EventRow) -> Result<(), sqlx::Error> {
        insert_event_with(&self.pool, e).await
    }

    /// Replaces the series. When the dates or the rule change, edited occurrences no longer match
    /// the series and are dropped (`drop_exceptions`).
    pub async fn update_event(
        &self,
        e: &EventRow,
        drop_exceptions: bool,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_events SET calendar_id = ?, title = ?, note = ?, location = ?, all_day = ?, \
             start_date = ?, end_date = ?, start_time = ?, end_time = ?, repeat_rule = ?, repeat_until = ?, \
             updated_at = ?, version = version + 1 WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&e.calendar_id)
        .bind(&e.title)
        .bind(&e.note)
        .bind(&e.location)
        .bind(e.all_day)
        .bind(e.start_date)
        .bind(e.end_date)
        .bind(&e.start_time)
        .bind(&e.end_time)
        .bind(&e.repeat_rule)
        .bind(e.repeat_until)
        .bind(e.updated_at)
        .bind(&e.id)
        .bind(&e.org_id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        if drop_exceptions {
            sqlx::query("DELETE FROM planner_event_exceptions WHERE event_id = ?")
                .bind(&e.id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    /// Ends a series before `occurrence` (the "following" split) and, if given, starts the new one.
    pub async fn split_event(
        &self,
        org_id: &str,
        id: &str,
        occurrence: NaiveDate,
        new_series: Option<&EventRow>,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_events SET repeat_until = DATE_SUB(?, INTERVAL 1 DAY), updated_at = ?, \
             version = version + 1 WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(occurrence)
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
            "DELETE FROM planner_event_exceptions WHERE event_id = ? AND occurrence_date >= ?",
        )
        .bind(id)
        .bind(occurrence)
        .execute(&mut *tx)
        .await?;
        if let Some(e) = new_series {
            insert_event_with(&mut *tx, e).await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    pub async fn upsert_exception(&self, x: &ExceptionRow, now: i64) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_event_exceptions (event_id, occurrence_date, cancelled, title, note, location, \
             all_day, start_date, end_date, start_time, end_time, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE cancelled = VALUES(cancelled), title = VALUES(title), note = VALUES(note), \
             location = VALUES(location), all_day = VALUES(all_day), start_date = VALUES(start_date), \
             end_date = VALUES(end_date), start_time = VALUES(start_time), end_time = VALUES(end_time), \
             updated_at = VALUES(updated_at)",
        )
        .bind(&x.event_id)
        .bind(x.occurrence_date)
        .bind(x.cancelled)
        .bind(&x.title)
        .bind(&x.note)
        .bind(&x.location)
        .bind(x.all_day)
        .bind(x.start_date)
        .bind(x.end_date)
        .bind(&x.start_time)
        .bind(&x.end_time)
        .bind(now)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn delete_event(
        &self,
        org_id: &str,
        id: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "UPDATE planner_events SET deleted_at = ?, updated_at = ? WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(now)
        .bind(id)
        .bind(org_id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    /// Open and done tasks due in the window (agenda).
    pub async fn tasks_due_between(
        &self,
        org_id: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<(String, String, NaiveDate, Option<String>, bool)>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT id, title, due_date, due_time, status FROM planner_tasks WHERE org_id = ? \
             AND deleted_at IS NULL AND due_date BETWEEN ? AND ? ORDER BY due_date, due_time LIMIT 2000",
        )
        .bind(org_id)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok((
                    r.try_get("id")?,
                    r.try_get("title")?,
                    r.try_get("due_date")?,
                    r.try_get("due_time")?,
                    r.try_get::<String, _>("status")? == "done",
                ))
            })
            .collect()
    }

    // -- ICS tokens --------------------------------------------------------------------------

    pub async fn insert_ics_token(&self, t: &IcsTokenRow, hash: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_ics_tokens (id, org_id, user_id, label, token_hash, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&t.id)
        .bind(&t.org_id)
        .bind(&t.user_id)
        .bind(&t.label)
        .bind(hash)
        .bind(t.created_at)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn list_ics_tokens(
        &self,
        org_id: &str,
        user_id: &str,
    ) -> Result<Vec<IcsTokenRow>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT id, org_id, user_id, label, created_at, last_used_at FROM planner_ics_tokens \
             WHERE org_id = ? AND user_id = ? AND revoked_at IS NULL ORDER BY created_at",
        )
        .bind(org_id)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(IcsTokenRow {
                    id: r.try_get("id")?,
                    org_id: r.try_get("org_id")?,
                    user_id: r.try_get("user_id")?,
                    label: r.try_get("label")?,
                    created_at: r.try_get("created_at")?,
                    last_used_at: r.try_get("last_used_at")?,
                })
            })
            .collect()
    }

    /// Revokes one of the user's own tokens.
    pub async fn revoke_ics_token(
        &self,
        user_id: &str,
        id: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "UPDATE planner_ics_tokens SET revoked_at = ? WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    /// The live token with this hash, marking it used.
    pub async fn use_ics_token(
        &self,
        hash: &str,
        now: i64,
    ) -> Result<Option<IcsTokenRow>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT id, org_id, user_id, label, created_at, last_used_at FROM planner_ics_tokens \
             WHERE token_hash = ? AND revoked_at IS NULL",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?;
        let Some(r) = row else { return Ok(None) };
        let t = IcsTokenRow {
            id: r.try_get("id")?,
            org_id: r.try_get("org_id")?,
            user_id: r.try_get("user_id")?,
            label: r.try_get("label")?,
            created_at: r.try_get("created_at")?,
            last_used_at: r.try_get("last_used_at")?,
        };
        sqlx::query("UPDATE planner_ics_tokens SET last_used_at = ? WHERE id = ?")
            .bind(now)
            .bind(&t.id)
            .execute(&self.pool)
            .await?;
        Ok(Some(t))
    }
}
