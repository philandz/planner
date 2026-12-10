//! Contacts of an org (people the dates are about).

use tonic::Status;

use super::{db_err, PlannerBiz, Scope};
use crate::converters::contact_to_pb;
use crate::manager::repository::ContactRow;
use crate::manager::validate;
use crate::pb::service::planner as pb;

impl PlannerBiz {
    async fn visible_contact(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<(Scope, ContactRow), Status> {
        validate::id("id", id)?;
        let row = self
            .repo
            .find_contact(id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| Status::not_found("contact not found"))?;
        let scope = self.scope(user_id, &row.org_id).await.map_err(|e| {
            if e.code() == tonic::Code::NotFound {
                Status::not_found("contact not found")
            } else {
                e
            }
        })?;
        Ok((scope, row))
    }

    pub async fn list_contacts(
        &self,
        user_id: &str,
        org_id: &str,
    ) -> Result<pb::ListContactsResponse, Status> {
        let scope = self.scope(user_id, org_id).await?;
        let rows = self
            .repo
            .list_contacts(&scope.org_id)
            .await
            .map_err(db_err)?;
        Ok(pb::ListContactsResponse {
            contacts: rows.iter().map(contact_to_pb).collect(),
        })
    }

    pub async fn create_contact(
        &self,
        user_id: &str,
        req: pb::CreateContactRequest,
    ) -> Result<pb::Contact, Status> {
        let scope = self.scope(user_id, &req.org_id).await?;
        let f = validate::contact_input(req.contact.as_ref())?;
        let now = self.now_ts();
        let row = ContactRow {
            id: uuid::Uuid::new_v4().to_string(),
            org_id: scope.org_id.clone(),
            name: f.name,
            relation: f.relation,
            phone: f.phone,
            email: f.email,
            note: f.note,
            created_by: scope.user_id.clone(),
            created_at: now,
            updated_at: now,
        };
        self.repo.insert_contact(&row).await.map_err(db_err)?;
        Ok(contact_to_pb(&row))
    }

    pub async fn update_contact(
        &self,
        user_id: &str,
        req: pb::UpdateContactRequest,
    ) -> Result<pb::Contact, Status> {
        let (scope, current) = self.visible_contact(user_id, &req.id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only edit contacts you created",
            ));
        }
        let f = validate::contact_input(req.contact.as_ref())?;
        let row = ContactRow {
            name: f.name,
            relation: f.relation,
            phone: f.phone,
            email: f.email,
            note: f.note,
            updated_at: self.now_ts(),
            ..current
        };
        if !self.repo.update_contact(&row).await.map_err(db_err)? {
            return Err(Status::not_found("contact not found"));
        }
        Ok(contact_to_pb(&row))
    }

    pub async fn delete_contact(
        &self,
        user_id: &str,
        id: &str,
    ) -> Result<pb::DeleteContactResponse, Status> {
        let (scope, current) = self.visible_contact(user_id, id).await?;
        if !scope.can_edit(&current.created_by, None) {
            return Err(Status::permission_denied(
                "you can only delete contacts you created",
            ));
        }
        let deleted = self
            .repo
            .delete_contact(&scope.org_id, id, self.now_ts())
            .await
            .map_err(db_err)?;
        Ok(pb::DeleteContactResponse { deleted })
    }
}
