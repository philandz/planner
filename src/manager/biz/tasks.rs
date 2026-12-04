//! Tasks and projects (Life OS M3).
//!
//! Rights (ADR-0001 §4): any member sees and creates; members edit/delete what they created or
//! are in charge of, owner/admin everything. Ticking a task done (or open again) is open to every
//! member — shared lists such as shopping are ticked by whoever does the job; `completed_by`
//! records who.

use chrono::NaiveDate;
use tonic::Status;

use super::recurrence::Repeat;
use super::{check_assignee, db_err, PlannerBiz, Scope};
use crate::converters::{project_to_pb, task_to_pb};
use crate::manager::repository::{ProjectRow, TaskRow, TaskView};
use crate::manager::validate::{self, TaskFields};
use crate::pb::service::planner as pb;

pub const DEFAULT_TZ: &str = "Asia/Ho_Chi_Minh";
const MAX_REORDER: usize = 1000;

/// The next task of a repeating series once `t` is done on `today`: same fields, due on the
/// first date of the series after both its due date and today.
pub fn next_of(t: &TaskRow, today: NaiveDate, new_id: String, now: i64) -> Option<TaskRow> {
    if t.parent_id.is_some() {
        return None;
    }
    let repeat = Repeat::parse(&t.repeat_rule).ok().flatten()?;
    let due = t.due_date?;
    let anchor = t.repeat_anchor.unwrap_or(due);
    let next_due = repeat.next_after(anchor, due.max(today))?;
    Some(TaskRow {
        id: new_id,
        status: "open".into(),
        due_date: Some(next_due),
        repeat_anchor: Some(anchor),
        next_task_id: None,
        completed_at: None,
        completed_by: None,
        created_at: now,
        updated_at: now,
        subtask_count: 0,
        subtask_done: 0,
        ..t.clone()
    })
}

