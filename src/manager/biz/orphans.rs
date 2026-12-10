//! Members who leave an org (ADR-0001 §5). Everything stays in the org; what the member was
//! personally in charge of becomes ownerless. Owner/admin hand it to someone within the grace
//! period, or the daily sweep deletes it (soft delete) when the period ends.

use std::time::Duration;

use tonic::Status;

use super::{db_err, PlannerBiz};
use crate::manager::client::Role;
use crate::manager::repository::orphans::{KIND_DATE, KIND_ITEM, KIND_TASK};
use crate::pb::service::planner as pb;

pub const DEFAULT_GRACE_DAYS: i64 = 30;
const DAY: i64 = 86_400;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OrphanSweep {
    pub checked: u32,
    pub orphaned: u64,
    pub deleted: u64,
}

impl PlannerBiz {
    /// What the caller would leave behind: shown before they leave the org.
    pub async fn my_holdings(&self, user_id: &str, org_id: &str) -> Result<pb::Holdings, Status> {
        let scope = self.scope(user_id, org_id).await?;
        let c = self
            .repo
            .holding_counts(&scope.org_id, &scope.user_id)
            .await
            .map_err(db_err)?;
        Ok(pb::Holdings {
            open_tasks: c.open_tasks as i32,
            dates: c.dates as i32,
            items: c.items as i32,
            grace_days: self.orphan_grace_days as i32,
        })
    }

    pub async fn list_orphans(
        &self,
        user_id: &str,
        org_id: &str,
    ) -> Result<pb::ListOrphansResponse, Status> {
        let scope = self.scope(user_id, org_id).await?;
        if !scope.role.manages() {
            return Err(Status::permission_denied(
                "only owners and admins handle ownerless things",
            ));
        }
        // Catch a member who left since the last daily sweep.
        self.detect_orphans(&scope.org_id).await.map_err(db_err)?;
        let rows = self
            .repo
            .list_orphans(&scope.org_id)
            .await
            .map_err(db_err)?;
        Ok(pb::ListOrphansResponse {
            orphans: rows
                .into_iter()
                .map(|r| pb::Orphan {
                    kind: r.kind.to_string(),
                    id: r.id,
                    title: r.title,
                    orphaned_from: r.orphaned_from,
                    orphaned_at: r.orphaned_at,
                    expires_at: r.orphaned_at + self.orphan_grace_days * DAY,
                })
                .collect(),
            grace_days: self.orphan_grace_days as i32,
        })
    }

    pub async fn assign_orphan(
        &self,
        user_id: &str,
        req: pb::AssignOrphanRequest,
    ) -> Result<pb::AssignOrphanResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        if !scope.role.manages() {
            return Err(Status::permission_denied(
                "only owners and admins handle ownerless things",
            ));
        }
        if ![KIND_TASK, KIND_DATE, KIND_ITEM].contains(&req.kind.as_str()) {
            return Err(Status::invalid_argument("kind must be task, date or item"));
        }
        crate::manager::validate::id("id", &req.id)?;
        crate::manager::validate::id("user_id", &req.user_id)?;
        if !self
            .orgs
            .role(&req.user_id, &scope.org_id)
            .await?
            .is_member()
        {
            return Err(Status::invalid_argument(
                "the new person in charge is not a member of this organization",
            ));
        }
        let assigned = self
            .repo
            .assign_orphan(
                &scope.org_id,
                &req.kind,
                &req.id,
                &req.user_id,
                self.now_ts(),
            )
            .await
            .map_err(db_err)?;
        if !assigned {
            return Err(Status::not_found("nothing ownerless with that id"));
        }
        Ok(pb::AssignOrphanResponse { assigned })
    }

    /// Marks as ownerless what members who are no longer in the org hold. `org_id` empty = all
    /// orgs. A failed membership check never orphans anything: it is retried on the next run.
    /// Safety: when most holders look gone at once (identity misconfigured or a bad deploy), the
    /// run orphans nothing and logs an error instead; members leave one at a time.
    pub async fn detect_orphans(&self, org_id: &str) -> anyhow::Result<OrphanSweep> {
        let mut stats = OrphanSweep::default();
        let mut gone = Vec::new();
        for (org, user) in self.repo.holders(org_id).await? {
            stats.checked += 1;
            match self.orgs.role(&user, &org).await {
                Ok(Role::None) => gone.push((org, user)),
                Ok(_) => {}
                Err(e) => tracing::warn!(%org, %user, "membership check failed, will retry: {e}"),
            }
        }
        if too_many_gone(gone.len(), stats.checked as usize) {
            tracing::error!(
                gone = gone.len(),
                checked = stats.checked,
                "most holders look gone at once: not orphaning anything this run"
            );
            return Ok(stats);
        }
        for (org, user) in gone {
            stats.orphaned += self
                .repo
                .orphan_holdings(&org, &user, self.now_ts())
                .await?;
        }
        Ok(stats)
    }

    /// One daily pass: new ownerless things, then delete what passed the grace period.
    pub async fn sweep_orphans(&self) -> anyhow::Result<OrphanSweep> {
        let mut stats = self.detect_orphans("").await?;
        let now = self.now_ts();
        stats.deleted = self
            .repo
            .delete_expired_orphans(now - self.orphan_grace_days * DAY, now)
            .await?;
        Ok(stats)
    }
}

/// More than half of at least 10 holders gone in one run looks like a fault, not people leaving.
pub(crate) fn too_many_gone(gone: usize, checked: usize) -> bool {
    checked >= 10 && gone * 2 > checked
}

/// Sweeps shortly after start-up, then once a day. Runs whether or not reminders are on.
pub async fn run_daily(biz: std::sync::Arc<PlannerBiz>, hour: u32) {
    let mut wait = Duration::from_secs(60);
    loop {
        tokio::time::sleep(wait).await;
        match biz.sweep_orphans().await {
            Ok(s) => tracing::info!(
                checked = s.checked,
                orphaned = s.orphaned,
                deleted = s.deleted,
                "planner orphan sweep done"
            ),
            Err(e) => tracing::error!("planner orphan sweep failed: {e:#}"),
        }
        wait = super::reminders::delay_until_next_run(chrono::Utc::now(), hour);
    }
}

#[cfg(test)]
mod tests {
    use super::too_many_gone;

    #[test]
    fn a_mass_departure_is_treated_as_a_fault() {
        assert!(!too_many_gone(1, 1));
        assert!(!too_many_gone(5, 9));
        assert!(!too_many_gone(5, 10));
        assert!(too_many_gone(6, 10));
    }
}
