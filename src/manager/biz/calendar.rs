//! Calendars, events, the merged agenda and the ICS feed (Life OS M4).
//!
//! Rights (ADR-0001): every member sees and adds events; members edit/delete what they created,
//! owner/admin everything. Calendars: any member creates; creator or owner/admin edit/delete; the
//! default calendar cannot be deleted (deleting another moves its events there).

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use sha2::{Digest, Sha256};
use tonic::Status;

use super::dates::rule_of;
use super::events::{expand, ics, series_dates, EventRow, ExceptionRow, IcsItem};
use super::recurrence::{self, Repeat};
use super::{db_err, PlannerBiz, Scope};
use crate::converters::fmt_date;
use crate::manager::repository::{CalendarRow, IcsTokenRow};
use crate::manager::validate::{self, EventFields};
use crate::pb::service::planner as pb;

pub const DEFAULT_CALENDAR_NAME: &str = "Lịch chung";
pub const DEFAULT_CALENDAR_COLOR: &str = "#2F62D9";
const DATE_COLOR: &str = "#D63A72";
const TASK_COLOR: &str = "#64748B";
/// ICS feed window around today.
const FEED_PAST_DAYS: i64 = 30;
const FEED_FUTURE_DAYS: i64 = 365;
const MAX_TOKENS_PER_USER: usize = 10;

pub fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn calendar_pb(c: &CalendarRow) -> pb::Calendar {
    pb::Calendar {
        id: c.id.clone(),
        org_id: c.org_id.clone(),
        name: c.name.clone(),
        color: c.color.clone(),
        is_default: c.is_default,
        created_by: c.created_by.clone(),
        created_at: c.created_at,
        updated_at: c.updated_at,
    }
}

fn event_pb(e: &EventRow) -> pb::Event {
    pb::Event {
        id: e.id.clone(),
        org_id: e.org_id.clone(),
        calendar_id: e.calendar_id.clone(),
        title: e.title.clone(),
        note: e.note.clone(),
        location: e.location.clone(),
        all_day: e.all_day,
        start_date: fmt_date(e.start_date),
        end_date: fmt_date(e.end_date),
        start_time: e.start_time.clone().unwrap_or_default(),
        end_time: e.end_time.clone().unwrap_or_default(),
        tz: e.tz.clone(),
        repeat: e.repeat_rule.clone(),
        repeat_until: e.repeat_until.map(fmt_date).unwrap_or_default(),
        created_by: e.created_by.clone(),
        created_at: e.created_at,
        updated_at: e.updated_at,
    }
}

fn token_pb(t: &IcsTokenRow) -> pb::IcsToken {
    pb::IcsToken {
        id: t.id.clone(),
        org_id: t.org_id.clone(),
        label: t.label.clone(),
        created_at: t.created_at,
        last_used_at: t.last_used_at.unwrap_or(0),
    }
}

/// Builds the stored series from the input; `base` keeps id, org and creator.
fn event_row(base: &EventRow, f: EventFields, calendar_id: String, now: i64) -> EventRow {
    EventRow {
        calendar_id,
        title: f.title,
        note: f.note,
        location: f.location,
        all_day: f.all_day,
        start_date: f.start_date,
        end_date: f.end_date,
        start_time: f.start_time,
        end_time: f.end_time,
        repeat_rule: f.repeat.map(Repeat::to_rule).unwrap_or_default(),
        repeat_until: f.repeat_until,
        updated_at: now,
        ..base.clone()
    }
}

impl PlannerBiz {
    // -- calendars ---------------------------------------------------------------------------

    async fn calendars_of(&self, scope: &Scope) -> Result<Vec<CalendarRow>, Status> {
        let mut list = self
            .repo
            .list_calendars(&scope.org_id)
            .await
            .map_err(db_err)?;
        if !list.iter().any(|c| c.is_default) {
            let now = self.now_ts();
            self.repo
                .ensure_default_calendar(&CalendarRow {
                    id: uuid::Uuid::new_v4().to_string(),
                    org_id: scope.org_id.clone(),
                    name: DEFAULT_CALENDAR_NAME.into(),
                    color: DEFAULT_CALENDAR_COLOR.into(),
                    is_default: true,
                    created_by: scope.user_id.clone(),
                    created_at: now,
                    updated_at: now,
                })
                .await
                .map_err(db_err)?;
            list = self
                .repo
                .list_calendars(&scope.org_id)
                .await
                .map_err(db_err)?;
        }
        Ok(list)
    }

