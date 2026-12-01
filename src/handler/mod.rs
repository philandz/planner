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
}
