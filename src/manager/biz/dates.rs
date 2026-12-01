//! Important dates: CRUD, occurrences, lunar conversion.

use chrono::NaiveDate;
use tonic::Status;

use super::lunar::LunarDate;
use super::recurrence::{self, Occ, Rule};
use super::{db_err, PlannerBiz, Scope};
use crate::converters::{date_to_pb, fmt_date, lunar_to_pb};
use crate::manager::repository::DateRow;
use crate::manager::validate::{self, DateFields};
use crate::pb::service::planner as pb;

/// The recurrence rule of a stored date.
pub fn rule_of(r: &DateRow) -> Option<Rule> {
    let yearly = r.repeat_rule == "yearly";
    if r.calendar == "lunar" {
        Some(Rule::Lunar {
            date: LunarDate {
                year: r.lunar_year,
                month: r.lunar_month,
                day: r.lunar_day,
                is_leap: r.lunar_leap,
            },
            yearly,
            include_leap: r.leap_policy == "include_leap",
        })
    } else {
        r.solar_date.map(|date| Rule::Solar { date, yearly })
    }
}

impl PlannerBiz {
    fn occurrence_pb(&self, r: &DateRow, o: Occ, today: NaiveDate) -> pb::Occurrence {
        pb::Occurrence {
            date_id: r.id.clone(),
            title: r.title.clone(),
            kind: r.kind.clone(),
            calendar: r.calendar.clone(),
            date: fmt_date(o.date),
            lunar: self.cal.to_lunar(o.date).map(lunar_to_pb),
            years: o.years.unwrap_or(0),
            days_until: (o.date - today).num_days() as i32,
            in_leap_month: o.in_leap_month,
        }
    }

    fn with_next(&self, r: &DateRow, today: NaiveDate) -> pb::ImportantDate {
        let next = rule_of(r)
            .and_then(|rule| recurrence::next_on_or_after(&rule, &self.cal, today))
            .map(|o| self.occurrence_pb(r, o, today));
        date_to_pb(r, next)
    }

