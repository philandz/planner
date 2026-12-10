//! Business rules of the planner service.

pub mod calendar;
pub mod contacts;
pub mod dates;
pub mod events;
pub mod items;
pub mod lunar;
pub mod orphans;
pub mod recurrence;
pub mod reminders;
pub mod tasks;

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Asia::Ho_Chi_Minh;
use tonic::Status;

use crate::manager::client::{OrgDirectory, Role};
use crate::manager::repository::PlannerRepository;
use lunar::LunarCalendar;

/// Module key in identity's `org_modules` (ADR-0002).
pub const MODULE: &str = "planner";

pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct PlannerBiz {
    pub(crate) repo: PlannerRepository,
    pub(crate) orgs: Arc<dyn OrgDirectory>,
    pub(crate) cal: Arc<LunarCalendar>,
    pub(crate) clock: Clock,
    /// Days owners have to hand over what a departed member held (ADR-0001 §5).
    pub(crate) orphan_grace_days: i64,
}

/// The caller inside one org: every org-data access goes through one of these (ADR-0001 §8).
#[derive(Debug, Clone)]
pub struct Scope {
    pub org_id: String,
    pub user_id: String,
    pub role: Role,
}

impl Scope {
    /// Members edit what they created or are in charge of; owner/admin edit everything.
    pub fn can_edit(&self, created_by: &str, assignee: Option<&str>) -> bool {
        self.role.manages() || created_by == self.user_id || assignee == Some(self.user_id.as_str())
    }
}

/// Assignee rules shared by dates and tasks (ADR-0001 §4): the person must be a member, and only
/// owner/admin assign someone else or clear the person in charge.
pub(crate) async fn check_assignee(
    orgs: &dyn OrgDirectory,
    scope: &Scope,
    wanted: Option<&str>,
    current: Option<&str>,
) -> Result<(), Status> {
    if wanted == current {
        return Ok(());
    }
    if let Some(a) = wanted {
        if a != scope.user_id && !scope.role.manages() {
            return Err(Status::permission_denied(
                "only owners and admins assign other people",
            ));
        }
        if !orgs.role(a, &scope.org_id).await?.is_member() {
            return Err(Status::invalid_argument(
                "assignee is not a member of this organization",
            ));
        }
    } else if !scope.role.manages() && current.is_some_and(|c| c != scope.user_id) {
        return Err(Status::permission_denied(
            "only owners and admins clear the person in charge",
        ));
    }
    Ok(())
}

pub(crate) fn db_err(e: impl std::fmt::Display) -> Status {
    tracing::error!("planner database error: {e}");
    Status::internal("database error")
}

impl PlannerBiz {
    pub fn new(
        repo: PlannerRepository,
        orgs: Arc<dyn OrgDirectory>,
        cal: Arc<LunarCalendar>,
    ) -> Self {
        Self {
            repo,
            orgs,
            cal,
            clock: Arc::new(Utc::now),
            orphan_grace_days: orphans::DEFAULT_GRACE_DAYS,
        }
    }

    pub fn with_orphan_grace_days(mut self, days: i64) -> Self {
        self.orphan_grace_days = days.max(1);
        self
    }

    /// For tests: a fixed "now".
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    pub fn calendar(&self) -> &LunarCalendar {
        &self.cal
    }

    /// Today in Vietnam.
    pub fn today(&self) -> NaiveDate {
        (self.clock)().with_timezone(&Ho_Chi_Minh).date_naive()
    }

    pub fn now_ts(&self) -> i64 {
        (self.clock)().timestamp()
    }

    /// Resolves the caller in `org_id`. Not a member → NotFound (the org's data does not exist
    /// for them); module off → FailedPrecondition.
    pub async fn scope(&self, user_id: &str, org_id: &str) -> Result<Scope, Status> {
        crate::manager::validate::id("org_id", org_id)?;
        let role = self.orgs.role(user_id, org_id).await?;
        if !role.is_member() {
            return Err(Status::not_found("organization not found"));
        }
        if !self.orgs.module_enabled(org_id, MODULE).await? {
            return Err(Status::failed_precondition(
                "the planner module is off for this organization",
            ));
        }
        Ok(Scope {
            org_id: org_id.to_string(),
            user_id: user_id.to_string(),
            role,
        })
    }
}