impl PlannerBiz {
    async fn visible_task(&self, user_id: &str, id: &str) -> Result<(Scope, TaskRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_task(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("task not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("task not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    async fn visible_project(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<(Scope, ProjectRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_project(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("project not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("project not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    /// Links must stay inside the org; subtasks are one level deep, don't repeat and follow their
    /// parent's project.
    async fn check_task_links(
        &self,
        scope: &Scope,
        f: &mut TaskFields,
        current: Option<&TaskRow>,
    ) -> Result<(), Status> {
        if let Some(parent_id) = f.parent_id.clone() {
            if current.is_some_and(|c| c.id == parent_id) {
                return Err(Status::invalid_argument("a task cannot be its own parent"));
            }
            if current.is_some_and(|c| c.subtask_count > 0) {
                return Err(Status::invalid_argument(
                    "a task with subtasks cannot become a subtask",
                ));
            }
            let parent = self
                .repo
                .task_in_org(&scope.org_id, &parent_id)
                .await
                .map_err(db_err)?
                .ok_or_else(|| {
                    Status::invalid_argument("parent task not found in this organization")
                })?;
            if parent.parent_id.is_some() {
                return Err(Status::invalid_argument("subtasks cannot have subtasks"));
            }
            if f.repeat.is_some() {
                return Err(Status::invalid_argument("subtasks do not repeat"));
            }
            f.project_id = parent.project_id;
        }
        if let Some(p) = &f.project_id {
            if !self
                .repo
                .project_in_org(&scope.org_id, p)
                .await
                .map_err(db_err)?
            {
                return Err(Status::invalid_argument(
                    "project not found in this organization",
                ));
            }
        }
        if let Some(d) = &f.date_id {
            if !self
                .repo
                .date_in_org(&scope.org_id, d)
                .await
                .map_err(db_err)?
            {
                return Err(Status::invalid_argument(
                    "important date not found in this organization",
                ));
            }
        }
        check_assignee(
            self.orgs.as_ref(),
            scope,
            f.assignee_user_id.as_deref(),
            current.and_then(|c| c.assignee_user_id.as_deref()),
        )
        .await
    }

    pub async fn list_tasks(
        &self,
        user_id: &str,
        req: pb::ListTasksRequest,
    ) -> Result<pb::ListTasksResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let today = self.today();
        let view = if !req.parent_id.is_empty() {
            TaskView::Subtasks(req.parent_id.clone())
        } else {
            match req.view.as_str() {
                "" | "inbox" => TaskView::Inbox,
                "today" => TaskView::Today(today),
                "upcoming" => TaskView::Upcoming(today),
                "project" => {
                    validate::id("project_id", &req.project_id)?;
                    TaskView::Project(req.project_id.clone())
                }
                "done" => TaskView::Done,
                "all" => TaskView::All,
                "date" => {
                    validate::id("date_id", &req.date_id)?;
                    TaskView::ForDate(req.date_id.clone())
                }
                _ => return Err(Status::invalid_argument("unknown view")),
            }
        };
        let rows = self
            .repo
            .list_tasks(&scope.org_id, &view)
            .await
            .map_err(db_err)?;
        Ok(pb::ListTasksResponse {
            tasks: rows.iter().map(task_to_pb).collect(),
        })
    }

    pub async fn get_task(&self, user_id: &str, id: &str) -> Result<pb::Task, Status> {
        let (_, row) = self.visible_task(user_id, id).await?;
        Ok(task_to_pb(&row))
    }

    pub async fn create_task(
        &self,
        user_id: &str,
        req: pb::CreateTaskRequest,
    ) -> Result<pb::Task, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let row = self.new_task_row(&scope, req.task.as_ref()).await?;
        self.repo.insert_task(&row).await.map_err(db_err)?;
        Ok(task_to_pb(&row))
    }

    /// Validates a new task and builds its row without storing it (inventory stores it together
    /// with the item, in one transaction).
    pub(super) async fn new_task_row(
        &self,
        scope: &Scope,
        input: Option<&pb::TaskInput>,
    ) -> Result<TaskRow, Status> {
        let mut f = validate::task_input(input)?;
        self.check_task_links(scope, &mut f, None).await?;
        let now = self.now_ts();
        Ok(TaskRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            project_id: f.project_id,
            parent_id: f.parent_id,
            title: f.title,
            note: f.note,
            status: "open".into(),
            priority: f.priority,
            due_date: f.due_date,
            due_time: f.due_time,
            tz: DEFAULT_TZ.into(),
            repeat_rule: f.repeat.map(Repeat::to_rule).unwrap_or_default(),
            repeat_anchor: f.repeat.and(f.due_date),
            next_task_id: None,
            estimate_minutes: f.estimate_minutes,
            date_id: f.date_id,
            budget_id: f.budget_id,
            assignee_user_id: f.assignee_user_id,
            sort_order: self
                .repo
                .next_sort_order(&scope.org_id)
                .await
                .map_err(db_err)?,
            completed_at: None,
            completed_by: None,
            created_by: scope.user_id.clone(),
            created_at: now,
            updated_at: now,
            remind_days_before: f.remind_days_before,
            subtask_count: 0,
            subtask_done: 0,
        })
    }

    pub async fn update_task(
        &self,
        user_id: &str,
        req: pb::UpdateTaskRequest,
    ) -> Result<pb::Task, Status> {
        let (scope, current) = self.visible_task(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, current.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "you can only edit tasks you created or are in charge of",
            ));
        }
        let mut f = validate::task_input(req.task.as_ref())?;
        self.check_task_links(&scope, &mut f, Some(&current))
            .await?;
        let rule = f.repeat.map(Repeat::to_rule).unwrap_or_default();
        // Keep the series' anchor unless the rule or the due date changed.
        let anchor = match f.repeat {
            None => None,
            Some(_) if rule == current.repeat_rule && f.due_date == current.due_date => {
                current.repeat_anchor.or(f.due_date)
            }
            Some(_) => f.due_date,
        };
        let row = TaskRow {
            project_id: f.project_id,
            parent_id: f.parent_id,
            title: f.title,
            note: f.note,
            priority: f.priority,
            due_date: f.due_date,
            due_time: f.due_time,
            repeat_rule: rule,
            repeat_anchor: anchor,
            estimate_minutes: f.estimate_minutes,
            date_id: f.date_id,
            budget_id: f.budget_id,
            assignee_user_id: f.assignee_user_id,
            remind_days_before: f.remind_days_before,
            updated_at: self.now_ts(),
            ..current
        };
        if !self.repo.update_task(&row).await.map_err(db_err)? {
            return Err(Status::not_found("task not found"));
        }
        self.get_task(user_id, &row.id).await
    }

    pub async fn complete_task(
        &self,
        user_id: &str,
        req: pb::CompleteTaskRequest,
    ) -> Result<pb::CompleteTaskResponse, Status> {
        let (scope, current) = self.visible_task(user_id, &req.id).await?;
        let now = self.now_ts();
        let next = (req.done && current.next_task_id.is_none())
            .then(|| {
                next_of(
                    &current,
                    self.today(),
                    uuid::Uuid::new_v4().to_string(),
                    now,
                )
            })
            .flatten();
        self.repo
            .set_task_status(
                &scope.org_id,
                &current.id,
                req.done,
                &scope.user_id,
                now,
                next.as_ref(),
            )
            .await
            .map_err(db_err)?;
        let task = self
            .repo
            .find_task(&current.id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("task not found"))?;
        // The next task only if this call opened it (completing twice opens one).
        let next = match (&next, &task.next_task_id) {
            (Some(n), Some(linked)) if &n.id == linked => self
                .repo
                .find_task(linked)
                .await
                .map_err(db_err)?
                .map(|r| task_to_pb(&r)),
            _ => None,
        };
        Ok(pb::CompleteTaskResponse {
            task: Some(task_to_pb(&task)),
            next,
        })
    }

    pub async fn delete_task(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteTaskResponse, Status> {
        let (scope, current) = self.visible_task(user_id, id).await?;
        if !scope.can_edit(&current.created_by, current.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "you can only delete tasks you created or are in charge of",
            ));
        }
        let deleted = self
            .repo
            .delete_task(&scope.org_id, id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteTaskResponse { deleted })
    }

    /// Order is shared by the workspace, so any member may reorder. Ids of other orgs are ignored.
    pub async fn reorder_tasks(
        &self,
        user_id: &str,
        req: pb::ReorderTasksRequest,
    ) -> Result<pb::ReorderTasksResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        if req.task_ids.len() > MAX_REORDER {
            return Err(Status::invalid_argument(format!(
                "at most {MAX_REORDER} tasks"
            )));
        }
        let mine: std::collections::HashSet<String> = self
            .repo
            .tasks_in_org(&scope.org_id, &req.task_ids)
            .await
            .map_err(db_err)?
            .into_iter()
            .collect();
        let ids: Vec<String> = req
            .task_ids
            .into_iter()
            .filter(|id| mine.contains(id))
            .collect();
        let updated = self
            .repo
            .reorder_tasks(&scope.org_id, &ids)
            .await
            .map_err(db_err)?;
        Ok(pb::ReorderTasksResponse { updated })
    }

