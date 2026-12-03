//! Thin gRPC handlers: read the caller from metadata, delegate to biz.

use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::manager::biz::PlannerBiz;
use crate::manager::validate::user_id_from_metadata;
use crate::pb::service::planner as pb;
use crate::pb::service::planner::planner_service_server::PlannerService;

pub struct PlannerHandler {
    biz: Arc<PlannerBiz>,
}

impl PlannerHandler {
    pub fn new(biz: Arc<PlannerBiz>) -> Self {
        Self { biz }
    }
}

#[tonic::async_trait]
impl PlannerService for PlannerHandler {
    async fn list_dates(
        &self,
        r: Request<pb::ListDatesRequest>,
    ) -> Result<Response<pb::ListDatesResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_dates(&user, r.into_inner()).await?,
        ))
    }

    async fn get_date(
        &self,
        r: Request<pb::GetDateRequest>,
    ) -> Result<Response<pb::ImportantDate>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.get_date(&user, &r.into_inner().id).await?,
        ))
    }

    async fn create_date(
        &self,
        r: Request<pb::CreateDateRequest>,
    ) -> Result<Response<pb::ImportantDate>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_date(&user, r.into_inner()).await?,
        ))
    }

    async fn update_date(
        &self,
        r: Request<pb::UpdateDateRequest>,
    ) -> Result<Response<pb::ImportantDate>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_date(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_date(
        &self,
        r: Request<pb::DeleteDateRequest>,
    ) -> Result<Response<pb::DeleteDateResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_date(&user, &r.into_inner().id).await?,
        ))
    }

    async fn list_occurrences(
        &self,
        r: Request<pb::ListOccurrencesRequest>,
    ) -> Result<Response<pb::ListOccurrencesResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_occurrences(&user, r.into_inner()).await?,
        ))
    }

    async fn convert_date(
        &self,
        r: Request<pb::ConvertDateRequest>,
    ) -> Result<Response<pb::ConvertDateResponse>, Status> {
        user_id_from_metadata(r.metadata())?;
        Ok(Response::new(self.biz.convert(r.into_inner())?))
    }

    async fn list_contacts(
        &self,
        r: Request<pb::ListContactsRequest>,
    ) -> Result<Response<pb::ListContactsResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz
                .list_contacts(&user, &r.into_inner().org_id)
                .await?,
        ))
    }

    async fn create_contact(
        &self,
        r: Request<pb::CreateContactRequest>,
    ) -> Result<Response<pb::Contact>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_contact(&user, r.into_inner()).await?,
        ))
    }

    async fn update_contact(
        &self,
        r: Request<pb::UpdateContactRequest>,
    ) -> Result<Response<pb::Contact>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_contact(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_contact(
        &self,
        r: Request<pb::DeleteContactRequest>,
    ) -> Result<Response<pb::DeleteContactResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_contact(&user, &r.into_inner().id).await?,
        ))
    }

    async fn list_tasks(
        &self,
        r: Request<pb::ListTasksRequest>,
    ) -> Result<Response<pb::ListTasksResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_tasks(&user, r.into_inner()).await?,
        ))
    }

    async fn get_task(&self, r: Request<pb::GetTaskRequest>) -> Result<Response<pb::Task>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.get_task(&user, &r.into_inner().id).await?,
        ))
    }

    async fn create_task(
        &self,
        r: Request<pb::CreateTaskRequest>,
    ) -> Result<Response<pb::Task>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_task(&user, r.into_inner()).await?,
        ))
    }

    async fn update_task(
        &self,
        r: Request<pb::UpdateTaskRequest>,
    ) -> Result<Response<pb::Task>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_task(&user, r.into_inner()).await?,
        ))
    }

    async fn complete_task(
        &self,
        r: Request<pb::CompleteTaskRequest>,
    ) -> Result<Response<pb::CompleteTaskResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.complete_task(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_task(
        &self,
        r: Request<pb::DeleteTaskRequest>,
    ) -> Result<Response<pb::DeleteTaskResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_task(&user, &r.into_inner().id).await?,
        ))
    }

    async fn reorder_tasks(
        &self,
        r: Request<pb::ReorderTasksRequest>,
    ) -> Result<Response<pb::ReorderTasksResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.reorder_tasks(&user, r.into_inner()).await?,
        ))
    }

    async fn list_projects(
        &self,
        r: Request<pb::ListProjectsRequest>,
    ) -> Result<Response<pb::ListProjectsResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_projects(&user, r.into_inner()).await?,
        ))
    }

    async fn create_project(
        &self,
        r: Request<pb::CreateProjectRequest>,
    ) -> Result<Response<pb::Project>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_project(&user, r.into_inner()).await?,
        ))
    }

    async fn update_project(
        &self,
        r: Request<pb::UpdateProjectRequest>,
    ) -> Result<Response<pb::Project>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_project(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_project(
        &self,
        r: Request<pb::DeleteProjectRequest>,
    ) -> Result<Response<pb::DeleteProjectResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_project(&user, &r.into_inner().id).await?,
        ))
    }

    async fn list_calendars(
        &self,
        r: Request<pb::ListCalendarsRequest>,
    ) -> Result<Response<pb::ListCalendarsResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz
                .list_calendars(&user, &r.into_inner().org_id)
                .await?,
        ))
    }

    async fn create_calendar(
        &self,
        r: Request<pb::CreateCalendarRequest>,
    ) -> Result<Response<pb::Calendar>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_calendar(&user, r.into_inner()).await?,
        ))
    }

    async fn update_calendar(
        &self,
        r: Request<pb::UpdateCalendarRequest>,
    ) -> Result<Response<pb::Calendar>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_calendar(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_calendar(
        &self,
        r: Request<pb::DeleteCalendarRequest>,
    ) -> Result<Response<pb::DeleteCalendarResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_calendar(&user, &r.into_inner().id).await?,
        ))
    }

    async fn get_event(
        &self,
        r: Request<pb::GetEventRequest>,
    ) -> Result<Response<pb::Event>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.get_event(&user, &r.into_inner().id).await?,
        ))
    }

    async fn create_event(
        &self,
        r: Request<pb::CreateEventRequest>,
    ) -> Result<Response<pb::Event>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_event(&user, r.into_inner()).await?,
        ))
    }

    async fn update_event(
        &self,
        r: Request<pb::UpdateEventRequest>,
    ) -> Result<Response<pb::Event>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_event(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_event(
        &self,
        r: Request<pb::DeleteEventRequest>,
    ) -> Result<Response<pb::DeleteEventResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_event(&user, r.into_inner()).await?,
        ))
    }

    async fn get_agenda(
        &self,
        r: Request<pb::GetAgendaRequest>,
    ) -> Result<Response<pb::GetAgendaResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.get_agenda(&user, r.into_inner()).await?,
        ))
    }

    async fn create_ics_token(
        &self,
        r: Request<pb::CreateIcsTokenRequest>,
    ) -> Result<Response<pb::CreateIcsTokenResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_ics_token(&user, r.into_inner()).await?,
        ))
    }

    async fn list_ics_tokens(
        &self,
        r: Request<pb::ListIcsTokensRequest>,
    ) -> Result<Response<pb::ListIcsTokensResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz
                .list_ics_tokens(&user, &r.into_inner().org_id)
                .await?,
        ))
    }

    async fn revoke_ics_token(
        &self,
        r: Request<pb::RevokeIcsTokenRequest>,
    ) -> Result<Response<pb::RevokeIcsTokenResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.revoke_ics_token(&user, &r.into_inner().id).await?,
        ))
    }

    /// No user header: the secret token in the URL is the credential.
    async fn get_ics_feed(
        &self,
        r: Request<pb::GetIcsFeedRequest>,
    ) -> Result<Response<pb::GetIcsFeedResponse>, Status> {
        Ok(Response::new(
            self.biz.ics_feed(&r.into_inner().token).await?,
        ))
    }

    async fn list_items(
        &self,
        r: Request<pb::ListItemsRequest>,
    ) -> Result<Response<pb::ListItemsResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_items(&user, r.into_inner()).await?,
        ))
    }

    async fn create_item(
        &self,
        r: Request<pb::CreateItemRequest>,
    ) -> Result<Response<pb::Item>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.create_item(&user, r.into_inner()).await?,
        ))
    }

    async fn update_item(
        &self,
        r: Request<pb::UpdateItemRequest>,
    ) -> Result<Response<pb::Item>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.update_item(&user, r.into_inner()).await?,
        ))
    }

    async fn delete_item(
        &self,
        r: Request<pb::DeleteItemRequest>,
    ) -> Result<Response<pb::DeleteItemResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.delete_item(&user, &r.into_inner().id).await?,
        ))
    }

    async fn get_my_holdings(
        &self,
        r: Request<pb::GetMyHoldingsRequest>,
    ) -> Result<Response<pb::Holdings>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.my_holdings(&user, &r.into_inner().org_id).await?,
        ))
    }

    async fn list_orphans(
        &self,
        r: Request<pb::ListOrphansRequest>,
    ) -> Result<Response<pb::ListOrphansResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.list_orphans(&user, &r.into_inner().org_id).await?,
        ))
    }

    async fn assign_orphan(
        &self,
        r: Request<pb::AssignOrphanRequest>,
    ) -> Result<Response<pb::AssignOrphanResponse>, Status> {
        let user = user_id_from_metadata(r.metadata())?;
        Ok(Response::new(
            self.biz.assign_orphan(&user, r.into_inner()).await?,
        ))
    }
}
