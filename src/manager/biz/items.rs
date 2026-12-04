//! Inventory (Life OS M7.4): household items with a warranty date and a maintenance task that
//! follow them. The date and the task are ordinary planner items (they show in /dates, /tasks,
//! the calendar and reminders); the item only keeps their ids.

use chrono::NaiveDate;
use tonic::{Code, Status};

use super::{db_err, PlannerBiz, Scope};
use crate::converters::{fmt_date, item_to_pb};
use crate::manager::repository::ItemRow;
use crate::manager::validate::{self, ItemFields};
use crate::pb::service::planner as pb;

/// Days before a warranty ends to remind.
pub const WARRANTY_REMINDERS: [i32; 2] = [30, 7];

/// Longest title a date or a task accepts (`validate::date_input` / `task_input`).
pub const LINK_TITLE_MAX: usize = 200;

/// `prefix` + `name`, shortened with "…" so the whole title fits `LINK_TITLE_MAX` characters:
/// an item name may already use the full 200.
fn link_title(prefix: &str, name: &str) -> String {
    let room = LINK_TITLE_MAX - prefix.chars().count();
    if name.chars().count() <= room {
        return format!("{prefix}{name}");
    }
    let cut: String = name.chars().take(room - 1).collect();
    format!("{prefix}{}…", cut.trim_end())
}

pub fn warranty_title(name: &str) -> String {
    link_title("Hết bảo hành: ", name)
}

pub fn maintenance_title(name: &str) -> String {
    link_title("Bảo dưỡng: ", name)
}

fn warranty_input(title: String, until: NaiveDate) -> pb::ImportantDateInput {
    pb::ImportantDateInput {
        title,
        kind: "warranty".into(),
        calendar: "solar".into(),
        solar_date: fmt_date(until),
        repeat: "none".into(),
        leap_policy: "normal".into(),
        remind_days_before: WARRANTY_REMINDERS.to_vec(),
        ..Default::default()
    }
}