    /// Loads a date the caller can see (same org, module on); otherwise NotFound.
    async fn visible_date(&self, user_id: &str, id: &str) -> Result<(Scope, DateRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_date(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("date not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("date not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    /// Contact must be in the org; assignee must be a member; only owner/admin assign others.
    async fn check_links(
        &self,
        scope: &Scope,
        f: &DateFields,
        current_assignee: Option<&str>,
    ) -> Result<(), Status> {
        if let Some(c) = &f.contact_id {
            if !self
                .repo
                .contact_in_org(&scope.org_id, c)
                .await
                .map_err(db_err)?
            {
                return Err(Status::invalid_argument(
                    "contact not found in this organization",
                ));
            }
        }
        let wanted = f.assignee_user_id.as_deref();
        if wanted == current_assignee {
            return Ok(());
        }
        if let Some(a) = wanted {
            if a != scope.user_id && !scope.role.manages() {
                return Err(Status::permission_denied(
                    "only owners and admins assign other people",
                ));
            }
            if !self.orgs.role(a, &scope.org_id).await?.is_member() {
                return Err(Status::invalid_argument(
                    "assignee is not a member of this organization",
                ));
            }
        } else if !scope.role.manages() && current_assignee.is_some() {
            return Err(Status::permission_denied(
                "only owners and admins clear the person in charge",
            ));
        }
        Ok(())
    }

    fn row_from_fields(
        id: String,
        scope: &Scope,
        f: DateFields,
        created_by: String,
        created_at: i64,
        now: i64,
    ) -> DateRow {
        DateRow {
            id,
            org_id: scope.org_id.clone(),
            title: f.title,
            kind: f.kind,
            calendar: f.calendar.clone(),
            solar_date: f.solar_date,
            // Solar dates keep only the solar day; the lunar fields are for lunar dates.
            lunar_year: if f.calendar == "lunar" {
                f.lunar.year
            } else {
                0
            },
            lunar_month: if f.calendar == "lunar" {
                f.lunar.month
            } else {
                0
            },
            lunar_day: if f.calendar == "lunar" {
                f.lunar.day
            } else {
                0
            },
            lunar_leap: f.calendar == "lunar" && f.lunar.is_leap,
            repeat_rule: f.repeat_rule,
            leap_policy: f.leap_policy,
            note: f.note,
            contact_id: f.contact_id,
            budget_id: f.budget_id,
            category_id: f.category_id,
            assignee_user_id: f.assignee_user_id,
            created_by,
            created_at,
            updated_at: now,
            version: 1,
            remind_days_before: f.remind_days_before,
        }
    }

    pub async fn list_dates(
        &self,
        user_id: &str,
        req: pb::ListDatesRequest,
    ) -> Result<pb::ListDatesResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let kind = (!req.kind.is_empty()).then_some(req.kind.as_str());
        let q = req.q.trim();
        let rows = self
            .repo
            .list_dates(&scope.org_id, kind, (!q.is_empty()).then_some(q))
            .await
            .map_err(db_err)?;
        let today = self.today();
        let mut dates: Vec<pb::ImportantDate> =
            rows.iter().map(|r| self.with_next(r, today)).collect();
        // Soonest first; past one-off dates last.
        dates.sort_by_key(|d| d.next.as_ref().map(|n| n.days_until).unwrap_or(i32::MAX));
        Ok(pb::ListDatesResponse { dates })
    }

    pub async fn get_date(&self, user_id: &str, id: &str) -> Result<pb::ImportantDate, Status> {
        let (_, row) = self.visible_date(user_id, id).await?;
        Ok(self.with_next(&row, self.today()))
    }

    pub async fn create_date(
        &self,
        user_id: &str,
        req: pb::CreateDateRequest,
    ) -> Result<pb::ImportantDate, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let mut f = validate::date_input(req.date.as_ref(), &self.cal)?;
        // Nobody named: the creator is in charge (gets the reminders).
        if f.assignee_user_id.is_none() {
            f.assignee_user_id = Some(scope.user_id.clone());
        }
        self.check_links(&scope, &f, Some(scope.user_id.as_str()))
            .await?;
        let now = self.now_ts();
        let row = Self::row_from_fields(
            uuid::Uuid::new_v4().to_string(),
            &scope,
            f,
            scope.user_id.clone(),
            now,
            now,
        );
        self.repo.insert_date(&row).await.map_err(db_err)?;
        Ok(self.with_next(&row, self.today()))
    }

    pub async fn update_date(
        &self,
        user_id: &str,
        req: pb::UpdateDateRequest,
    ) -> Result<pb::ImportantDate, Status> {
        let (scope, current) = self.visible_date(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, current.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "you can only edit dates you created or are in charge of",
            ));
        }
        let f = validate::date_input(req.date.as_ref(), &self.cal)?;
        self.check_links(&scope, &f, current.assignee_user_id.as_deref())
            .await?;
        let row = Self::row_from_fields(
            current.id.clone(),
            &scope,
            f,
            current.created_by.clone(),
            current.created_at,
            self.now_ts(),
        );
        if !self.repo.update_date(&row).await.map_err(db_err)? {
            return Err(Status::not_found("date not found"));
        }
        let saved = self
            .repo
            .find_date(&row.id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("date not found"))?;
        Ok(self.with_next(&saved, self.today()))
    }

    pub async fn delete_date(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteDateResponse, Status> {
        let (scope, current) = self.visible_date(user_id, id).await?;
        if !scope.can_edit(&current.created_by, current.assignee_user_id.as_deref()) {
            return Err(Status::permission_denied(
                "you can only delete dates you created or are in charge of",
            ));
        }
        let deleted = self
            .repo
            .delete_date(&scope.org_id, id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteDateResponse { deleted })
    }

    pub async fn list_occurrences(
        &self,
        user_id: &str,
        req: pb::ListOccurrencesRequest,
    ) -> Result<pb::ListOccurrencesResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let (from, to) = validate::window(&req.from, &req.to)?;
        let rows = self
            .repo
            .list_dates(&scope.org_id, None, None)
            .await
            .map_err(db_err)?;
        let today = self.today();
        let mut occurrences: Vec<pb::Occurrence> = rows
            .iter()
            .flat_map(|r| {
                rule_of(r)
                    .map(|rule| recurrence::occurrences(&rule, &self.cal, from, to))
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |o| (r, o))
            })
            .map(|(r, o)| self.occurrence_pb(r, o, today))
            .collect();
        occurrences.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.title.cmp(&b.title)));
        Ok(pb::ListOccurrencesResponse { occurrences })
    }

    /// Table lookup; no org data, so any signed-in user may call it.
    pub fn convert(&self, req: pb::ConvertDateRequest) -> Result<pb::ConvertDateResponse, Status> {
        let (solar, lunar) = if !req.solar_date.trim().is_empty() {
            let d = validate::parse_date("solar_date", &req.solar_date)?;
            let l = self
                .cal
                .to_lunar(d)
                .ok_or_else(|| Status::out_of_range("date is outside the lunar table"))?;
            (d, l)
        } else {
            let l = req
                .lunar
                .ok_or_else(|| Status::invalid_argument("give solar_date or lunar"))?;
            if l.year == 0 || !(1..=12).contains(&l.month) || !(1..=30).contains(&l.day) {
                return Err(Status::invalid_argument(
                    "lunar needs year, month 1-12 and day 1-30",
                ));
            }
            let l = LunarDate {
                year: l.year,
                month: l.month as u32,
                day: l.day as u32,
                is_leap: l.is_leap,
            };
            let d = self
                .cal
                .to_solar(l)
                .ok_or_else(|| Status::invalid_argument("that lunar day does not exist"))?;
            (d, l)
        };
        let month_days = self
            .cal
            .month(lunar.year, lunar.month, lunar.is_leap)
            .map(|m| m.days as i32)
            .unwrap_or(0);
        Ok(pb::ConvertDateResponse {
            solar_date: fmt_date(solar),
            lunar: Some(lunar_to_pb(lunar)),
            month_days,
            leap_month: self.cal.leap_month(lunar.year) as i32,
        })
    }
}
