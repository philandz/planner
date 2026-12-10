//! SQL for inventory items (Life OS M7.4). Every query filters by the caller's `org_id`.

use chrono::NaiveDate;
use sqlx::Row;

use super::{DateRow, PlannerRepository, TaskRow};

#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub category: String,
    pub location: String,
    pub purchase_date: Option<NaiveDate>,
    pub price: f64,
    pub currency: String,
    pub warranty_until: Option<NaiveDate>,
    pub warranty_date_id: Option<String>,
    pub maintenance_repeat: String,
    pub maintenance_task_id: Option<String>,
    /// Due date of the maintenance task, read with the item.
    pub maintenance_due: Option<NaiveDate>,
    pub budget_id: Option<String>,
    pub entry_id: Option<String>,
    pub note: String,
    pub created_by: String,
    /// Person in charge after an owner handed the item over (ADR-0001 §5); None = whoever added it.
    pub assignee_user_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const ITEM_COLS: &str = "i.id, i.org_id, i.name, i.category, i.location, i.purchase_date, i.price, \
     i.currency, i.warranty_until, i.warranty_date_id, i.maintenance_repeat, i.maintenance_task_id, \
     t.due_date AS maintenance_due, i.budget_id, i.entry_id, COALESCE(i.note, '') AS note, \
     i.created_by, i.assignee_user_id, i.created_at, i.updated_at";

/// The maintenance task's due date comes along (an open task that still exists).
const FROM: &str = "planner_items i LEFT JOIN planner_tasks t ON t.id = i.maintenance_task_id \
     AND t.org_id = i.org_id AND t.deleted_at IS NULL AND t.status = 'open'";

fn item_from_row(r: &sqlx::mysql::MySqlRow) -> Result<ItemRow, sqlx::Error> {
    Ok(ItemRow {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        name: r.try_get("name")?,
        category: r.try_get("category")?,
        location: r.try_get("location")?,
        purchase_date: r.try_get("purchase_date")?,
        price: r.try_get("price")?,
        currency: r.try_get("currency")?,
        warranty_until: r.try_get("warranty_until")?,
        warranty_date_id: r.try_get("warranty_date_id")?,
        maintenance_repeat: r.try_get("maintenance_repeat")?,
        maintenance_task_id: r.try_get("maintenance_task_id")?,
        maintenance_due: r.try_get("maintenance_due")?,
        budget_id: r.try_get("budget_id")?,
        entry_id: r.try_get("entry_id")?,
        note: r.try_get("note")?,
        created_by: r.try_get("created_by")?,
        assignee_user_id: r.try_get("assignee_user_id")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

impl PlannerRepository {
    pub async fn list_items(
        &self,
        org_id: &str,
        q: &str,
        category: &str,
    ) -> Result<Vec<ItemRow>, sqlx::Error> {
        let mut sql =
            format!("SELECT {ITEM_COLS} FROM {FROM} WHERE i.org_id = ? AND i.deleted_at IS NULL");
        if !q.is_empty() {
            sql.push_str(" AND (i.name LIKE ? OR i.location LIKE ? OR i.note LIKE ?)");
        }
        if !category.is_empty() {
            sql.push_str(" AND i.category = ?");
        }
        sql.push_str(" ORDER BY i.name LIMIT 1000");
        let mut query = sqlx::query(&sql).bind(org_id);
        if !q.is_empty() {
            let p = format!(
                "%{}%",
                q.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            query = query.bind(p.clone()).bind(p.clone()).bind(p);
        }
        if !category.is_empty() {
            query = query.bind(category);
        }
        query
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(item_from_row)
            .collect()
    }

    /// A live item by id; the caller then resolves its org for the user.
    pub async fn get_item(&self, id: &str) -> Result<Option<ItemRow>, sqlx::Error> {
        sqlx::query(&format!(
            "SELECT {ITEM_COLS} FROM {FROM} WHERE i.id = ? AND i.deleted_at IS NULL"
        ))
        .bind(id)
        .fetch_optional(self.pool())
        .await?
        .map(|r| item_from_row(&r))
        .transpose()
    }

    /// Inserts an item with its warranty date and maintenance task in one transaction: all of
    /// them are stored, or none is.
    pub async fn insert_item_with_links(
        &self,
        it: &ItemRow,
        date: Option<&DateRow>,
        task: Option<&TaskRow>,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        if let Some(d) = date {
            Self::insert_date_tx(&mut tx, d).await?;
        }
        if let Some(t) = task {
            Self::insert_task_tx(&mut tx, t).await?;
        }
        sqlx::query(
            "INSERT INTO planner_items (id, org_id, name, category, location, purchase_date, price, \
             currency, warranty_until, warranty_date_id, maintenance_repeat, maintenance_task_id, \
             budget_id, entry_id, note, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&it.id)
        .bind(&it.org_id)
        .bind(&it.name)
        .bind(&it.category)
        .bind(&it.location)
        .bind(it.purchase_date)
        .bind(it.price)
        .bind(&it.currency)
        .bind(it.warranty_until)
        .bind(&it.warranty_date_id)
        .bind(&it.maintenance_repeat)
        .bind(&it.maintenance_task_id)
        .bind(&it.budget_id)
        .bind(&it.entry_id)
        .bind(&it.note)
        .bind(&it.created_by)
        .bind(it.created_at)
        .bind(it.updated_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    pub async fn update_item(&self, it: &ItemRow) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE planner_items SET name = ?, category = ?, location = ?, purchase_date = ?, \
             price = ?, currency = ?, warranty_until = ?, warranty_date_id = ?, maintenance_repeat = ?, \
             maintenance_task_id = ?, budget_id = ?, entry_id = ?, note = ?, updated_at = ? \
             WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(&it.name)
        .bind(&it.category)
        .bind(&it.location)
        .bind(it.purchase_date)
        .bind(it.price)
        .bind(&it.currency)
        .bind(it.warranty_until)
        .bind(&it.warranty_date_id)
        .bind(&it.maintenance_repeat)
        .bind(&it.maintenance_task_id)
        .bind(&it.budget_id)
        .bind(&it.entry_id)
        .bind(&it.note)
        .bind(it.updated_at)
        .bind(&it.id)
        .bind(&it.org_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn delete_item(&self, org_id: &str, id: &str, now: i64) -> Result<bool, sqlx::Error> {
        let res = sqlx::query(
            "UPDATE planner_items SET deleted_at = ? WHERE id = ? AND org_id = ? AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(id)
        .bind(org_id)
        .execute(self.pool())
        .await?;
        Ok(res.rows_affected() == 1)
    }
}