    async fn visible_calendar(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<(Scope, CalendarRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_calendar(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("calendar not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("calendar not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    pub async fn list_calendars(
        &self,
        user_id: &str,
        org_id: &str,
    ) -> Result<pb::ListCalendarsResponse, Status> {
        let scope = self.scope(user_id, org_id).await?;
        Ok(pb::ListCalendarsResponse {
            calendars: self
                .calendars_of(&scope)
                .await?
                .iter()
                .map(calendar_pb)
                .collect(),
        })
    }

    pub async fn create_calendar(
        &self,
        user_id: &str,
        req: pb::CreateCalendarRequest,
    ) -> Result<pb::Calendar, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let (name, color) = validate::calendar_input(req.calendar.as_ref())?;
        let now = self.now_ts();
        let row = CalendarRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            name,
            color,
            is_default: false,
            created_by: scope.user_id.clone(),
            created_at: now,
            updated_at: now,
        };
        self.repo.insert_calendar(&row).await.map_err(db_err)?;
        Ok(calendar_pb(&row))
    }

    pub async fn update_calendar(
        &self,
        user_id: &str,
        req: pb::UpdateCalendarRequest,
    ) -> Result<pb::Calendar, Status> {
        let (scope, current) = self.visible_calendar(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only edit calendars you created",
            ));
        }
        let (name, color) = validate::calendar_input(req.calendar.as_ref())?;
        let row = CalendarRow {
            name,
            color,
            updated_at: self.now_ts(),
            ..current
        };
        if !self.repo.update_calendar(&row).await.map_err(db_err)? {
            return Err(Status::not_found("calendar not found"));
        }
        Ok(calendar_pb(&row))
    }