    // -- projects ----------------------------------------------------------------------------

    pub async fn list_projects(
        &self,
        user_id: &str,
        req: pb::ListProjectsRequest,
    ) -> Result<pb::ListProjectsResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let rows = self
            .repo
            .list_projects(&scope.org_id, req.include_archived)
            .await
            .map_err(db_err)?;
        Ok(pb::ListProjectsResponse {
            projects: rows.iter().map(project_to_pb).collect(),
        })
    }

    pub async fn create_project(
        &self,
        user_id: &str,
        req: pb::CreateProjectRequest,
    ) -> Result<pb::Project, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let f = validate::project_input(req.project.as_ref())?;
        let now = self.now_ts();
        let row = ProjectRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            name: f.name,
            color: f.color,
            note: f.note,
            budget_id: f.budget_id,
            archived: f.archived,
            open_count: 0,
            done_count: 0,
            created_by: scope.user_id.clone(),
            created_at: now,
            updated_at: now,
        };
        self.repo.insert_project(&row).await.map_err(db_err)?;
        Ok(project_to_pb(&row))
    }

    pub async fn update_project(
        &self,
        user_id: &str,
        req: pb::UpdateProjectRequest,
    ) -> Result<pb::Project, Status> {
        let (scope, current) = self.visible_project(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only edit projects you created",
            ));
        }
        let f = validate::project_input(req.project.as_ref())?;
        let row = ProjectRow {
            name: f.name,
            color: f.color,
            note: f.note,
            budget_id: f.budget_id,
            archived: f.archived,
            updated_at: self.now_ts(),
            ..current
        };
        if !self.repo.update_project(&row).await.map_err(db_err)? {
            return Err(Status::not_found("project not found"));
        }
        Ok(project_to_pb(&row))
    }

    pub async fn delete_project(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteProjectResponse, Status> {
        let (scope, current) = self.visible_project(user_id, id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only delete projects you created",
            ));
        }
        let deleted = self
            .repo
            .delete_project(&scope.org_id, id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteProjectResponse { deleted })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::biz::lunar::tests::d;

    fn task(rule: &str, due: &str) -> TaskRow {
        TaskRow {
            id: "t1".into(),
            org_id: "o".into(),
            project_id: None,
            parent_id: None,
            title: "Đóng tiền điện".into(),
            note: String::new(),
            status: "open".into(),
            priority: 0,
            due_date: Some(d(due)),
            due_time: None,
            tz: DEFAULT_TZ.into(),
            repeat_rule: rule.into(),
            repeat_anchor: Some(d("2026-01-31")),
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
            remind_days_before: vec![1],
            subtask_count: 0,
            subtask_done: 0,
        }
    }

    #[test]
    fn next_task_follows_the_anchor() {
        let t = task("FREQ=MONTHLY;INTERVAL=1", "2026-02-28");
        let n = next_of(&t, d("2026-02-20"), "t2".into(), 5).unwrap();
        assert_eq!(n.due_date, Some(d("2026-03-31")));
        assert_eq!(n.status, "open");
        assert_eq!(n.remind_days_before, vec![1]);
    }

    #[test]
    fn late_completion_skips_past_dates() {
        let t = task("FREQ=MONTHLY;INTERVAL=1", "2026-02-28");
        // Done on 15/05: the next one is 31/05, not March or April.
        let n = next_of(&t, d("2026-05-15"), "t2".into(), 5).unwrap();
        assert_eq!(n.due_date, Some(d("2026-05-31")));
    }

    #[test]
    fn no_next_without_rule_or_for_subtasks() {
        assert!(next_of(&task("", "2026-02-28"), d("2026-02-01"), "x".into(), 0).is_none());
        let mut sub = task("FREQ=DAILY", "2026-02-28");
        sub.parent_id = Some("p".into());
        assert!(next_of(&sub, d("2026-02-01"), "x".into(), 0).is_none());
    }
}
