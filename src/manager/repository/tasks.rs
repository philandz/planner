//! SQL for tasks and projects (Life OS M3). Same rule as the rest of the repository: every
//! query on org data filters by the caller's `org_id`.

use chrono::NaiveDate;
use sqlx::{MySql, Row, Transaction};

use super::{placeholders, PlannerRepository, ITEM_TASK};

#[derive(Debug, Clone, PartialEq)]
pub struct TaskRow {
    pub id: String,
    pub org_id: String,
    pub project_id: Option<String>,
    pub parent_id: Option<String>,
    pub title: String,
    pub note: String,
    pub status: String,
    pub priority: i32,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<String>,
    pub tz: String,
    pub repeat_rule: String,
    pub repeat_anchor: Option<NaiveDate>,
    pub next_task_id: Option<String>,
    pub estimate_minutes: i32,
    pub date_id: Option<String>,
    pub budget_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub sort_order: i64,
    pub completed_at: Option<i64>,
    pub completed_by: Option<String>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub remind_days_before: Vec<i32>,
    pub subtask_count: i32,
    pub subtask_done: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectRow {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub color: String,
    pub note: String,
    pub budget_id: Option<String>,
    pub archived: bool,
    pub open_count: i32,
    pub done_count: i32,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Which tasks a list shows (see `ListTasksRequest.view`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskView {
    Inbox,
    Today(NaiveDate),
    Upcoming(NaiveDate),
    Project(String),
    Done,
    All,
    Subtasks(String),
    /// Open tasks linked to an important date.
    ForDate(String),
}

const TASK_COLS: &str = "t.id, t.org_id, t.project_id, t.parent_id, t.title, COALESCE(t.note, '') AS note, \
     t.status, t.priority, t.due_date, t.due_time, t.tz, t.repeat_rule, t.repeat_anchor, t.next_task_id, \
     t.estimate_minutes, t.date_id, t.budget_id, t.assignee_user_id, t.sort_order, t.completed_at, \
     t.completed_by, t.created_by, t.created_at, t.updated_at, \
     (SELECT COUNT(*) FROM planner_tasks c WHERE c.parent_id = t.id AND c.deleted_at IS NULL) AS subtask_count, \
     (SELECT COUNT(*) FROM planner_tasks c WHERE c.parent_id = t.id AND c.deleted_at IS NULL \
        AND c.status = 'done') AS subtask_done";

const PROJECT_COLS: &str =
    "p.id, p.org_id, p.name, p.color, COALESCE(p.note, '') AS note, p.budget_id, \
     p.archived, p.created_by, p.created_at, p.updated_at, \
     (SELECT COUNT(*) FROM planner_tasks t WHERE t.project_id = p.id AND t.deleted_at IS NULL \
        AND t.status = 'open' AND t.parent_id IS NULL) AS open_count, \
     (SELECT COUNT(*) FROM planner_tasks t WHERE t.project_id = p.id AND t.deleted_at IS NULL \
        AND t.status = 'done' AND t.parent_id IS NULL) AS done_count";

fn task_from_row(r: &sqlx::mysql::MySqlRow) -> Result<TaskRow, sqlx::Error> {
    Ok(TaskRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        project_id: r.try_get("project_id")?,
        parent_id: r.try_get("parent_id")?,
        title: r.try_get("title")?,
        note: r.try_get("note")?,
        status: r.try_get("status")?,
        priority: r.try_get::<i8, _>("priority")? as i32,
        due_date: r.try_get("due_date")?,
        due_time: r.try_get("due_time")?,
        tz: r.try_get("tz")?,
        repeat_rule: r.try_get("repeat_rule")?,
        repeat_anchor: r.try_get("repeat_anchor")?,
        next_task_id: r.try_get("next_task_id")?,
        estimate_minutes: r.try_get("estimate_minutes")?,
        date_id: r.try_get("date_id")?,
        budget_id: r.try_get("budget_id")?,
        assignee_user_id: r.try_get("assignee_user_id")?,
        sort_order: r.try_get("sort_order")?,
        completed_at: r.try_get("completed_at")?,
        completed_by: r.try_get("completed_by")?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        remind_days_before: Vec::new(),
        subtask_count: r.try_get::<i64, _>("subtask_count")? as i32,
        subtask_done: r.try_get::<i64, _>("subtask_done")? as i32,
    })
}

fn project_from_row(r: &sqlx::mysql::MySqlRow) -> Result<ProjectRow, sqlx::Error> {
    Ok(ProjectRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        color: r.try_get("color")?,
        note: r.try_get("note")?,
        budget_id: r.try_get("budget_id")?,
        archived: r.try_get::<bool, _>("archived")?,
        open_count: r.try_get::<i64, _>("open_count")? as i32,
        done_count: r.try_get::<i64, _>("done_count")? as i32,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

impl PlannerRepository {
    async fn attach_task_reminders(&self, rows: &mut [TaskRow]) -> Result<(), sqlx::Error> {
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let mut rules = self.reminder_rules(ITEM_TASK, &ids).await?;
        for r in rows.iter_mut() {
            r.remind_days_before = rules.remove(&r.id).unwrap_or_default();
        }
        Ok(())
    }

    pub async fn list_tasks(
        &self,
        org_id: &str,
        view: &TaskView,
    ) -> Result<Vec<TaskRow>, sqlx::Error> {
        const DUE_ORDER: &str =
            "ORDER BY t.due_date, t.due_time IS NULL, t.due_time, t.priority DESC, t.sort_order, t.created_at";
        let (filter, order) = match view {
            TaskView::Inbox => (
                "t.status = 'open' AND t.parent_id IS NULL AND t.project_id IS NULL AND t.due_date IS NULL",
                "ORDER BY t.sort_order, t.created_at LIMIT 1000",
            ),
            TaskView::Today(_) => ("t.status = 'open' AND t.due_date <= ?", DUE_ORDER),
            TaskView::Upcoming(_) => ("t.status = 'open' AND t.due_date > ?", "ORDER BY t.due_date, t.due_time IS NULL, t.due_time, t.priority DESC, t.sort_order LIMIT 500"),
            TaskView::Project(_) => (
                "t.status = 'open' AND t.parent_id IS NULL AND t.project_id = ?",
                "ORDER BY t.sort_order, t.created_at LIMIT 1000",
            ),
            TaskView::Done => ("t.status = 'done' AND t.parent_id IS NULL", "ORDER BY t.completed_at DESC LIMIT 100"),
            TaskView::All => (
                "t.status = 'open' AND t.parent_id IS NULL",
                "ORDER BY t.sort_order, t.created_at LIMIT 1000",
            ),
            TaskView::Subtasks(_) => ("t.parent_id = ?", "ORDER BY t.sort_order, t.created_at LIMIT 200"),
            TaskView::ForDate(_) => ("t.status = 'open' AND t.date_id = ?", DUE_ORDER),
        };
        let sql = format!(
            "SELECT {TASK_COLS} FROM planner_tasks t WHERE t.org_id = ? AND t.deleted_at IS NULL AND {filter} {order}"
        );
        let mut q = sqlx::query(&sql).bind(org_id);
        q = match view {
            TaskView::Today(d) | TaskView::Upcoming(d) => q.bind(*d),
            TaskView::Project(id) | TaskView::Subtasks(id) | TaskView::ForDate(id) => {
                q.bind(id.clone())
            }
            _ => q,
        };
        let mut rows = q
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(task_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        self.attach_task_reminders(&mut rows).await?;
        Ok(rows)
    }

    /// A task by id, whatever its org; the caller checks the org.
    pub async fn find_task(&self, id: &str) -> Result<Option<TaskRow>, sqlx::Error> {
        let row = sqlx::query(&format!(
            "SELECT {TASK_COLS} FROM planner_tasks t WHERE t.id = ? AND t.deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let mut rows = vec![task_from_row(&row)?];
        self.attach_task_reminders(&mut rows).await?;
        Ok(rows.pop())
    }

    pub(crate) async fn insert_task_tx(
        tx: &mut Transaction<'_, MySql>,
        t: &TaskRow,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_tasks (id, org_id, project_id, parent_id, title, note, status, priority, \
             due_date, due_time, tz, repeat_rule, repeat_anchor, next_task_id, estimate_minutes, date_id, \
             budget_id, assignee_user_id, sort_order, completed_at, completed_by, created_by, created_at, \
             updated_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&t.id)
        .bind(&t.org_id)
        .bind(&t.project_id)
        .bind(&t.parent_id)
        .bind(&t.title)
        .bind(&t.note)
        .bind(&t.status)
        .bind(t.priority as i8)
        .bind(t.due_date)
        .bind(&t.due_time)
        .bind(&t.tz)
        .bind(&t.repeat_rule)
        .bind(t.repeat_anchor)
        .bind(&t.next_task_id)
        .bind(t.estimate_minutes)
        .bind(&t.date_id)
        .bind(&t.budget_id)
        .bind(&t.assignee_user_id)
        .bind(t.sort_order)
        .bind(t.completed_at)
        .bind(&t.completed_by)
        .bind(&t.created_by)
        .bind(t.created_at)
        .bind(t.updated_at)
        .execute(&mut **tx)
        .await?;
        Self::replace_reminders(tx, ITEM_TASK, &t.id, &t.remind_days_before).await
    }

    pub async fn insert_task(&self, t: &TaskRow) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        Self::insert_task_tx(&mut tx, t).await?;
        tx.commit().await
    }

    pub async fn update_task(&self, t: &TaskRow) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_tasks SET project_id = ?, parent_id = ?, title = ?, note = ?, priority = ?, \
             due_date = ?, due_time = ?, repeat_rule = ?, repeat_anchor = ?, estimate_minutes = ?, \
             date_id = ?, budget_id = ?, assignee_user_id = ?, updated_at = ?, version = version + 1 \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&t.project_id)
        .bind(&t.parent_id)
        .bind(&t.title)
        .bind(&t.note)
        .bind(t.priority as i8)
        .bind(t.due_date)
        .bind(&t.due_time)
        .bind(&t.repeat_rule)
        .bind(t.repeat_anchor)
        .bind(t.estimate_minutes)
        .bind(&t.date_id)
        .bind(&t.budget_id)
        .bind(&t.assignee_user_id)
        .bind(t.updated_at)
        .bind(&t.id)
        .bind(&t.org_id)
        .execute(&mut *tx)
        .await?;
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        // Subtasks follow their parent's project.
        sqlx::query("UPDATE planner_tasks SET project_id = ? WHERE parent_id = ? AND org_id = ?")
            .bind(&t.project_id)
            .bind(&t.id)
            .bind(&t.org_id)
            .execute(&mut *tx)
            .await?;
        Self::replace_reminders(&mut tx, ITEM_TASK, &t.id, &t.remind_days_before).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Marks done or open. When `next` is given (a repeating task being done for the first time),
    /// it is inserted with this task's subtasks copied open, and linked — all in one transaction,
    /// and only if this task has no next one yet (completing twice never opens two).
    pub async fn set_task_status(
        &self,
        org_id: &str,
        id: &str,
        done: bool,
        by: &str,
        now: i64,
        next: Option<&TaskRow>,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = if done {
            sqlx::query(
                "UPDATE planner_tasks SET status = 'done', completed_at = ?, completed_by = ?, updated_at = ?, \
                 version = version + 1 WHERE id = ? AND org_id = ? AND deleted_at IS NULL AND status = 'open'",
            )
            .bind(now)
            .bind(by)
            .bind(now)
            .bind(id)
            .bind(org_id)
            .execute(&mut *tx)
            .await?
        } else {
            sqlx::query(
                "UPDATE planner_tasks SET status = 'open', completed_at = NULL, completed_by = NULL, \
                 updated_at = ?, version = version + 1 \
                 WHERE id = ? AND org_id = ? AND deleted_at IS NULL AND status = 'done'",
            )
            .bind(now)
            .bind(id)
            .bind(org_id)
            .execute(&mut *tx)
            .await?
        };
        if res.rows_affected() == 0 {
            tx.rollback().await?;
            return Ok(false);
        }
        if let Some(next) = next {
            let linked = sqlx::query(
                "UPDATE planner_tasks SET next_task_id = ? WHERE id = ? AND org_id = ? AND next_task_id IS NULL",
            )
            .bind(&next.id)
            .bind(id)
            .bind(org_id)
            .execute(&mut *tx)
            .await?;
            if linked.rows_affected() == 1 {
                Self::insert_task_tx(&mut tx, next).await?;
                let subs = sqlx::query(
                    "SELECT title, sort_order FROM planner_tasks WHERE parent_id = ? AND org_id = ? \
                     AND deleted_at IS NULL ORDER BY sort_order, created_at",
                )
                .bind(id)
                .bind(org_id)
                .fetch_all(&mut *tx)
                .await?;
                for s in subs {
                    sqlx::query(
                        "INSERT INTO planner_tasks (id, org_id, project_id, parent_id, title, status, \
                         tz, sort_order, created_by, created_at, updated_at) \
                         VALUES (?, ?, ?, ?, ?, 'open', ?, ?, ?, ?, ?)",
                    )
                    .bind(uuid::Uuid::new_v4().to_string())
                    .bind(org_id)
                    .bind(&next.project_id)
                    .bind(&next.id)
                    .bind(s.try_get::<String, _>("title")?)
                    .bind(&next.tz)
                    .bind(s.try_get::<i64, _>("sort_order")?)
                    .bind(&next.created_by)
                    .bind(now)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        tx.commit().await?;
        Ok(true)
    }

    /// Soft-deletes the task and its subtasks.
    pub async fn delete_task(&self, org_id: &str, id: &str, now: i64) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE planner_tasks SET deleted_at = ?, updated_at = ? \
             WHERE (id = ? OR parent_id = ?) AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(now)
        .bind(id)
        .bind(id)
        .bind(org_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Sets `sort_order` to the position in `ids` (×1024 leaves room for later inserts).
    pub async fn reorder_tasks(&self, org_id: &str, ids: &[String]) -> Result<i32, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let mut updated = 0;
        for (i, id) in ids.iter().enumerate() {
            updated += sqlx::query(
                "UPDATE planner_tasks SET sort_order = ? WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
            )
            .bind((i as i64 + 1) * 1024)
            .bind(id)
            .bind(org_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as i32;
        }
        tx.commit().await?;
        Ok(updated)
    }

    /// Bottom of a list: one more than the largest sort order in the org.
    pub async fn next_sort_order(&self, org_id: &str) -> Result<i64, sqlx::Error> {
        let max: Option<i64> =
            sqlx::query_scalar("SELECT MAX(sort_order) FROM planner_tasks WHERE org_id = ?")
                .bind(org_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(max.unwrap_or(0) + 1024)
    }

    pub async fn task_in_org(
        &self,
        org_id: &str,
        id: &str,
    ) -> Result<Option<TaskRow>, sqlx::Error> {
        Ok(self.find_task(id).await?.filter(|t| t.org_id == org_id))
    }

    pub async fn date_in_org(&self, org_id: &str, id: &str) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "SELECT 1 FROM planner_dates WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await?
        .is_some())
    }

    /// Open tasks with a due date and reminder rules, every org, keyset-paged by id.
    pub async fn list_tasks_with_reminders_after(
        &self,
        after_id: &str,
        limit: i64,
    ) -> Result<Vec<TaskRow>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "SELECT {TASK_COLS} FROM planner_tasks t WHERE t.deleted_at IS NULL AND t.status = 'open' \
             AND t.due_date IS NOT NULL AND t.id > ? \
             AND EXISTS (SELECT 1 FROM planner_reminder_rules r WHERE r.item_type = 'task' AND r.item_id = t.id) \
             ORDER BY t.id LIMIT ?"
        ))
        .bind(after_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        let mut rows = rows
            .iter()
            .map(task_from_row)
            .collect::<Result<Vec<_>, _>>()?;
        self.attach_task_reminders(&mut rows).await?;
        Ok(rows)
    }

    // -- projects ----------------------------------------------------------------------------

    pub async fn list_projects(
        &self,
        org_id: &str,
        include_archived: bool,
    ) -> Result<Vec<ProjectRow>, sqlx::Error> {
        let archived = if include_archived {
            ""
        } else {
            " AND p.archived = 0"
        };
        sqlx::query(&format!(
            "SELECT {PROJECT_COLS} FROM planner_projects p WHERE p.org_id = ? AND p.deleted_at IS NULL{archived} \
             ORDER BY p.archived, p.name, p.id LIMIT 500"
        ))
        .bind(org_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(project_from_row)
        .collect()
    }

    /// A project by id, whatever its org; the caller checks the org.
    pub async fn find_project(&self, id: &str) -> Result<Option<ProjectRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {PROJECT_COLS} FROM planner_projects p WHERE p.id = ? AND p.deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(project_from_row)
        .transpose()
    }

    pub async fn insert_project(&self, p: &ProjectRow) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO planner_projects (id, org_id, name, color, note, budget_id, archived, created_by, \
             created_at, updated_at, version) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
        )
        .bind(&p.id)
        .bind(&p.org_id)
        .bind(&p.name)
        .bind(&p.color)
        .bind(&p.note)
        .bind(&p.budget_id)
        .bind(p.archived)
        .bind(&p.created_by)
        .bind(p.created_at)
        .bind(p.updated_at)
        .execute(&self.pool)
        .await
        .map(|_| ())
    }

    pub async fn update_project(&self, p: &ProjectRow) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE planner_projects SET name = ?, color = ?, note = ?, budget_id = ?, archived = ?, \
             updated_at = ?, version = version + 1 WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&p.name)
        .bind(&p.color)
        .bind(&p.note)
        .bind(&p.budget_id)
        .bind(p.archived)
        .bind(p.updated_at)
        .bind(&p.id)
        .bind(&p.org_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Soft-deletes the project; its tasks go back to the Inbox.
    pub async fn delete_project(
        &self,
        org_id: &str,
        id: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let res = sqlx::query(
            "UPDATE planner_projects SET deleted_at = ?, updated_at = ? \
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
            "UPDATE planner_tasks SET project_id = NULL WHERE project_id = ? AND org_id = ?",
        )
        .bind(id)
        .bind(org_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn project_in_org(&self, org_id: &str, id: &str) -> Result<bool, sqlx::Error> {
        Ok(sqlx::query(
            "SELECT 1 FROM planner_projects WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(org_id)
        .fetch_optional(&self.pool)
        .await?
        .is_some())
    }

    /// Ids of tasks in `ids` that belong to the org (reorder ignores the rest).
    pub async fn tasks_in_org(
        &self,
        org_id: &str,
        ids: &[String],
    ) -> Result<Vec<String>, sqlx::Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT id FROM planner_tasks WHERE org_id = ? AND deleted_at IS NULL AND id IN ({})",
            placeholders(ids.len())
        );
        let mut q = sqlx::query_scalar::<_, String>(&sql).bind(org_id);
        for id in ids {
            q = q.bind(id);
        }
        q.fetch_all(&self.pool).await
    }
}