    pub async fn delete_calendar(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteCalendarResponse, Status> {
        let (scope, current) = self.visible_calendar(user_id, id).await?;
        if current.is_default {
            return Err(Status::failed_precondition(
                "the default calendar cannot be deleted",
            ));
        }
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only delete calendars you created",
            ));
        }
        let default = self
            .calendars_of(&scope)
            .await?
            .into_iter()
            .find(|c| c.is_default)
            .ok_or_else(|| Status::internal("no default calendar"))?;
        let deleted = self
            .repo
            .delete_calendar(&scope.org_id, id, &default.id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteCalendarResponse { deleted })
    }

    // -- events ------------------------------------------------------------------------------

    async fn visible_event(&self, user_id: &str, id: &str) -> Result<(Scope, EventRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_event(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("event not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("event not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    /// The calendar the event goes in: the one asked for (must be in the org) or the default.
    async fn calendar_for(&self, scope: &Scope, wanted: Option<&str>) -> Result<String, Status> {
        let calendars = self.calendars_of(scope).await?;
        match wanted {
            Some(id) => calendars
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.id.clone())
                .ok_or_else(|| Status::invalid_argument("calendar not found in this organization")),
            None => Ok(calendars
                .iter()
                .find(|c| c.is_default)
                .map(|c| c.id.clone())
                .unwrap_or_default()),
        }
    }

    /// `occurrence` must be a date of the series.
    fn check_occurrence(e: &EventRow, raw: &str) -> Result<NaiveDate, Status> {
        let occ = validate::parse_date("occurrence_date", raw)?;
        if !series_dates(e, occ, occ).contains(&occ) {
            return Err(Status::invalid_argument(
                "occurrence_date is not an occurrence of this event",
            ));
        }
        Ok(occ)
    }

    pub async fn get_event(&self, user_id: &str, id: &str) -> Result<pb::Event, Status> {
        let (_, row) = self.visible_event(user_id, id).await?;
        Ok(event_pb(&row))
    }

    pub async fn create_event(
        &self,
        user_id: &str,
        req: pb::CreateEventRequest,
    ) -> Result<pb::Event, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let f = validate::event_input(req.event.as_ref())?;
        let calendar_id = self.calendar_for(&scope, f.calendar_id.as_deref()).await?;
        let now = self.now_ts();
        let base = EventRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            calendar_id: String::new(),
            title: String::new(),
            note: String::new(),
            location: String::new(),
            all_day: true,
            start_date: f.start_date,
            end_date: f.end_date,
            start_time: None,
            end_time: None,
            tz: super::tasks::DEFAULT_TZ.into(),
            repeat_rule: String::new(),
            repeat_until: None,
            created_by: scope.user_id.clone(),
            created_at: now,
            updated_at: now,
        };
        let row = event_row(&base, f, calendar_id, now);
        self.repo.insert_event(&row).await.map_err(db_err)?;
        Ok(event_pb(&row))
    }

    pub async fn update_event(
        &self,
        user_id: &str,
        req: pb::UpdateEventRequest,
    ) -> Result<pb::Event, Status> {
        let (scope, current) = self.visible_event(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only edit events you created",
            ));
        }
        let f = validate::event_input(req.event.as_ref())?;
        let now = self.now_ts();
        let repeating = !current.repeat_rule.is_empty();
        let scope_kind = if repeating { req.scope.as_str() } else { "all" };
        match scope_kind {
            "" | "all" => {
                let calendar_id = self.calendar_for(&scope, f.calendar_id.as_deref()).await?;
                let row = event_row(&current, f, calendar_id, now);
                let drop = row.start_date != current.start_date
                    || row.end_date != current.end_date
                    || row.repeat_rule != current.repeat_rule;
                if !self.repo.update_event(&row, drop).await.map_err(db_err)? {
                    return Err(Status::not_found("event not found"));
                }
                Ok(event_pb(&row))
            }
            "this" => {
                let occ = Self::check_occurrence(&current, &req.occurrence_date)?;
                let x = ExceptionRow {
                    event_id: current.id.clone(),
                    occurrence_date: Some(occ),
                    cancelled: false,
                    title: Some(f.title),
                    note: Some(f.note),
                    location: Some(f.location),
                    all_day: Some(f.all_day),
                    start_date: Some(f.start_date),
                    end_date: Some(f.end_date),
                    start_time: f.start_time,
                    end_time: f.end_time,
                };
                self.repo.upsert_exception(&x, now).await.map_err(db_err)?;
                Ok(event_pb(&current))
            }
            "following" => {
                let occ = Self::check_occurrence(&current, &req.occurrence_date)?;
                let calendar_id = self.calendar_for(&scope, f.calendar_id.as_deref()).await?;
                if occ == current.start_date {
                    let row = event_row(&current, f, calendar_id, now);
                    self.repo.update_event(&row, true).await.map_err(db_err)?;
                    return Ok(event_pb(&row));
                }
                let base = EventRow {
                    id: uuid::Uuid::new_v4().to_string(),
                    created_by: scope.user_id.clone(),
                    created_at: now,
                    ..current.clone()
                };
                let new_series = event_row(&base, f, calendar_id, now);
                if !self
                    .repo
                    .split_event(&scope.org_id, &current.id, occ, Some(&new_series), now)
                    .await
                    .map_err(db_err)?
                {
                    return Err(Status::not_found("event not found"));
                }
                Ok(event_pb(&new_series))
            }
            _ => Err(Status::invalid_argument(
                "scope must be all, this or following",
            )),
        }
    }

    pub async fn delete_event(
        &self,
        user_id: &str,
        req: pb::DeleteEventRequest,
    ) -> Result<pb::DeleteEventResponse, Status> {
        let (scope, current) = self.visible_event(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only delete events you created",
            ));
        }
        let now = self.now_ts();
        let repeating = !current.repeat_rule.is_empty();
        let deleted = match (repeating, req.scope.as_str()) {
            (false, _) | (true, "" | "all") => {
                self.repo
                    .delete_event(&scope.org_id, &current.id, now)
                    .await
            }
            (true, "this") => {
                let occ = Self::check_occurrence(&current, &req.occurrence_date)?;
                let x = ExceptionRow {
                    event_id: current.id.clone(),
                    occurrence_date: Some(occ),
                    cancelled: true,
                    ..Default::default()
                };
                self.repo.upsert_exception(&x, now).await.map(|_| true)
            }
            (true, "following") => {
                let occ = Self::check_occurrence(&current, &req.occurrence_date)?;
                if occ == current.start_date {
                    self.repo
                        .delete_event(&scope.org_id, &current.id, now)
                        .await
                } else {
                    self.repo
                        .split_event(&scope.org_id, &current.id, occ, None, now)
                        .await
                }
            }
            _ => {
                return Err(Status::invalid_argument(
                    "scope must be all, this or following",
                ))
            }
        }
        .map_err(db_err)?;
        Ok(pb::DeleteEventResponse { deleted })
    }

    // -- agenda ------------------------------------------------------------------------------

    /// Events, tasks with a due date and important dates between `from` and `to`, sorted.
    async fn agenda_items(
        &self,
        scope: &Scope,
        from: NaiveDate,
        to: NaiveDate,
        tasks: bool,
        dates: bool,
    ) -> Result<Vec<pb::AgendaItem>, Status> {
        let colors: HashMap<String, String> = self
            .calendars_of(scope)
            .await?
            .into_iter()
            .map(|c| (c.id, c.color))
            .collect();
        let events = self
            .repo
            .list_events(&scope.org_id, from, to)
            .await
            .map_err(db_err)?;
        let ids: Vec<&str> = events.iter().map(|e| e.id.as_str()).collect();
        let exceptions = self.repo.exceptions_for(&ids).await.map_err(db_err)?;
        let mut items = Vec::new();
        for e in &events {
            let mine: Vec<ExceptionRow> = exceptions
                .iter()
                .filter(|x| x.event_id == e.id)
                .cloned()
                .collect();
            for i in expand(e, &mine, from, to) {
                items.push(pb::AgendaItem {
                    kind: "event".into(),
                    id: e.id.clone(),
                    occurrence_date: fmt_date(i.occurrence_date),
                    title: i.title,
                    calendar_id: e.calendar_id.clone(),
                    color: colors.get(&e.calendar_id).cloned().unwrap_or_default(),
                    all_day: i.all_day,
                    start_date: fmt_date(i.start_date),
                    end_date: fmt_date(i.end_date),
                    start_time: i.start_time.unwrap_or_default(),
                    end_time: i.end_time.unwrap_or_default(),
                    repeating: !e.repeat_rule.is_empty(),
                    location: i.location,
                    is_exception: i.is_exception,
                    ..Default::default()
                });
            }
        }
        if tasks {
            for (id, title, due, time, done) in self
                .repo
                .tasks_due_between(&scope.org_id, from, to)
                .await
                .map_err(db_err)?
            {
                items.push(pb::AgendaItem {
                    kind: "task".into(),
                    id,
                    title,
                    color: TASK_COLOR.into(),
                    all_day: time.is_none(),
                    start_date: fmt_date(due),
                    end_date: fmt_date(due),
                    start_time: time.clone().unwrap_or_default(),
                    end_time: time.unwrap_or_default(),
                    done,
                    ..Default::default()
                });
            }
        }
        if dates {
            for d in self
                .repo
                .list_dates(&scope.org_id, None, None)
                .await
                .map_err(db_err)?
            {
                let Some(rule) = rule_of(&d) else { continue };
                for o in recurrence::occurrences(&rule, &self.cal, from, to) {
                    items.push(pb::AgendaItem {
                        kind: "date".into(),
                        id: d.id.clone(),
                        occurrence_date: fmt_date(o.date),
                        title: d.title.clone(),
                        color: DATE_COLOR.into(),
                        all_day: true,
                        start_date: fmt_date(o.date),
                        end_date: fmt_date(o.date),
                        repeating: d.repeat_rule == "yearly",
                        date_kind: d.kind.clone(),
                        ..Default::default()
                    });
                }
            }
        }
        items.sort_by(|a, b| {
            a.start_date
                .cmp(&b.start_date)
                .then_with(|| b.all_day.cmp(&a.all_day))
                .then_with(|| a.start_time.cmp(&b.start_time))
                .then_with(|| a.title.cmp(&b.title))
        });
        Ok(items)
    }

    pub async fn get_agenda(
        &self,
        user_id: &str,
        req: pb::GetAgendaRequest,
    ) -> Result<pb::GetAgendaResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let (from, to) = validate::window(&req.from, &req.to)?;
        Ok(pb::GetAgendaResponse {
            items: self
                .agenda_items(&scope, from, to, !req.exclude_tasks, !req.exclude_dates)
                .await?,
        })
    }

    // -- ICS ---------------------------------------------------------------------------------

    pub async fn create_ics_token(
        &self,
        user_id: &str,
        req: pb::CreateIcsTokenRequest,
    ) -> Result<pb::CreateIcsTokenResponse, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let label = req.label.trim().chars().take(80).collect::<String>();
        let existing = self
            .repo
            .list_ics_tokens(&scope.org_id, &scope.user_id)
            .await
            .map_err(db_err)?;
        if existing.len() >= MAX_TOKENS_PER_USER {
            return Err(Status::failed_precondition(format!(
                "at most {MAX_TOKENS_PER_USER} feed links; revoke one first"
            )));
        }
        // 244 random bits from two v4 UUIDs, hex.
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let row = IcsTokenRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            user_id: scope.user_id.clone(),
            label,
            created_at: self.now_ts(),
            last_used_at: None,
        };
        self.repo
            .insert_ics_token(&row, &hash_token(&token))
            .await
            .map_err(db_err)?;
        Ok(pb::CreateIcsTokenResponse {
            info: Some(token_pb(&row)),
            token,
        })
    }

    pub async fn list_ics_tokens(
        &self,
        user_id: &str,
        org_id: &str,
    ) -> Result<pb::ListIcsTokensResponse, Status> {
        let scope = self.scope(user_id, org_id).await?;
        let rows = self
            .repo
            .list_ics_tokens(&scope.org_id, &scope.user_id)
            .await
            .map_err(db_err)?;
        Ok(pb::ListIcsTokensResponse {
            tokens: rows.iter().map(token_pb).collect(),
        })
    }

    pub async fn revoke_ics_token(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::RevokeIcsTokenResponse, Status> {
        validate::id("id", id)?;
        let revoked = self
            .repo
            .revoke_ics_token(user_id, id, self.now_ts())
            .await
            .map_err(db_err)?;
        if !revoked {
            return Err(Status::not_found("feed link not found"));
        }
        Ok(pb::RevokeIcsTokenResponse { revoked })
    }

    /// The feed of the token's owner. Any problem (unknown token, owner left the org, module off)
    /// is the same NotFound, so a URL reveals nothing.
    pub async fn ics_feed(&self, token: &str) -> Result<pb::GetIcsFeedResponse, Status> {
        let not_found = || Status::not_found("feed not found");
        if token.len() != 64 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(not_found());
        }
        let row = self
            .repo
            .use_ics_token(&hash_token(token), self.now_ts())
            .await
            .map_err(db_err)?
            .ok_or_else(not_found)?;
        let scope = self
            .scope(&row.user_id, &row.org_id)
            .await
            .map_err(|_| not_found())?;
        let today = self.today();
        let from = today - Duration::days(FEED_PAST_DAYS);
        let to = today + Duration::days(FEED_FUTURE_DAYS);
        let items = self.agenda_items(&scope, from, to, true, true).await?;
        let ics_items: Vec<IcsItem> = items
            .iter()
            .filter(|i| !(i.kind == "task" && i.done))
            .map(|i| {
                let start = NaiveDate::parse_from_str(&i.start_date, "%Y-%m-%d").unwrap_or(today);
                let end = NaiveDate::parse_from_str(&i.end_date, "%Y-%m-%d").unwrap_or(start);
                let uid = match i.kind.as_str() {
                    "task" => format!("task-{}@philandz", i.id),
                    kind => format!("{kind}-{}-{}@philandz", i.id, i.occurrence_date),
                };
                IcsItem {
                    uid,
                    title: i.title.clone(),
                    description: String::new(),
                    location: i.location.clone(),
                    all_day: i.all_day,
                    start_date: start,
                    end_date: end,
                    start_time: (!i.start_time.is_empty()).then(|| i.start_time.clone()),
                    end_time: (!i.end_time.is_empty()).then(|| i.end_time.clone()),
                    tz: super::tasks::DEFAULT_TZ.into(),
                }
            })
            .collect();
        let name = if row.label.is_empty() {
            "Philandz".to_string()
        } else {
            format!("Philandz · {}", row.label)
        };
        let now = (self.clock)().format("%Y%m%dT%H%M%SZ").to_string();
        Ok(pb::GetIcsFeedResponse {
            ics: ics(&name, &ics_items, &now),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_hash_is_sha256_hex() {
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
