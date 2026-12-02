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
}
