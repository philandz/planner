//! SQL for members who leave an org (ADR-0001 §5): who holds what, marking it ownerless, handing
//! it over and deleting it after the grace period. Every query filters by `org_id`.

use sqlx::Row;

use super::PlannerRepository;

/// Kinds of things a member can personally hold.
pub const KIND_TASK: &str = "task";
pub const KIND_DATE: &str = "date";
pub const KIND_ITEM: &str = "item";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HoldingCounts {
    pub open_tasks: i64,
    pub dates: i64,
    pub items: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanRow {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub orphaned_from: String,
    pub orphaned_at: i64,
}

/// The person in charge of an item: its assignee, or the member who added it.
const ITEM_HOLDER: &str = "COALESCE(assignee_user_id, created_by)";

impl PlannerRepository {
    pub async fn holding_counts(
        &self,
        org_id: &str,
        user_id: &str,
    ) -> Result<HoldingCounts, sqlx::Error> {
        let row = sqlx::query(&format!(
            "SELECT \
               (SELECT COUNT(*) FROM planner_tasks WHERE org_id = ? AND assignee_user_id = ? \
                  AND status = 'open' AND deleted_at IS NULL) AS open_tasks, \
               (SELECT COUNT(*) FROM planner_dates WHERE org_id = ? AND assignee_user_id = ? \
                  AND deleted_at IS NULL) AS dates, \
               (SELECT COUNT(*) FROM planner_items WHERE org_id = ? AND {ITEM_HOLDER} = ? \
                  AND orphaned_at IS NULL AND deleted_at IS NULL) AS items"
        ))
        .bind(org_id)
        .bind(user_id)
        .bind(org_id)
        .bind(user_id)
        .bind(org_id)
        .bind(user_id)
        .fetch_one(self.pool())
        .await?;
        Ok(HoldingCounts {
            open_tasks: row.try_get("open_tasks")?,
            dates: row.try_get("dates")?,
            items: row.try_get("items")?,
        })
    }

    /// Every (org, user) that personally holds something, for the membership check. `org_id`
    /// narrows it to one org; empty = all orgs.
    pub async fn holders(&self, org_id: &str) -> Result<Vec<(String, String)>, sqlx::Error> {
        let rows = sqlx::query(&format!(
            "SELECT org_id, assignee_user_id AS user_id FROM planner_tasks \
               WHERE assignee_user_id IS NOT NULL AND status = 'open' AND deleted_at IS NULL \
                 AND (? = '' OR org_id = ?) \
             UNION \
             SELECT org_id, assignee_user_id FROM planner_dates \
               WHERE assignee_user_id IS NOT NULL AND deleted_at IS NULL AND (? = '' OR org_id = ?) \
             UNION \
             SELECT org_id, {ITEM_HOLDER} FROM planner_items \
               WHERE orphaned_at IS NULL AND deleted_at IS NULL AND (? = '' OR org_id = ?)"
        ))
        .bind(org_id)
        .bind(org_id)
        .bind(org_id)
        .bind(org_id)
        .bind(org_id)
        .bind(org_id)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|r| Ok((r.try_get("org_id")?, r.try_get("user_id")?)))
            .collect()
    }

    /// Marks everything `user_id` holds in `org_id` as ownerless. Returns how many rows changed.
    pub async fn orphan_holdings(
        &self,
        org_id: &str,
        user_id: &str,
        now: i64,
    ) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool().begin().await?;
        let mut n = 0;
        // Done tasks keep their assignee: they are history, not work someone has to pick up.
        for (table, open_only) in [
            ("planner_tasks", " AND status = 'open'"),
            ("planner_dates", ""),
        ] {
            n += sqlx::query(&format!(
                "UPDATE {table} SET assignee_user_id = NULL, orphaned_from = ?, orphaned_at = ?, updated_at = ? \
                 WHERE org_id = ? AND assignee_user_id = ? AND deleted_at IS NULL{open_only}"
            ))
            .bind(user_id)
            .bind(now)
            .bind(now)
            .bind(org_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        n += sqlx::query(&format!(
            "UPDATE planner_items SET assignee_user_id = NULL, orphaned_from = ?, orphaned_at = ?, updated_at = ? \
             WHERE org_id = ? AND {ITEM_HOLDER} = ? AND orphaned_at IS NULL AND deleted_at IS NULL"
        ))
        .bind(user_id)
        .bind(now)
        .bind(now)
        .bind(org_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(n)
    }

    pub async fn list_orphans(&self, org_id: &str) -> Result<Vec<OrphanRow>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT 'task' AS kind, id, title, orphaned_from, orphaned_at FROM planner_tasks \
               WHERE org_id = ? AND orphaned_at IS NOT NULL AND deleted_at IS NULL \
             UNION ALL \
             SELECT 'date', id, title, orphaned_from, orphaned_at FROM planner_dates \
               WHERE org_id = ? AND orphaned_at IS NOT NULL AND deleted_at IS NULL \
             UNION ALL \
             SELECT 'item', id, name, orphaned_from, orphaned_at FROM planner_items \
               WHERE org_id = ? AND orphaned_at IS NOT NULL AND deleted_at IS NULL \
             ORDER BY orphaned_at, kind, title",
        )
        .bind(org_id)
        .bind(org_id)
        .bind(org_id)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|r| {
                let kind: String = r.try_get("kind")?;
                Ok(OrphanRow {
                    kind: match kind.as_str() {
                        KIND_TASK => KIND_TASK,
                        KIND_DATE => KIND_DATE,
                        _ => KIND_ITEM,
                    },
                    id: r.try_get("id")?,
                    title: r.try_get("title")?,
                    orphaned_from: r
                        .try_get::<Option<String>, _>("orphaned_from")?
                        .unwrap_or_default(),
                    orphaned_at: r.try_get("orphaned_at")?,
                })
            })
            .collect()
    }

    /// Hands an ownerless row to `user_id`. False when it is not ownerless (any more).
    pub async fn assign_orphan(
        &self,
        org_id: &str,
        kind: &str,
        id: &str,
        user_id: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let table = match kind {
            KIND_TASK => "planner_tasks",
            KIND_DATE => "planner_dates",
            KIND_ITEM => "planner_items",
            _ => return Ok(false),
        };
        let res = sqlx::query(&format!(
            "UPDATE {table} SET assignee_user_id = ?, orphaned_from = NULL, orphaned_at = NULL, updated_at = ? \
             WHERE id = ? AND org_id = ? AND orphaned_at IS NOT NULL AND deleted_at IS NULL"
        ))
        .bind(user_id)
        .bind(now)
        .bind(id)
        .bind(org_id)
        .execute(self.pool())
        .await?;
        Ok(res.rows_affected() == 1)
    }

    /// Soft-deletes ownerless rows whose grace period ended before `cutoff`. Returns the count.
    pub async fn delete_expired_orphans(&self, cutoff: i64, now: i64) -> Result<u64, sqlx::Error> {
        let mut n = 0;
        for table in ["planner_tasks", "planner_dates", "planner_items"] {
            n += sqlx::query(&format!(
                "UPDATE {table} SET deleted_at = ? \
                 WHERE orphaned_at IS NOT NULL AND orphaned_at < ? AND deleted_at IS NULL"
            ))
            .bind(now)
            .bind(cutoff)
            .execute(self.pool())
            .await?
            .rows_affected();
        }
        Ok(n)
    }
}
