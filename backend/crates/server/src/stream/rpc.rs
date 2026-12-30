//! Serves DeletionService.

use std::sync::Arc;

use connectrpc::{RequestContext, Response, ServiceRequest, ServiceResult};
use idp_api::v1 as pb;
use idp_core::stream::{ClearingUp, OpenDeletions, Service};

use crate::rpcx::{admin, id, time, to_connect};

pub struct Handler(pub Arc<Service>);

fn open(o: OpenDeletions) -> pb::OpenDeletions {
    let accounts = o.accounts.into_iter().map(|(id, at)| pb::GoneAccount {
        id: id.to_string(),
        gone_at: Some(time(at)).into(),
        ..Default::default()
    });
    pb::OpenDeletions {
        program_id: o.client,
        clearing_up: match o.clearing_up {
            ClearingUp::Said => pb::ClearingUp::CLEARING_UP_SAID,
            ClearingUp::NotSaid => pb::ClearingUp::CLEARING_UP_NOT_SAID,
            ClearingUp::NotHeard => pb::ClearingUp::CLEARING_UP_NOT_HEARD,
        }
        .into(),
        count: o.count,
        accounts: accounts.collect(),
        ..Default::default()
    }
}

impl pb::DeletionService for Handler {
    async fn list_open_deletions(
        &self,
        ctx: RequestContext,
        _: ServiceRequest<'_, pb::ListOpenDeletionsRequest>,
    ) -> ServiceResult<pb::ListOpenDeletionsResponse> {
        let all = self.0.open_deletions(admin(&ctx)?.tenant).await;
        Response::ok(pb::ListOpenDeletionsResponse {
            programs: all.map_err(to_connect)?.into_iter().map(open).collect(),
            ..Default::default()
        })
    }

    async fn close_deletion(
        &self,
        ctx: RequestContext,
        r: ServiceRequest<'_, pb::CloseDeletionRequest>,
    ) -> ServiceResult<pb::CloseDeletionResponse> {
        let (by, account) = (admin(&ctx)?, id(r.account_id)?);
        let closed = self.0.close_deletion(by, r.program_id, account).await;
        closed.map_err(to_connect)?;
        Response::ok(pb::CloseDeletionResponse::default())
    }
}