/// Treats "already gone" as done: the person may have removed the date or task by hand.
fn ignore_missing<T>(r: Result<T, Status>) -> Result<(), Status> {
    match r {
        Ok(_) => Ok(()),
        Err(e) if e.code() == Code::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

impl PlannerBiz {
    async fn item_scope(&self, user_id: &str, id: &str) -> Result<(ItemRow, Scope), Status> {
        validate::id("id", id)?;
        let it = self
            .repo
            .get_item(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("item not found"))?;
        let scope = self.scope(user_id, &it.org_id).await.map_err(|e| {
            if e.code() == Code::NotFound {
                Status::not_found("item not found")
            } else {
                e
            }
        })?;
        Ok((it, scope))
    }

    /// A repeating task done is followed by the next one: keep the item pointing at the open one.
    async fn current_maintenance(&self, it: &mut ItemRow) -> Result<(), Status> {
        let Some(mut id) = it.maintenance_task_id.clone() else {
            return Ok(());
        };
        if it.maintenance_due.is_some() {
            return Ok(());
        }
        for _ in 0..50 {
            match self.repo.find_task(&id).await.map_err(db_err)? {
                Some(t) if t.org_id == it.org_id && t.status == "open" => {
                    it.maintenance_due = t.due_date;
                    if it.maintenance_task_id.as_deref() != Some(t.id.as_str()) {
                        it.maintenance_task_id = Some(t.id);
                        self.repo.update_item(it).await.map_err(db_err)?;
                    }
                    return Ok(());
                }
                Some(t) if t.org_id == it.org_id => match t.next_task_id {
                    Some(next) => id = next,
                    None => return Ok(()),
                },
                _ => return Ok(()),
            }
        }
        Ok(())
    }

    /// Creates, updates or removes the warranty date and the maintenance task to match `it`.
    async fn sync_item_links(
        &self,
        user_id: &str,
        scope: &Scope,
        it: &mut ItemRow,
        start: Option<NaiveDate>,
    ) -> Result<(), Status> {
        // Warranty → a one-off important date.
        match (it.warranty_until, it.warranty_date_id.clone()) {
            (Some(until), existing) => {
                let input = warranty_input(warranty_title(&it.name), until);
                let updated = match existing {
                    Some(id) => match self
                        .update_date(
                            user_id,
                            pb::UpdateDateRequest {
                                id,
                                date: Some(input.clone()),
                            },
                        )
                        .await
                    {
                        Ok(_) => true,
                        Err(e) if e.code() == Code::NotFound => false,
                        Err(e) => return Err(e),
                    },
                    None => false,
                };
                if !updated {
                    let d = self
                        .create_date(
                            user_id,
                            pb::CreateDateRequest {
                                org_id: scope.org_id.clone(),
                                date: Some(input),
                            },
                        )
                        .await?;
                    it.warranty_date_id = Some(d.id);
                }
            }
            (None, Some(id)) => {
                ignore_missing(self.delete_date(user_id, &id).await)?;
                it.warranty_date_id = None;
            }
            (None, None) => {}
        }

        // Maintenance → a repeating task.
        match (
            it.maintenance_repeat.is_empty(),
            it.maintenance_task_id.clone(),
        ) {
            (false, existing) => {
                let current = match &existing {
                    Some(id) => match self.get_task(user_id, id).await {
                        Ok(t) if t.status == "open" => Some(t),
                        Ok(_) => None,
                        Err(e) if e.code() == Code::NotFound => None,
                        Err(e) => return Err(e),
                    },
                    None => None,
                };
                // A start given in the form wins; otherwise the task keeps its schedule.
                let due = match (&current, start) {
                    (_, Some(s)) => fmt_date(s),
                    (Some(t), None) => t.due_date.clone(),
                    (None, None) => fmt_date(self.today()),
                };
                match current {
                    Some(t) => {
                        let input = pb::TaskInput {
                            title: maintenance_title(&it.name),
                            note: t.note.clone(),
                            project_id: t.project_id.clone(),
                            priority: t.priority,
                            due_date: due,
                            due_time: t.due_time.clone(),
                            repeat: it.maintenance_repeat.clone(),
                            estimate_minutes: t.estimate_minutes,
                            budget_id: t.budget_id.clone(),
                            assignee_user_id: t.assignee_user_id.clone(),
                            remind_days_before: t.remind_days_before.clone(),
                            ..Default::default()
                        };
                        self.update_task(
                            user_id,
                            pb::UpdateTaskRequest {
                                id: t.id.clone(),
                                task: Some(input),
                            },
                        )
                        .await?;
                    }
                    None => {
                        let input = pb::TaskInput {
                            title: maintenance_title(&it.name),
                            due_date: due,
                            repeat: it.maintenance_repeat.clone(),
                            remind_days_before: vec![1],
                            ..Default::default()
                        };
                        let t = self
                            .create_task(
                                user_id,
                                pb::CreateTaskRequest {
                                    org_id: scope.org_id.clone(),
                                    task: Some(input),
                                },
                            )
                            .await?;
                        it.maintenance_task_id = Some(t.id);
                    }
                }
            }
            (true, Some(id)) => {
                ignore_missing(self.delete_task(user_id, &id).await)?;
                it.maintenance_task_id = None;
            }
            (true, None) => {}
        }
        Ok(())
    }

    fn apply(it: &mut ItemRow, f: ItemFields) {
        it.name = f.name;
        it.category = f.category;
        it.location = f.location;
        it.purchase_date = f.purchase_date;
        it.price = f.price;
        it.currency = f.currency;
        it.warranty_until = f.warranty_until;
        it.maintenance_repeat = f.maintenance_repeat;
        it.budget_id = f.budget_id;
        it.entry_id = f.entry_id;
        it.note = f.note;
    }

    async fn reread(&self, id: &str) -> Result<pb::Item, Status> {
        let mut it = self
            .repo
            .get_item(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("item not found"))?;
        self.current_maintenance(&mut it).await?;
        Ok(item_to_pb(&it))
    }

    pub async fn list_items(
        &self,
        user_id: &str,
        r: pb::ListItemsRequest,
    ) -> Result<pb::ListItemsResponse, Status> {
        let scope = self.scope(user_id, &r.org_id).await?;
        let category = r.category.trim();
        if !category.is_empty() && !validate::ITEM_CATEGORIES.contains(&category) {
            return Err(Status::invalid_argument("unknown category"));
        }
        let q: String = r.q.trim().chars().take(100).collect();
        let mut items = self
            .repo
            .list_items(&scope.org_id, &q, category)
            .await
            .map_err(db_err)?;
        for it in items.iter_mut() {
            self.current_maintenance(it).await?;
        }
        Ok(pb::ListItemsResponse {
            items: items.iter().map(item_to_pb).collect(),
        })
    }

    pub async fn create_item(
        &self,
        user_id: &str,
        r: pb::CreateItemRequest,
    ) -> Result<pb::Item, Status> {
        let scope = self.scope(user_id, &r.org_id).await?;
        let f = validate::item_input(r.item.as_ref())?;
        let start = f.maintenance_start;
        let now = self.now_ts();
        let mut it = ItemRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            name: String::new(),
            category: String::new(),
            location: String::new(),
            purchase_date: None,
            price: 0.0,
            currency: String::new(),
            warranty_until: None,
            warranty_date_id: None,
            maintenance_repeat: String::new(),
            maintenance_task_id: None,
            maintenance_due: None,
            budget_id: None,
            entry_id: None,
            note: String::new(),
            created_by: user_id.to_string(),
            assignee_user_id: None,
            created_at: now,
            updated_at: now,
        };
        Self::apply(&mut it, f);

        // Build and validate the warranty date and the maintenance task first, then store all
        // three in one transaction: a bad input or a failed write leaves nothing behind.
        let date = match it.warranty_until {
            Some(until) => {
                let input = warranty_input(warranty_title(&it.name), until);
                Some(self.new_date_row(&scope, Some(&input)).await?)
            }
            None => None,
        };
        let task = if it.maintenance_repeat.is_empty() {
            None
        } else {
            let input = pb::TaskInput {
                title: maintenance_title(&it.name),
                due_date: fmt_date(start.unwrap_or_else(|| self.today())),
                repeat: it.maintenance_repeat.clone(),
                remind_days_before: vec![1],
                ..Default::default()
            };
            Some(self.new_task_row(&scope, Some(&input)).await?)
        };
        it.warranty_date_id = date.as_ref().map(|d| d.id.clone());
        it.maintenance_task_id = task.as_ref().map(|t| t.id.clone());
        self.repo
            .insert_item_with_links(&it, date.as_ref(), task.as_ref())
            .await
            .map_err(db_err)?;
        self.reread(&it.id).await
    }

    pub async fn update_item(
        &self,
        user_id: &str,
        r: pb::UpdateItemRequest,
    ) -> Result<pb::Item, Status> {
        let (prev, scope) = self.item_scope(user_id, &r.id).await?;
        if !scope.can_edit(&prev.created_by, prev.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "only its creator, owners and admins change this item",
            ));
        }
        let f = validate::item_input(r.item.as_ref())?;
        let start = f.maintenance_start;
        let mut it = prev.clone();
        Self::apply(&mut it, f);
        it.updated_at = self.now_ts();
        // Check what the links will be before writing any of them, so bad input changes nothing.
        if let Some(until) = it.warranty_until {
            validate::date_input(
                Some(&warranty_input(warranty_title(&it.name), until)),
                &self.cal,
            )?;
        }
        if !it.maintenance_repeat.is_empty() {
            validate::task_input(Some(&pb::TaskInput {
                title: maintenance_title(&it.name),
                due_date: fmt_date(start.unwrap_or_else(|| self.today())),
                repeat: it.maintenance_repeat.clone(),
                remind_days_before: vec![1],
                ..Default::default()
            }))?;
        }
        // The warranty date and maintenance task are changed with the caller's rights: if one of
        // them is someone else's, refuse before touching anything (QA: a 403 on the task used to
        // leave the date renamed and the item unchanged).
        self.check_links_editable(&scope, &prev, false).await?;
        self.sync_item_links(user_id, &scope, &mut it, start)
            .await?;
        self.repo.update_item(&it).await.map_err(db_err)?;
        self.reread(&it.id).await
    }

    /// PermissionDenied when the caller may not change the item's existing warranty date or
    /// maintenance task (same rule as `update_date` / `update_task`). An update only touches an
    /// open task; a delete touches it whatever its status. Missing ones are fine.
    async fn check_links_editable(
        &self,
        scope: &Scope,
        prev: &ItemRow,
        any_task_status: bool,
    ) -> Result<(), Status> {
        if let Some(id) = &prev.warranty_date_id {
            if let Some(d) = self.repo.find_date(id).await.map_err(db_err)? {
                if d.org_id == scope.org_id
                    && !scope.can_edit(&d.created_by, d.assignee_user_id.as_deref())
                {
                    return Err(Status::permission_denied(
                        "the item's warranty date belongs to someone else; ask them or an admin",
                    ));
                }
            }
        }
        if let Some(id) = &prev.maintenance_task_id {
            if let Some(t) = self.repo.find_task(id).await.map_err(db_err)? {
                if t.org_id == scope.org_id
                    && (any_task_status || t.status == "open")
                    && !scope.can_edit(&t.created_by, t.assignee_user_id.as_deref())
                {
                    return Err(Status::permission_denied(
                        "the item's maintenance task belongs to someone else; ask them or an admin",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Removes the item with its warranty date and maintenance task.
    pub async fn delete_item(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteItemResponse, Status> {
        let (it, scope) = self.item_scope(user_id, id).await?;
        if !scope.can_edit(&it.created_by, it.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "only its creator, owners and admins change this item",
            ));
        }
        self.check_links_editable(&scope, &it, true).await?;
        if let Some(d) = &it.warranty_date_id {
            ignore_missing(self.delete_date(user_id, d).await)?;
        }
        if let Some(t) = &it.maintenance_task_id {
            ignore_missing(self.delete_task(user_id, t).await)?;
        }
        let deleted = self
            .repo
            .delete_item(&scope.org_id, &it.id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteItemResponse { deleted })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_titles_fit_even_for_the_longest_name() {
        let name = "Đ".repeat(200);
        for t in [warranty_title(&name), maintenance_title(&name)] {
            assert_eq!(t.chars().count(), LINK_TITLE_MAX);
            assert!(t.ends_with('…'));
        }
        assert_eq!(warranty_title("Tủ lạnh"), "Hết bảo hành: Tủ lạnh");
        let exact = "a".repeat(LINK_TITLE_MAX - "Bảo dưỡng: ".chars().count());
        assert_eq!(maintenance_title(&exact), format!("Bảo dưỡng: {exact}"));
    }
}
